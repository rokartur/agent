//! TextMate grammars as vscode-textmate runs them for Shiki, so code gets the colors the web gave it: the same grammars
//! and themes (`assets/syntax/grammars.pack`, written by `web/look/grammars.ts`) over the same Oniguruma expressions.
//! The names below follow vscode-textmate's, where every odd-looking rule here is explained by a grammar that needs it.

use std::cell::RefCell;
use std::collections::HashMap;
use std::io::Read as _;
use std::ops::Range;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use flate2::read::GzDecoder;
use onig::{MatchParam, Regex, RegexOptions, Region, SearchOptions, Syntax};
use serde_json::Value;

static PACK: &[u8] = include_bytes!("../assets/syntax/grammars.pack");

/// What the pack says of itself: names people write, the grammars' places in it and the two themes.
static INDEX: LazyLock<(Value, usize)> = LazyLock::new(|| {
    let length = u32::from_le_bytes(PACK[..4].try_into().expect("four bytes")) as usize;
    (unpack(&PACK[4..4 + length]), 4 + length)
});

static THEMES: LazyLock<[Theme; 2]> = LazyLock::new(|| [Theme::new(&INDEX.0["themes"][0]), Theme::new(&INDEX.0["themes"][1])]);

/// Parsed grammars stay for the app's life: every grammar that embeds one shares it.
static GRAMMARS: Mutex<Option<HashMap<&'static str, &'static Value>>> = Mutex::new(None);

type Engines = HashMap<&'static str, Arc<Mutex<Engine>>>;
static ENGINES: Mutex<Option<Engines>> = Mutex::new(None);

fn unpack(bytes: &[u8]) -> Value {
    let mut json = String::new();
    GzDecoder::new(bytes).read_to_string(&mut json).expect("the pack is built with the app");
    serde_json::from_str(&json).expect("the pack is built with the app")
}

fn grammar(name: &'static str) -> &'static Value {
    let mut grammars = GRAMMARS.lock().expect("no panic while held");
    grammars.get_or_insert_default().entry(name).or_insert_with(|| {
        let at = &INDEX.0["grammars"][name]["at"];
        let start = INDEX.1 + at[0].as_u64().expect("an offset") as usize;
        Box::leak(Box::new(unpack(&PACK[start..start + at[1].as_u64().expect("a length") as usize])))
    })
}

/// A color as 0xRRGGBB in the light and the dark theme.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Colors {
    pub light: u32,
    pub dark: u32,
}

/// The color of code no rule colors, which is not the app's text color.
pub static PLAIN: LazyLock<Colors> = LazyLock::new(|| Colors { light: THEMES[0].foreground, dark: THEMES[1].foreground });

/// The grammar for a language name as people write it after a fence, or a file extension.
pub fn find(language: &str) -> Option<Arc<Mutex<Engine>>> {
    let id = language.trim().to_lowercase();
    if matches!(id.as_str(), "" | "text" | "txt" | "plain" | "plaintext") {
        return None;
    }
    let name = INDEX.0["names"].get(&id)?.as_str()?;
    let mut engines = ENGINES.lock().expect("no panic while held");
    Some(engines.get_or_insert_default().entry(name).or_insert_with(|| Arc::new(Mutex::new(Engine::new(name)))).clone())
}

struct Theme {
    foreground: u32,
    root: Trie,
}

#[derive(Clone, Default)]
struct Trie {
    main: ThemeRule,
    with_parents: Vec<ThemeRule>,
    children: HashMap<String, Trie>,
}

#[derive(Clone, Default)]
struct ThemeRule {
    depth: usize,
    /// Nearest first.
    parents: Vec<String>,
    color: Option<u32>,
}

fn hex(color: &Value) -> Option<u32> {
    let digits = color.as_str()?.strip_prefix('#')?;
    u32::from_str_radix(digits.get(..6)?, 16).ok()
}

impl Theme {
    fn new(theme: &Value) -> Self {
        let mut rules = Vec::new();
        for entry in theme["rules"].as_array().into_iter().flatten() {
            let scopes: Vec<&str> = match &entry["scope"] {
                Value::String(scope) => scope.trim_matches(',').split(',').collect(),
                Value::Array(scopes) => scopes.iter().filter_map(Value::as_str).collect(),
                _ => continue,
            };
            for scope in scopes {
                let mut parents: Vec<String> = scope.trim().split(' ').map(Into::into).collect();
                let scope = parents.pop().unwrap_or_default();
                parents.reverse();
                rules.push((scope, parents, hex(&entry["settings"]["foreground"])));
            }
        }
        // Stable, so of two rules for one scope the later one overrides.
        rules.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.len().cmp(&b.1.len())).then_with(|| a.1.cmp(&b.1)));
        let mut root = Trie::default();
        for (scope, parents, color) in rules {
            root.insert(0, &scope, parents, color);
        }
        Self { foreground: hex(&theme["foreground"]).unwrap_or_default(), root }
    }

    /// The rules for a scope's name, the most specific first.
    fn rules(&self, scope: &str) -> Vec<ThemeRule> {
        let mut node = &self.root;
        for part in scope.split('.') {
            let Some(child) = node.children.get(part) else { break };
            node = child;
        }
        let mut rules = node.with_parents.clone();
        rules.push(node.main.clone());
        rules.sort_by(|a, b| {
            let names = |rule: &ThemeRule| rule.parents.iter().filter(|parent| *parent != ">").map(String::len).collect::<Vec<_>>();
            let (left, right) = (names(a), names(b));
            let longer = left.iter().zip(&right).map(|(a, b)| b.cmp(a)).find(|order| order.is_ne());
            b.depth.cmp(&a.depth).then(longer.unwrap_or(std::cmp::Ordering::Equal)).then(b.parents.len().cmp(&a.parents.len()))
        });
        rules
    }
}

