use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd, TextMergeStream};

use std::cell::RefCell;

use syntect::easy::HighlightLines;
use syntect::highlighting::HighlightState;
use syntect::parsing::ParseState;

use super::diff::{HIGHLIGHTED_LINES, SYNTAXES, highlighted, syntax_theme};
use super::render::{Line, MUTED, PLAIN, Span, Style, line_width, span, wrap};

const BULLET: Style = Style::fg(245);
const INLINE_CODE: Style = Style::fg(245);
const CODE: Style = Style::fg(252);
const CODE_BORDER: Style = Style::rgb(0x555555);
const QUOTE: Style = Style::fg(245);
const LINK: Style = Style::fg(245).underline();

/// Renders assistant markdown to `width` columns with pi's indent of one space.
pub fn render(text: &str, width: usize) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::new();
    let mut spans: Vec<Span> = Vec::new();
    let mut styles: Vec<Style> = vec![PLAIN];
    // Each open list: the next number of an ordered one, and the width of its current item's marker.
    let mut lists: Vec<(Option<u64>, usize)> = Vec::new();
    let mut item_prefix: Option<Span> = None;
    let mut quote_depth = 0;
    // The open code block's language and text, drawn whole at its end so a `ui` block can parse.
    let mut code: Option<(String, String)> = None;
    let mut table: Vec<Vec<Line>> = Vec::new();
    // The open link's URL and where its text starts in `spans`.
    let mut link: Option<(String, usize)> = None;
    let base = |list_columns: usize, quote: usize| -> Line {
        let mut indent = vec![span(" ", PLAIN)];
        for _ in 0..quote {
            indent.push(span("▎ ", QUOTE));
        }
        if list_columns > 0 {
            indent.push(span(" ".repeat(list_columns), PLAIN));
        }
        indent
    };
    let flush = |out: &mut Vec<Line>, spans: &mut Vec<Span>, prefix: &mut Option<Span>, indent: Line| {
        if spans.is_empty() && prefix.is_none() {
            return;
        }
        let mut first_indent = indent.clone();
        let mut rest_indent = indent;
        if let Some(prefix) = prefix.take() {
            rest_indent.push(span(" ".repeat(super::render::width(&prefix.text)), PLAIN));
            first_indent.push(prefix);
        }
        let mut lines = wrap(spans, width, &rest_indent);
        if let Some(first) = lines.first_mut() {
            first.splice(0..rest_indent.len(), first_indent);
        }
        out.extend(lines);
        spans.clear();
    };
    let gap = |out: &mut Vec<Line>| {
        if out.last().is_some_and(|l| !l.is_empty()) {
            out.push(Vec::new());
        }
    };
    // The parser splits text at `_` and `*`, which would cut a bare URL like x.com/a_/b in two.
    let parser = Parser::new_ext(text, Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS);
    for event in TextMergeStream::new(parser) {
        let style = *styles.last().unwrap();
        match event {
            Event::Start(Tag::Paragraph) => {
                if lists.is_empty() {
                    gap(&mut out);
                }
            }
            Event::End(TagEnd::Paragraph) => flush(&mut out, &mut spans, &mut item_prefix, base(list_indent(&lists), quote_depth)),
            Event::Start(Tag::Heading { level, .. }) => {
                gap(&mut out);
                let marker = match level {
                    HeadingLevel::H1 => "# ",
                    HeadingLevel::H2 => "## ",
                    _ => "### ",
                };
                spans.push(span(marker, Style::fg(245).bold()));
                styles.push(PLAIN.bold());
            }
            Event::End(TagEnd::Heading(_)) => {
                styles.pop();
                flush(&mut out, &mut spans, &mut item_prefix, base(0, quote_depth));
            }
            Event::Start(Tag::BlockQuote(_)) => {
                gap(&mut out);
                quote_depth += 1;
            }
            Event::End(TagEnd::BlockQuote(_)) => quote_depth -= 1,
            Event::Start(Tag::List(start)) => {
                flush(&mut out, &mut spans, &mut item_prefix, base(list_indent(&lists), quote_depth));
                if lists.is_empty() {
                    gap(&mut out);
                }
                lists.push((start, 0));
            }
            Event::End(TagEnd::List(_)) => {
                lists.pop();
            }
            Event::Start(Tag::Item) => {
                flush(&mut out, &mut spans, &mut item_prefix, base(list_indent(&lists), quote_depth));
                let (number, marker_width) = lists.last_mut().expect("an item is inside a list");
                let marker = match number {
                    Some(n) => {
                        *n += 1;
                        format!("{}. ", *n - 1)
                    }
                    None => "- ".to_string(),
                };
                *marker_width = marker.len();
                item_prefix = Some(span(marker, BULLET));
            }
            Event::End(TagEnd::Item) => flush(&mut out, &mut spans, &mut item_prefix, base(list_indent(&lists), quote_depth)),
            Event::TaskListMarker(done) => spans.push(span(if done { "[x] " } else { "[ ] " }, BULLET)),
            Event::Start(Tag::CodeBlock(kind)) => {
                flush(&mut out, &mut spans, &mut item_prefix, base(list_indent(&lists), quote_depth));
                gap(&mut out);
                let language = match &kind {
                    CodeBlockKind::Fenced(info) => info.split_whitespace().next().unwrap_or_default(),
                    CodeBlockKind::Indented => "",
                };
                code = Some((language.to_string(), String::new()));
            }
            Event::End(TagEnd::CodeBlock) => {
                let (language, source) = code.take().expect("a code block ends after it starts");
                out.extend(code_block(&language, &source, width, &base(list_indent(&lists), quote_depth)));
            }
            // Inside a list item or quote pulldown-cmark sends one Text per line.
            Event::Text(text) => match code.as_mut() {
                Some((_, source)) => source.push_str(&text),
                None => spans.push(span(text.to_string(), style)),
            },
            Event::Code(text) => spans.push(span(text.to_string(), INLINE_CODE)),
            Event::Start(Tag::Strong) => styles.push(Style { bold: true, ..style }),
            Event::Start(Tag::Emphasis) => styles.push(Style { italic: true, ..style }),
            Event::Start(Tag::Strikethrough) => styles.push(Style { strikethrough: true, ..style }),
            Event::Start(Tag::Link { dest_url, .. }) => {
                link = Some((dest_url.to_string(), spans.len()));
                styles.push(LINK);
            }
            Event::End(TagEnd::Link) => {
                styles.pop();
                let (url, start) = link.take().expect("a link ends after it starts");
                let label: String = spans[start..].iter().map(|s| s.text.as_str()).collect();
                let valid = super::file_links::is_osc8_url(&url);
                let id = valid.then(super::render::next_link_id);
                if valid {
                    for s in &mut spans[start..] {
                        s.link = Some(url.clone());
                        s.link_id = id;
                    }
                }
                let mut url_span = span(url.clone(), MUTED);
                if label != url_span.text {
                    spans.push(span(" (", MUTED));
                    if valid {
                        url_span.link = Some(url);
                        url_span.link_id = id;
                    }
                    spans.push(url_span);
                    spans.push(span(")", MUTED));
                }
            }
            Event::End(TagEnd::Strong | TagEnd::Emphasis | TagEnd::Strikethrough) => {
                styles.pop();
            }
            Event::SoftBreak => spans.push(span(" ", style)),
            Event::HardBreak => spans.push(span("\n", style)),
            Event::Rule => {
                gap(&mut out);
                out.push(vec![span(" ", PLAIN), span("─".repeat(width.saturating_sub(1)), CODE_BORDER)]);
            }
            Event::Html(html) | Event::InlineHtml(html) => spans.push(span(html.to_string(), style)),
            Event::Start(Tag::Table(_)) => gap(&mut out),
            Event::Start(Tag::TableHead | Tag::TableRow) => table.push(Vec::new()),
            Event::End(TagEnd::TableCell) => table.last_mut().expect("a cell sits in a row").push(std::mem::take(&mut spans)),
            Event::End(TagEnd::Table) => {
                let room = width.saturating_sub(line_width(&base(list_indent(&lists), quote_depth)));
                for row in aligned(std::mem::take(&mut table), room) {
                    spans = row;
                    flush(&mut out, &mut spans, &mut item_prefix, base(list_indent(&lists), quote_depth));
                }
            }
            _ => {}
        }
    }
    flush(&mut out, &mut spans, &mut item_prefix, base(list_indent(&lists), quote_depth));
    while out.first().is_some_and(|l| l.is_empty()) {
        out.remove(0);
    }
    out
}

