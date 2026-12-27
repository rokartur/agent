//! A theme's own CSS (`appearance-css.ts`): what of it is kept, and what it can change where no browser reads it. A
//! theme file comes from a stranger, so nothing in it may fetch, and it has limits.
//!
//! `sanitize` gives the text that is saved, shown in the editor and exported, written in one way. `applied` reads the
//! declarations of that text which are about the root of the page: its variables, font and text size, by the cascade.
//! Everything below the root inherits from it, so `html`, `body` and `*` all name the whole interface. A rule for a
//! single element applies when it names one of the few this app promises to keep (`look::elements`); any other is kept,
//! and the editor lists it.

pub mod elements;

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

use cssparser::{BasicParseErrorKind, Delimiter, ParseError, ParseErrorKind, Parser, ToCss, Token, TokenSerializationType};

use self::elements::{Declared, Dressed};
use crate::look::color;
use crate::look::elements::Hook;

pub const MAX_BYTES: usize = 64 * 1024;
const MAX_DEPTH: usize = 8;
const MAX_RULES: usize = 2000;
const MAX_BRACKETS: usize = 32;
/// How many variables may stand behind one another.
const MAX_CHAIN: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    TooLarge,
    TooDeep,
    TooManyRules,
    ForbiddenAtRule,
    Fetches,
    Protected,
    BadSyntax,
}