impl Trie {
    fn insert(&mut self, depth: usize, scope: &str, parents: Vec<String>, color: Option<u32>) {
        if !scope.is_empty() {
            let (head, tail) = scope.split_once('.').unwrap_or((scope, ""));
            let inherited = Trie { main: self.main.clone(), with_parents: self.with_parents.clone(), children: HashMap::new() };
            return self.children.entry(head.into()).or_insert(inherited).insert(depth + 1, tail, parents, color);
        }
        let rule = if parents.is_empty() { Some(&mut self.main) } else { self.with_parents.iter_mut().find(|rule| rule.parents == parents) };
        match rule {
            Some(rule) => {
                rule.depth = depth;
                rule.color = color.or(rule.color);
            }
            None => self.with_parents.push(ThemeRule { depth, parents, color: color.or(self.main.color) }),
        }
    }
}

fn is_scope(name: &str, pattern: &str) -> bool {
    name.strip_prefix(pattern).is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
}

/// The scopes a piece of text is in, the innermost at the head, with the color they give it.
pub struct Scopes {
    parent: Option<Arc<Scopes>>,
    pub name: Arc<str>,
    pub colors: Colors,
}

impl Scopes {
    /// The names from the innermost out.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        std::iter::successors(Some(self), |scopes| scopes.parent.as_deref()).map(|scopes| &*scopes.name)
    }

    fn matches(&self, parents: &[String]) -> bool {
        let mut scopes = self.parent.as_deref();
        let mut patterns = parents.iter();
        while let Some(mut pattern) = patterns.next() {
            let direct = pattern == ">";
            if direct {
                let Some(next) = patterns.next() else { return false };
                pattern = next;
            }
            loop {
                let Some(current) = scopes else { return false };
                scopes = current.parent.as_deref();
                if is_scope(&current.name, pattern) {
                    break;
                }
                if direct {
                    return false;
                }
            }
        }
        true
    }
}

/// What a line leaves for the next one.
#[derive(Clone)]
pub struct State(Arc<Frame>);

struct Frame {
    parent: Option<Arc<Frame>>,
    rule: usize,
    /// The line `enter` and `anchor` were taken on: on any other they say nothing.
    row: u64,
    enter: usize,
    anchor: Option<usize>,
    ends_line: bool,
    /// The end or while expression with the begin's captures filled in.
    end: Option<Arc<str>>,
    name: Arc<Scopes>,
    content: Arc<Scopes>,
    depth: usize,
}

impl Drop for Frame {
    // A deep stack would overflow the thread's in the nested drops.
    fn drop(&mut self) {
        let mut parent = self.parent.take();
        while let Some(mut frame) = parent.and_then(Arc::into_inner) {
            parent = frame.parent.take();
        }
    }
}

/// Text nested deeper than this keeps the color it has: no grammar's own nesting comes near.
const DEPTH: usize = 500;

/// What the web gives one line before it leaves the rest uncolored. A test on a busy machine gets its colors whole.
const LINE_TIME: Duration = Duration::from_millis(if cfg!(test) { 60_000 } else { 500 });

const END: usize = usize::MAX;
const WHILE: usize = usize::MAX - 1;

struct Name {
    text: Arc<str>,
    captures: bool,
}

struct Rule {
    name: Option<Name>,
    content: Option<Name>,
    kind: Kind,
    /// The expressions tried inside this rule, collected on its first use, without its own end.
    inside: Option<Vec<(usize, usize)>>,
}

enum Kind {
    Capture(Option<usize>),
    Match { source: usize, captures: Vec<Option<usize>> },
    Include { patterns: Vec<usize>, missing: bool },
    Begin { source: usize, captures: Vec<Option<usize>>, end: usize, end_captures: Vec<Option<usize>>, end_last: bool, patterns: Vec<usize>, missing: bool },
    While { source: usize, captures: Vec<Option<usize>>, check: usize, check_captures: Vec<Option<usize>>, patterns: Vec<usize>, missing: bool },
}

/// An expression and its compiled forms for where `\A` and `\G` may match.
struct Source {
    text: Arc<str>,
    anchored: bool,
    references: bool,
    compiled: [Option<usize>; 4],
}

struct Expression {
    /// None when Oniguruma refuses it; it then never matches, as on the web.
    regex: Option<Regex>,
    /// `\G` ties a match to where the search began, so such a result holds for no other place.
    positional: bool,
    text: u64,
    from: usize,
    found: Option<Vec<Range<usize>>>,
}

/// Where names in `include` lead: the grammar they stand in, the one that began it all, and the rules nested nearer.
#[derive(Clone)]
struct Repository {
    own: &'static Value,
    base: &'static Value,
    local: Option<Arc<Nested>>,
}