/// Where the innermost list's markers start: under the text of the item that holds it.
fn list_indent(lists: &[(Option<u64>, usize)]) -> usize {
    lists.iter().rev().skip(1).map(|(_, marker_width)| marker_width).sum()
}

/// A `ui` block whose JSON parses, drawn by `ui_block`; any other block is its code between two rules, and a `ui`
/// block that fails to draw adds the reason under it. Mid-stream the JSON is cut off, so it shows as code until it closes.
fn code_block(language: &str, source: &str, width: usize, indent: &Line) -> Vec<Line> {
    let mut problem = None;
    if language == "ui"
        && let Ok(node) = serde_json::from_str(source)
    {
        match super::ui_block::render(&node, width.saturating_sub(line_width(indent))) {
            Ok(lines) => return lines.into_iter().map(|line| [indent.clone(), line].concat()).collect(),
            Err(error) => problem = Some(error),
        }
    }
    let mut out = vec![code_rule(indent, width, language)];
    for line in code_lines(language, source.trim_end_matches('\n')) {
        out.extend(wrap(&line, width, indent));
    }
    out.push(code_rule(indent, width, ""));
    if let Some(problem) = problem {
        out.extend(wrap(&[span(format!("ui block: {problem}"), super::WARN)], width, indent));
    }
    out
}

