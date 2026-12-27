//! The window's keys as T3 Code keeps them (`packages/shared/src/keybindings.ts`, `apps/server/src/keybindings.ts` and
//! `apps/web/src/keybindings.ts` at 3f4e5a2): ordered rules of a key, a command and a `when` condition, where the last
//! rule that matches a key press wins. `~/.agents/app/keybindings.json` holds them as an object of command ids, which
//! 0.1.138 and older read too, or as T3 Code's array of rules. Nothing here touches a window or the disk.
//! Copyright (c) 2026 T3 Tools Inc. MIT license in ade/web/public/licenses/t3-code-MIT.txt.

use std::collections::{BTreeSet, HashSet};
use std::fmt;

use gpui_kit::SharedString;
use serde_json::{Map, Value, json};

use super::Command;

/// T3 Code's limits (`packages/contracts/src/keybindings.ts`).
pub const MAX_RULES: usize = 256;
const MAX_KEY: usize = 64;
pub const MAX_WHEN: usize = 256;
const MAX_DEPTH: usize = 64;

/// The names the platform decides whatever has the focus: this is the desktop app, never the web.
pub fn platform_value(name: &str, mac: bool) -> Option<bool> {
    match name {
        "isMac" => Some(mac),
        "isDesktop" => Some(true),
        "isWeb" => Some(false),
        _ => None,
    }
}

// --- Keys --------------------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Stroke {
    pub key: String,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub meta: bool,
}

/// The keys with a name of more than one letter, but F1 to F24.
const NAMED: [&str; 18] =
    ["space", "up", "down", "left", "right", "tab", "enter", "escape", "backspace", "delete", "insert", "home", "end", "pageup", "pagedown", "numpad0", "numpadadd", "numpadsubtract"];

pub fn is_function_key(name: &str) -> bool {
    name.strip_prefix('f').and_then(|number| number.parse::<u8>().ok().filter(|n| number == n.to_string())).is_some_and(|n| (1..=24).contains(&n))
}

pub fn is_named(name: &str) -> bool {
    NAMED.contains(&name) || is_function_key(name)
}

/// The key in the file's words from T3 Code's or the DOM's, or None for no key the window can bind.
fn key_name(token: &str) -> Option<&str> {
    let name = match token {
        "esc" => "escape",
        "arrowup" => "up",
        "arrowdown" => "down",
        "arrowleft" => "left",
        "arrowright" => "right",
        "return" => "enter",
        token => token,
    };
    let one = name.chars().count() == 1 && !name.contains(char::is_whitespace);
    (one || is_named(name)).then_some(name)
}

/// A key as `keybindings.json` writes it: T3 Code's `mod+shift+k` (`mod++` is the plus key) or ADE's
/// `secondary-shift-k` (`cmd--` is the minus key). `mod` and `secondary` are command on macOS and control elsewhere.
pub fn parse_key(text: &str, mac: bool) -> Result<Stroke, String> {
    let value = text.trim();
    if value.is_empty() {
        return Err("The shortcut names no key.".into());
    }
    if value.chars().count() > MAX_KEY {
        return Err(format!("The shortcut is longer than {MAX_KEY} characters."));
    }
    if value.contains(char::is_whitespace) {
        return Err(format!("\"{value}\" is a sequence of keys, which this window does not run."));
    }
    let lower = value.to_lowercase();
    match lower.contains('+').then(|| parse_plus(&lower, mac)).flatten() {
        Some(stroke) => Ok(stroke),
        None => parse_dash(&lower, mac, value),
    }
}

impl Stroke {
    /// Holds the modifier `token` names; false when it names none.
    fn hold(&mut self, token: &str, mac: bool) -> bool {
        match token {
            "ctrl" | "control" => self.ctrl = true,
            "alt" | "option" => self.alt = true,
            "shift" => self.shift = true,
            "cmd" | "meta" | "command" | "super" | "win" => self.meta = true,
            "mod" | "secondary" if mac => self.meta = true,
            "mod" | "secondary" => self.ctrl = true,
            _ => return false,
        }
        true
    }

    /// Ctrl and nothing else is held.
    pub fn plain_ctrl(&self) -> bool {
        self.ctrl && !self.shift && !self.alt && !self.meta
    }
}

/// T3 Code's parseKeybindingShortcut, with ADE's names for the key.
fn parse_plus(lower: &str, mac: bool) -> Option<Stroke> {
    let mut tokens: Vec<&str> = lower.split('+').map(str::trim).collect();
    let trailing = tokens.iter().rev().take_while(|token| token.is_empty()).count();
    tokens.truncate(tokens.len() - trailing);
    match trailing {
        0 => {}
        2 => tokens.push("+"),
        _ => return None,
    }
    let mut stroke = Stroke::default();
    for token in tokens {
        if stroke.hold(token, mac) {
            continue;
        }
        if !stroke.key.is_empty() {
            return None;
        }
        stroke.key = key_name(token)?.into();
    }
    (!stroke.key.is_empty()).then_some(stroke)
}