impl Reason {
    pub fn label(self) -> &'static str {
        match self {
            Reason::TooLarge => "The CSS is larger than 64 KiB",
            Reason::TooDeep => "Nested more than 8 levels",
            Reason::TooManyRules => "More than 2000 rules",
            Reason::ForbiddenAtRule => "At-rule that loads other files",
            Reason::Fetches => "Would load something from outside the app",
            Reason::Protected => "Targets approvals, questions, consent or secrets",
            Reason::BadSyntax => "Not valid CSS",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Removed {
    pub reason: Reason,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cleaned {
    pub css: String,
    pub removed: Vec<Removed>,
}

/// `1 item`, `2 items`.
pub fn items(count: usize) -> String {
    format!("{count} item{}", if count == 1 { "" } else { "s" })
}

#[derive(Debug)]
enum Node {
    Declaration { name: String, value: String, important: bool },
    Rule { selector: String, body: Vec<Node> },
    At { name: String, condition: String, body: Option<Vec<Node>> },
}

// ---- reading ----

type Judged<T = ()> = Result<T, ParseError<Reason>>;

const FETCHING_FUNCTIONS: [&str; 10] = ["image-set", "-webkit-image-set", "image", "cross-fade", "-webkit-cross-fade", "element", "-moz-element", "paint", "expression", "src"];
/// A selector that names what the person is asked. It could not reach it here either; its author learns so at once.
const PROTECTED: [&str; 6] = ["approval", "permission", "alertdialog", "question", "consent", "secret"];
const FETCHING_AT_RULES: [&str; 3] = ["import", "namespace", "charset"];

fn fail<T>(reason: Reason) -> Judged<T> {
    Err(ParseError::custom(reason))
}

/// `selector`, unless it names what the person is asked.
fn allowed(selector: Kept) -> Judged<Kept> {
    let words = selector.text.to_lowercase();
    if PROTECTED.iter().any(|word| words.contains(word)) { fail(Reason::Protected) } else { Ok(selector) }
}

fn reason(error: &ParseError<Reason>) -> Reason {
    match error.kind {
        ParseErrorKind::Custom(reason) => reason,
        ParseErrorKind::Basic(_) => Reason::BadSyntax,
    }
}

fn cut(text: &str) -> String {
    text.trim().chars().take(120).collect()
}

/// A value, a selector or a condition as it is written back.
#[derive(Default)]
struct Kept {
    text: String,
    important: bool,
    space: bool,
    last: TokenSerializationType,
}

impl Kept {
    fn push(&mut self, text: &str, kind: TokenSerializationType) {
        self.text += text;
        (self.last, self.space) = (kind, false);
    }

    /// Reads to the end of `input`. Comments go, and two halves around one may not become a token of their own.
    fn read(&mut self, input: &mut Parser, value: bool, brackets: usize) -> Judged {
        if brackets > MAX_BRACKETS {
            return fail(Reason::BadSyntax);
        }
        let mut comment = false;
        loop {
            let start = input.position();
            let Ok(token) = input.next_including_whitespace_and_comments().cloned() else { return Ok(()) };
            let kind = token.serialization_type();
            if matches!(token, Token::Comment(_)) {
                comment = true;
                continue;
            }
            if std::mem::take(&mut comment) && self.last.needs_separator_when_before(kind) {
                return fail(Reason::BadSyntax);
            }
            let written = input.slice_from(start);
            match &token {
                Token::WhiteSpace(_) => {
                    if !self.text.is_empty() && !self.space {
                        self.push(" ", kind);
                        self.space = true;
                    }
                }
                Token::Delim('!') if value && brackets == 0 => {
                    if input.expect_ident_matching("important").is_err() || !input.is_exhausted() {
                        return fail(Reason::BadSyntax);
                    }
                    self.important = true;
                    return Ok(());
                }
                Token::Semicolon if !value => return fail(Reason::BadSyntax),
                Token::Delim('!' | '\\' | '\0'..='\x1f' | '\x7f')
                | Token::BadUrl(_)
                | Token::BadString(_)
                | Token::CDO
                | Token::CDC
                | Token::CurlyBracketBlock
                | Token::CloseCurlyBracket
                | Token::CloseParenthesis
                | Token::CloseSquareBracket => return fail(Reason::BadSyntax),
                Token::UnquotedUrl(target) => {
                    // One the text ends in is closed there by a browser; here it is not kept.
                    if !written.ends_with(')') {
                        return fail(Reason::BadSyntax);
                    }
                    self.url(target, value)?;
                }
                Token::Function(name) if name.eq_ignore_ascii_case("url") => {
                    let target = input.parse_nested_block(|input| input.expect_string_cloned().map_err(Into::into));
                    self.url(&target.or_else(|_: ParseError<Reason>| fail(Reason::Fetches))?, value)?;
                }
                Token::Function(name) if FETCHING_FUNCTIONS.iter().any(|known| name.eq_ignore_ascii_case(known)) => return fail(Reason::Fetches),
                Token::Function(_) | Token::ParenthesisBlock | Token::SquareBracketBlock => {
                    self.push(&token.to_css_string(), kind);
                    let close = if matches!(token, Token::SquareBracketBlock) { ']' } else { ')' };
                    // Space after a bracket stays, as at the start of a value it does not.
                    input.parse_nested_block(|input| self.read(input, value, brackets + 1))?;
                    if !input.slice_from(start).ends_with(close) {
                        return fail(Reason::BadSyntax);
                    }
                    self.push(close.encode_utf8(&mut [0; 4]), TokenSerializationType::default());
                }
                // As they were written: `1e3px` stays.
                Token::Number { .. } | Token::Percentage { .. } | Token::Dimension { .. } => self.push(written, kind),
                _ => self.push(&token.to_css_string(), kind),
            }
        }
    }

    /// Only a part of the same document, or a picture carried in the text itself.
    fn url(&mut self, target: &str, value: bool) -> Judged {
        let target = target.trim();
        let fragment = target.strip_prefix('#').is_some_and(|id| !id.is_empty() && id.chars().all(|letter| letter.is_ascii_alphanumeric() || "-_".contains(letter)));
        let picture = target.split_once([';', ',']).map(|(kind, _)| kind.to_ascii_lowercase());
        let picture =
            picture.as_deref().and_then(|kind| kind.strip_prefix("data:image/")).is_some_and(|kind| ["png", "jpg", "jpeg", "gif", "webp", "avif", "bmp", "x-icon", "svg+xml"].contains(&kind));
        if !value || !(fragment || picture) {
            return fail(Reason::Fetches);
        }
        let text = if fragment { format!("url({target})") } else { format!("url({})", Token::QuotedString(target.into()).to_css_string()) };
        self.push(&text, TokenSerializationType::default());
        Ok(())
    }

    fn done(mut self) -> Kept {
        if self.space {
            self.text.pop();
        }
        self
    }
}

fn kept(input: &mut Parser, value: bool) -> Judged<Kept> {
    let mut kept = Kept::default();
    kept.read(input, value, 0)?;
    Ok(kept.done())
}

#[derive(Default)]
struct Reader {
    removed: Vec<Removed>,
    rules: usize,
    stopped: bool,
}

impl Reader {
    fn drop(&mut self, reason: Reason, text: &str) {
        self.removed.push(Removed { reason, text: cut(text) });
    }

    /// The rules and declarations up to the end of `input`: of the sheet, or of a block `depth` levels in it.
    fn contents(&mut self, input: &mut Parser, depth: usize) -> Vec<Node> {
        let mut nodes = Vec::new();
        while !self.stopped {
            input.skip_whitespace();
            let (state, start) = (input.state(), input.position());
            let Ok(token) = input.next().cloned() else { break };
            match token {
                Token::Semicolon if depth > 0 => {}
                Token::CDO | Token::CDC if depth == 0 => {}
                Token::AtKeyword(name) => nodes.extend(self.at_rule(input, &name, depth)),
                Token::Ident(name) if depth > 0 && declares(input, &name) => {
                    let value = input.parse_until_before(Delimiter::Semicolon, |input| kept(input, true));
                    let custom = name.starts_with("--");
                    let plain = name.trim_start_matches('-').starts_with(|letter: char| letter.is_ascii_alphabetic()) && name.chars().all(|letter| letter.is_ascii_alphanumeric() || letter == '-');
                    match value {
                        Ok(value) if custom || (plain && !value.text.is_empty()) => {
                            nodes.push(Node::Declaration { name: if custom { name.to_string() } else { name.to_ascii_lowercase() }, value: value.text, important: value.important })
                        }
                        Ok(_) => self.drop(Reason::BadSyntax, input.slice_from(start)),
                        Err(error) => self.drop(reason(&error), input.slice_from(start)),
                    }
                }
                _ => {
                    input.reset(&state);
                    nodes.extend(self.rule(input, depth));
                }
            }
        }
        nodes
    }

    fn rule(&mut self, input: &mut Parser, depth: usize) -> Option<Node> {
        let start = input.position();
        let ends = if depth > 0 { Delimiter::CurlyBracketBlock | Delimiter::Semicolon } else { Delimiter::CurlyBracketBlock };
        let selector = input.parse_until_before(ends, |input| kept(input, false)).and_then(allowed);
        let written = input.slice_from(start);
        if !matches!(input.next(), Ok(Token::CurlyBracketBlock)) {
            self.drop(Reason::BadSyntax, written);
            return None;
        }
        let selector = match selector {
            // `--x: {...}` is a variable that lost its way, never a rule.
            Ok(selector) if !selector.text.is_empty() && !(selector.text.starts_with("--") && selector.text.contains(':')) => selector.text,
            Ok(_) => {
                self.drop(Reason::BadSyntax, written);
                return None;
            }
            Err(error) => {
                self.drop(reason(&error), written);
                return None;
            }
        };
        let body = self.block(input, depth, &selector)?;
        (!body.is_empty()).then_some(Node::Rule { selector, body })
    }

    fn at_rule(&mut self, input: &mut Parser, name: &str, depth: usize) -> Option<Node> {
        let start = input.position();
        let condition = input.parse_until_before(Delimiter::CurlyBracketBlock | Delimiter::Semicolon, |input| kept(input, false)).and_then(allowed);
        let label = format!("@{name} {}", input.slice_from(start).trim());
        let opens = matches!(input.next(), Ok(Token::CurlyBracketBlock));
        let name = name.to_ascii_lowercase();
        let condition = match condition {
            _ if FETCHING_AT_RULES.contains(&name.as_str()) => Err(Reason::ForbiddenAtRule),
            Ok(condition) => Ok(condition.text),
            Err(error) => Err(reason(&error)),
        };
        match condition {
            Err(reason) => {
                self.drop(reason, &label);
                None
            }
            Ok(condition) if opens => {
                let body = self.block(input, depth, &label)?;
                (!body.is_empty()).then_some(Node::At { name, condition, body: Some(body) })
            }
            Ok(condition) => Some(Node::At { name, condition, body: None }),
        }
    }

    /// The block whose bracket was just read: its contents, or None when it is one too many or one too deep.
    fn block(&mut self, input: &mut Parser, depth: usize, label: &str) -> Option<Vec<Node>> {
        self.rules += 1;
        if self.rules > MAX_RULES {
            self.stopped = true;
            self.drop(Reason::TooManyRules, label);
            return None;
        }
        if depth >= MAX_DEPTH {
            self.drop(Reason::TooDeep, label);
            return None;
        }
        let read = input.parse_nested_block(|input| {
            let nodes = self.contents(input, depth + 1);
            // Past the last rule there may be is nothing to read.
            while input.next().is_ok() {}
            Ok::<_, ParseError<Reason>>(nodes)
        });
        read.ok()
    }
}

/// Whether what follows `name` makes it a declaration; `a:hover {` is a rule. Reads the colon when it does.
fn declares(input: &mut Parser, name: &str) -> bool {
    let before = input.state();
    if input.expect_colon().is_err() {
        input.reset(&before);
        return false;
    }
    let value = input.state();
    let mut others = false;
    let rule = !name.starts_with("--")
        && loop {
            match input.next() {
                Ok(Token::CurlyBracketBlock) => break others,
                Ok(Token::Semicolon) | Err(_) => break false,
                Ok(_) => others = true,
            }
        };
    input.reset(if rule { &before } else { &value });
    !rule
}

fn write(nodes: &[Node], indent: usize, out: &mut String) {
    let pad = "  ".repeat(indent);
    let ident = |name: &str| Token::Ident(name.into()).to_css_string();
    for node in nodes {
        let (head, body) = match node {
            Node::Declaration { name, value, important } => {
                *out += &format!("{pad}{}: {value}{};\n", ident(name), if *important { " !important" } else { "" });
                continue;
            }
            Node::Rule { selector, body } => (selector.clone(), Some(body)),
            Node::At { name, condition, body } => (format!("@{} {condition}", ident(name)).trim_end().to_string(), body.as_ref()),
        };
        match body {
            Some(body) => {
                *out += &format!("{pad}{head} {{\n");
                write(body, indent + 1, out);
                *out += &format!("{pad}}}\n");
            }
            None => *out += &format!("{pad}{head};\n"),
        }
    }
}

fn read(input: &str) -> (Vec<Node>, Cleaned) {
    // Two lines more: a string, a url or a bracket the text ends in is then left open, and not kept.
    let text = format!("{input}\n\n");
    let mut reader = Reader::default();
    let nodes = reader.contents(&mut Parser::new(&text), 0);
    let mut css = String::new();
    write(&nodes, 0, &mut css);
    (nodes, Cleaned { css, removed: reader.removed })
}

/// The CSS that may be saved, and what was left out of `input` and why.
pub fn sanitize(input: &str) -> Cleaned {
    if input.len() > MAX_BYTES {
        return Cleaned { css: String::new(), removed: vec![Removed { reason: Reason::TooLarge, text: format!("{} bytes", input.len()) }] };
    }
    let mut first = read(input).1;
    // What was written is read again, and must be the same rules with nothing left out of them.
    let again = read(&first.css).1;
    if again.css != first.css || !again.removed.is_empty() {
        first.css.clear();
        first.removed.push(Removed { reason: Reason::BadSyntax, text: "the result could not be checked".into() });
    }
    first
}

// ---- applying ----

/// What the root of the page is: the mode, what the person asks for, and its attributes.
#[derive(Clone, Debug, Default)]
pub struct Page {
    pub dark: bool,
    pub more_contrast: bool,
    pub reduced_motion: bool,
    pub attributes: BTreeMap<&'static str, String>,
}

/// What a theme's CSS says of the root.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Applied {
    /// The variables, `--name` and what it was set to.
    pub variables: BTreeMap<String, String>,
    pub font_family: Option<String>,
    pub font_size: Option<f32>,
    /// What the rules for the elements of `look::elements` declare, in the order of the cascade.
    pub elements: Vec<Declared>,
    /// Rules that do not apply, by their selectors or conditions, and where they stand: for elements this app does not
    /// promise, or under a condition it does not know.
    pub unknown: Vec<(usize, String)>,
    /// The root itself was given something else than variables, a font and a text size.
    pub others: bool,
}

impl Applied {
    /// What does not apply, in the order of the text: whole rules, and what `dressed` has no style for.
    pub fn skipped(&self, dressed: &Dressed) -> Vec<String> {
        let mut all: Vec<&(usize, String)> = self.unknown.iter().chain(&dressed.skipped).collect();
        all.sort_by_key(|(at, _)| *at);
        let mut texts: Vec<String> = Vec::new();
        for (_, text) in all {
            if !texts.contains(text) {
                texts.push(text.clone());
            }
        }
        texts
    }

    /// What the page says of CSS for the root that does not all apply.
    pub fn note(&self) -> Option<&'static str> {
        self.others.then_some("Of the root itself, only its variables, font-family and font-size apply.")
    }
}

/// What a selector can name here, from the outside in: a value set further in is the one everything below inherits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Level {
    Root,
    Body,
    Every,
}