/// A highlighted block: its language and syntax theme, its source up to the last newline, those lines drawn, and the
/// highlighter's state after them.
struct Highlighted {
    language: String,
    theme: &'static str,
    complete: String,
    lines: Vec<Line>,
    state: (HighlightState, ParseState),
}

// Every frame of a stream renders the whole reply again: closed blocks come from here, the open one highlights
// only its new lines (a 500-line Rust block takes 28 ms to highlight from scratch).
thread_local! {
    static HIGHLIGHTED: RefCell<Vec<Highlighted>> = const { RefCell::new(Vec::new()) };
}
const REMEMBERED_BLOCKS: usize = 64;

/// Drops the remembered blocks, whose spans hold hidden characters the way they were shown when drawn.
pub fn forget_blocks() {
    HIGHLIGHTED.with_borrow_mut(Vec::clear);
}

/// A block's lines, highlighted when `language` names a syntax (`rust`, `ts`, `sh`) and the block is short enough.
fn code_lines(language: &str, source: &str) -> Vec<Line> {
    let tabs = |line: &str| line.replace('\t', "    ");
    let syntax = SYNTAXES.find_syntax_by_token(language).filter(|_| source.lines().count() <= HIGHLIGHTED_LINES);
    let Some(syntax) = syntax else { return source.lines().map(|line| vec![span(tabs(line), CODE)]).collect() };
    let (complete, open) = source.split_at(source.rfind('\n').map_or(0, |newline| newline + 1));
    let theme = syntax_theme();
    HIGHLIGHTED.with_borrow_mut(|blocks| {
        let known = blocks
            .iter()
            .enumerate()
            .filter(|(_, block)| block.language == language && block.theme == theme.name && complete.starts_with(&block.complete))
            .max_by_key(|(_, block)| block.complete.len())
            .map(|(index, _)| index);
        let mut block = match known {
            Some(index) => blocks.remove(index),
            None => Highlighted { language: language.into(), theme: theme.name, complete: String::new(), lines: Vec::new(), state: HighlightLines::new(syntax, theme.theme).state() },
        };
        let mut highlighter = HighlightLines::from_state(theme.theme, block.state.0, block.state.1);
        for line in complete[block.complete.len()..].lines() {
            block.lines.push(highlighted(&mut highlighter, &tabs(line), theme.exact));
        }
        block.state = highlighter.state();
        block.complete = complete.to_string();
        let mut lines = block.lines.clone();
        let mut highlighter = HighlightLines::from_state(theme.theme, block.state.0.clone(), block.state.1.clone());
        lines.extend(open.lines().map(|line| highlighted(&mut highlighter, &tabs(line), theme.exact)));
        blocks.push(block);
        if blocks.len() > REMEMBERED_BLOCKS {
            blocks.remove(0);
        }
        lines
    })
}