/// One stroke in ADE's words, joined by dashes.
fn parse_dash(lower: &str, mac: bool, original: &str) -> Result<Stroke, String> {
    let mut parts: Vec<&str> = lower.split('-').collect();
    // `cmd--` ends in an empty part: the key is the minus itself.
    let last = if parts.last() == Some(&"") {
        parts.truncate(parts.len().saturating_sub(2));
        "-"
    } else {
        parts.pop().unwrap_or_default()
    };
    let Some(key) = key_name(last) else { return Err(format!("\"{original}\" names no key this window knows.")) };
    let mut stroke = Stroke { key: key.into(), ..Stroke::default() };
    for part in parts {
        if !stroke.hold(part, mac) {
            return Err(format!("\"{original}\" has an unknown modifier {part}."));
        }
    }
    Ok(stroke)
}

fn joined(parts: [(bool, &str); 5], key: &str, separator: &str) -> String {
    let mut words: Vec<&str> = parts.into_iter().filter_map(|(held, word)| held.then_some(word)).collect();
    words.push(key);
    words.join(separator)
}

/// The stroke in T3 Code's words, as a rule of T3 Code's array writes it: `mod` for the platform key.
pub fn t3_key(stroke: &Stroke, mac: bool) -> String {
    let key = match stroke.key.as_str() {
        "up" => "arrowup",
        "down" => "arrowdown",
        "left" => "arrowleft",
        "right" => "arrowright",
        key => key,
    };
    let (platform, other, other_name) = if mac { (stroke.meta, stroke.ctrl, "ctrl") } else { (stroke.ctrl, stroke.meta, "meta") };
    joined([(platform, "mod"), (other, other_name), (stroke.alt, "alt"), (stroke.shift, "shift"), (false, "")], key, "+")
}

/// The stroke in ADE's words and order, joined by dashes; `platform` is the name of the platform key, `cmd`, `win` or
/// `super`.
pub fn dash_key(stroke: &Stroke, platform: &str) -> String {
    joined([(stroke.ctrl, "ctrl"), (stroke.alt, "alt"), (stroke.meta, platform), (stroke.shift, "shift"), (false, "")], &stroke.key, "-")
}

/// The stroke's parts as a hint draws them, a key cap each, as T3 Code's formatShortcutKeyParts: `⌃⌥⇧⌘` and the key on
/// macOS, `Ctrl`, `Alt`, `Shift`, `Meta` and the key elsewhere.
pub fn label_parts(stroke: &Stroke, mac: bool) -> Vec<String> {
    let key = match stroke.key.as_str() {
        "escape" => "Esc".to_string(),
        "pageup" => "PageUp".to_string(),
        "pagedown" => "PageDown".to_string(),
        key => {
            let mut letters = key.chars();
            letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
        }
    };
    let names = if mac { ["⌃", "⌥", "⇧", "⌘"] } else { ["Ctrl", "Alt", "Shift", "Meta"] };
    let held = [stroke.ctrl, stroke.alt, stroke.shift, stroke.meta];
    names.into_iter().zip(held).filter(|&(_, held)| held).map(|(name, _)| name.to_string()).chain([key]).collect()
}

/// The stroke as a hint writes it, as T3 Code's formatShortcutLabel: `⇧⌘K` on macOS, `Ctrl+Shift+K` elsewhere.
pub fn label(stroke: &Stroke, mac: bool) -> String {
    label_parts(stroke, mac).join(if mac { "" } else { "+" })
}

// --- When --------------------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum When {
    Name(String),
    Not(Box<When>),
    And(Box<When>, Box<When>),
    Or(Box<When>, Box<When>),
}

#[derive(Debug, PartialEq)]
enum Token<'a> {
    And,
    Or,
    Not,
    Open,
    Close,
    Name(&'a str),
}

fn tokenize(mut rest: &str) -> Option<Vec<Token<'_>>> {
    let mut tokens = Vec::new();
    while let Some(first) = rest.chars().next() {
        let (token, length) = match first {
            space if space.is_whitespace() => {
                rest = &rest[space.len_utf8()..];
                continue;
            }
            '&' if rest.starts_with("&&") => (Token::And, 2),
            '|' if rest.starts_with("||") => (Token::Or, 2),
            '!' => (Token::Not, 1),
            '(' => (Token::Open, 1),
            ')' => (Token::Close, 1),
            letter if letter.is_ascii_alphabetic() || letter == '_' => {
                let length = rest.find(|c: char| !(c.is_ascii_alphanumeric() || "_.-".contains(c))).unwrap_or(rest.len());
                (Token::Name(&rest[..length]), length)
            }
            _ => return None,
        };
        tokens.push(token);
        rest = &rest[length..];
    }
    Some(tokens)
}

struct Parser<'a> {
    tokens: Vec<Token<'a>>,
    at: usize,
}

