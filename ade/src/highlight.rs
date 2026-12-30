//! Code's colors: whole texts and growing ones, made off the main thread in the two themes the web's code blocks and
//! diffs use whatever theme the app wears. The editor instead names its spans and takes the app theme's colors.

use std::collections::{HashMap, VecDeque};
use std::hash::{BuildHasher as _, RandomState};
use std::ops::Range;
use std::rc::Rc;
use std::sync::{Arc, LazyLock, Mutex};

use gpui_kit::base::input::{EditorState, FoldRange, HighlightStyleResolver, InputEdit, InputHighlighter, InputHighlighterFactory, Rope};
use gpui_kit::{Context, HighlightStyle, Hsla, SharedString, Task, Window, rgb};

use crate::textmate::{self, Colors, Engine, PLAIN, State};

/// One line's colors by where each ends.
pub type Line = Arc<[(usize, Colors)]>;

/// The color of highlighted code that no rule colors.
pub fn plain(dark: bool) -> Hsla {
    color(*PLAIN, dark)
}

fn color(colors: Colors, dark: bool) -> Hsla {
    rgb(if dark { colors.dark } else { colors.light }).into()
}

/// The colored ranges of a line.
pub fn colors(line: &Line, dark: bool) -> impl Iterator<Item = (Range<usize>, Hsla)> {
    let mut start = 0;
    line.iter().map(move |(end, colors)| (std::mem::replace(&mut start, *end)..*end, color(*colors, dark)))
}

fn line(engine: &mut Engine, text: &str, state: Option<&State>) -> (Line, State) {
    let (tokens, state) = engine.line(text.strip_suffix('\r').unwrap_or(text), state);
    let mut runs: Vec<(usize, Colors)> = Vec::new();
    for (end, scopes) in tokens {
        match runs.last_mut() {
            Some((last, colors)) if *colors == scopes.colors => *last = end,
            _ => runs.push((end, scopes.colors)),
        }
    }
    (runs.into(), state)
}

/// Finished texts, so code scrolled away and back, or a block drawn again, has its colors at once.
#[derive(Default)]
struct Cache {
    texts: HashMap<u64, Arc<Vec<Line>>>,
    order: VecDeque<u64>,
    lines: usize,
}

/// About 50 MB of dense code.
const CACHED_LINES: usize = 200_000;

static CACHE: LazyLock<Mutex<Cache>> = LazyLock::new(Mutex::default);
static HASHER: LazyLock<RandomState> = LazyLock::new(RandomState::new);

impl Cache {
    fn put(&mut self, key: u64, lines: Arc<Vec<Line>>) {
        self.lines += lines.len();
        if let Some(old) = self.texts.insert(key, lines) {
            self.lines -= old.len();
        } else {
            self.order.push_back(key);
        }
        while self.lines > CACHED_LINES && self.order.len() > 1 {
            let oldest = self.order.pop_front().and_then(|key| self.texts.remove(&key));
            self.lines -= oldest.map_or(0, |lines| lines.len());
        }
    }
}

/// The colors of one text, which come after it: a view shows the plain text and draws again when this notifies. A text
/// that only grew keeps the lines it has, and of one still growing the last line waits until it ends.
pub struct Highlighted {
    language: SharedString,
    code: SharedString,
    growing: bool,
    lines: Arc<Vec<Line>>,
    state: Option<State>,
    /// Where the first line without colors starts; past the end once all have them.
    at: usize,
    work: Option<Task<()>>,
}

/// So many lines at a time, so a long file's first screen has its colors before the rest is read.
const CHUNK: usize = 400;

struct Chunk {
    lines: Vec<Line>,
    state: Option<State>,
    at: usize,
}

fn chunk(engine: &Mutex<Engine>, code: &str, growing: bool, mut at: usize, mut state: Option<State>) -> Chunk {
    let mut engine = engine.lock().expect("no panic while held");
    let mut lines = Vec::new();
    while lines.len() < CHUNK && at <= code.len() {
        let end = code[at..].find('\n').map(|end| at + end);
        if end.is_none() && growing {
            break;
        }
        let end = end.unwrap_or(code.len());
        let (colors, next) = line(&mut engine, &code[at..end], state.as_ref());
        lines.push(colors);
        state = Some(next);
        at = end + 1;
    }
    Chunk { lines, state, at }
}

