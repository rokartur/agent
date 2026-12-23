use super::{Instructions, Source, SourceStatus, instruction_key, read_text};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use std::collections::HashSet;
use std::ops::Range;
use std::path::{Component, Path, PathBuf, Prefix};

/// Claude Code follows an import of an import up to this depth.
const MAX_DEPTH: usize = 4;

/// `any_file` lets the imports leave `root` without an approval of each one. A file in `seen` is in the context already.
pub(super) fn expand(path: &Path, content: String, root: &Path, any_file: bool, trace: &Instructions, seen: &mut HashSet<PathBuf>, rows: &mut Vec<Source>) -> String {
    if !content.contains('@') {
        return content;
    }
    let mut imports = Imports::new(path, root, any_file, trace, seen, rows);
    imports.expand(path, content, 0)
}

/// The files `path` pulls in through `@path` imports, in load order, with their import depth from 1 and the `@token` as written.
pub fn imported(path: &Path, root: &Path, any_file: bool) -> Vec<(PathBuf, usize, String)> {
    let Some(content) = read_text(path).map(|text| clean(&text)) else { return Vec::new() };
    let (trace, mut seen, mut rows) = (Instructions::default(), HashSet::from([instruction_key(path)]), Vec::new());
    let mut imports = Imports::new(path, root, any_file, &trace, &mut seen, &mut rows);
    imports.expand(path, content, 0);
    imports.loaded
}

/// An instruction file as Claude Code sends it: without its frontmatter and its top-level HTML comments.
pub(crate) fn clean(text: &str) -> String {
    let text = super::without_frontmatter(text);
    if !text.contains("<!--") {
        return text.into();
    }
    let mut output = String::new();
    let mut cursor = 0;
    let mut depth = 0;
    for (event, range) in Parser::new(text).into_offset_iter() {
        match event {
            Event::Start(tag) => {
                if depth == 0 && tag == Tag::HtmlBlock && text[range.clone()].trim_start().starts_with("<!--") {
                    output.push_str(&text[cursor..range.start]);
                    let rest = without_comments(&text[range.clone()]);
                    let after = &text[range.end..];
                    cursor = range.end;
                    if rest.trim().is_empty() {
                        cursor += after.len() - after.trim_start_matches(['\r', '\n']).len();
                    } else {
                        output.push_str(&rest);
                    }
                }
                depth += 1;
            }
            Event::End(_) => depth -= 1,
            _ => {}
        }
    }
    output.push_str(&text[cursor..]);
    output.trim_end().into()
}

fn without_comments(html: &str) -> String {
    let mut output = String::new();
    let mut rest = html;
    while let Some((before, comment)) = rest.split_once("<!--")
        && let Some((_, after)) = comment.split_once("-->")
    {
        output.push_str(before);
        rest = after;
    }
    output + rest
}

struct Imports<'a> {
    trace: &'a Instructions,
    claude: bool,
    seen: &'a mut HashSet<PathBuf>,
    rows: &'a mut Vec<Source>,
    stack: HashSet<PathBuf>,
    root: PathBuf,
    any_file: bool,
    loaded: Vec<(PathBuf, usize, String)>,
    remaining: u64,
}

impl<'a> Imports<'a> {
    fn new(path: &Path, root: &Path, any_file: bool, trace: &'a Instructions, seen: &'a mut HashSet<PathBuf>, rows: &'a mut Vec<Source>) -> Self {
        Self {
            trace,
            claude: super::is_claude_file(path),
            seen,
            rows,
            stack: HashSet::from([instruction_key(path)]),
            root: instruction_key(root),
            any_file,
            loaded: Vec::new(),
            remaining: 1024 * 1024,
        }
    }

