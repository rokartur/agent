use super::{instruction_key, read_text};
use pulldown_cmark::{Event, Parser, Tag, TagEnd};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

pub(super) fn expand(path: &Path, content: String, root: &Path) -> String {
    if !content.contains('@') {
        return content;
    }
    Imports::new(path, root).expand(path, content, 0)
}

/// The files `path` pulls in through `@path` imports, in load order, with their import depth from 1 and the `@token` as written.
pub fn imported(path: &Path, root: &Path) -> Vec<(PathBuf, usize, String)> {
    let Some(content) = read_text(path) else { return Vec::new() };
    let mut imports = Imports::new(path, root);
    imports.expand(path, content, 0);
    imports.loaded
}

struct Imports {
    root: PathBuf,
    seen: HashSet<PathBuf>,
    loaded: Vec<(PathBuf, usize, String)>,
    remaining: u64,
}

impl Imports {
    fn new(path: &Path, root: &Path) -> Self {
        Self { root: instruction_key(root), seen: HashSet::from([instruction_key(path)]), loaded: Vec::new(), remaining: 1024 * 1024 }
    }

    fn load(&mut self, path: &Path, token: &str, depth: usize) -> Option<String> {
        let key = crate::process::canonicalize(path).ok()?;
        if !key.starts_with(&self.root) {
            return None;
        }
        if self.seen.contains(&key) {
            return Some(String::new());
        }
        let meta = key.metadata().ok()?;
        if !meta.is_file() || meta.len() > self.remaining {
            return None;
        }
        let text = read_text(&key)?;
        self.remaining -= meta.len();
        self.seen.insert(key.clone());
        self.loaded.push((key, depth, format!("@{token}")));
        Some(self.expand(path, text, depth))
    }

    fn expand(&mut self, path: &Path, content: String, depth: usize) -> String {
        if depth == 5 || !content.contains('@') {
            return content;
        }
        let mut output = String::new();
        let mut cursor = 0;
        let mut code = false;
        for (event, range) in Parser::new(&content).into_offset_iter() {
            match event {
                Event::Start(Tag::CodeBlock(_)) => code = true,
                Event::End(TagEnd::CodeBlock) => code = false,
                Event::Text(_) if !code => {
                    // Markdown can split a path across text events. Read the token from the source.
                    for (offset, _) in content[range.clone()].match_indices('@') {
                        let start = range.start + offset;
                        if start < cursor || content[..start].ends_with(|c: char| !c.is_whitespace()) {
                            continue;
                        }
                        let token = content[start + 1..].split(char::is_whitespace).next().unwrap_or_default().trim_end_matches(['.', ',', ':', ';', '!', '?']);
                        if token.is_empty() || token.starts_with(['/', '\\']) {
                            continue;
                        }
                        let Some(replacement) = self.load(&path.with_file_name(token), token, depth + 1) else { continue };
                        output.push_str(&content[cursor..start]);
                        output.push_str(&replacement);
                        cursor = start + 1 + token.len();
                    }
                }
                _ => {}
            }
        }
        output.push_str(&content[cursor..]);
        output
    }
}