impl Parser<'_> {
    fn take(&mut self, token: Token<'_>) -> bool {
        let found = self.tokens.get(self.at) == Some(&token);
        self.at += usize::from(found);
        found
    }

    fn primary(&mut self, depth: usize) -> Option<When> {
        if depth > MAX_DEPTH {
            return None;
        }
        if let Some(Token::Name(name)) = self.tokens.get(self.at) {
            self.at += 1;
            // The key contexts ADE's own commands and older files name, as the T3 Code keys they stand for.
            let name = match *name {
                "Thread" => "threadFocus",
                "Terminal" => "terminalFocus",
                "Editor" => "editorFocus",
                "Browser" => "browserFocus",
                name => name,
            };
            return Some(When::Name(name.into()));
        }
        if !self.take(Token::Open) {
            return None;
        }
        let inner = self.or(depth + 1)?;
        self.take(Token::Close).then_some(inner)
    }

    fn unary(&mut self, depth: usize) -> Option<When> {
        let mut nots = 0;
        while self.take(Token::Not) {
            nots += 1;
            if nots > MAX_DEPTH {
                return None;
            }
        }
        let node = self.primary(depth)?;
        Some((0..nots).fold(node, |node, _| When::Not(node.into())))
    }

    fn and(&mut self, depth: usize) -> Option<When> {
        let mut left = self.unary(depth)?;
        while self.take(Token::And) {
            left = When::And(left.into(), self.unary(depth)?.into());
        }
        Some(left)
    }

    fn or(&mut self, depth: usize) -> Option<When> {
        let mut left = self.and(depth)?;
        while self.take(Token::Or) {
            left = When::Or(left.into(), self.and(depth)?.into());
        }
        Some(left)
    }
}

/// T3 Code's parseKeybindingWhenExpression: `!`, `&&`, `||` and parentheses over names, `&&` binding tighter. None for
/// an expression that does not parse, is longer than 256 characters or nests deeper than 64.
pub fn parse_when(expression: &str) -> Option<When> {
    if expression.chars().count() > MAX_WHEN {
        return None;
    }
    let mut parser = Parser { tokens: tokenize(expression)?, at: 0 };
    let when = parser.or(0)?;
    (parser.at == parser.tokens.len()).then_some(when)
}

/// Why `expression` is no condition, as the editor says it; None when it parses.
pub fn when_error(expression: &str) -> Option<&'static str> {
    if expression.trim().is_empty() || parse_when(expression).is_some() {
        return None;
    }
    if expression.chars().count() > MAX_WHEN {
        return Some("Use at most 256 characters.");
    }
    Some("Use variables with !, &&, ||, and parentheses.")
}

impl When {
    /// Whether the condition holds; `true` and `false` are themselves, an unknown name is false as in T3 Code.
    pub fn holds(&self, read: &dyn Fn(&str) -> bool) -> bool {
        match self {
            When::Name(name) if name == "true" => true,
            When::Name(name) if name == "false" => false,
            When::Name(name) => read(name),
            When::Not(node) => !node.holds(read),
            When::And(left, right) => left.holds(read) && right.holds(read),
            When::Or(left, right) => left.holds(read) || right.holds(read),
        }
    }

    pub fn names(&self) -> BTreeSet<&str> {
        match self {
            When::Name(name) => [name.as_str()].into(),
            When::Not(node) => node.names(),
            When::And(left, right) | When::Or(left, right) => left.names().into_iter().chain(right.names()).collect(),
        }
    }
}

/// The condition written back, with the parentheses it needs.
impl fmt::Display for When {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let wrap = |child: &When| match (child, self) {
            (When::Or(..), When::Not(_) | When::And(..)) | (When::And(..), When::Not(_)) => format!("({child})"),
            _ => child.to_string(),
        };
        match self {
            When::Name(name) => f.write_str(name),
            When::Not(node) => write!(f, "!{}", wrap(node)),
            When::And(left, right) => write!(f, "{} && {}", wrap(left), wrap(right)),
            When::Or(left, right) => write!(f, "{} || {}", wrap(left), wrap(right)),
        }
    }
}

/// The condition written out, empty for none.
pub fn when_text(when: Option<&When>) -> String {
    when.map(When::to_string).unwrap_or_default()
}

fn holds(when: Option<&When>, read: &dyn Fn(&str) -> bool) -> bool {
    when.is_none_or(|when| when.holds(read))
}

/// Whether `when` is literally `false`: T3 Code's unassigned key.
pub fn never(when: Option<&When>) -> bool {
    matches!(when, Some(When::Name(name)) if name == "false")
}

/// Whether two conditions can hold at once on this platform, by trying every value of the names they use; a key bound
/// under both then runs only the later rule. Past twelve names it answers as T3 Code's conflictsWithWhen does.
pub fn overlap(a: Option<&When>, b: Option<&When>, mac: bool) -> bool {
    if never(a) || never(b) {
        return false;
    }
    let names: BTreeSet<&str> = a.into_iter().chain(b).flat_map(When::names).filter(|name| !["true", "false"].contains(name) && platform_value(name, mac).is_none()).collect();
    if names.len() > 12 {
        return a.is_none() || b.is_none() || a == b;
    }
    (0..1u32 << names.len()).any(|mask| {
        let read = |name: &str| platform_value(name, mac).unwrap_or_else(|| names.iter().position(|known| *known == name).is_some_and(|at| mask & (1 << at) != 0));
        holds(a, &read) && holds(b, &read)
    })
}

