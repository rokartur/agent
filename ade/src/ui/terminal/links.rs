//! The URLs and paths in a line of a terminal (`terminal-links.ts`).

/// A link in a line: the bytes `start..end` hold it, `url` is what opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub start: usize,
    pub end: usize,
    pub url: String,
}

const BOUNDS: &str = "\"'`<>()[]{}|";

/// The URLs and paths in `line`: a word with `/` or `.`, a trailing `:line:col` and punctuation dropped from what opens.
pub fn links_in(line: &str) -> Vec<Link> {
    let mut links = Vec::new();
    let mut start = 0;
    let ends = line.char_indices().filter(|(_, c)| c.is_whitespace() || BOUNDS.contains(*c)).map(|(at, c)| (at, at + c.len_utf8()));
    for (at, next) in ends.chain([(line.len(), line.len())]) {
        links.extend(link_of(&line[start..at], start));
        start = next;
    }
    links
}

fn link_of(word: &str, start: usize) -> Option<Link> {
    let token = word.trim_end_matches(['.', ',', ';', ':', '!', '?']);
    let end = start + token.len();
    if token.starts_with("http://") || token.starts_with("https://") {
        return Some(Link { start, end, url: token.into() });
    }
    let path = token.split(':').next()?;
    (path.contains('/') || path.contains('.')).then(|| Link { start, end, url: path.into() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lines_links_are_its_urls_and_paths_without_line_numbers_and_punctuation() {
        let line = "see https://example.com/a?b=1, then src/main.rs:12:5 and (docs/x.md).";
        let links = links_in(line);
        assert_eq!(links.iter().map(|link| link.url.as_str()).collect::<Vec<_>>(), ["https://example.com/a?b=1", "src/main.rs", "docs/x.md"]);
        assert_eq!(&line[links[0].start..links[0].end], "https://example.com/a?b=1");
        assert_eq!(&line[links[1].start..links[1].end], "src/main.rs:12:5");
        assert_eq!(links_in("no links here"), []);
    }
}