/// The rules, and where they stand.
type Nested = (&'static Value, Repository);

impl Repository {
    fn get(&self, name: &str) -> Option<&'static Value> {
        match &self.local {
            Some(local) => local.0.get(name).or_else(|| local.1.get(name)),
            None => self.own.get("repository")?.get(name),
        }
    }
}

enum Selector {
    Names(Vec<String>),
    Not(Option<Box<Selector>>),
    All(Vec<Selector>),
    Any(Vec<Selector>),
}

struct Injection {
    selector: Selector,
    first: bool,
    rule: usize,
}

/// One language's compiled rules. It fills in as text needs them, hence `&mut`.
pub struct Engine {
    scopes: HashMap<&'static str, &'static str>,
    included: HashMap<&'static str, Repository>,
    rules: Vec<Option<Rule>>,
    /// Rules by the address of their JSON, which lives as long as the app.
    ids: HashMap<usize, usize>,
    sources: Vec<Source>,
    expressions: Vec<Expression>,
    by_text: HashMap<Arc<str>, usize>,
    injections: Vec<Injection>,
    themed: HashMap<Arc<str>, [Vec<ThemeRule>; 2]>,
    root: State,
    row: u64,
    text: u64,
    texts: u64,
}

/// The text and the scopes of its runs, by where each ends.
pub type Tokens = Vec<(usize, Arc<Scopes>)>;

struct Found {
    rule: usize,
    captures: Vec<Range<usize>>,
}

impl Engine {
    fn new(name: &'static str) -> Self {
        let index = &INDEX.0["grammars"];
        let mut names = vec![name];
        let mut scopes = HashMap::new();
        while let Some(name) = names.pop() {
            let entry = &index[name];
            if scopes.insert(entry["scope"].as_str().unwrap_or_default(), name).is_none() {
                names.extend(entry["embedded"].as_array().into_iter().flatten().filter_map(Value::as_str));
            }
        }
        let own = grammar(name);
        let repository = Repository { own, base: own, local: None };
        let scope: Arc<str> = own["scopeName"].as_str().unwrap_or("unknown").into();
        let plain = Arc::new(Scopes { parent: None, name: scope.clone(), colors: *PLAIN });
        let frame = Frame { parent: None, rule: 0, row: 0, enter: 0, anchor: None, ends_line: false, end: None, name: plain.clone(), content: plain, depth: 0 };
        let mut engine = Self {
            scopes,
            included: HashMap::new(),
            rules: Vec::new(),
            ids: HashMap::new(),
            sources: Vec::new(),
            expressions: Vec::new(),
            by_text: HashMap::new(),
            injections: Vec::new(),
            themed: HashMap::new(),
            root: State(Arc::new(frame)),
            row: 0,
            text: 0,
            texts: 0,
        };
        engine.rule(own, &repository);
        for pair in own["injections"].as_array().into_iter().flatten() {
            engine.inject(pair[0].as_str().unwrap_or_default(), &pair[1], &repository);
        }
        // Grammars that inject themselves into this one, by the scopes they name from the widest in.
        let parts: Vec<&str> = scope.split('.').collect();
        for end in 1..=parts.len() {
            let target = parts[..end].join(".");
            let mut into: Vec<_> =
                engine.scopes.iter().map(|(scope, name)| (*scope, *name)).filter(|(_, name)| index[*name]["inject"].as_array().is_some_and(|all| all.iter().any(|scope| *scope == *target))).collect();
            into.sort();
            for (scope, _) in into {
                let Some(repository) = engine.external(scope, None) else { continue };
                if let Some(selector) = repository.own["injectionSelector"].as_str() {
                    engine.inject(selector, repository.own, &repository);
                }
            }
        }
        engine.injections.sort_by_key(|injection| !injection.first);
        engine
    }

    fn inject(&mut self, selector: &str, rule: &'static Value, repository: &Repository) {
        let rule = self.rule(rule, repository);
        for (selector, first) in selectors(selector) {
            self.injections.push(Injection { selector, first, rule });
        }
    }

    fn external(&mut self, scope: &str, from: Option<&Repository>) -> Option<Repository> {
        if let Some(repository) = self.included.get(scope) {
            return Some(repository.clone());
        }
        let (scope, name) = self.scopes.get_key_value(scope)?;
        let own = grammar(name);
        let repository = Repository { own, base: from.map_or(own, |from| from.base), local: None };
        self.included.insert(scope, repository.clone());
        Some(repository)
    }