// --- Rules -------------------------------------------------------------------------------------------------------

/// Where a rule comes from: the defaults, an item of T3 Code's array, or a command's entry in the object, under the
/// name the file gives it and at its place when the entry is a list.
#[derive(Clone, Debug, PartialEq)]
pub enum Origin {
    Default,
    Array(usize),
    Object(String, Option<usize>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Rule {
    pub command: Command,
    pub stroke: Stroke,
    /// The key as written, for the editor.
    pub key: String,
    pub when: Option<When>,
    pub origin: Origin,
}

impl Rule {
    /// The same command on the same key under the same condition, wherever it is written.
    pub fn same(&self, other: &Rule) -> bool {
        self.command == other.command && self.stroke == other.stroke && self.when == other.when
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum IssueKind {
    Malformed,
    Version,
    Entry,
    Command,
    TooMany,
}

/// A problem with `keybindings.json`, as T3 Code's KeybindingsConfigWarning reports one.
#[derive(Clone, Debug, PartialEq)]
pub struct Issue {
    pub kind: IssueKind,
    pub message: String,
    pub index: Option<usize>,
    pub id: Option<String>,
}

impl Issue {
    fn new(kind: IssueKind, message: impl Into<String>) -> Issue {
        Issue { kind, message: message.into(), index: None, id: None }
    }
}

/// A command as the rules need it.
#[derive(Clone, Debug)]
pub struct Spec {
    pub id: Command,
    pub title: SharedString,
    /// The default keys, the one a hint shows first; `keybindings.json` replaces them all.
    pub keys: Vec<SharedString>,
    /// Where its default keys work, and a key of the file that names no condition; None is the whole window.
    pub when: Option<When>,
    /// Holding the key runs the command again; toggles and creating commands run once per press.
    pub repeats: bool,
    /// Its ctrl-letter key works in a focused terminal too, where the shell has every other such key.
    pub over_shell: bool,
}

#[derive(Clone, Debug)]
pub struct Context {
    pub commands: Vec<Spec>,
    pub mac: bool,
    /// Other apps' names for a command, such as T3 Code's `sidebar.toggle`, with the command's id.
    pub aliases: &'static [(&'static str, &'static str)],
}

impl Context {
    pub fn spec(&self, id: &str) -> Option<&Spec> {
        self.commands.iter().find(|spec| spec.id == id)
    }

    fn when(&self, id: &str) -> Option<&When> {
        self.spec(id)?.when.as_ref()
    }

    /// The id of the command `name` stands for.
    fn command(&self, name: &str) -> Option<Command> {
        if is_script(name) {
            return Some(name.to_string().into());
        }
        let known = |id: &str| self.spec(id).map(|spec| spec.id.clone());
        known(name).or_else(|| known(self.aliases.iter().find(|(alias, _)| *alias == name)?.1))
    }

    /// The default keys of the command `id`.
    pub fn defaults_of(&self, id: &str) -> Vec<Rule> {
        self.spec(id).map(|spec| self.spec_rules(spec)).unwrap_or_default()
    }

    fn spec_rules(&self, spec: &Spec) -> Vec<Rule> {
        let rule = |key: &SharedString| Some(Rule { command: spec.id.clone(), stroke: parse_key(key, self.mac).ok()?, key: key.to_string(), when: spec.when.clone(), origin: Origin::Default });
        spec.keys.iter().filter_map(rule).collect()
    }

    /// Every command's default keys, in the order of the commands and their keys.
    pub fn defaults(&self) -> Vec<Rule> {
        self.commands.iter().flat_map(|spec| self.spec_rules(spec)).collect()
    }
}

/// `script.<id>.run`, a script of a project.
pub fn is_script(id: &str) -> bool {
    id.strip_prefix("script.").and_then(|rest| rest.strip_suffix(".run")).is_some_and(|id| (1..=128).contains(&id.len()) && id.chars().all(|c| c.is_ascii_alphanumeric() || "_-".contains(c)))
}

#[derive(Clone, Debug, PartialEq)]
pub enum Document {
    Missing,
    Object(Map<String, Value>),
    Array(Vec<Value>),
    /// Not JSON, not a document of either shape, or a newer one: the defaults apply and nothing is written.
    Broken(Issue),
}

/// The document `text` holds; None is a missing file.
pub fn read_document(text: Option<&str>) -> Document {
    let Some(text) = text else { return Document::Missing };
    match serde_json::from_str(text) {
        Err(error) => Document::Broken(Issue::new(IssueKind::Malformed, format!("keybindings.json is not valid JSON: {error}"))),
        Ok(Value::Array(items)) => Document::Array(items),
        Ok(Value::Object(object)) if object.contains_key("version") || object.contains_key("schema_version") => {
            Document::Broken(Issue::new(IssueKind::Version, "keybindings.json was written by a newer Agent. Open it with a compatible Agent or restore a backup."))
        }
        Ok(Value::Object(object)) => Document::Object(object),
        Ok(_) => Document::Broken(Issue::new(IssueKind::Malformed, "keybindings.json must hold an object of command ids or an array of rules.")),
    }
}

#[derive(Clone, Debug, Default)]
pub struct Custom {
    /// The file's rules that bind a key, in the file's order.
    pub rules: Vec<Rule>,
    /// The commands the file sets, whose default keys it replaces: T3 Code's merge, and the object's key or null.
    pub customized: HashSet<Command>,
    pub issues: Vec<Issue>,
}

/// One rule's key and condition checked as T3 Code's schema does; a message when they are no rule.
fn check(key: Option<&Value>, when: Option<&Value>, mac: bool) -> Result<(Stroke, String, Option<When>), String> {
    let Some(Value::String(key)) = key else { return Err("Its key is not text.".into()) };
    let stroke = parse_key(key, mac)?;
    let when = match when {
        None => None,
        Some(Value::String(text)) => match parse_when(text) {
            Some(when) => Some(when),
            None => return Err(format!("Its when condition \"{text}\" does not parse. {}", when_error(text).unwrap_or_default()).trim_end().into()),
        },
        Some(_) => return Err("Its when condition is not text.".into()),
    };
    Ok((stroke, key.clone(), when))
}

/// The rules the file adds, and what it says that the window cannot use.
pub fn custom_rules(document: &Document, context: &Context) -> Custom {
    let mut custom = Custom::default();
    match document {
        Document::Missing => {}
        Document::Broken(issue) => custom.issues.push(issue.clone()),
        Document::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                match array_rule(item, index, context) {
                    Ok(rule) => custom.rules.push(rule),
                    Err((kind, message)) => custom.issues.push(Issue { index: Some(index), ..Issue::new(kind, message) }),
                }
            }
        }
        Document::Object(object) => {
            for (name, value) in object {
                object_rules(name, value, context, &mut custom);
            }
        }
    }
    let count = custom.rules.len();
    if count > MAX_RULES {
        custom.issues.push(Issue::new(IssueKind::TooMany, format!("keybindings.json has {count} rules: only the last {MAX_RULES} apply.")));
        custom.rules.drain(..count - MAX_RULES);
    }
    if matches!(document, Document::Array(_)) {
        custom.customized = custom.rules.iter().map(|rule| rule.command.clone()).collect();
    }
    custom
}

fn array_rule(item: &Value, index: usize, context: &Context) -> Result<Rule, (IssueKind, String)> {
    let number = index + 1;
    let Value::Object(entry) = item else { return Err((IssueKind::Entry, format!("Rule {number} is not an object with a key and a command."))) };
    let Some(command) = entry.get("command").and_then(Value::as_str).and_then(|name| context.command(name)) else {
        let named = entry.get("command").map_or_else(|| "undefined".into(), Value::to_string);
        return Err((IssueKind::Command, format!("Rule {number} names no command of this window: {named}.")));
    };
    match check(entry.get("key"), entry.get("when"), context.mac) {
        Ok((stroke, key, when)) => Ok(Rule { command, stroke, key, when, origin: Origin::Array(index) }),
        Err(error) => Err((IssueKind::Entry, format!("Rule {number} ({command}) is skipped. {error}"))),
    }
}

/// The rules of one entry of the object.
fn object_rules(name: &str, value: &Value, context: &Context, custom: &mut Custom) {
    let mut issue = |kind, index, message: String| custom.issues.push(Issue { index, id: Some(name.into()), ..Issue::new(kind, message) });
    let Some(command) = context.command(name) else {
        return issue(IssueKind::Command, None, format!("keybindings.json names no command of this window: {name}."));
    };
    let own = context.when(&command).cloned();
    let items = match value {
        Value::Null => {
            custom.customized.insert(command);
            return;
        }
        // The object's key: the command keeps its own context on its new key, and a key that does not parse leaves it none.
        Value::String(key) => {
            match parse_key(key, context.mac) {
                Ok(stroke) => custom.rules.push(Rule { command: command.clone(), stroke, key: key.clone(), when: own, origin: Origin::Object(name.into(), None) }),
                Err(error) => issue(IssueKind::Entry, None, format!("{name}: {error}")),
            }
            custom.customized.insert(command);
            return;
        }
        Value::Array(items) => items.as_slice(),
        Value::Object(_) => std::slice::from_ref(value),
        _ => return issue(IssueKind::Entry, None, format!("{name} has a value this window does not read; it stays in the file.")),
    };
    let mut rules = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let at = value.is_array().then_some(index);
        let Value::Object(fields) = item else {
            issue(IssueKind::Entry, at, format!("{name}: a rule is not an object with a key."));
            continue;
        };
        match check(fields.get("key"), fields.get("when"), context.mac) {
            // A rule without a condition keeps the command's own, as a plain key does.
            Ok((stroke, key, when)) => rules.push(Rule { command: command.clone(), stroke, key, when: when.or_else(|| own.clone()), origin: Origin::Object(name.into(), at) }),
            Err(error) => issue(IssueKind::Entry, at, format!("{name}: a rule is skipped. {error}")),
        }
    }
    // An entry with no usable rule is skipped as T3 Code skips one: the command keeps its defaults.
    if items.is_empty() || !rules.is_empty() {
        custom.customized.insert(command);
    }
    custom.rules.extend(rules);
}

/// T3 Code's mergeWithDefaultKeybindings: a command the file sets loses every default key, the file's rules come after
/// the defaults they keep so that they win, and only the last 256 rules count.
fn merge(defaults: Vec<Rule>, custom: &Custom) -> Vec<Rule> {
    let mut merged: Vec<Rule> = defaults.into_iter().filter(|rule| !custom.customized.contains(&rule.command)).chain(custom.rules.iter().cloned()).collect();
    merged.drain(..merged.len().saturating_sub(MAX_RULES));
    merged
}

/// Everything the window needs from `keybindings.json`.
#[derive(Clone, Debug)]
pub struct KeyState {
    pub document: Document,
    /// The rules in force: the defaults the file keeps, then the file's, the last match winning.
    pub rules: Vec<Rule>,
    pub custom: Custom,
}

impl KeyState {
    /// The state of the file's text; None is a missing file.
    pub fn read(text: Option<&str>, context: &Context) -> KeyState {
        KeyState::of(read_document(text), context)
    }