/// A rule across the code block, with the fence's language on the opening one: `── rust ─────`.
fn code_rule(indent: &Line, width: usize, language: &str) -> Line {
    let rule_width = width.saturating_sub(line_width(indent)).max(1);
    let mut rule = indent.clone();
    if language.is_empty() {
        rule.push(span("─".repeat(rule_width), CODE_BORDER));
        return rule;
    }
    let label = format!(" {language} ");
    let rest = rule_width.saturating_sub(2 + super::render::width(&label));
    rule.extend([span("──", CODE_BORDER), span(label, MUTED), span("─".repeat(rest), CODE_BORDER)]);
    rule
}

/// Fits the columns into `room`, wraps each cell inside its column, splits columns with `│` and rules off every row from the next.
fn aligned(rows: Vec<Vec<Line>>, room: usize) -> Vec<Line> {
    let mut natural: Vec<usize> = Vec::new();
    for row in &rows {
        for (column, cell) in row.iter().enumerate() {
            if column == natural.len() {
                natural.push(0);
            }
            natural[column] = natural[column].max(line_width(cell));
        }
    }
    let widths = fit(&natural, room.saturating_sub(3 * natural.len().saturating_sub(1)));
    let rule: Vec<String> = widths.iter().map(|w| "─".repeat(*w)).collect();
    let mut lines = Vec::new();
    let row_count = rows.len();
    for (index, row) in rows.into_iter().enumerate() {
        let last = row.len().saturating_sub(1);
        let cells: Vec<Vec<Line>> = row.iter().enumerate().map(|(column, cell)| wrap(cell, widths[column], &Vec::new())).collect();
        let height = cells.iter().map(Vec::len).max().unwrap_or(0);
        for row_line in 0..height {
            let mut line = Vec::new();
            for (column, cell) in cells.iter().enumerate() {
                let part = cell.get(row_line).cloned().unwrap_or_default();
                let pad = widths[column].saturating_sub(line_width(&part));
                line.extend(part);
                if column != last {
                    line.push(span(" ".repeat(pad), PLAIN));
                    line.push(span(" │ ", CODE_BORDER));
                }
            }
            lines.push(line);
        }
        if index + 1 < row_count {
            lines.push(vec![span(rule.join("─┼─"), CODE_BORDER)]);
        }
    }
    lines
}