    fn rule(&mut self, desc: &'static Value, repository: &Repository) -> usize {
        let key = std::ptr::from_ref(desc) as usize;
        if let Some(id) = self.ids.get(&key) {
            return *id;
        }
        let id = self.rules.len();
        self.ids.insert(key, id);
        self.rules.push(None);
        let is_grammar = desc.get("scopeName").is_some();
        let text = |key: &str| desc.get(key).and_then(Value::as_str).filter(|text| !text.is_empty());
        let captures = |own: &str| desc.get(own).or_else(|| desc.get("captures"));
        let kind = if let Some(expression) = text("match") {
            Kind::Match { source: self.source(expression), captures: self.captures(desc.get("captures"), repository) }
        } else if let Some(begin) = text("begin") {
            let source = self.source(begin);
            let own = self.captures(captures("beginCaptures"), repository);
            if let Some(check) = text("while") {
                let check = self.source(check);
                let check_captures = self.captures(captures("whileCaptures"), repository);
                let (patterns, missing) = self.patterns(desc.get("patterns"), repository);
                Kind::While { source, captures: own, check, check_captures, patterns, missing }
            } else {
                let end = self.source(text("end").unwrap_or("\u{FFFF}"));
                let end_captures = self.captures(captures("endCaptures"), repository);
                let (patterns, missing) = self.patterns(desc.get("patterns"), repository);
                let end_last = desc.get("applyEndPatternLast").is_some_and(|last| last.as_bool().unwrap_or(last.as_u64() == Some(1)));
                Kind::Begin { source, captures: own, end, end_captures, end_last, patterns, missing }
            }
        } else {
            let nested = match desc.get("repository") {
                Some(rules) if !is_grammar => Repository { local: Some(Arc::new((rules, repository.clone()))), ..repository.clone() },
                _ => repository.clone(),
            };
            let (patterns, missing) = match (desc.get("patterns"), desc.get("include")) {
                (None, Some(_)) => {
                    let one = self.pattern(desc, &nested);
                    (one.into_iter().collect(), one.is_none())
                }
                (patterns, _) => self.patterns(patterns, &nested),
            };
            Kind::Include { patterns, missing }
        };
        let name = |text: Option<&str>| text.map(|text| Name { text: text.into(), captures: fill(text, |_| Some("")).is_some() });
        self.rules[id] = Some(Rule { name: name(text(if is_grammar { "scopeName" } else { "name" })), content: name(text("contentName")), kind, inside: None });
        id
    }

    fn captures(&mut self, captures: Option<&'static Value>, repository: &Repository) -> Vec<Option<usize>> {
        let all: Vec<(usize, &'static Value)> = match captures {
            Some(Value::Object(captures)) => captures.iter().filter_map(|(key, capture)| Some((key.parse().ok()?, capture))).collect(),
            Some(Value::Array(captures)) => captures.iter().enumerate().collect(),
            _ => return Vec::new(),
        };
        let mut rules = vec![None; all.iter().map(|(index, _)| index + 1).max().unwrap_or(0)];
        for (index, capture) in all {
            let retokenize = capture.get("patterns").map(|_| self.rule(capture, repository));
            let name = |key: &str| capture.get(key).and_then(Value::as_str).map(|text| Name { text: text.into(), captures: fill(text, |_| Some("")).is_some() });
            self.rules.push(Some(Rule { name: name("name"), content: name("contentName"), kind: Kind::Capture(retokenize), inside: None }));
            rules[index] = Some(self.rules.len() - 1);
        }
        rules
    }

    /// The rules of a list, and whether some of it leads nowhere.
    fn patterns(&mut self, patterns: Option<&'static Value>, repository: &Repository) -> (Vec<usize>, bool) {
        let Some(patterns) = patterns.and_then(Value::as_array) else { return (Vec::new(), false) };
        let rules: Vec<usize> = patterns.iter().filter_map(|pattern| self.pattern(pattern, repository)).collect();
        let missing = rules.len() != patterns.len();
        (rules, missing)
    }

    fn pattern(&mut self, pattern: &'static Value, repository: &Repository) -> Option<usize> {
        let id = match pattern.get("include").and_then(Value::as_str) {
            None => self.rule(pattern, repository),
            Some("$self") => self.rule(repository.own, repository),
            Some("$base") => {
                let base = Repository { own: repository.base, base: repository.base, local: None };
                self.rule(repository.base, &base)
            }
            Some(include) => match include.split_once('#') {
                Some(("", name)) => self.rule(repository.get(name)?, repository),
                Some((scope, name)) => {
                    let external = self.external(scope, Some(repository))?;
                    self.rule(external.get(name)?, &external)
                }
                None => {
                    let external = self.external(include, Some(repository))?;
                    self.rule(external.own, &external)
                }
            },
        };
        // A rule still being built is one that contains itself: it stays.
        let empty = self.rules[id].as_ref().is_some_and(|rule| match &rule.kind {
            Kind::Include { patterns, missing } | Kind::Begin { patterns, missing, .. } | Kind::While { patterns, missing, .. } => *missing && patterns.is_empty(),
            _ => false,
        });
        (!empty).then_some(id)
    }

    fn source(&mut self, text: &str) -> usize {
        // `\z` would match at the end of the line's text, where vscode-textmate wants the end of the file, which it never sees.
        let mut own = String::with_capacity(text.len());
        let (mut anchored, mut references) = (false, false);
        let mut chars = text.chars();
        while let Some(char) = chars.next() {
            if char != '\\' {
                own.push(char);
                continue;
            }
            match chars.next() {
                Some('z') => own.push_str("$(?!\\n)(?<!\\n)"),
                Some(next) => {
                    anchored |= matches!(next, 'A' | 'G');
                    references |= next.is_ascii_digit();
                    own.extend(['\\', next]);
                }
                None => own.push('\\'),
            }
        }
        self.sources.push(Source { text: own.into(), anchored, references, compiled: [None; 4] });
        self.sources.len() - 1
    }

    /// The compiled form of a source where `\A` and `\G` may match or not.
    fn compiled(&mut self, source: usize, start: bool, anchor: bool) -> usize {
        let slot = usize::from(start) * 2 + usize::from(anchor);
        if let Some(expression) = self.sources[source].compiled[slot] {
            return expression;
        }
        let text = anchors(&self.sources[source].text, self.sources[source].anchored, start, anchor);
        let expression = self.expression(text);
        self.sources[source].compiled[slot] = Some(expression);
        expression
    }