    /// The state of a file the app could not read, for `message`: the defaults apply, and nothing is written over it.
    pub fn unreadable(message: &str, context: &Context) -> KeyState {
        KeyState::of(Document::Broken(Issue::new(IssueKind::Malformed, message)), context)
    }

    fn of(document: Document, context: &Context) -> KeyState {
        let custom = custom_rules(&document, context);
        KeyState { rules: merge(context.defaults(), &custom), document, custom }
    }

    pub fn issues(&self) -> &[Issue] {
        &self.custom.issues
    }

    /// The rule of the file at `index` of T3 Code's array, None for an entry that is none.
    fn array_rule(&self, index: usize) -> Option<&Rule> {
        self.custom.rules.iter().find(|rule| rule.origin == Origin::Array(index))
    }

    /// `items` without those whose rule `drops`; what the window cannot read stays.
    fn retained(&self, items: &[Value], drops: impl Fn(&Rule) -> bool) -> Vec<Value> {
        items.iter().enumerate().filter(|(index, _)| !self.array_rule(*index).is_some_and(&drops)).map(|(_, item)| item.clone()).collect()
    }
}

/// The last rule that `matches` the key and whose condition holds: the one that runs (T3 Code's resolveShortcutCommand).
pub fn winner<'a>(rules: &'a [Rule], matches: impl Fn(&Rule) -> bool, read: &dyn Fn(&str) -> bool) -> Option<&'a Rule> {
    rules.iter().rev().find(|rule| matches(rule) && holds(rule.when.as_ref(), read))
}