    fn load(&mut self, parent: &Path, path: &Path, token: &str, depth: usize) -> Option<String> {
        let target = crate::process::canonicalize(path);
        let key = target.as_deref().unwrap_or(path).to_owned();
        let parent = instruction_key(parent);
        let row = self.rows.len();
        self.rows.push(Source { path: key.clone(), parent: Some(parent.clone()), depth, status: SourceStatus::Imported });
        let status = if depth > MAX_DEPTH {
            SourceStatus::DepthLimit
        } else if let Err(e) = target {
            if e.kind() == std::io::ErrorKind::NotFound { SourceStatus::Missing } else { SourceStatus::Unreadable }
        } else if self.trace.excluded(&key, &self.root, self.claude) || self.trace.excluded(path, &self.root, self.claude) {
            SourceStatus::Excluded
        } else if !self.any_file && !key.starts_with(&self.root) && !self.trace.approved.contains(&(parent, key.clone())) {
            SourceStatus::Pending
        } else if self.stack.contains(&key) {
            SourceStatus::Cycle
        } else if self.seen.contains(&key) || self.trace.launched.contains(&key) {
            SourceStatus::Duplicate
        } else {
            match key.metadata() {
                Ok(meta) if meta.len() > self.remaining => SourceStatus::SizeLimit,
                Ok(meta) if meta.is_file() => {
                    if let Some(text) = read_text(&key).map(|text| clean(&text)) {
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
        // A duplicate keeps its `@path`, which names the copy already in the context.
        (!matches!(status, SourceStatus::Missing | SourceStatus::Duplicate)).then(String::new)
    }

    fn expand(&mut self, path: &Path, content: String, depth: usize) -> String {
        if !content.contains('@') {
            return content;
        }
        let mut output = String::new();
        let mut cursor = 0;
        let mut code = false;
        let events: Vec<_> = Parser::new_ext(&content, Options::ENABLE_TABLES).into_offset_iter().collect();
        for (index, (event, range)) in events.iter().enumerate() {
            match event {
                Event::Start(Tag::CodeBlock(_)) => code = true,
                Event::End(TagEnd::CodeBlock) => code = false,
                Event::Text(_) if !code => {
                    // Markdown can split a path across text events. Read the token from the source.
                    for (offset, _) in content[range.clone()].match_indices('@') {
                        let start = range.start + offset;
                        // `**@a.md**` and `[@a.md](url)` start a text; `user@host` and `\@a.md` do not.
                        let starts_text = offset == 0 && index > 0 && !matches!(events[index - 1].0, Event::Text(_)) && !content[..start].ends_with('\\');
                        if start < cursor || !(starts_text || content[..start].chars().next_back().is_none_or(char::is_whitespace)) {
                            continue;
                        }
                        let token = import_token(&content[start + 1..text_end(&events[index..])]);
                        // `@a.md#part` imports the whole file.
                        let file = token.split('#').next().unwrap_or_default();
                        if file.is_empty() || file.starts_with('\\') {
                            continue;
                        }
                        let dir = path.parent().expect("an instruction file has a directory");
                        let target = crate::tools::hashline::resolve(dir, &file.replace("\\ ", " "));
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

/// Where the text that `events` starts in ends, before the closing `**`, `](url)` or `|`.
fn text_end(events: &[(Event, Range<usize>)]) -> usize {
    let (mut depth, mut end) = (0, 0);
    for (event, range) in events {
        match event {
            Event::Start(_) => depth += 1,
            Event::End(_) if depth == 0 => break,
            Event::End(_) => depth -= 1,
            _ => {}
        }
        end = range.end.max(end);
    }
    end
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

#[test]
fn imports_are_found_where_claude_code_2_1_357_finds_them() {
    use std::fs;
    let root = std::env::temp_dir().join(format!("agent-import-tokens-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("a.md"), "---\ntitle: x\n---\nA\n").unwrap();
    fs::write(root.join("x_y_.md"), "A").unwrap();
    let path = root.join("CLAUDE.md");
    let expand = |text: &str| expand(&path, clean(text), &root, false, &Instructions::default(), &mut HashSet::new(), &mut Vec::new());
    let cases = [
        ("**@a.md** _@a.md_", "**A** _@a.md_"),
        ("[see @a.md](u)", "[see A](u)"),
        ("[@a.md](u)", "[A](u)"),
        ("# head @a.md", "# head A"),
        (">@a.md", ">A"),
        ("|a|b|\n|-|-|\n|@a.md|x|", "|a|b|\n|-|-|\n|A|x|"),
        ("@a.md#part: rest", "A: rest"),
        ("@x_y_.md?", "A?"),
        ("(@a.md) \"@a.md\" me@a.md x**@a.md** \\@a.md `@a.md` @#a", "(@a.md) \"@a.md\" me@a.md x**@a.md** \\@a.md `@a.md` @#a"),
        ("x <!-- @a.md --> y\n\n<div>@a.md</div>\n\n    @a.md", "x <!-- @a.md --> y\n\n<div>@a.md</div>\n\n    @a.md"),
        ("---\nt: 1\n---\none\n\n<!-- gone @a.md -->\n\ntwo\n<!-- a\nb --> tail @a.md", "one\n\ntwo\n tail A"),
        ("```\n<!-- kept -->\n```\n- <!-- kept -->", "```\n<!-- kept -->\n```\n- <!-- kept -->"),
    ];
    for (text, expected) in cases {
        assert_eq!(expand(text), expected, "{text}");
    }
    fs::remove_dir_all(&root).unwrap();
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
    let result = expand(&path, text.into(), &root, false, &Instructions::default(), &mut HashSet::from([instruction_key(&path)]), &mut rows);
    assert_eq!(result.split_whitespace().collect::<Vec<_>>(), ["@cycle.md", "@missing.md"]);
    for status in [SourceStatus::Cycle, SourceStatus::Duplicate, SourceStatus::SizeLimit, SourceStatus::Missing, SourceStatus::DepthLimit] {
        assert!(rows.iter().any(|r| r.status == status), "{status:?}");
    }
    assert!(rows.iter().all(|r| (r.status == SourceStatus::DepthLimit) == (r.depth == 5)));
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
        assert_eq!(expand(&path, "@rules".into(), &root, false, &trace, &mut HashSet::new(), &mut rows), "");
        assert_eq!(rows[0].status, SourceStatus::Pending);
        trace.approved.insert((instruction_key(&path), instruction_key(&target)));
        assert_eq!(expand(&path, "@rules".into(), &root, false, &trace, &mut HashSet::new(), &mut rows), name);
        fs::remove_file(&link).unwrap();
    }
    fs::remove_dir_all(home).unwrap();
}