/// What the selector of a rule names.
#[derive(Clone, Debug, Default)]
struct Named {
    /// Some of the list is about the root, whether or not it names it now.
    root: bool,
    /// Per level, how specific the selector that names it now is; None for a level none does.
    levels: [Option<u32>; 3],
    /// The same for the elements; None for one that is named under a condition that does not hold.
    hooks: BTreeMap<Hook, Option<u32>>,
}

impl Named {
    fn name(&mut self, hook: Hook, points: Option<u32>) {
        let known = self.hooks.entry(hook).or_default();
        *known = (*known).max(points);
    }
}

/// One compound of a selector: the level it names, how specific it is, and whether it names it now.
#[derive(Clone, Copy)]
struct Compound {
    level: Level,
    points: u32,
    holds: bool,
}

/// `text` as compounds, outermost first, or None when it names anything else than the root, the body or everything.
/// `&` is `parent`.
fn compounds(input: &mut Parser, parent: Option<Compound>, page: &Page) -> Option<Vec<Compound>> {
    let mut found: Vec<Compound> = Vec::new();
    let mut now: Option<Compound> = None;
    let mut own = false;
    loop {
        let Ok(token) = input.next_including_whitespace().cloned() else { break };
        let add = |now: Option<Compound>, level: Level, points: u32, holds: bool| {
            let before = now.unwrap_or(Compound { level, points: 0, holds: true });
            // Only the root has the attributes: `*[data-theme=dark]` is it, and a body with them is nothing.
            let level = match (before.level, level) {
                (Level::Every, level) | (level, Level::Every) => level,
                (one, two) if one == two => one,
                _ => return None,
            };
            Some(Compound { level, points: before.points + points, holds: before.holds && holds })
        };
        now = Some(match token {
            Token::WhiteSpace(_) | Token::Delim('>') => {
                found.extend(now.take());
                continue;
            }
            Token::Delim('*') if now.is_none() => add(now, Level::Every, 0, true)?,
            Token::Delim('&') if parent.is_some() => {
                own = true;
                let Compound { level, points, holds } = parent?;
                add(now, level, points, holds)?
            }
            Token::Ident(name) if now.is_none() && name.eq_ignore_ascii_case("html") => add(now, Level::Root, 1, true)?,
            Token::Ident(name) if now.is_none() && name.eq_ignore_ascii_case("body") => add(now, Level::Body, 1, true)?,
            Token::Colon => match input.next_including_whitespace() {
                Ok(Token::Ident(name)) if name.eq_ignore_ascii_case("root") => add(now, Level::Root, 100, true)?,
                _ => return None,
            },
            Token::Delim('.') => match input.next_including_whitespace() {
                Ok(Token::Ident(name)) if &**name == "dark" || &**name == "light" => add(now, Level::Root, 100, (&**name == "dark") == page.dark)?,
                _ => return None,
            },
            Token::SquareBracketBlock => {
                let holds = input.parse_nested_block(|input| {
                    let name = input.expect_ident_cloned()?;
                    let wanted = if input.expect_delim('=').is_ok() { Some(input.expect_ident_or_string()?.to_string()) } else { None };
                    let has = page.attributes.get(&*name.to_ascii_lowercase()).ok_or(ParseError::from_basic_kind(BasicParseErrorKind::UnexpectedToken))?;
                    Ok::<_, ParseError<Reason>>(wanted.is_none_or(|wanted| wanted == *has))
                });
                add(now, Level::Root, 100, holds.ok()?)?
            }
            _ => return None,
        });
    }
    found.extend(now);
    // A nested selector without `&` is about what is inside.
    if let Some(parent) = parent.filter(|_| !own) {
        found.insert(0, parent);
    }
    let inward = found.windows(2).all(|pair| pair[0].level < pair[1].level || pair[1].level == Level::Every);
    (!found.is_empty() && inward).then_some(found)
}