    fn expression(&mut self, text: Arc<str>) -> usize {
        if let Some(expression) = self.by_text.get(&text) {
            return *expression;
        }
        let regex = Regex::with_options(&text, RegexOptions::REGEX_OPTION_CAPTURE_GROUP, Syntax::default()).ok();
        self.expressions.push(Expression { regex, positional: text.contains("\\G"), text: 0, from: 0, found: None });
        self.by_text.insert(text, self.expressions.len() - 1);
        self.expressions.len() - 1
    }

    /// The expressions to try inside a rule: those of its patterns, with included lists opened.
    fn inside(&mut self, rule: usize) -> &[(usize, usize)] {
        if self.rules[rule].as_ref().is_some_and(|rule| rule.inside.is_none()) {
            let mut found = Vec::new();
            match &self.rules[rule].as_ref().expect("built").kind {
                Kind::Match { source, .. } => found.push((*source, rule)),
                Kind::Capture(_) => {}
                Kind::Include { patterns, .. } | Kind::Begin { patterns, .. } | Kind::While { patterns, .. } => patterns.iter().for_each(|rule| self.collect(*rule, &mut found, &mut Vec::new())),
            }
            self.rules[rule].as_mut().expect("built").inside = Some(found);
        }
        self.rules[rule].as_ref().and_then(|rule| rule.inside.as_deref()).unwrap_or_default()
    }

    fn collect(&self, id: usize, found: &mut Vec<(usize, usize)>, open: &mut Vec<usize>) {
        match &self.rules[id].as_ref().expect("built").kind {
            Kind::Match { source, .. } | Kind::Begin { source, .. } | Kind::While { source, .. } => found.push((*source, id)),
            Kind::Capture(_) => {}
            Kind::Include { patterns, .. } if !open.contains(&id) => {
                open.push(id);
                patterns.iter().for_each(|rule| self.collect(*rule, found, open));
                open.pop();
            }
            Kind::Include { .. } => {}
        }
    }

    /// The first match of an expression at or after `from`. A result holds for every later place up to where it was
    /// found, so the many rules that share an expression search a line once.
    fn search(&mut self, expression: usize, text: &str, from: usize) -> Option<usize> {
        thread_local!(static REGION: RefCell<Region> = RefCell::new(Region::new()));
        let id = self.text;
        let expression = &mut self.expressions[expression];
        let regex = expression.regex.as_ref()?;
        let known = !expression.positional && expression.text == id && expression.from <= from && expression.found.as_ref().is_none_or(|found| found[0].start >= from);
        if !known {
            expression.found = REGION.with_borrow_mut(|region| {
                region.clear();
                let result = regex.search_with_param(text, from, text.len(), SearchOptions::SEARCH_OPTION_NONE, Some(region), MatchParam::default());
                // An unmatched group is an empty one at the end, past every other.
                matches!(result, Ok(Some(_))).then(|| (0..region.len()).map(|group| region.pos(group).map_or(usize::MAX..usize::MAX, |(start, end)| start..end)).collect())
            });
            (expression.text, expression.from) = (id, from);
        }
        expression.found.as_ref().map(|found| found[0].start)
    }

    /// The earliest match inside `rule`, the first listed of those at one place.
    fn next(&mut self, rule: usize, end: Option<&Arc<str>>, text: &str, start: bool, at: usize, anchor: bool) -> Option<Found> {
        let mut best: Option<(usize, usize, usize)> = None;
        let own = match &self.rules[rule].as_ref().expect("built").kind {
            Kind::Begin { end: source, end_last, .. } => Some((*source, *end_last)),
            _ => None,
        };
        let own = own.map(|(source, last)| (self.closing(source, end, start, anchor), last));
        let try_one = |engine: &mut Self, expression: usize, rule: usize, best: &mut Option<(usize, usize, usize)>| {
            if let Some(found) = engine.search(expression, text, at)
                && best.is_none_or(|(place, _, _)| found < place)
            {
                *best = Some((found, expression, rule));
            }
            best.is_some_and(|(place, _, _)| place == at)
        };
        let done = own.is_some_and(|(expression, last)| !last && try_one(self, expression, END, &mut best));
        if !done {
            for index in 0..self.inside(rule).len() {
                let (source, inner) = self.inside(rule)[index];
                let expression = self.compiled(source, start, anchor);
                if try_one(self, expression, inner, &mut best) {
                    break;
                }
            }
            if let Some((expression, true)) = own
                && best.is_none_or(|(place, _, _)| place != at)
            {
                try_one(self, expression, END, &mut best);
            }
        }
        let (_, expression, rule) = best?;
        Some(Found { rule, captures: self.expressions[expression].found.clone()? })
    }

    /// An end or while expression, with the begin's text in it where it refers back.
    fn closing(&mut self, source: usize, end: Option<&Arc<str>>, start: bool, anchor: bool) -> usize {
        match end {
            Some(end) if self.sources[source].references => {
                let text = anchors(end, self.sources[source].anchored, start, anchor);
                self.expression(text)
            }
            _ => self.compiled(source, start, anchor),
        }
    }