impl Highlighted {
    pub fn new(language: impl Into<SharedString>, code: impl Into<SharedString>, growing: bool, cx: &mut Context<Self>) -> Self {
        let mut this = Self { language: language.into(), code: SharedString::default(), growing: false, lines: Arc::default(), state: None, at: 0, work: None };
        this.set(code.into(), growing, cx);
        this
    }

    pub fn line(&self, index: usize) -> Option<&Line> {
        self.lines.get(index)
    }

    pub fn set(&mut self, code: SharedString, growing: bool, cx: &mut Context<Self>) {
        let done = self.at.min(self.code.len());
        // Past the end stands the last line's color, which holds while nothing was added to that line.
        let grew = code.as_bytes().get(..done) == Some(&self.code.as_bytes()[..done]) && (self.at <= done || code.len() == done || code.as_bytes()[done] == b'\n');
        if !grew || self.at == 0 {
            (self.lines, self.state, self.at, self.work) = (Arc::default(), None, 0, None);
        }
        let same = grew && self.growing == growing && self.code == code;
        (self.code, self.growing) = (code, growing);
        if same && self.work.is_some() || self.at > self.code.len() {
            return;
        }
        if self.at == 0
            && !growing
            && let Some(lines) = CACHE.lock().expect("no panic while held").texts.get(&self.key())
        {
            (self.lines, self.at) = (lines.clone(), self.code.len() + 1);
            return;
        }
        if self.work.is_none() {
            self.work = Some(self.run(cx));
        }
    }

    fn key(&self) -> u64 {
        HASHER.hash_one((&*self.language, &*self.code))
    }

    fn run(&self, cx: &mut Context<Self>) -> Task<()> {
        let language = self.language.clone();
        cx.spawn(async move |this, cx| {
            let Some(engine) = cx.background_executor().spawn(async move { textmate::find(&language) }).await else { return };
            loop {
                let Ok((code, growing, at, state)) = this.read_with(cx, |this, _| (this.code.clone(), this.growing, this.at, this.state.clone())) else { return };
                let engine = engine.clone();
                let found = cx.background_executor().spawn(async move { chunk(&engine, &code, growing, at, state) }).await;
                let more = this.update(cx, |this, cx| {
                    if !found.lines.is_empty() {
                        Arc::make_mut(&mut this.lines).extend(found.lines);
                        (this.state, this.at) = (found.state, found.at);
                        cx.notify();
                    }
                    if this.at > this.code.len() {
                        CACHE.lock().expect("no panic while held").put(this.key(), this.lines.clone());
                    }
                    // The text may have grown meanwhile.
                    let more = this.at <= this.code.len() && (!this.growing || this.code[this.at..].contains('\n'));
                    if !more {
                        this.work = None;
                    }
                    more
                });
                if !more.unwrap_or(false) {
                    return;
                }
            }
        })
    }
}

