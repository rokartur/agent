//! An answer cut where the kit's Markdown cannot draw what T3 Code draws: a fence at the margin (one inside a list item
//! stays in its list), display math on lines of its own, and a `<details>` section. A fence holds its text whole, so
//! `<details>` or `$$` in one stays code.

use super::math;

#[derive(Clone, Debug, PartialEq)]
pub enum Segment {
    Markdown(String),
    Code { language: String, meta: String, code: String, open: bool },
    Math(String),
    Details { summary: String, body: String, open: bool },
}

/// Up to three blanks before a mark, and what follows them.
fn margin(line: &str) -> Option<&str> {
    let rest = line.trim_start();
    (line.len() - rest.len() <= 3).then_some(rest)
}

/// The run of ticks or tildes a line starts with, three or more.
fn fence(line: &str) -> Option<&str> {
    let run = line.len() - line.trim_start_matches(line.chars().next().filter(|char| matches!(char, '`' | '~'))?).len();
    (run >= 3).then(|| &line[..run])
}

pub fn segments(text: &str, math: bool) -> Vec<Segment> {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut out = Vec::new();
    let mut prose: Vec<&str> = Vec::new();
    let flush = |prose: &mut Vec<&str>, out: &mut Vec<Segment>| {
        if prose.iter().any(|line| !line.trim().is_empty()) {
            out.push(Segment::Markdown(prose.join("\n")));
        }
        prose.clear();
    };
    let mut at = 0;
    while at < lines.len() {
        let line = lines[at];
        if let Some(mark) = fence(line).filter(|mark| !(mark.starts_with('`') && line[mark.len()..].contains('`'))) {
            let closes = |line: &&str| margin(line).and_then(fence).is_some_and(|close| close.starts_with(mark) && margin(line).is_some_and(|rest| rest[close.len()..].trim().is_empty()));
            let close = lines[at + 1..].iter().position(closes).map(|end| at + 1 + end);
            let code = lines[at + 1..close.unwrap_or(lines.len())].join("\n");
            let mut info = line[mark.len()..].split_whitespace();
            let language = info.next().unwrap_or_default().to_owned();
            flush(&mut prose, &mut out);
            out.push(if language == "math" && math {
                Segment::Math(code.trim().to_owned())
            } else {
                Segment::Code { language, meta: info.collect::<Vec<_>>().join(" "), code, open: close.is_none() }
            });
            at = close.map_or(lines.len(), |close| close + 1);
            continue;
        }
        let rest = margin(line);
        if let Some((tex, end)) = rest.filter(|rest| math && (rest.starts_with("$$") || rest.starts_with("\\["))).and_then(|_| math::block_at(&lines, at)) {
            flush(&mut prose, &mut out);
            out.push(Segment::Math(tex));
            at = end;
            continue;
        }
        if rest.is_some_and(|rest| tag(rest, "<details").is_some()) {
            flush(&mut prose, &mut out);
            let (details, end) = details_at(&lines, at);
            out.push(details);
            at = end;
            continue;
        }
        prose.push(line);
        at += 1;
    }
    flush(&mut prose, &mut out);
    out
}

/// The length of a tag, `<details …>`, that `text` starts with, in any case.
fn tag(text: &str, name: &str) -> Option<usize> {
    let rest = text.get(name.len()..).filter(|_| text[..name.len()].eq_ignore_ascii_case(name))?;
    if !rest.starts_with(|char: char| char == '>' || char.is_whitespace()) {
        return None;
    }
    rest.find('>').map(|end| name.len() + end + 1)
}

fn count(line: &str, opening: bool) -> usize {
    line.match_indices('<').filter(|(at, _)| if opening { tag(&line[*at..], "<details").is_some() } else { line[*at..].get(..10).is_some_and(|tag| tag.eq_ignore_ascii_case("</details>")) }).count()
}