    fn next_or_injected(&mut self, stack: &Frame, text: &str, start: bool, at: usize, anchor: bool) -> Option<Found> {
        let own = self.next(stack.rule, stack.end.as_ref(), text, start, at, anchor);
        if self.injections.is_empty() {
            return own;
        }
        let mut names: Vec<&str> = stack.content.names().collect();
        names.reverse();
        let mut best: Option<(Found, bool)> = None;
        for index in 0..self.injections.len() {
            let Injection { selector, first, rule } = &self.injections[index];
            let (first, rule) = (*first, *rule);
            if !selector.matches(&names) {
                continue;
            }
            let Some(found) = self.next(rule, None, text, start, at, anchor) else { continue };
            let place = found.captures[0].start;
            if best.as_ref().is_none_or(|(best, _)| place < best.captures[0].start) {
                best = Some((found, first));
            }
            if place == at {
                break;
            }
        }
        match (own, best) {
            (Some(own), Some((injected, first))) => {
                let (own_at, injected_at) = (own.captures[0].start, injected.captures[0].start);
                Some(if injected_at < own_at || first && injected_at == own_at { injected } else { own })
            }
            (own, injected) => own.or(injected.map(|(found, _)| found)),
        }
    }

    fn push_scopes(&mut self, scopes: &Arc<Scopes>, names: Option<Arc<str>>) -> Arc<Scopes> {
        let Some(names) = names else { return scopes.clone() };
        let mut scopes = scopes.clone();
        for name in names.split(' ') {
            let name: Arc<str> = if name.len() == names.len() { names.clone() } else { name.into() };
            let mut next = Scopes { colors: scopes.colors, parent: Some(scopes), name: name.clone() };
            let rules = self.themed.entry(name).or_insert_with_key(|name| [THEMES[0].rules(name), THEMES[1].rules(name)]);
            let color = |rules: &[ThemeRule]| rules.iter().find(|rule| next.matches(&rule.parents)).and_then(|rule| rule.color);
            let (light, dark) = (color(&rules[0]), color(&rules[1]));
            next.colors = Colors { light: light.unwrap_or(next.colors.light), dark: dark.unwrap_or(next.colors.dark) };
            scopes = Arc::new(next);
        }
        scopes
    }

    fn name(&self, rule: usize, content: bool, text: &str, captures: &[Range<usize>]) -> Option<Arc<str>> {
        let rule = self.rules[rule].as_ref()?;
        let name = if content { rule.content.as_ref()? } else { rule.name.as_ref()? };
        if !name.captures {
            return Some(name.text.clone());
        }
        Some(fill(&name.text, |group| captures.get(group).map(|range| text.get(range.clone()).unwrap_or_default())).map_or_else(|| name.text.clone(), Into::into))
    }

    /// The colors of one line, given without its line break, and the state for the next.
    pub fn line(&mut self, line: &str, state: Option<&State>) -> (Tokens, State) {
        self.row += 1;
        let text = format!("{line}\n");
        let first = state.is_none();
        let stack = state.unwrap_or(&self.root).0.clone();
        let mut tokens = Writer(Vec::new());
        let stack = self.tokenize(&text, first, 0, stack, &mut tokens, true, Instant::now() + LINE_TIME);
        for (end, _) in &mut tokens.0 {
            *end = (*end).min(line.len());
        }
        (tokens.0, State(stack))
    }

    #[allow(clippy::too_many_arguments)]
    fn tokenize(&mut self, text: &str, mut first: bool, mut at: usize, mut stack: Arc<Frame>, out: &mut Writer, check: bool, until: Instant) -> Arc<Frame> {
        self.texts += 1;
        self.text = self.texts;
        let mut anchor = None;
        if check {
            anchor = stack.ends_line.then_some(0);
            let mut frames = Vec::new();
            let mut frame = Some(stack.clone());
            while let Some(current) = frame {
                frame = current.parent.clone();
                if let Kind::While { check, .. } = self.rules[current.rule].as_ref().expect("built").kind {
                    frames.push((current, check));
                }
            }
            for (frame, check) in frames.into_iter().rev() {
                let expression = self.closing(check, frame.end.as_ref(), first, anchor == Some(at));
                let Some(captures) = self.search(expression, text, at).and_then(|_| self.expressions[expression].found.clone()) else {
                    stack = frame.parent.clone().unwrap_or(frame);
                    break;
                };
                out.write(captures[0].start, &frame.content);
                self.write_captures(text, first, &frame, out, WHILE, &captures, until);
                out.write(captures[0].end, &frame.content);
                anchor = Some(captures[0].end);
                if captures[0].end > at {
                    at = captures[0].end;
                    first = false;
                }
            }
        }
        loop {
            let found = if Instant::now() < until && stack.depth < DEPTH { self.next_or_injected(&stack, text, first, at, anchor == Some(at)) } else { None };
            let Some(Found { rule, captures }) = found else {
                out.write(text.len(), &stack.content);
                return stack;
            };
            let whole = captures[0].clone();
            let advanced = whole.end > at;
            out.write(whole.start, &stack.content);
            if rule == END {
                let closing = Arc::new(stack.with_content(&stack.name));
                self.write_captures(text, first, &closing, out, END, &captures, until);
                out.write(whole.end, &closing.content);
                let entered = (closing.row == self.row).then_some(closing.enter);
                anchor = closing.anchor.filter(|_| closing.row == self.row);
                if !advanced && entered == Some(at) {
                    // Pushed and popped at one place: it would go on forever.
                    out.write(text.len(), &closing.content);
                    return closing;
                }
                stack = stack.parent.clone().expect("the root has no end");
            } else {
                let name = self.name(rule, false, text, &captures);
                let scopes = self.push_scopes(&stack.content, name);
                let mut pushed = Frame {
                    parent: Some(stack.clone()),
                    rule,
                    row: self.row,
                    enter: at,
                    anchor,
                    ends_line: whole.end == text.len(),
                    end: None,
                    name: scopes.clone(),
                    content: scopes,
                    depth: stack.depth + 1,
                };
                let closing = match self.rules[rule].as_ref().expect("built").kind {
                    Kind::Begin { end, .. } => Some(end),
                    Kind::While { check, .. } => Some(check),
                    _ => None,
                };
                self.write_captures(text, first, &pushed, out, rule, &captures, until);
                out.write(whole.end, &pushed.content);
                if let Some(closing) = closing {
                    anchor = Some(whole.end);
                    let content = self.name(rule, true, text, &captures);
                    pushed.content = self.push_scopes(&pushed.name, content);
                    if self.sources[closing].references {
                        pushed.end = Some(refer(&self.sources[closing].text, text, &captures));
                    }
                    let entered = std::iter::successors(Some(&stack), |frame| frame.parent.as_ref()).take_while(|frame| frame.row == self.row && frame.enter == at);
                    if !advanced && entered.into_iter().any(|frame| frame.rule == rule) {
                        out.write(text.len(), &stack.content);
                        return stack;
                    }
                    stack = Arc::new(pushed);
                } else if !advanced {
                    let stack = stack.parent.clone().unwrap_or(stack);
                    out.write(text.len(), &stack.content);
                    return stack;
                }
            }
            if advanced {
                at = whole.end;
                first = false;
            }
        }
    }

