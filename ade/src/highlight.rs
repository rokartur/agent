//! Syntax highlighting for the diff and the editor from `syntect` with a reduced syntax set (see `build.rs`), named
//! with the kit theme's highlight names so the colors follow the app's theme.

use std::ops::Range;
use std::rc::Rc;
use std::sync::{Arc, LazyLock};

use gpui_kit::base::input::{EditorState, FoldRange, HighlightStyleResolver, InputEdit, InputHighlighter, InputHighlighterFactory, Rope};
use gpui_kit::component::diff::DiffState;
use gpui_kit::component::{ActiveTheme as _, Theme};
use gpui_kit::{App, Context, Entity, HighlightStyle, SharedString, Window};
use syntect::parsing::{ParseState, Scope, ScopeStack, SyntaxReference, SyntaxSet};
use syntect::util::LinesWithEndings;

/// Loading the set takes a few milliseconds, so it happens on the first highlight.
static SYNTAXES: LazyLock<SyntaxSet> = LazyLock::new(|| syntect::dumps::from_binary(include_bytes!(concat!(env!("OUT_DIR"), "/syntaxes.packdump"))));

/// Highlight names, ordered and non-overlapping.
pub type Names = Vec<(Range<usize>, &'static str)>;

/// Highlights `diff` now and again on each theme change: the light and dark themes color apart, and the diff keeps the
/// styles it was given.
pub fn highlight_diff<V: 'static>(diff: &Entity<DiffState>, cx: &mut Context<V>) {
    fn set(diff: &Entity<DiffState>, cx: &mut App) {
        let theme = cx.theme().highlight_theme.clone();
        diff.update(cx, |diff, cx| diff.set_syntax_highlighter(self::diff(theme), cx));
    }
    set(diff, cx);
    let diff = diff.clone();
    cx.observe_global::<Theme>(move |_, cx| set(&diff, cx)).detach();
}