/// The element the last compound of `part` names, how specific that is, and what stands before it.
fn hook(part: &str) -> Option<(&str, Hook, u32)> {
    let (mut start, mut brackets, mut quote) = (0, 0, None);
    for (at, letter) in part.char_indices() {
        match letter {
            _ if quote == Some(letter) => quote = None,
            _ if quote.is_some() => {}
            '"' | '\'' => quote = Some(letter),
            '[' | '(' => brackets += 1,
            ']' | ')' => brackets -= 1,
            ' ' | '>' if brackets == 0 => start = at + 1,
            _ => {}
        }
    }
    let mut input = Parser::new(&part[start..]);
    let button = input.try_parse(|input| input.expect_ident_matching("button")).is_ok();
    let mark = match input.next_including_whitespace().ok()?.clone() {
        Token::Delim('.') => ("class", input.next_including_whitespace().ok().and_then(|token| if let Token::Ident(name) = token { Some(name.to_string()) } else { None })?),
        Token::SquareBracketBlock => input
            .parse_nested_block(|input| {
                input.expect_ident_matching("data-slot")?;
                input.expect_delim('=')?;
                Ok::<_, ParseError<Reason>>(("slot", input.expect_ident_or_string()?.to_string()))
            })
            .ok()?,
        _ => return None,
    };
    let hook = Hook::ALL.into_iter().find(|hook| hook.mark() == (mark.0, mark.1.as_str()))?;
    let plain = input.next_including_whitespace().is_err() && (!button || hook == Hook::Button);
    let before = part[..start].trim();
    // Right inside the root or the body is none of them.
    let before = match before.strip_suffix('>') {
        Some(before) => before.trim().ends_with('*').then_some(before.trim())?,
        None => before,
    };
    plain.then_some((before, hook, 100 + u32::from(button)))
}

/// What `selector` names, and the parts of its list that name nothing here.
fn select(selector: &str, parents: Option<&Named>, page: &Page) -> (Named, Vec<String>) {
    let (mut selected, mut unknown) = (Named::default(), Vec::new());
    let levels = [Level::Root, Level::Body, Level::Every];
    // The parent once for each level it can be: the most specific of them there is.
    let mut around: Vec<Option<Compound>> =
        parents.into_iter().flat_map(|named| named.levels).zip(levels).filter_map(|(points, level)| Some(Some(Compound { level, points: points?, holds: true }))).collect();
    if around.is_empty() && parents.is_none_or(|named| named.root) {
        // One that names nothing now still says what the rules in it are about.
        around.push(parents.map(|_| Compound { level: Level::Root, points: 0, holds: false }));
    }
    for part in color::split(selector) {
        let part = part.trim();
        let mut about = false;
        if part == "&" {
            for (hook, points) in parents.into_iter().flat_map(|named| &named.hooks) {
                selected.name(*hook, *points);
                about = true;
            }
        }
        let hook = hook(part);
        for parent in &around {
            let found = match hook {
                Some(("", ..)) => Some(parent.iter().copied().collect()),
                Some((before, ..)) => compounds(&mut Parser::new(before), *parent, page),
                None => compounds(&mut Parser::new(part), *parent, page),
            };
            let Some(found) = found else { continue };
            about = true;
            let (points, holds) = found.iter().fold((0, true), |(points, holds), one| (points + one.points, holds && one.holds));
            if let Some((_, hook, own)) = hook {
                selected.name(hook, holds.then_some(points + own));
                continue;
            }
            selected.root = true;
            if let Some(last) = found.last().filter(|_| holds) {
                let slot = &mut selected.levels[last.level as usize];
                *slot = Some(slot.map_or(points, |known| known.max(points)));
            }
        }
        if !about {
            unknown.push(cut(part));
        }
    }
    (selected, unknown)
}

/// Whether a media query holds; None for one that asks what this app has no answer to.
fn holds(input: &mut Parser, page: &Page) -> Option<bool> {
    let (mut all, mut not, mut or) = (None::<bool>, false, false);
    while let Ok(token) = input.next().cloned() {
        let part = match token {
            Token::Ident(word) => match word.to_ascii_lowercase().as_str() {
                "not" if all.is_none() && !not => {
                    not = true;
                    continue;
                }
                "only" if all.is_none() => continue,
                word @ ("and" | "or") if all.is_some() => {
                    or = word == "or";
                    continue;
                }
                "all" | "screen" => true,
                "print" => false,
                _ => return None,
            },
            Token::ParenthesisBlock => input.parse_nested_block(|input| Ok::<_, ParseError<Reason>>(feature(input, page))).ok()??,
            _ => return None,
        };
        all = Some(match all {
            None => part,
            Some(before) if or => before || part,
            Some(before) => before && part,
        });
    }
    Some(all? != not)
}