/// The keys of `command`, in their order, the first being the one a hint shows. A rule that `when: false` unassigns is no
/// key, nor is one that a later rule for the same key takes wherever it would run.
pub fn strokes_of(rules: &[Rule], command: &str) -> Vec<Stroke> {
    let mut strokes: Vec<Stroke> = Vec::new();
    for (index, rule) in rules.iter().enumerate().filter(|(_, rule)| rule.command == command && !never(rule.when.as_ref())) {
        let taken = rules[index + 1..].iter().any(|later| later.stroke == rule.stroke && !never(later.when.as_ref()) && (later.when.is_none() || later.when == rule.when));
        if !taken && !strokes.contains(&rule.stroke) {
            strokes.push(rule.stroke.clone());
        }
    }
    strokes
}

/// The first rule for another command on `stroke` whose condition can hold together with `when`.
pub fn conflict<'a>(rules: &'a [Rule], command: &str, stroke: &Stroke, when: Option<&When>, mac: bool) -> Option<&'a Rule> {
    conflicts(rules, command, stroke, when, mac).next()
}

fn conflicts<'a>(rules: &'a [Rule], command: &str, stroke: &Stroke, when: Option<&When>, mac: bool) -> impl Iterator<Item = &'a Rule> {
    rules.iter().filter(move |other| other.command != command && other.stroke == *stroke && overlap(when, other.when.as_ref(), mac))
}

// --- Edits -------------------------------------------------------------------------------------------------------

/// A rule as the editor writes it; an empty condition is none.
#[derive(Clone, Debug)]
pub struct Input {
    pub command: Command,
    pub key: String,
    pub when: String,
}

/// The new document, or why there is none.
pub type Edit = Result<Value, String>;

fn writable(document: &Document) -> Result<(), String> {
    let Document::Broken(issue) = document else { return Ok(()) };
    Err(format!("{} Fix keybindings.json before changing a shortcut here; it is unchanged.", issue.message))
}

/// A command's rule in the object; one without a condition keeps the command's own.
#[derive(Clone, Debug)]
struct Entry {
    key: String,
    when: Option<String>,
}

