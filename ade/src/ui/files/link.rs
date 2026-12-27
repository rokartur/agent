//! Where a link to a file leads (`file-link.ts`, `resolveLink` of `file-preview-kind.ts`), decided from its text alone.

use percent_encoding::percent_decode_str;

use crate::ui::nav::OpenFile;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Inside(OpenFile),
    /// A file elsewhere. Such a link allows nothing; it only names what the user may choose by hand.
    Outside(OutsideFile),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutsideFile {
    /// Its name without the folder.
    pub name: String,
    pub line: Option<u32>,
    pub column: Option<u32>,
}

fn decode(text: &str) -> Option<String> {
    // `decodeURIComponent` refuses a `%` that starts no byte, where the crate leaves it as it is.
    let bytes = text.as_bytes();
    for (at, _) in text.match_indices('%') {
        if !bytes.get(at + 1..at + 3).is_some_and(|digits| digits.iter().all(u8::is_ascii_hexdigit)) {
            return None;
        }
    }
    percent_decode_str(text).decode_utf8().ok().map(Into::into)
}

fn is_drive(path: &str) -> bool {
    matches!(path.as_bytes(), [letter, b':', b'/', ..] if letter.is_ascii_alphabetic())
}

/// The scheme `path` starts with: `https:`.
fn has_scheme(path: &str) -> bool {
    path.split_once(':').is_some_and(|(scheme, _)| scheme.starts_with(|first: char| first.is_ascii_alphabetic()) && scheme.chars().all(|char| char.is_ascii_alphanumeric() || "+.-".contains(char)))
}

type Position = (Option<f64>, Option<f64>);

fn digits(text: &str) -> (&str, &str) {
    text.split_at(text.find(|char: char| !char.is_ascii_digit()).unwrap_or(text.len()))
}

fn count(text: &str) -> Option<f64> {
    text.parse().ok()
}

/// `#L12C5-L14` at the end: the line and column it starts at.
fn hash(href: &str) -> Option<Position> {
    let rest = &href[href.rfind('#')? + 1..];
    let (line, rest) = digits(rest.strip_prefix(['L', 'l'])?);
    let line = count(line)?;
    let column = |rest: &str| rest.strip_prefix(['C', 'c']).map(digits).filter(|(column, _)| !column.is_empty()).map(|(column, rest)| (count(column), rest.len()));
    let (first, rest) = column(rest).map_or((None, rest), |(column, left)| (column, &rest[rest.len() - left..]));
    if let Some(rest) = rest.strip_prefix('-') {
        let (end, rest) = digits(rest.strip_prefix(['L', 'l']).unwrap_or(rest));
        let left = column(rest).map_or(rest.len(), |(_, left)| left);
        return (!end.is_empty() && left == 0).then_some((Some(line), first));
    }
    rest.is_empty().then_some((Some(line), first))
}

/// `:12:5` at the end of `path`: what is before it, and the place.
fn suffix(path: &str) -> Option<(&str, Position)> {
    let split = |path| str::rsplit_once(path, ':').filter(|(_, digits)| !digits.is_empty() && digits.bytes().all(|digit| digit.is_ascii_digit()));
    let (before, last) = split(path)?;
    Some(match split(before) {
        Some((before, line)) => (before, (count(line), count(last))),
        None => (before, (count(last), None)),
    })
}

fn segments(path: &str) -> (Vec<&str>, bool) {
    let (mut result, mut escaped) = (Vec::new(), false);
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => escaped |= result.pop().is_none(),
            part => result.push(part),
        }
    }
    (result, escaped)
}

fn folder_of(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(folder, _)| folder)
}