fn feature(input: &mut Parser, page: &Page) -> Option<bool> {
    let state = input.state();
    let Ok(name) = input.expect_ident_cloned() else {
        input.reset(&state);
        return holds(input, page);
    };
    if name.eq_ignore_ascii_case("not") {
        input.reset(&state);
        return holds(input, page);
    }
    let value = if input.expect_colon().is_ok() { Some(input.expect_ident_cloned().ok()?.to_ascii_lowercase()) } else { None };
    match (name.to_ascii_lowercase().as_str(), value.as_deref()) {
        ("prefers-color-scheme", Some("dark")) => Some(page.dark),
        ("prefers-color-scheme", Some("light")) => Some(!page.dark),
        ("prefers-contrast", Some("more") | None) => Some(page.more_contrast),
        ("prefers-contrast", Some("no-preference")) => Some(!page.more_contrast),
        ("prefers-reduced-motion", Some("reduce") | None) => Some(page.reduced_motion),
        ("prefers-reduced-motion", Some("no-preference")) => Some(!page.reduced_motion),
        _ => None,
    }
}

/// Where a declaration stands in the cascade; the greatest is the one that counts.
type Place = (Level, bool, u32, usize);

struct Cascade<'a> {
    page: &'a Page,
    set: Vec<(Place, &'a str, &'a str)>,
    elements: Vec<((bool, u32), Declared)>,
    /// How much was read, which tells where a thing stands in the text.
    at: usize,
    out: Applied,
}

impl<'a> Cascade<'a> {
    /// `named` is what the rule around `nodes` names and its selector, and None outside of one; `on` whether its
    /// conditions hold.
    fn walk(&mut self, nodes: &'a [Node], named: Option<(&Named, &'a str)>, on: bool) {
        for node in nodes {
            self.at += 1;
            match node {
                Node::Declaration { name, value, important } => {
                    let Some((named, selector)) = named else { continue };
                    for (hook, points) in &named.hooks {
                        let declared =
                            Declared { hook: *hook, name: name.clone(), value: value.clone(), important: *important, holds: on && points.is_some(), at: self.at, selector: cut(selector) };
                        self.elements.push(((*important, points.unwrap_or_default()), declared));
                    }
                    if !named.root {
                        continue;
                    }
                    if !name.starts_with("--") && !matches!(name.as_str(), "font-family" | "font-size") {
                        self.out.others = true;
                        continue;
                    }
                    for (level, points) in [Level::Root, Level::Body, Level::Every].into_iter().zip(named.levels) {
                        if let Some(points) = points.filter(|_| on) {
                            self.set.push(((level, *important, points, self.set.len()), name, value));
                        }
                    }
                }
                Node::Rule { selector, body } => {
                    let (inner, unknown) = select(selector, named.map(|(named, _)| named), self.page);
                    self.out.unknown.extend(unknown.into_iter().map(|part| (self.at, part)));
                    if inner.root || !inner.hooks.is_empty() {
                        let selector = if selector == "&" { named.map_or(selector.as_str(), |(_, selector)| selector) } else { selector };
                        self.walk(body, Some((&inner, selector)), on);
                    }
                }
                Node::At { name, condition, body: Some(body) } => {
                    let parts = color::split(condition).into_iter().map(|part| holds(&mut Parser::new(part), self.page));
                    match parts.collect::<Option<Vec<bool>>>().filter(|_| name == "media") {
                        Some(parts) => self.walk(body, named, on && parts.contains(&true)),
                        None => self.out.unknown.push((self.at, cut(&format!("@{name} {condition}")))),
                    }
                }
                // `@layer a, b;` alone sets nothing.
                Node::At { body: None, .. } => {}
            }
        }
    }
}

/// What `css` says of the root and of the elements as `page` is now.
pub fn applied(css: &str, page: &Page) -> Applied {
    if css.is_empty() || css.len() > MAX_BYTES {
        return Applied::default();
    }
    let nodes = read(css).0;
    let mut cascade = Cascade { page, set: Vec::new(), elements: Vec::new(), at: 0, out: Applied::default() };
    cascade.walk(&nodes, None, true);
    let Cascade { mut set, mut elements, mut out, .. } = cascade;
    set.sort_by_key(|(place, ..)| *place);
    // The later of two that weigh the same stays the later.
    elements.sort_by_key(|(place, _)| *place);
    out.elements = elements.into_iter().map(|(_, declared)| declared).collect();
    out.variables = set.into_iter().map(|(_, name, value)| (name.to_string(), value.to_string())).collect();
    out.font_family = out.variables.remove("font-family");
    let size = out.variables.remove("font-size");
    out.font_size = size.and_then(|size| length(&size, &out.variables));
    out
}

/// A plain length in px, or that of the variable it names; a rem is the 16 px of a page nobody changed.
pub fn length(text: &str, variables: &BTreeMap<String, String>) -> Option<f32> {
    fn at(text: &str, variables: &BTreeMap<String, String>, depth: usize) -> Option<f32> {
        if depth > MAX_CHAIN {
            return None;
        }
        let text = text.trim();
        if let Some(inside) = text.strip_prefix("var(").and_then(|text| text.strip_suffix(')')) {
            let (name, or) = inside.split_once(',').map_or((inside, None), |(name, or)| (name, Some(or)));
            return variables.get(name.trim()).and_then(|text| at(text, variables, depth + 1)).or_else(|| at(or?, variables, depth + 1));
        }
        let mut input = Parser::new(text);
        let value = match input.next().ok()?.clone() {
            Token::Number { value: 0., .. } => 0.,
            Token::Percentage { unit_value, .. } => unit_value * 16.,
            Token::Dimension { value, unit, .. } => match unit.to_ascii_lowercase().as_str() {
                "px" => value,
                "rem" | "em" => value * 16.,
                _ => return None,
            },
            _ => return None,
        };
        (input.is_exhausted() && value.is_finite() && value >= 0.).then_some(value)
    }
    at(text, variables, 0)
}