impl Entry {
    fn is(&self, target: &Rule, context: &Context) -> bool {
        let when = match &self.when {
            None => context.when(&target.command).cloned(),
            Some(text) => parse_when(text),
        };
        parse_key(&self.key, context.mac).is_ok_and(|stroke| stroke == target.stroke) && when == target.when
    }

    /// Whether `rule`, one the editor shows, is this `index`th of the command's rules in the object.
    fn shows(&self, rule: &Rule, index: usize, context: &Context) -> bool {
        match &rule.origin {
            Origin::Object(_, at) => at.unwrap_or(0) == index,
            _ => self.is(rule, context),
        }
    }
}

fn entries(value: &Value) -> Option<Vec<Entry>> {
    let items = match value {
        Value::String(key) => return Some(vec![Entry { key: key.clone(), when: None }]),
        Value::Array(items) => items.as_slice(),
        Value::Object(_) => std::slice::from_ref(value),
        _ => return None,
    };
    let entry = |item: &Value| {
        let when = match item.get("when") {
            None => None,
            Some(when) => Some(when.as_str()?.to_string()),
        };
        Some(Entry { key: item.get("key")?.as_str()?.into(), when })
    };
    items.iter().map(entry).collect()
}

/// The entry for a command's rules in the object: one key under the command's own condition stays the plain text 0.1.138
/// reads, more keys or another condition the newer list, and none the null that unassigns it.
fn object_value(entries: Vec<Entry>, own: Option<&When>) -> Value {
    let own = own.map_or_else(|| "true".into(), When::to_string);
    let plain: Vec<Entry> = entries.into_iter().map(|entry| Entry { when: entry.when.filter(|when| parse_when(when).is_none_or(|when| when.to_string() != own)), ..entry }).collect();
    match plain.as_slice() {
        [] => Value::Null,
        [Entry { key, when: None }] => json!(key),
        plain => plain
            .iter()
            .map(|entry| match &entry.when {
                None => json!({ "key": entry.key }),
                Some(when) => json!({ "key": entry.key, "when": when }),
            })
            .collect(),
    }
}

/// `object` with `value` as the entry of `id`, in the place it has; None takes the entry away.
fn set_entry(object: &Map<String, Value>, id: &str, value: Option<Value>) -> Value {
    let mut next = object.clone();
    match value {
        Some(value) => drop(next.insert(id.into(), value)),
        None => next.retain(|name, _| name != id),
    }
    Value::Object(next)
}

fn object_of(document: &Document) -> Map<String, Value> {
    match document {
        Document::Object(object) => object.clone(),
        _ => Map::new(),
    }
}

/// The rules a command has in the object now: its entry's, or its defaults while it has none.
fn current(object: &Map<String, Value>, command: &str, context: &Context) -> Result<Vec<Entry>, String> {
    match object.get(command) {
        None => Ok(context.defaults_of(command).into_iter().map(|rule| Entry { key: rule.key, when: None }).collect()),
        Some(Value::Null) => Ok(Vec::new()),
        Some(value) => entries(value).ok_or_else(|| format!("The entry for {command} in keybindings.json has a shape this window does not edit. Change it in the file.")),
    }
}

/// A rule as T3 Code's array writes it.
fn array_item(key: &str, command: &str, when: &str) -> Value {
    if when.is_empty() { json!({ "key": key, "command": command }) } else { json!({ "key": key, "command": command, "when": when }) }
}

/// The last rules there is room for beside one more.
fn with_room(mut items: Vec<Value>) -> Vec<Value> {
    items.drain(..items.len().saturating_sub(MAX_RULES - 1));
    items
}

/// Whether Agent 0.1.138 and older read this document: an object of keys and nulls, which they parse strictly.
pub fn old_agent_reads(document: &Document) -> bool {
    match document {
        Document::Missing => true,
        Document::Object(object) => object.values().all(|value| value.is_null() || value.is_string()),
        _ => false,
    }
}