/// Splits the link `href` of the file `from` without looking at any disk. Only a path inside `cwd` can be opened.
pub fn file_link(cwd: &str, href: &str, from: &str) -> Option<Target> {
    if href.is_empty() || href.len() > 8192 || href.starts_with('#') {
        return None;
    }
    let mut path = href.split(['?', '#']).next().unwrap_or_default().to_string();
    let mut place = hash(href);
    if place.is_none()
        && let Some((name, at)) = suffix(&path)
    {
        // A line on "name.ext:12" is not a scheme; "javascript:1" is one and stays refused.
        if !name.contains(['.', '\\', '/']) {
            return None;
        }
        place = Some(at);
        path = name.to_string();
    }
    let (line, column) = place.unwrap_or_default();
    if [line, column].into_iter().flatten().any(|number| !(1. ..=f64::from(u32::MAX)).contains(&number)) {
        return None;
    }
    let (line, column) = (line.map(|line| line as u32), column.map(|column| column as u32));
    if path.get(..7).is_some_and(|scheme| scheme.eq_ignore_ascii_case("file://")) {
        path = path[7..].to_string();
        if path.get(..10).is_some_and(|host| host.eq_ignore_ascii_case("localhost/")) {
            path = path[9..].to_string();
        }
        if !path.starts_with('/') {
            return None;
        }
        if is_drive(&path[1..]) {
            path.remove(0);
        }
    }
    let path = decode(&path)?.replace('\\', "/");
    if path.is_empty() || path.starts_with("//") || path.ends_with('/') || path.contains(char::is_control) || has_scheme(&path) && !is_drive(&path) {
        return None;
    }
    let base = cwd.replace('\\', "/");
    let rooted = path.starts_with('/') || is_drive(&path);
    let windows = is_drive(&base);
    let folder = segments(&base).0;
    let whole = if rooted { path.clone() } else { format!("{}/{path}", folder_of(from)) };
    let (parts, escaped) = segments(&whole);
    let name = parts.last().filter(|name| !name.contains(':'))?.to_string();
    let same = |a: &str, b: &str| if windows { a.to_lowercase() == b.to_lowercase() } else { a == b };
    let holds = || !base.is_empty() && is_drive(&path) == windows && folder.iter().enumerate().all(|(at, part)| parts.get(at).is_some_and(|other| same(part, other)));
    if escaped || path.starts_with("~/") || rooted && !holds() {
        return Some(Target::Outside(OutsideFile { name, line, column }));
    }
    let relative = if rooted { &parts[folder.len()..] } else { &parts[..] };
    if relative.is_empty() || relative.iter().any(|part| part.contains(':')) {
        return None;
    }
    Some(Target::Inside(OpenFile { path: relative.join("/"), line, column, preview: None }))
}

