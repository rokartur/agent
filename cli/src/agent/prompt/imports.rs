use super::{Instructions, Source, SourceStatus, instruction_key, read_text};
use pulldown_cmark::{Event, Parser, Tag, TagEnd};
use std::collections::HashSet;
use std::path::{Component, Path, PathBuf, Prefix};

/// `any_file` lets the imports leave `root` without an approval of each one.
pub(super) fn expand(path: &Path, content: String, root: &Path, any_file: bool, trace: &Instructions, claude: bool, rows: &mut Vec<Source>) -> String {
    if !content.contains('@') {
        return content;
    }
    let mut imports = Imports::new(path, root, any_file, trace, claude, rows);
    imports.expand(path, content, 0)
}

/// The files `path` pulls in through `@path` imports, in load order, with their import depth from 1 and the `@token` as written.
pub fn imported(path: &Path, root: &Path, any_file: bool) -> Vec<(PathBuf, usize, String)> {
    let Some(content) = read_text(path) else { return Vec::new() };
    let (trace, mut rows) = (Instructions::default(), Vec::new());
    let mut imports = Imports::new(path, root, any_file, &trace, false, &mut rows);
    imports.expand(path, content, 0);
    imports.loaded
}

struct Imports<'a> {
    trace: &'a Instructions,
    claude: bool,
    rows: &'a mut Vec<Source>,
    stack: HashSet<PathBuf>,
    root: PathBuf,
    any_file: bool,
    seen: HashSet<PathBuf>,
    loaded: Vec<(PathBuf, usize, String)>,
    remaining: u64,
}

impl<'a> Imports<'a> {
    fn new(path: &Path, root: &Path, any_file: bool, trace: &'a Instructions, claude: bool, rows: &'a mut Vec<Source>) -> Self {
        let key = instruction_key(path);
        Self { trace, claude, rows, stack: HashSet::from([key.clone()]), root: instruction_key(root), any_file, seen: HashSet::from([key]), loaded: Vec::new(), remaining: 1024 * 1024 }
    }

    fn load(&mut self, parent: &Path, path: &Path, token: &str, depth: usize) -> Option<String> {
        let target = crate::process::canonicalize(path);
        let key = target.as_deref().unwrap_or(path).to_owned();
        let parent = instruction_key(parent);
        let row = self.rows.len();
        self.rows.push(Source { path: key.clone(), parent: Some(parent.clone()), depth, status: SourceStatus::Imported });
        let status = if depth > 5 {
            SourceStatus::DepthLimit
        } else if let Err(e) = target {
            if e.kind() == std::io::ErrorKind::NotFound { SourceStatus::Missing } else { SourceStatus::Unreadable }
        } else if self.trace.excluded(&key, &self.root, self.claude) || self.trace.excluded(path, &self.root, self.claude) {
            SourceStatus::Excluded
        } else if !self.any_file && !key.starts_with(&self.root) && !self.trace.approved.contains(&(parent, key.clone())) {
            SourceStatus::Pending
        } else if self.stack.contains(&key) {
            SourceStatus::Cycle
        } else if self.seen.contains(&key) {
            SourceStatus::Duplicate
        } else {
            match key.metadata() {
                Ok(meta) if meta.len() > self.remaining => SourceStatus::SizeLimit,
                Ok(meta) if meta.is_file() => {
                    if let Some(text) = read_text(&key) {
                        self.remaining -= meta.len();
                        self.seen.insert(key.clone());
                        self.stack.insert(key.clone());
                        self.loaded.push((key.clone(), depth, format!("@{token}")));
                        let result = self.expand(path, text, depth);
                        self.stack.remove(&key);
                        return Some(result);
                    }
                    SourceStatus::Unreadable
                }
                _ => SourceStatus::Unreadable,
            }
        };
        self.rows[row].status = status;
        (status != SourceStatus::Missing).then(String::new)
    }