/// Saves `input`, in place of `replace` when the editor changes a rule: T3 Code's upsertKeybindingRule. A command that
/// still had its defaults keeps its other default keys, which the new rule would otherwise drop.
pub fn upsert(state: &KeyState, context: &Context, input: &Input, replace: Option<&Rule>) -> Edit {
    writable(&state.document)?;
    if context.spec(&input.command).is_none() {
        return Err(format!("No command {}.", input.command));
    }
    let when = input.when.trim();
    let given = (!when.is_empty()).then(|| json!(input.when));
    let (stroke, key, condition) = check(Some(&json!(input.key)), given.as_ref(), context.mac)?;
    let rule = Rule { command: input.command.clone(), stroke, key, when: condition, origin: Origin::Default };
    let replaces = |each: &Rule| replace.is_some_and(|replace| each.same(replace));
    if let Document::Array(items) = &state.document {
        let siblings: Vec<&Rule> = if state.custom.customized.contains(&rule.command) {
            Vec::new()
        } else {
            state.rules.iter().filter(|each| each.command == rule.command && each.origin == Origin::Default && !replaces(each) && !each.same(&rule)).collect()
        };
        // T3 Code keeps the file's other entries, unreadable ones included, and drops the rule it replaces and any copy.
        let retained = state.retained(items, |each| replaces(each) || each.same(&rule));
        if !siblings.is_empty() && retained.len() + siblings.len() > MAX_RULES - 1 {
            return Err("Not enough room to save this shortcut and its inherited shortcuts.".into());
        }
        let inherited = siblings.into_iter().map(|each| array_item(&t3_key(&each.stroke, context.mac), &each.command, &when_text(each.when.as_ref())));
        return Ok(inherited.chain(with_room(retained)).chain([array_item(input.key.trim(), &rule.command, when)]).collect());
    }
    let object = object_of(&state.document);
    let own = context.when(&rule.command);
    let mut kept: Vec<Entry> = Vec::new();
    for (index, each) in current(&object, &rule.command, context)?.into_iter().enumerate() {
        let replaced = replace.is_some_and(|replace| replace.command == rule.command && each.shows(replace, index, context));
        if !replaced && !each.is(&rule, context) {
            kept.push(each);
        }
    }
    // An empty condition is no condition, as in T3 Code; the object says so with `true` where the command has its own.
    let when = if when.is_empty() { own.map(|_| "true".to_string()) } else { Some(when.to_string()) };
    // In ADE's words, which 0.1.138 reads too, whatever spelling the editor had.
    kept.push(Entry { key: dash_key(&rule.stroke, if context.mac { "cmd" } else { "super" }), when });
    Ok(set_entry(&object, &rule.command, Some(object_value(kept, own))))
}

/// The command's rules in the object but `target`.
fn without(object: &Map<String, Value>, context: &Context, target: &Rule) -> Result<Vec<Entry>, String> {
    let rules = current(object, &target.command, context)?;
    Ok(rules.into_iter().enumerate().filter(|(index, each)| !each.shows(target, *index, context)).map(|(_, each)| each).collect())
}

/// Takes one rule away: T3 Code's removeKeybindingRule; the command's defaults return once it has no rule of its own.
pub fn remove(state: &KeyState, context: &Context, target: &Rule) -> Edit {
    writable(&state.document)?;
    if let Document::Array(items) = &state.document {
        return Ok(Value::Array(state.retained(items, |rule| rule.same(target))));
    }
    let object = object_of(&state.document);
    if !object.contains_key(target.command.as_ref()) {
        return Ok(Value::Object(object));
    }
    let kept = without(&object, context, target)?;
    let value = (!kept.is_empty()).then(|| object_value(kept, context.when(&target.command)));
    Ok(set_entry(&object, &target.command, value))
}

/// Leaves the command without this key: T3 Code writes the rule again with `when: false`, the object drops it or nulls
/// the command.
pub fn unassign(state: &KeyState, context: &Context, target: &Rule) -> Edit {
    writable(&state.document)?;
    if matches!(state.document, Document::Array(_)) {
        let input = Input { command: target.command.clone(), key: t3_key(&target.stroke, context.mac), when: "false".into() };
        return upsert(state, context, &input, Some(target));
    }
    let object = object_of(&state.document);
    let kept = without(&object, context, target)?;
    Ok(set_entry(&object, &target.command, Some(object_value(kept, context.when(&target.command)))))
}

/// Gives a command exactly `key` under its own condition, or no key for None: what the shortcut sheet saves. The object
/// keeps the plain text or null 0.1.138 reads; T3 Code's array drops the command's rules for one in their place.
pub fn set_key(state: &KeyState, context: &Context, command: &str, key: Option<&str>) -> Edit {
    writable(&state.document)?;
    let Some(spec) = context.spec(command) else { return Err(format!("No command {command}.")) };
    let parsed = key.map(|key| parse_key(key, context.mac)).transpose()?;
    let Document::Array(items) = &state.document else {
        return Ok(set_entry(&object_of(&state.document), command, Some(key.map_or(Value::Null, |key| json!(key.trim())))));
    };
    let kept = state.retained(items, |rule| rule.command == command);
    let when = if parsed.is_some() { when_text(spec.when.as_ref()) } else { "false".into() };
    // No key: the command's first default key again, with the `false` that unassigns it and so every default.
    let Some(stroke) = parsed.or_else(|| context.defaults_of(command).into_iter().next().map(|rule| rule.stroke)) else { return Ok(Value::Array(kept)) };
    Ok(with_room(kept).into_iter().chain([array_item(&t3_key(&stroke, context.mac), command, &when)]).collect())
}

/// Gives a command its default keys back: every rule of its own leaves the file.
pub fn reset(state: &KeyState, command: &str) -> Edit {
    writable(&state.document)?;
    match &state.document {
        Document::Array(items) => Ok(Value::Array(state.retained(items, |rule| rule.command == command))),
        document => Ok(set_entry(&object_of(document), command, None)),
    }
}

/// The document as `keybindings.json` writes it: two spaces, and a final newline as T3 Code's.
pub fn document_text(value: &Value) -> String {
    format!("{value:#}\n")
}

#[cfg(test)]
#[path = "rules_tests.rs"]
mod tests;