/// A picture or link in the Markdown file `from`, from its folder; None when it leaves the project. A range goes to
/// its beginning, and a fragment counts before a number at the end of the name.
pub fn resolve(from: &str, href: &str) -> Option<OpenFile> {
    if href.is_empty() || href.starts_with('#') || has_scheme(href) || href.starts_with("//") {
        return None;
    }
    let mut target = href.split(['?', '#']).next().unwrap_or_default();
    let mut place = hash(href);
    if place.is_none()
        && let Some((name, at)) = suffix(target)
    {
        place = Some(at);
        target = name;
    }
    let (line, column) = place.unwrap_or_default();
    let target = decode(target)?;
    let whole = if target.starts_with('/') { target } else { format!("{}/{target}", folder_of(from)) };
    let (parts, escaped) = segments(&whole);
    if escaped || parts.is_empty() {
        return None;
    }
    Some(OpenFile { path: parts.join("/"), line: line.map(|line| line as u32), column: column.map(|column| column as u32), preview: None })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inside(path: &str, line: Option<u32>, column: Option<u32>) -> Option<Target> {
        Some(Target::Inside(OpenFile { path: path.into(), line, column, preview: None }))
    }

    fn outside(name: &str, line: Option<u32>) -> Option<Target> {
        Some(Target::Outside(OutsideFile { name: name.into(), line, column: None }))
    }

    #[test]
    fn a_target_in_the_folder_keeps_only_its_path_and_place() {
        let link = |href| file_link("/work/repo", href, "");
        assert_eq!(link("src/index.ts#L2C7"), inside("src/index.ts", Some(2), Some(7)));
        assert_eq!(link("index.ts:2:7"), inside("index.ts", Some(2), Some(7)));
        assert_eq!(link("file:///work/repo/words%20here.md#L1-L5"), inside("words here.md", Some(1), None));
        assert_eq!(link("/work/repo/./src/index.ts:20"), inside("src/index.ts", Some(20), None));
        assert_eq!(file_link("/work/repo", "../src/index.ts", "docs/guide.md"), inside("src/index.ts", None, None));
        assert_eq!(file_link("C:\\Work\\repo", "file:///C:/Work/repo/src/a.ts:1:4", ""), inside("src/a.ts", Some(1), Some(4)));
        assert_eq!(file_link("C:\\Work\\repo", "c:\\Work\\repo\\src\\a.ts", ""), inside("src/a.ts", None, None));
    }

    #[test]
    fn a_path_outside_keeps_only_a_name_for_the_users_own_choice() {
        let link = |href| file_link("/work/repo", href, "");
        assert_eq!(link("../outside.txt#L1200"), outside("outside.txt", Some(1200)));
        assert_eq!(link("/work/repo-copy/src/app.rs:33"), outside("app.rs", Some(33)));
        assert_eq!(link("/work/repo/%2e%2e/example.rs"), outside("example.rs", None));
        assert_eq!(link("~/file.txt"), outside("file.txt", None));
        assert_eq!(link("D:\\tmp\\a.txt"), outside("a.txt", None));
        assert_eq!(link("file://localhost/other/folder/a.txt"), outside("a.txt", None));
    }

    #[test]
    fn no_scheme_host_control_character_or_bad_encoding_becomes_a_file() {
        for href in [
            "https://example.test/a",
            "//host/file",
            "file://host/a",
            "file:////host/a",
            "\\\\host\\a",
            "vbscript:1",
            "javascript:1",
            "data:,123",
            "mailto:a@mail.test",
            "#L2",
            "%ZZ",
            "a%00b",
            "a%0Ab",
            "https%3A%2F%2Fexample.test/file",
            "%2f%2fhost/file",
            "/work/repo",
        ] {
            assert_eq!(file_link("/work/repo", href, ""), None, "{href}");
        }
    }

    #[test]
    fn a_link_in_a_markdown_file_resolves_from_its_folder_and_never_leaves_the_project() {
        let link = |href| resolve("docs/guide.md", href).map(|file| (file.path, file.line, file.column));
        let at = |path: &str, line, column| Some((path.to_string(), line, column));
        assert_eq!(link("img/a.png"), at("docs/img/a.png", None, None));
        assert_eq!(link("../README.md#L12"), at("README.md", Some(12), None));
        assert_eq!(link("./b.md:7"), at("docs/b.md", Some(7), None));
        assert_eq!(link("/src/main.rs"), at("src/main.rs", None, None));
        assert_eq!(link("my%20file.md"), at("docs/my file.md", None, None));
        for href in ["../../etc/passwd", "https://example.com/x.png", "#heading", "../../outside#L5C1", "https://example.com/file.ts:7:5"] {
            assert_eq!(link(href), None, "{href}");
        }
    }

    #[test]
    fn a_link_keeps_its_column_and_a_fragment_counts_before_a_colon() {
        let link = |href| resolve("docs/guide.md", href).map(|file| (file.path, file.line, file.column)).unwrap();
        assert_eq!(link("../src/main.ts:7:5"), ("src/main.ts".into(), Some(7), Some(5)));
        assert_eq!(link("../src/main.ts#L7C5-L9C2"), ("src/main.ts".into(), Some(7), Some(5)));
        assert_eq!(link("./file.txt:12#L5C3"), ("docs/file.txt:12".into(), Some(5), Some(3)));
        assert_eq!(link("./a%3A4.txt#L8-L9"), ("docs/a:4.txt".into(), Some(8), None));
    }
}