/// Column widths that fit `available`: narrow columns keep their natural width, wide ones split what is left evenly.
fn fit(natural: &[usize], mut available: usize) -> Vec<usize> {
    let mut by_width: Vec<usize> = (0..natural.len()).collect();
    by_width.sort_by_key(|&column| natural[column]);
    let mut widths = vec![0; natural.len()];
    for (sized, &column) in by_width.iter().enumerate() {
        let share = available / (natural.len() - sized);
        widths[column] = natural[column].min(share).max(1);
        available = available.saturating_sub(widths[column]);
    }
    widths
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(lines: &[Line]) -> Vec<String> {
        lines.iter().map(|l| l.iter().map(|s| s.text.as_str()).collect::<String>().trim_end().to_string()).collect()
    }

    #[test]
    fn list_and_code_block_match_pi_layout() {
        let lines = render("- one `a.txt`\n- two\n\n```\nhello\n```", 10);
        assert_eq!(text(&lines), [" - one", "   a.txt", " - two", "", " ─────────", " hello", " ─────────"]);
        assert_eq!(lines[1].last().unwrap().style, INLINE_CODE);
    }

    #[test]
    fn a_nested_list_starts_under_its_parent_items_text() {
        assert_eq!(text(&render("1. one\n   - a\n     - b\n", 20)), [" 1. one", "    - a", "      - b"]);
    }

    #[test]
    fn a_code_block_in_a_list_item_is_one_box() {
        assert_eq!(text(&render("- step\n\n  ```\n  a\n  b\n  ```\n", 12)), [" - step", "", " ───────────", " a", " b", " ───────────"]);
    }

    #[test]
    fn a_fenced_code_block_names_its_language_on_the_opening_rule() {
        assert_eq!(text(&render("```rust ignore\nfn a() {}\n```", 14)), [" ── rust ─────", " fn a() {}", " ─────────────"]);
    }

    #[test]
    fn a_fenced_block_is_highlighted_by_its_language_and_keeps_its_text() {
        let lines = render("```ts\r\nconst a = 1;\r\n\tlet b;\r\n```", 30);
        assert_eq!(text(&lines), [" ── ts ───────────────────────", " const a = 1;", "     let b;", " ─────────────────────────────"]);
        let keyword = lines[1].iter().find(|piece| piece.text == "const").expect("`const` is its own piece");
        assert_ne!(keyword.style.fg, CODE.fg);
        let plain = render("```nolang\nconst a = 1;\n```", 30);
        assert!(plain[1].iter().skip(1).all(|piece| piece.style == CODE));
    }

    #[test]
    fn a_block_streamed_in_highlights_as_it_would_whole() {
        let reply = "```rust\nlet a = \"one\ntwo\";\n/* x\n*/ fn b() {}\n```";
        for end in 1..reply.len() {
            render(&reply[..end], 40);
        }
        let streamed = render(reply, 40);
        let whole = std::thread::spawn(move || render(reply, 40)).join().unwrap();
        assert_eq!(format!("{streamed:?}"), format!("{whole:?}"));
    }

    #[test]
    fn paragraphs_are_separated_by_one_blank_line() {
        assert_eq!(text(&render("a\n\nb", 20)), [" a", "", " b"]);
    }

    #[test]
    fn table_columns_line_up() {
        let lines = render("text\n\n| a | bb |\n|---|---|\n| ccc | d |\n| e | f |", 40);
        assert_eq!(text(&lines), [" text", "", " a   │ bb", " ────┼───", " ccc │ d", " ────┼───", " e   │ f"]);
    }

    #[test]
    fn table_too_wide_wraps_inside_its_columns() {
        let lines = render("| a | b |\n|---|---|\n| one two three | x |", 12);
        assert_eq!(text(&lines), [" a       │ b", " ────────┼──", " one two │ x", " three   │"]);
    }

    #[test]
    fn links_show_their_url_and_strikethrough_is_styled() {
        assert_eq!(text(&render("[docs](https://a.dev) <https://b.dev>", 60)), [" docs (https://a.dev) https://b.dev"]);
        let lines = render("~~old~~", 20);
        assert!(lines[0].iter().any(|s| s.text == "old" && s.style.strikethrough));
    }

    #[test]
    fn a_link_keeps_its_target_and_shows_the_hidden_characters_in_it() {
        let lines = render("[docs\u{200B}](https://a.dev/\u{200B}x) <https://b.dev/\u{2060}>", 80);
        let shown = crate::tui::render::text_in(&lines[0], 0, usize::MAX);
        assert_eq!(shown, " docsU+200B (https://a.dev/U+200Bx) https://b.dev/U+2060");
        assert_eq!(crate::tui::render::link_at(&lines[0], 2).as_deref(), Some("https://a.dev/\u{200B}x"));
    }

    #[test]
    fn a_bare_url_with_an_underscore_is_one_link() {
        let lines = render("https://x.com/a_/status/1 (x)", 60);
        assert_eq!(crate::tui::render::link_at(&lines[0], 20).as_deref(), Some("https://x.com/a_/status/1"));
    }

    #[test]
    fn a_url_wrapped_in_a_table_cell_opens_whole_from_every_row() {
        let lines = render("| a | PR |\n|---|---|\n| x | http://h:3000/o/vapp-v2/pulls/323 |", 30);
        let url = Some("http://h:3000/o/vapp-v2/pulls/323");
        assert_eq!(crate::tui::render::link_at(&lines[2], 6).as_deref(), url);
        assert_eq!(crate::tui::render::link_at(&lines[3], 6).as_deref(), url);
    }
}
