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