/// Those of `variables` that are colors, each said by itself. `base` is what a variable is that the CSS does not set.
/// Each is worked out once, however many others name it, and one that comes back to itself is none.
pub fn colors(variables: &BTreeMap<String, String>, base: &dyn Fn(&str) -> Option<String>) -> BTreeMap<String, String> {
    struct Colors<'a> {
        variables: &'a BTreeMap<String, String>,
        base: &'a dyn Fn(&str) -> Option<String>,
        known: RefCell<BTreeMap<String, Option<String>>>,
        chain: Cell<usize>,
    }
    impl Colors<'_> {
        fn of(&self, name: &str) -> Option<String> {
            if let Some(known) = self.known.borrow().get(name) {
                return known.clone();
            }
            if self.chain.get() >= MAX_CHAIN {
                return None;
            }
            self.known.borrow_mut().insert(name.into(), None);
            self.chain.set(self.chain.get() + 1);
            let text = self.variables.get(name).cloned().or_else(|| (self.base)(name));
            let found = text.and_then(|text| color::parse(&text, &|name| self.of(name))).map(color::hex);
            self.chain.set(self.chain.get() - 1);
            self.known.borrow_mut().insert(name.into(), found.clone());
            found
        }
    }
    let colors = Colors { variables, base, known: RefCell::default(), chain: Cell::new(0) };
    variables.keys().filter_map(|name| Some((name.clone(), colors.of(name)?))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clean(css: &str) -> Cleaned {
        sanitize(css)
    }

    fn reasons(css: &str) -> Vec<Reason> {
        clean(css).removed.into_iter().map(|item| item.reason).collect()
    }

    fn gone(css: &str) -> Cleaned {
        let result = clean(css);
        let text = result.css.to_lowercase();
        for word in ["url(", "image-set", "@import", "expression", "javascript", "evil"] {
            assert!(!text.contains(word), "{css}: {text}");
        }
        assert!(!result.removed.is_empty(), "{css}");
        result
    }

    fn light() -> Page {
        Page { attributes: [("data-theme", "light".to_string())].into(), ..Page::default() }
    }

    fn dark() -> Page {
        Page { dark: true, attributes: [("data-theme", "dark".to_string())].into(), ..Page::default() }
    }

    fn set(css: &str, page: &Page) -> String {
        applied(css, page).variables.into_iter().map(|(name, value)| format!("{name}:{value}")).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn what_is_kept_is_written_in_one_way_whatever_way_it_came_in() {
        let result = clean(concat!(
            ".a{COLOR:RED!important;background:URL( 'data:image/png;base64,AAAA' ),url(data:image/gif;base64,BBBB);mask:url(\"#m\")}",
            "\n@MEDIA (min-width:700px){.b>.c{margin:0   auto}}"
        ));
        assert_eq!(result.removed, []);
        let lines = [
            ".a {",
            "  color: RED !important;",
            "  background: url(\"data:image/png;base64,AAAA\"),url(\"data:image/gif;base64,BBBB\");",
            "  mask: url(#m);",
            "}",
            "@media (min-width:700px) {",
            "  .b>.c {",
            "    margin: 0 auto;",
            "  }",
            "}",
            "",
        ];
        assert_eq!(result.css, lines.join("\n"));
    }

    #[test]
    fn the_css_people_write_goes_through_whole() {
        let css = r##"
          :root[data-theme="dark"] { --my-radius: 3px; color-scheme: dark; --empty:; }
          html, body { margin: 0; font: 13px/1.4 "Inter Variable", system-ui, sans-serif; }
          .a > .b + .c ~ .d { color: #fff; background: rgb(0 0 0 / 50%); border-color: #0f08; }
          a:not(.x):hover::before { content: "\201C" attr(title) "”"; }
          [data-slot="button"]:is(:hover, :focus-visible) { outline: 2px solid color-mix(in oklab, var(--accent) 60%, transparent); }
          li:nth-child(2n+1), li:nth-last-child(-n + 3) { margin: -1px 0 +2px; }
          /* a comment between rules */
          .note { color: red /* and inside a value */ ; margin: 0 /* here */ auto; }
          @media (width >= 600px) { .wide { padding: 1e3px 1.5e-3px; } }
          @supports (display: grid) and (not (display: inline-grid)) { .s { display: grid; } }
          @layer base, theme;
          @keyframes pulse { from { opacity: .5 } 50%, 75% { opacity: .8 } to { opacity: 1 } }
          .a { color: red; &:hover { color: blue } .b & { color: green } > .c { margin: 0 } @media (width > 600px) { padding: 4px } }
          .zażółć { font-family: "Zażółć"; }
        "##;
        let result = clean(css);
        assert_eq!(result.removed, []);
        for part in [
            "--empty: ;",
            "font: 13px/1.4 \"Inter Variable\", system-ui, sans-serif;",
            "li:nth-child(2n+1), li:nth-last-child(-n + 3)",
            "margin: -1px 0 +2px;",
            "color: red;",
            "margin: 0 auto;",
            "@media (width >= 600px)",
            "@layer base, theme;",
            "50%, 75%",
            "padding: 1e3px 1.5e-3px;",
            "> .c {",
            ".b & {",
            "&:hover {",
            "content: \"“\" attr(title) \"”\";",
        ] {
            assert!(result.css.contains(part), "{part} in {}", result.css);
        }
        assert!(!result.css.contains("comment"));
        assert_eq!(clean(&result.css), Cleaned { css: result.css.clone(), removed: Vec::new() });
    }

    #[test]
    fn nothing_that_loads_is_kept_in_any_spelling() {
        for css in [
            ".a{background:url(https://evil.test/a.png)}",
            ".a{background:URL( 'https://evil.test/a.png' )}",
            ".a{background:url(//evil.test/a.png)}",
            ".a{background:url(/relative.png)}",
            ".a{background:url(file:///etc/passwd)}",
            ".a{background:url(data:text/html;base64,AAAA)}",
            ".a{background:url(javascript:alert(1))}",
            ".a{background:url(\"\")}",
            ".a{background:url()}",
            ".a{background:url(\"#a\" format(\"x\"))}",
            ".a{background:url(var(--x))}",
            ".a{background:\\75rl(https://evil.test/a.png)}",
            ".a{background:\\000075rl(https://evil.test/a.png)}",
            ".a{background:\\69mage-set('https://evil.test/a.png' 1x)}",
            "@\\69mport 'https://evil.test/a.css';",
            ".a{background:ur/**/l(https://evil.test/a.png)}",
            ".a{background:/*x*/url(https://evil.test/a.png)}",
            ".a{background:url(https://evil.test/a\\).png)}",
            ".a{content:'\\'';background:url(https://evil.test/a.png)}",
            ":root{--bg:url(https://evil.test/a.png)}",
            ".a{background:-webkit-image-set(url(https://evil.test/a.png) 1x)}",
            ".a{background:image('https://evil.test/a.png')}",
            ".a{background:cross-fade(url(https://evil.test/a.png), red)}",
            ".a{width:expression(alert(1))}",
            "@import \"https://evil.test/a.css\"; .a{color:red}",
            "@import url(https://evil.test/a.css);",
            "@namespace svg url(http://www.w3.org/2000/svg);",
            "@font-face{font-family:x;src:url(https://evil.test/a.woff)}",
            ".a{--x:src('https://evil.test/a.png')}",
            "@charset \"utf-7\"; .a{color:red}",
            ".a[style=url(https://evil.test/a.png)]{color:red}",
        ] {
            gone(css);
        }
        assert_eq!(clean(".a::before { content: \"url(https://not-a-fetch)\"; }").removed, []);
    }

    #[test]
    fn a_rule_that_aims_at_what_the_person_is_asked_is_left_out() {
        for selector in
            ["[data-testid=\"approval-card\"]", "[role=\"alertdialog\"]", ".permission-prompt", "#consent-banner", "[data-secret-field]", ".APPROVAL", ".appr\\6fval", "[data-question-form] input"]
        {
            let result = clean(&format!("{selector}{{display:none}} .ok{{color:red}}"));
            assert_eq!(result.css, ".ok {\n  color: red;\n}\n", "{selector}");
            assert_eq!(result.removed[0].reason, Reason::Protected, "{selector}");
        }
        assert_eq!(reasons("@media (min-width:1px){.permission-prompt{display:none}} @scope ([role=alertdialog]){*{top:0}}"), [Reason::Protected, Reason::Protected]);
    }

    #[test]
    fn two_halves_around_a_comment_cannot_make_a_token() {
        for css in [".a{margin:1//**/*2} .b{color:red}", ".a{--x:/ /**/* a} .b{color:red}", "a//**/*{color:red} *//**/b{color:blue}"] {
            let result = clean(css);
            assert!(!result.css.contains("/*"), "{css}");
            assert_eq!(clean(&result.css), Cleaned { css: result.css.clone(), removed: Vec::new() }, "{css}");
        }
    }

    #[test]
    fn what_is_not_css_is_left_out_and_what_stands_after_it_is_still_read() {
        let result = clean(
            &[
                "a; b { color: red }",
                ".c { color: red) ; margin: 0 }",
                ".e { --x: {a:b}; color: blue }",
                "--f: g { color: red } .ok1 { color: red }",
                ".h { color: red !ie; margin: 0 }",
                ".i { color: \\\n red }",
                ".j { *zoom: 1; margin: 0 }",
                "<!-- .k { margin: 0 } -->",
                ".l { margin: 0 } } .m { margin: 0 }",
                ".p { margin: 0 }",
                // A bracket left open takes everything after it, as it does in a browser.
                ".d { margin: 0; color: rgb(1, 2 } .never { color: red }",
            ]
            .join("\n"),
        );
        let kept = |name: &str, value: &str| format!(".{name} {{\n  {value};\n}}\n");
        let zero = ["h", "j", "k", "l", "p", "d"].map(|name| kept(name, "margin: 0")).concat();
        assert_eq!(result.css, kept("c", "margin: 0") + &kept("e", "color: blue") + &kept("ok1", "color: red") + &zero);
        assert!(result.removed.iter().all(|item| item.reason == Reason::BadSyntax));
        // A block the text ends in is closed there; a string or a url is not kept.
        assert_eq!(clean(".q { color: red").css, kept("q", "color: red"));
        for end in ["content:\"x", "content:\"x\\", "background:url(#a", "color:rgb(0 0 0"] {
            assert_eq!(clean(&format!(".a{{color:red;{end}")).css, kept("a", "color: red"), "{end}");
        }
        let deep = format!("{}1{}", "(".repeat(40), ")".repeat(40));
        assert_eq!(reasons(&format!(".a{{width:calc{deep}}}")), [Reason::BadSyntax]);
        assert_eq!(reasons(&format!(".a:not{deep}{{color:red}}")), [Reason::BadSyntax]);
    }

    #[test]
    fn the_limits_hold() {
        // 14 bytes and two for each letter.
        let rule = |letters: usize| format!(".a{{content:\"{}\"}}", "ą".repeat(letters));
        assert_eq!(clean(&rule(32762)).removed, [Removed { reason: Reason::TooLarge, text: "65538 bytes".into() }]);
        assert_eq!(clean(&rule(32761)).removed, []);
        let nested = |levels: usize| (0..levels).fold(".a{color:red}".to_string(), |css, _| format!("@media (min-width:1px){{{css}}}"));
        // Seven conditions around one rule.
        assert_eq!(clean(&nested(7)).removed, []);
        assert_eq!(reasons(&nested(8)), [Reason::TooDeep]);
        assert_eq!(clean(&nested(12)).css, "");
        let many = clean(&(0..2500).map(|at| format!(".a{at}{{color:red}}\n")).collect::<String>());
        assert!(many.removed.iter().any(|item| item.reason == Reason::TooManyRules));
        assert_eq!(many.css.matches('{').count(), 2000);
    }

    #[test]
    fn garbage_is_read_to_its_end() {
        let long = [("(", 60000), ("{", 60000), ("a{", 30000), ("@media {", 8000), ("\\", 60000), ("\"", 60001), ("url(", 16000), ("a:not(", 10000), ("/**/", 16000), ("--x:{", 13000)];
        let short = ["", "}}}", "{{{", ".a{", "@", "@media", ".a{color:", ".a{content:\"unterminated}", "\\", "/*", "a{b:c;;;}", "\0"];
        for css in short.map(str::to_string).into_iter().chain(long.map(|(text, times)| text.repeat(times))) {
            let result = clean(&css);
            assert_eq!(clean(&result.css), Cleaned { css: result.css.clone(), removed: Vec::new() });
            applied(&css, &dark());
        }
    }

    #[test]
    fn the_variables_of_the_root_apply_in_the_mode_they_are_for() {
        let css = r##"
            :root { --accent: red; --radius-md: 2px }
            html[data-theme="dark"], .light { --accent: blue }
            @media (prefers-color-scheme: dark) { body { --border: white } }
            @media not (prefers-color-scheme: dark) { :root { --border: black } }
            @media (prefers-contrast: more), (prefers-reduced-motion) { * { --ring: gold } }
            :root { &[data-theme=dark] { --info: pink } @media screen { --danger: maroon } }
        "##;
        assert_eq!(set(css, &light()), "--accent:blue --border:black --danger:maroon --radius-md:2px");
        assert_eq!(set(css, &dark()), "--accent:blue --border:white --danger:maroon --info:pink --radius-md:2px");
        assert!(set(css, &Page { more_contrast: true, ..light() }).contains("--ring:gold"));
        assert!(set(css, &Page { reduced_motion: true, ..light() }).contains("--ring:gold"));
        assert_eq!(applied(css, &light()).note(), None);
        assert_eq!(applied(css, &dark()).note(), None);
    }

    #[test]
    fn the_cascade_decides_between_two() {
        let one = |css: &str| set(css, &dark());
        assert_eq!(one(":root{--x:1} :root{--x:2}"), "--x:2");
        assert_eq!(one(":root[data-theme=dark]{--x:1} :root{--x:2}"), "--x:1");
        assert_eq!(one(":root{--x:1!important} .dark{--x:2}"), "--x:1");
        assert_eq!(one("html{--x:1} :root{--x:2} html{--x:3}"), "--x:2");
        // What is set further in is what everything there inherits.
        assert_eq!(one("body{--x:1} :root{--x:2!important}"), "--x:1");
        assert_eq!(one("*{--x:1} body{--x:2}"), "--x:1");
        assert_eq!(one(":root[data-theme=dark] body{--x:1} body{--x:2}"), "--x:1");
        assert_eq!(one(":root[data-theme=light] *{--x:1} :root{--x:2}"), "--x:2");
    }

    #[test]
    fn a_rule_applies_to_the_root_or_to_an_element_the_app_promises() {
        let css = ".chat-body{color:red} html, .card{--y:2} :root:hover{--z:3} [data-slot=button]{border-radius:2px} body main{--x:1} @supports (display:grid){:root{--x:1}}";
        let found = applied(css, &dark());
        let unknown = |found: &Applied| found.unknown.iter().map(|(_, text)| text.clone()).collect::<Vec<_>>();
        assert_eq!(found.variables, [("--y".to_string(), "2".to_string())].into());
        assert_eq!((unknown(&found), found.others), (vec![".card".into(), ":root:hover".into(), "body main".into(), "@supports (display:grid)".into()], false));
        assert_eq!(found.elements.iter().map(|one| (one.hook, one.name.as_str())).collect::<Vec<_>>(), [(Hook::Chat, "color"), (Hook::Button, "border-radius")]);
        assert_eq!(found.note(), None);
        // The root cannot be hidden, nor can a rule reach what is in it.
        let found = applied("*{display:none!important} main{opacity:0}", &dark());
        assert_eq!((found.variables.len(), unknown(&found), found.others), (0, vec!["main".into()], true));
        assert_eq!(found.note(), Some("Of the root itself, only its variables, font-family and font-size apply."));
        // One about an approval is not even read.
        assert_eq!(applied("[role=alertdialog]{opacity:0}", &dark()), Applied::default());
        // The same in both modes.
        let nested = ":root[data-theme=dark]{ &{--x:1} .chat-body{color:red} }";
        for (page, holds) in [(light(), false), (dark(), true)] {
            let found = applied(nested, &page);
            assert_eq!((found.unknown.len(), found.elements.len(), found.elements[0].holds), (0, 1, holds));
        }
        // An element is no place in the page that a selector may count on.
        for selector in [":root > .chat-body", ".session-list + .chat-body", ".session-list .chat-body", ".chat-body.x", "div.chat-body", "button.chat-body", ".chat-body::before", "[data-slot]"] {
            assert_eq!(applied(&format!("{selector}{{color:red}}"), &dark()).unknown.len(), 1, "{selector}");
        }
        for selector in ["* .chat-body", "body .chat-body", "html[data-theme=dark] body .chat-body", ":root .chat-body", "* > .chat-body"] {
            assert_eq!(applied(&format!("{selector}{{color:red}}"), &dark()).elements.len(), 1, "{selector}");
        }
    }

    #[test]
    fn a_font_and_plain_lengths_are_read() {
        let found = applied(":root{--s:1.125rem;font-size:var(--s);font-family:\"Iowan Old Style\", serif}", &light());
        assert_eq!((found.font_size, found.font_family.as_deref()), (Some(18.), Some("\"Iowan Old Style\", serif")));
        for (text, px) in [("2px", Some(2.)), ("0", Some(0.)), ("var(--no, 4px)", Some(4.)), ("var(--loop)", None), ("-2px", None), ("calc(1px)", None), ("3vw", None), ("2px 3px", None)] {
            assert_eq!(length(text, &[("--loop".to_string(), "var(--loop)".to_string())].into()), px, "{text}");
        }
    }

    #[test]
    fn colors_name_each_other_and_the_app_s() {
        let of = |pairs: &[(&str, &str)]| {
            let variables = pairs.iter().map(|(name, value)| (name.to_string(), value.to_string())).collect();
            colors(&variables, &|name| (name == "--foreground").then(|| "var(--ink)".to_string()))
        };
        let found = of(&[
            ("--ink", "#102030"),
            ("--accent", "var(--foreground)"),
            ("--border", "color-mix(in srgb, var(--accent) 50%, transparent)"),
            ("--gap", "2px"),
            ("--a", "var(--b)"),
            ("--b", "var(--a)"),
        ]);
        assert_eq!(found.keys().collect::<Vec<_>>(), ["--accent", "--border", "--ink"]);
        assert_eq!((found["--accent"].as_str(), found["--border"].as_str()), ("#102030ff", "#10203080"));
        // Two of the next in each: worked out once, not a million times.
        let chain: Vec<(String, String)> =
            (0..30).map(|at| (format!("--v{at}"), format!("color-mix(in srgb, var(--v{0}), var(--v{0}))", at + 1))).chain([("--v30".to_string(), "red".to_string())]).collect();
        let chain: Vec<(&str, &str)> = chain.iter().map(|(name, value)| (name.as_str(), value.as_str())).collect();
        assert_eq!(of(&chain)["--v0"], "#ff0000ff");
        let endless: Vec<(String, String)> = (0..3000).map(|at| (format!("--v{at}"), format!("var(--v{})", at + 1))).collect();
        assert!(of(&endless.iter().map(|(name, value)| (name.as_str(), value.as_str())).collect::<Vec<_>>()).is_empty());
    }
}