/// The section that opens at line `at`, to its `</details>` or, while it still comes, the end.
fn details_at(lines: &[&str], at: usize) -> (Segment, usize) {
    let first = lines[at].trim();
    let opening = tag(first, "<details").unwrap_or(0);
    let open = first[..opening].to_ascii_lowercase().split(|char: char| !char.is_ascii_alphanumeric() && char != '-').skip(2).any(|word| word == "open");
    let (mut depth, mut end) = (0usize, at);
    let mut inside: Option<&str> = None;
    let mut inner: Vec<String> = Vec::new();
    while end < lines.len() {
        let line = lines[end];
        let mark = margin(line).and_then(fence);
        if let Some(mark) = mark.filter(|mark| inside.is_none_or(|open| mark.starts_with(open))) {
            inside = if inside.is_none() { Some(mark) } else { None };
        } else if inside.is_none() {
            depth = (depth + count(line, true)).saturating_sub(count(line, false));
        }
        let own = if end == at { &first[opening..] } else { line };
        end += 1;
        if depth == 0 && inside.is_none() {
            let trimmed = own.trim_end();
            let cut = trimmed.len().checked_sub(10).filter(|cut| trimmed.get(*cut..).is_some_and(|tag| tag.eq_ignore_ascii_case("</details>")));
            inner.push(cut.map_or(own, |cut| &own[..cut]).to_owned());
            break;
        }
        inner.push(own.to_owned());
    }
    let mut body = inner.join("\n");
    let lower = body.to_ascii_lowercase();
    let mut summary = String::new();
    if let Some(from) = lower.find("<summary>")
        && let Some(to) = lower[from..].find("</summary>").map(|to| from + to)
    {
        summary = plain(&body[from + "<summary>".len()..to]);
        body.replace_range(from..to + "</summary>".len(), "");
    }
    let blank = body.len() - body.trim_start().len();
    let start = body[..blank].rfind('\n').map_or(0, |end| end + 1);
    (Segment::Details { summary, body: body[start..].trim_end().to_owned(), open }, end)
}

/// A summary is one line of text: tags and inline marks drop out.
fn plain(summary: &str) -> String {
    let mut text = String::new();
    let mut rest = summary;
    while let Some(at) = rest.find('<') {
        text.push_str(&rest[..at]);
        match rest[at + 1..].find('>').filter(|length| *length > 0) {
            Some(length) => rest = &rest[at + length + 2..],
            None => {
                text.push('<');
                rest = &rest[at + 1..];
            }
        }
    }
    text.push_str(rest);
    text.replace("**", "").replace("__", "").replace('`', "").trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(text: &str, math: bool) -> Vec<&'static str> {
        let kind = |segment: Segment| match segment {
            Segment::Markdown(_) => "markdown",
            Segment::Code { .. } => "code",
            Segment::Math(_) => "math",
            Segment::Details { .. } => "details",
        };
        segments(text, math).into_iter().map(kind).collect()
    }

    fn code(language: &str, meta: &str, code: &str, open: bool) -> Vec<Segment> {
        vec![Segment::Code { language: language.into(), meta: meta.into(), code: code.into(), open }]
    }

    #[test]
    fn a_fence_at_the_margin_is_a_code_block_and_one_in_a_list_item_stays_there() {
        assert_eq!(kinds("Run:\n\n```bash\nls\n```\n\nDone", false), ["markdown", "code", "markdown"]);
        assert_eq!(kinds("1. Run\n   ```bash\n   ls\n   ```\n2. Done", false), ["markdown"]);
        assert_eq!(segments("```ts title=\"a.ts\"\nconst a = 1;\n```", false), code("ts", "title=\"a.ts\"", "const a = 1;", false));
        assert_eq!(segments("```py\nprint(1)", false), code("py", "", "print(1)", true));
    }

    #[test]
    fn formulas_are_read_only_with_math_on() {
        assert_eq!(kinds("```math\nx^2\n```", true), ["math"]);
        assert_eq!(kinds("```math\nx^2\n```", false), ["code"]);
        assert_eq!(kinds("Sum:\n\n$$\n\\sum x\n$$\n\nend", true), ["markdown", "math", "markdown"]);
        assert_eq!(kinds("Sum:\n\n$$\n\\sum x\n$$\n\nend", false), ["markdown"]);
    }

    #[test]
    fn details_are_one_section_with_their_summary() {
        let details = Segment::Details { summary: "Build log".into(), body: "line 1".into(), open: true };
        assert_eq!(segments("<details open>\n<summary>Build **log**</summary>\n\nline 1\n\n</details>", false), [details]);
        assert_eq!(kinds("```html\n<details>\n<summary>x</summary>\n</details>\n```", false), ["code"]);
        let nested = "<details>\n<summary>A</summary>\n\n<details>\n<summary>B</summary>\nin\n</details>\n\nout\n</details>\nafter";
        assert_eq!(kinds(nested, false), ["details", "markdown"]);
    }
}