    /// Colors a match's groups by the captures of `rule`, or of the frame's rule for its end and while.
    #[allow(clippy::too_many_arguments)]
    fn write_captures(&mut self, text: &str, first: bool, stack: &Frame, out: &mut Writer, rule: usize, groups: &[Range<usize>], until: Instant) {
        let of = if rule >= WHILE { stack.rule } else { rule };
        let captures = match (&self.rules[of].as_ref().expect("built").kind, rule) {
            (Kind::Begin { end_captures, .. }, END) => end_captures,
            (Kind::While { check_captures, .. }, WHILE) => check_captures,
            (Kind::Match { captures, .. } | Kind::Begin { captures, .. } | Kind::While { captures, .. }, _) => captures,
            _ => return,
        }
        .clone();
        let mut open: Vec<(Arc<Scopes>, usize)> = Vec::new();
        for (capture, group) in captures.iter().zip(groups) {
            let Some(capture) = *capture else { continue };
            if group.is_empty() {
                continue;
            }
            if group.start > groups[0].end {
                break;
            }
            while let Some((scopes, end)) = open.pop_if(|(_, end)| *end <= group.start) {
                out.write(end, &scopes);
            }
            out.write(group.start, open.last().map_or(&stack.content, |(scopes, _)| scopes));
            let name = self.name(capture, false, text, groups);
            let Kind::Capture(retokenize) = self.rules[capture].as_ref().expect("built").kind else { continue };
            if let Some(rule) = retokenize {
                let name = self.push_scopes(&stack.content, name);
                let content = self.name(capture, true, text, groups);
                let content = self.push_scopes(&name, content);
                let frame = Frame {
                    parent: Some(Arc::new(stack.with_content(&stack.content))),
                    rule,
                    row: self.row,
                    enter: group.start,
                    anchor: None,
                    ends_line: false,
                    end: None,
                    name,
                    content,
                    depth: stack.depth + 1,
                };
                let outer = self.text;
                self.tokenize(&text[..group.end], first && group.start == 0, group.start, Arc::new(frame), out, false, until);
                self.text = outer;
            } else if name.is_some() {
                let scopes = self.push_scopes(open.last().map_or(&stack.content, |(scopes, _)| scopes), name);
                open.push((scopes, group.end));
            }
        }
        while let Some((scopes, end)) = open.pop() {
            out.write(end, &scopes);
        }
    }
}

impl Frame {
    fn with_content(&self, content: &Arc<Scopes>) -> Self {
        Self {
            parent: self.parent.clone(),
            rule: self.rule,
            row: self.row,
            enter: self.enter,
            anchor: self.anchor,
            ends_line: self.ends_line,
            end: self.end.clone(),
            name: self.name.clone(),
            content: content.clone(),
            depth: self.depth,
        }
    }
}

struct Writer(Tokens);

impl Writer {
    fn write(&mut self, end: usize, scopes: &Arc<Scopes>) {
        if end > self.0.last().map_or(0, |(end, _)| *end) {
            self.0.push((end, scopes.clone()));
        }
    }
}

/// `\A` and `\G` where they may not match become a character no text has.
fn anchors(text: &Arc<str>, anchored: bool, start: bool, anchor: bool) -> Arc<str> {
    if !anchored || start && anchor {
        return text.clone();
    }
    let mut own = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(char) = chars.next() {
        own.push(char);
        if char == '\\' {
            own.extend(chars.next().map(|next| if next == 'A' && !start || next == 'G' && !anchor { '\u{FFFF}' } else { next }));
        }
    }
    own.into()
}