    fn expand(&mut self, path: &Path, content: String, depth: usize) -> String {
        if !content.contains('@') {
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
                        let token = import_token(&content[start + 1..]);
                        if token.is_empty() || token.starts_with('\\') {
                            continue;
                        }
                        let dir = path.parent().expect("an instruction file has a directory");
                        let target = crate::tools::hashline::resolve(dir, &token.replace("\\ ", " "));
                        if names_another_host(&target, dir) {
                            continue;
                        }
                        let Some(replacement) = self.load(path, &target, token, depth + 1) else { continue };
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

/// Whether `target` is a Windows network path that `dir` is not on: looking it up contacts the host before the import is approved.
fn names_another_host(target: &Path, dir: &Path) -> bool {
    let prefix = target.components().next();
    let local = !matches!(prefix, Some(Component::Prefix(p)) if !matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)));
    !local && prefix != dir.components().next()
}

/// The path at the start of `text`, up to the first space that has no backslash before it, as in Claude Code.
fn import_token(text: &str) -> &str {
    let end = text.match_indices(char::is_whitespace).find(|(i, space)| *space != " " || !text[..*i].ends_with('\\')).map_or(text.len(), |(i, _)| i);
    text[..end].trim_end_matches(['.', ',', ':', ';', '!', '?'])
}

#[cfg(windows)]
#[test]
fn an_import_never_looks_up_another_host() {
    let dir = Path::new(r"C:\repo");
    for token in ["//host/share/x", r"/\host\share\x", "~///host/share/x", r"~/\\host\share\x"] {
        assert!(names_another_host(&crate::tools::hashline::resolve(dir, token), dir), "{token}");
    }
    assert!(!names_another_host(Path::new("D:/rules.md"), dir));
    assert!(!names_another_host(Path::new(r"\\host\share\repo\x"), Path::new(r"\\host\share\repo")));
}

#[test]
fn import_diagnostics_cover_cycles_limits_and_missing_files() {
    use std::fs;
    let root = std::env::temp_dir().join(format!("agent-import-diagnostics-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let path = root.join("CLAUDE.md");
    let text = "@cycle.md @cycle.md @oversize.md @missing.md @1.md";
    fs::write(&path, text).unwrap();
    fs::write(root.join("cycle.md"), "@CLAUDE.md").unwrap();
    fs::write(root.join("oversize.md"), vec![b'a'; 1024 * 1024 + 1]).unwrap();
    for i in 1..=5 {
        fs::write(root.join(format!("{i}.md")), format!("@{}.md", i + 1)).unwrap();
    }
    let mut rows = Vec::new();
    let result = expand(&path, text.into(), &root, false, &Instructions::default(), true, &mut rows);
    assert_eq!(result.trim(), "@missing.md");
    for status in [SourceStatus::Cycle, SourceStatus::Duplicate, SourceStatus::SizeLimit, SourceStatus::Missing, SourceStatus::DepthLimit] {
        assert!(rows.iter().any(|r| r.status == status), "{status:?}");
    }
    fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
#[test]
fn replacing_a_link_does_not_transfer_an_import_approval() {
    use std::fs;
    let home = std::env::temp_dir().join(format!("agent-import-link-{}", std::process::id()));
    let root = home.join("repo");
    fs::create_dir_all(&root).unwrap();
    let path = root.join("CLAUDE.md");
    fs::write(&path, "@rules").unwrap();
    let link = root.join("rules");
    let mut trace = Instructions::default();
    for name in ["first", "second"] {
        let target = home.join(name);
        fs::write(&target, name).unwrap();
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let mut rows = Vec::new();
        assert_eq!(expand(&path, "@rules".into(), &root, false, &trace, true, &mut rows), "");
        assert_eq!(rows[0].status, SourceStatus::Pending);
        trace.approved.insert((instruction_key(&path), instruction_key(&target)));
        assert_eq!(expand(&path, "@rules".into(), &root, false, &trace, true, &mut rows), name);
        fs::remove_file(&link).unwrap();
    }
    fs::remove_dir_all(home).unwrap();
}