/// The diff's highlighter: `language` is the name the kit's diff detects from the path (`rust`, `typescript`, `tsx`).
pub fn diff(theme: Arc<impl HighlightStyleResolver + 'static>) -> impl Fn(&str, &str) -> Vec<(Range<usize>, HighlightStyle)> + Send + Sync + 'static {
    move |language, text| {
        let Some(syntax) = find(language) else { return Vec::new() };
        names(syntax, text).into_iter().filter_map(|(range, name)| Some((range, theme.style(name)?))).collect()
    }
}

/// Past this a file is reparsed on no keystroke and shows unhighlighted.
/// shortcut: syntect has no incremental mode and this parses on the UI thread; parse off it when larger files matter.
const EDITOR_MAX: usize = 128 * 1024;

/// The editor's highlighters, one per open file, for languages the set has.
pub fn editor() -> InputHighlighterFactory {
    Rc::new(|language| {
        let syntax = find(language)?;
        Some(Box::new(EditorHighlighter { language: language.to_string().into(), syntax, names: Names::new(), folds: Vec::new() }) as Box<dyn InputHighlighter>)
    })
}

struct EditorHighlighter {
    language: SharedString,
    syntax: &'static SyntaxReference,
    names: Names,
    folds: Vec<FoldRange>,
}

impl InputHighlighter for EditorHighlighter {
    fn language(&self) -> SharedString {
        self.language.clone()
    }

    fn update(&mut self, _: Option<InputEdit>, text: &Rope, folding: bool, _: &mut Window, _: &mut Context<EditorState>) {
        let text = if text.len() <= EDITOR_MAX { text.to_string() } else { String::new() };
        self.names = names(self.syntax, &text);
        self.folds = if folding { brace_folds(&text) } else { Vec::new() };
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

/// Folds from braces outside strings and line comments: without a syntax tree, the structure most languages share.
fn brace_folds(text: &str) -> Vec<FoldRange> {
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
                (None, '}') => {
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
/// The syntax for a language name, a file extension or a file name, or none for one the set leaves out.
pub fn find(language: &str) -> Option<&'static SyntaxReference> {
    let token = match language {
        "make" => "Makefile",
        "markdown" => "md",
        other => other,
    };
    SYNTAXES.find_syntax_by_token(token).filter(|syntax| !syntax.name.is_empty() && syntax.name != "Plain Text")
}

pub fn names(syntax: &SyntaxReference, text: &str) -> Names {
    let mut parser = ParseState::new(syntax);
    let mut scopes = ScopeStack::new();
    let mut found = Names::new();
    let mut push = |range: Range<usize>, scopes: &ScopeStack| {
        // The innermost scope that names something wins, so a string's quotes color as the string.
        let Some(name) = scopes.scopes.iter().rev().find_map(|scope| name_of(*scope)) else { return };
        if range.is_empty() {
            return;
        }
        match found.last_mut() {
            Some((last, last_name)) if last.end == range.start && *last_name == name => last.end = range.end,
            _ => found.push((range, name)),
        }
    };
    let mut offset = 0;
    for line in LinesWithEndings::from(text) {
        // A line syntect cannot parse keeps the scopes it started with; the next one starts from them.
        if let Ok(operations) = parser.parse_line(line, &SYNTAXES) {
            let mut cursor = 0;
            for (index, operation) in operations {
                push(offset + cursor..offset + index, &scopes);
                let _ = scopes.apply(&operation);
                cursor = index;
            }
            push(offset + cursor..offset + line.len(), &scopes);
        }
        offset += line.len();
    }
    found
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

fn name_of(scope: Scope) -> Option<&'static str> {
    let scope = scope.build_string();
    let is = |prefix: &str| scope.strip_prefix(prefix).is_some_and(|rest| rest.is_empty() || rest.starts_with('.'));
    // `fn`, `class` and `let` declare, `int` and `bool` are types: Sublime scopes both `storage.type`.
    if is("storage.type") && ["function", "class", "struct", "enum", "trait", "impl", "interface", "module", "namespace", "let", "var", "const", "type."].iter().any(|word| scope.contains(word)) {
        return Some("keyword");
    }
    NAMES.iter().find(|(prefix, _)| is(prefix)).and_then(|(_, name)| *name)
}

#[cfg(test)]
mod tests {
    use gpui_kit::component::highlighter::HighlightTheme;

    use super::{diff, find, names};

    fn named(language: &str, code: &str) -> Vec<(&'static str, String)> {
        names(find(language).expect("a syntax in the set"), code).into_iter().map(|(range, name)| (name, code[range].to_string())).collect()
    }

    #[test]
    fn rust_and_typescript_are_highlighted() {
        let rust = named("rust", "fn main() { let s = \"hi\"; } // done\n");
        assert!(rust.contains(&("keyword", "fn".into())), "{rust:?}");
        assert!(rust.contains(&("string", "\"hi\"".into())), "{rust:?}");
        assert!(rust.contains(&("comment", "// done\n".into())), "{rust:?}");
        let ts = named("typescript", "const n: number = 1;\n");
        assert!(ts.contains(&("number", "1".into())), "{ts:?}");
        assert!(ts.iter().any(|(name, text)| *name == "keyword" && text == "const"), "{ts:?}");
        assert!(!named("tsx", "const a = <div />;\n").is_empty());
    }

    #[test]
    fn the_diff_paints_rust_and_typescript_in_the_theme_colors() {
        let theme = HighlightTheme::default_dark();
        let keyword = theme.style.syntax.style("keyword").expect("the theme colors keywords");
        let highlight = diff(theme);
        assert!(highlight("rust", "fn main() {}\n").contains(&(0..2, keyword)));
        assert!(highlight("typescript", "const n = 1;\n").contains(&(0..5, keyword)));
        assert!(highlight("text", "fn main() {}\n").is_empty());
    }

    #[test]
    fn the_diff_names_and_extensions_find_a_syntax_and_the_left_out_ones_none() {
        for language in [
            "rust",
            "rs",
            "typescript",
            "ts",
            "tsx",
            "javascript",
            "js",
            "json",
            "toml",
            "yaml",
            "yml",
            "markdown",
            "md",
            "html",
            "css",
            "bash",
            "sh",
            "python",
            "py",
            "go",
            "c",
            "cpp",
            "swift",
            "java",
            "ruby",
            "sql",
            "diff",
            "make",
            "lua",
            "zig",
            "xml",
        ] {
            assert!(find(language).is_some(), "`{language}` has no syntax");
        }
        for language in ["text", "txt", "haskell", "no-such-language"] {
            assert!(find(language).is_none(), "`{language}` found a syntax");
        }
    }
}