/// Puts the text of the begin's groups where its end refers to them.
fn refer(source: &str, text: &str, captures: &[Range<usize>]) -> Arc<str> {
    let mut own = String::new();
    let mut rest = source;
    while let Some(slash) = rest.find('\\') {
        own.push_str(&rest[..slash]);
        rest = &rest[slash + 1..];
        let digits = rest.len() - rest.trim_start_matches(|char: char| char.is_ascii_digit()).len();
        if digits == 0 {
            own.push('\\');
            let next = rest.chars().next().map_or(0, char::len_utf8);
            own.push_str(&rest[..next]);
            rest = &rest[next..];
            continue;
        }
        let group = rest[..digits].parse::<usize>().ok().and_then(|group| text.get(captures.get(group)?.clone())).unwrap_or_default();
        for char in group.chars() {
            if "-\\{}*+?|^$.,[]()#".contains(char) || char.is_whitespace() {
                own.push('\\');
            }
            own.push(char);
        }
        rest = &rest[digits..];
    }
    own.push_str(rest);
    own.into()
}

/// A scope's name with `$1` and `${1:/downcase}` replaced by the text of groups, or none when it has no such place.
fn fill<'t>(name: &str, group: impl Fn(usize) -> Option<&'t str>) -> Option<String> {
    let mut own = String::new();
    let mut rest = name;
    let mut filled = false;
    while let Some(dollar) = rest.find('$') {
        own.push_str(&rest[..dollar]);
        let after = &rest[dollar + 1..];
        let braced = after.strip_prefix('{');
        let digits = braced.unwrap_or(after);
        let count = digits.len() - digits.trim_start_matches(|char: char| char.is_ascii_digit()).len();
        let command = match braced {
            Some(_) => ["downcase", "upcase"].into_iter().find(|command| digits[count..].strip_prefix(":/").and_then(|rest| rest.strip_prefix(command)).is_some_and(|rest| rest.starts_with('}'))),
            None => Some(""),
        };
        let (Some(command), Ok(index)) = (command, digits[..count].parse::<usize>()) else {
            own.push('$');
            rest = after;
            continue;
        };
        filled = true;
        let length = if braced.is_some() { 1 + count + 2 + command.len() + 1 } else { count };
        match group(index).map(|text| text.trim_start_matches('.')) {
            Some(text) if command == "downcase" => own.push_str(&text.to_lowercase()),
            Some(text) if command == "upcase" => own.push_str(&text.to_uppercase()),
            Some(text) => own.push_str(text),
            None => own.push_str(&rest[dollar..dollar + 1 + length]),
        }
        rest = &after[length..];
    }
    own.push_str(rest);
    filled.then_some(own)
}

impl Selector {
    fn matches(&self, scopes: &[&str]) -> bool {
        match self {
            Self::Names(names) => {
                let mut scopes = scopes.iter();
                names.iter().all(|name| scopes.any(|scope| is_scope(scope, name)))
            }
            Self::Not(inner) => inner.as_ref().is_some_and(|inner| !inner.matches(scopes)),
            Self::All(all) => all.iter().all(|one| one.matches(scopes)),
            Self::Any(any) => any.iter().any(|one| one.matches(scopes)),
        }
    }
}

/// Reads an injection's selector, such as `L:source.ts -comment -(string | regexp)`: each part with whether it goes
/// before the grammar's own rules.
fn selectors(text: &str) -> Vec<(Selector, bool)> {
    let mut tokens = Vec::new();
    let mut rest = text;
    while let Some(char) = rest.chars().next() {
        let word = |char: char| char.is_alphanumeric() || matches!(char, '_' | '.' | ':');
        let length = if rest.starts_with("L:") || rest.starts_with("R:") {
            2
        } else if word(char) {
            rest.find(|char| !word(char) && char != '-').unwrap_or(rest.len())
        } else {
            char.len_utf8()
        };
        if word(char) || ",|-()".contains(char) {
            tokens.push(&rest[..length]);
        }
        rest = &rest[length..];
    }
    tokens.reverse();
    let mut all = Vec::new();
    while let Some(token) = tokens.last() {
        let first = *token == "L:";
        if token.len() == 2 && token.ends_with(':') {
            tokens.pop();
        }
        all.push((conjunction(&mut tokens), first));
        if tokens.pop() != Some(",") {
            break;
        }
    }
    all
}

fn conjunction(tokens: &mut Vec<&str>) -> Selector {
    Selector::All(std::iter::from_fn(|| operand(tokens)).collect())
}

fn operand(tokens: &mut Vec<&str>) -> Option<Selector> {
    let name = |token: &&str| token.starts_with(|char: char| char.is_alphanumeric() || matches!(char, '_' | '.' | ':'));
    match *tokens.last()? {
        "-" => {
            tokens.pop();
            Some(Selector::Not(operand(tokens).map(Box::new)))
        }
        "(" => {
            tokens.pop();
            let mut any = vec![conjunction(tokens)];
            while matches!(tokens.last(), Some(&("|" | ","))) {
                tokens.pop();
                any.push(conjunction(tokens));
            }
            if tokens.last() == Some(&")") {
                tokens.pop();
            }
            Some(Selector::Any(any))
        }
        token if name(&token) => Some(Selector::Names(std::iter::from_fn(|| tokens.pop_if(|token| name(token)).map(Into::into)).collect())),
        _ => None,
    }
}