/// Highlight names, ordered and non-overlapping.
type Names = Vec<(Range<usize>, &'static str)>;

/// Past this a file is reparsed on no keystroke and shows unhighlighted.
/// shortcut: this parses the whole file on the UI thread; keep each line's state and start at the edit when larger files matter.
const EDITOR_MAX: usize = 128 * 1024;

/// The editor's highlighters, one per open file, for languages the set has.
pub fn editor() -> InputHighlighterFactory {
    Rc::new(|language| {
        let engine = textmate::find(language)?;
        Some(Box::new(EditorHighlighter { language: language.to_string().into(), engine, names: Names::new(), folds: Vec::new() }) as Box<dyn InputHighlighter>)
    })
}

struct EditorHighlighter {
    language: SharedString,
    engine: Arc<Mutex<Engine>>,
    names: Names,
    folds: Vec<FoldRange>,
}

impl InputHighlighter for EditorHighlighter {
    fn language(&self) -> SharedString {
        self.language.clone()
    }

    fn update(&mut self, _: Option<InputEdit>, text: &Rope, folding: bool, _: &mut Window, _: &mut Context<EditorState>) {
        let text = if text.len() <= EDITOR_MAX { text.to_string() } else { String::new() };
        self.names = names(&mut self.engine.lock().expect("no panic while held"), &text);
        self.folds = if folding { folds(&self.language, &text) } else { Vec::new() };
    }

    fn styles(&self, range: &Range<usize>, resolver: &dyn HighlightStyleResolver) -> Vec<(Range<usize>, HighlightStyle)> {
        let mut runs = Vec::new();
        let mut cursor = range.start;
        let first = self.names.partition_point(|(name, _)| name.end <= range.start);
        for (span, name) in &self.names[first..] {
            if span.start >= range.end {
                break;
            }
            let (start, end) = (span.start.max(cursor), span.end.min(range.end));
            if start >= end {
                continue;
            }
            if cursor < start {
                runs.push((cursor..start, HighlightStyle::default()));
            }
            runs.push((start..end, resolver.style(name).unwrap_or_default()));
            cursor = end;
        }
        if cursor < range.end {
            runs.push((cursor..range.end, HighlightStyle::default()));
        }
        runs
    }

    fn fold_ranges(&self, _: &Rope) -> Vec<FoldRange> {
        self.folds.clone()
    }
}

/// What folds in a text of `language`, a file's extension. There is no syntax tree here, so it is told by the structure
/// the languages share.
fn folds(language: &str, text: &str) -> Vec<FoldRange> {
    match language {
        "py" | "pyi" | "yml" | "yaml" => indented_folds(text),
        "md" | "markdown" | "mdx" => section_folds(text),
        "js" | "jsx" | "mjs" | "cjs" | "ts" | "tsx" | "mts" | "cts" | "json" | "jsonc" => bracket_folds(text, true),
        _ => bracket_folds(text, false),
    }
}

/// A line folds what is indented deeper right under it.
fn indented_folds(text: &str) -> Vec<FoldRange> {
    let deep = |line: &str| line.len() - line.trim_start().len();
    let lines: Vec<_> = text.lines().enumerate().filter(|(_, line)| !line.trim().is_empty()).map(|(at, line)| (at, deep(line))).collect();
    let fold = |(place, (start, own)): (usize, &(usize, usize))| {
        let inside = lines[place + 1..].iter().take_while(|(_, deep)| deep > own).last()?;
        // A fold leaves its last line, so it ends on the one after what it hides, which a text may not have.
        Some(FoldRange::new(*start, inside.0 + 1)).filter(|fold| fold.end_line < text.split('\n').count())
    };
    lines.iter().enumerate().filter_map(fold).collect()
}

/// A heading folds all up to the next one that is no deeper.
fn section_folds(text: &str) -> Vec<FoldRange> {
    let (mut fenced, mut headings, mut last) = (false, Vec::new(), 0);
    for (at, line) in text.lines().enumerate().filter(|(_, line)| !line.trim().is_empty()) {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
        }
        let depth = line.bytes().take_while(|letter| *letter == b'#').count();
        if !fenced && (1..=6).contains(&depth) && line[depth..].starts_with(' ') {
            headings.push((at, depth, last));
        }
        last = at;
    }
    let count = text.split('\n').count();
    let fold = |(place, (start, depth, _)): (usize, &(usize, usize, usize))| {
        let end = headings[place + 1..].iter().find(|(_, next, _)| next <= depth).map_or(last, |(_, _, before)| *before);
        (end > *start && end + 1 < count).then(|| FoldRange::new(*start, end + 1))
    };
    headings.iter().enumerate().filter_map(fold).collect()
}

/// Folds from braces, and `lists` from square brackets, outside strings and line comments.
fn bracket_folds(text: &str, lists: bool) -> Vec<FoldRange> {
    let mut open = Vec::new();
    let mut folds = Vec::new();
    for (line, content) in text.lines().enumerate() {
        let mut chars = content.chars().peekable();
        let mut quote = None;
        while let Some(char) = chars.next() {
            match (quote, char) {
                (Some(_), '\\') => {
                    chars.next();
                }
                (Some(close), char) if char == close => quote = None,
                (Some(_), _) => {}
                (None, '/') if chars.peek() == Some(&'/') => break,
                (None, '"' | '\'' | '`') => quote = Some(char),
                (None, '{') => open.push(line),
                (None, '[') if lists => open.push(line),
                (None, ']') if !lists => {}
                (None, '}' | ']') => {
                    if let Some(start) = open.pop().filter(|start| line >= start + 2) {
                        folds.push(FoldRange::new(start, line));
                    }
                }
                _ => {}
            }
        }
    }
    folds.sort_by_key(|fold| fold.start_line);
    folds.dedup_by_key(|fold| fold.start_line);
    folds
}

fn names(engine: &mut Engine, text: &str) -> Names {
    let mut found = Names::new();
    let (mut offset, mut state) = (0, None);
    for line in text.split_inclusive('\n') {
        let (tokens, next) = engine.line(line.trim_end_matches(['\n', '\r']), state.as_ref());
        state = Some(next);
        let mut start = offset;
        for (end, scopes) in tokens {
            let range = std::mem::replace(&mut start, offset + end)..offset + end;
            // The innermost scope that names something wins, so a string's quotes color as the string.
            let Some(name) = scopes.names().find_map(name_of) else { continue };
            let name = if defines(name, scopes.names()) { DEFINITION } else { name };
            match found.last_mut() {
                Some((last, last_name)) if last.end == range.start && *last_name == name => last.end = range.end,
                _ => found.push((range, name)),
            }
        }
        offset += line.len();
    }
    found
}

/// The theme's name for a variable or a function where it is made, which the web's editor gives a color of its own. The
/// kit has no better one that nothing here uses.
const DEFINITION: &str = "variant";

fn defines<'a>(name: &str, mut scopes: impl Iterator<Item = &'a str>) -> bool {
    match name {
        "variable" | "constant" => scopes.any(|scope| scope.starts_with("meta.definition.variable")),
        // A function's name in no call is where it is made.
        "function" => scopes.all(|scope| !scope.contains("call") && !scope.starts_with("support.")),
        _ => false,
    }
}

/// TextMate scope prefixes and the theme's name for each; the first that matches wins, and `None` leaves the color to
/// an enclosing scope.
const NAMES: [(&str, Option<&str>); 43] = [
    ("punctuation.definition.string", None),
    ("punctuation.definition.comment", None),
    ("invalid", None),
    ("meta", None),
    ("source", None),
    ("text", None),
    ("comment.block.documentation", Some("comment.doc")),
    ("comment.line.documentation", Some("comment.doc")),
    ("comment", Some("comment")),
    ("constant.character.escape", Some("string.escape")),
    ("string.regexp", Some("string.regex")),
    ("string", Some("string")),
    ("constant.numeric", Some("number")),
    ("constant.language.boolean", Some("boolean")),
    ("constant", Some("constant")),
    ("support.constant", Some("constant")),
    ("entity.name.constant", Some("constant")),
    ("keyword.operator", Some("operator")),
    ("keyword.control.import", Some("preproc")),
    ("keyword", Some("keyword")),
    ("storage.modifier", Some("keyword")),
    ("storage.type", Some("type")),
    ("entity.name.function", Some("function")),
    ("support.function", Some("function")),
    ("variable.function", Some("function")),
    ("entity.name.tag", Some("tag")),
    ("entity.name.section", Some("title")),
    ("entity.name.label", Some("label")),
    ("entity.name", Some("type")),
    ("entity.other.inherited-class", Some("type")),
    ("support.type", Some("type")),
    ("support.class", Some("type")),
    ("entity.other.attribute-name", Some("attribute")),
    ("variable.language", Some("variable.special")),
    ("variable.other.member", Some("property")),
    ("variable.other.property", Some("property")),
    ("support.variable.property", Some("property")),
    ("variable", Some("variable")),
    ("markup.heading", Some("title")),
    ("markup.bold", Some("emphasis.strong")),
    ("markup.italic", Some("emphasis")),
    ("markup.raw", Some("text.literal")),
    ("punctuation", Some("punctuation")),
];

fn name_of(scope: &str) -> Option<&'static str> {
    let is = |prefix: &str| scope.strip_prefix(prefix).is_some_and(|rest| rest.is_empty() || rest.starts_with('.'));
    // `const` is `storage.type.ts` and `int` is `storage.type.numeric.go`: only what a grammar names further is a type.
    if is("storage.type") && (scope.split('.').count() == 3 || ["function", "class", "struct", "enum", "interface", "module", "namespace", "var"].iter().any(|word| scope.contains(word))) {
        return Some("keyword");
    }
    if is("support.type.property-name") {
        return Some("property");
    }
    NAMES.iter().find(|(prefix, _)| is(prefix)).and_then(|(_, name)| *name)
}
