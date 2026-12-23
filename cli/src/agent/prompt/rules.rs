//! `.claude/rules/**/*.md`, matched the way Claude Code 2.1.357 does.
use super::{instruction_key, read_text};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

pub fn is_rule(path: &Path) -> bool {
    base(path).is_some()
}

/// Whether `path` is a rule linked in from outside the directory that holds its `.claude`.
pub fn linked_from_outside(path: &Path) -> bool {
    base(path).is_some_and(|base| !instruction_key(path).starts_with(instruction_key(base)))
}

/// The directory whose `.claude/rules` holds `path`.
fn base(path: &Path) -> Option<&Path> {
    path.ancestors().skip(1).find(|dir| dir.ends_with(".claude/rules"))?.ancestors().nth(2)
}

pub fn files(rules: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    collect(rules, &mut found, &mut HashSet::new());
    found.sort();
    found
}

fn collect(dir: &Path, found: &mut Vec<PathBuf>, visited: &mut HashSet<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    // A link can point back at a parent directory.
    if !visited.insert(instruction_key(dir)) {
        return;
    }
    for path in entries.filter_map(|entry| Some(entry.ok()?.path())) {
        if path.is_dir() {
            collect(&path, found, visited);
        } else if path.extension().is_some_and(|extension| extension == "md") {
            found.push(path);
        }
    }
}

/// The rules without `paths`, which load with the CLAUDE.md beside them.
pub fn unscoped(rules: &Path) -> Vec<PathBuf> {
    files(rules).into_iter().filter(|path| patterns(path).is_empty()).collect()
}

/// The rules whose `paths`, relative to `base`, cover `file`.
pub fn matching(rules: &Path, base: &Path, file: &Path) -> Vec<PathBuf> {
    let scoped: Vec<_> = files(rules).into_iter().map(|path| (patterns(&path), path)).filter(|(patterns, _)| !patterns.is_empty()).collect();
    if scoped.is_empty() {
        return Vec::new();
    }
    let Some(file) = crate::agent::permissions::real_path(file) else { return Vec::new() };
    let Ok(file) = file.strip_prefix(instruction_key(base)) else { return Vec::new() };
    scoped.into_iter().filter(|(patterns, _)| patterns.iter().any(|pattern| covers(pattern, file))).map(|(_, path)| path).collect()
}

/// A `.gitignore` line without its negation: a pattern with no inner slash matches at any depth, and a matched directory covers its files.
fn covers(pattern: &str, file: &Path) -> bool {
    let pattern = pattern.trim_end_matches('/').to_lowercase();
    let pattern = match pattern.strip_prefix('/') {
        Some(anchored) => anchored.to_string(),
        None if pattern.contains('/') => pattern,
        None => format!("**/{pattern}"),
    };
    file.ancestors().any(|path| crate::agent::edit_hooks::matches_with_classes(&pattern, &path.to_string_lossy().replace('\\', "/").to_lowercase()))
}

fn patterns(path: &Path) -> Vec<String> {
    read_text(path).map(|text| parse_paths(&text)).unwrap_or_default()
}

/// `paths:` as a block list, `[a, b]` or `a, b`. Empty when the rule applies everywhere.
fn parse_paths(text: &str) -> Vec<String> {
    let mut lines = text.lines();
    if lines.next().is_none_or(|line| line.trim_end() != "---") {
        return Vec::new();
    }
    let mut lines = lines.take_while(|line| line.trim_end() != "---").skip_while(|line| !line.starts_with("paths:"));
    let Some(first) = lines.next() else { return Vec::new() };
    let first = without_note(&first["paths:".len()..]);
    let mut found = split_commas(first.strip_prefix('[').and_then(|list| list.strip_suffix(']')).unwrap_or(first));
    for line in lines.take_while(|line| line.is_empty() || line.starts_with([' ', '\t', '-', '#'])) {
        if let Some(item) = line.trim_start().strip_prefix('-') {
            found.push(without_note(item).to_string());
        }
    }
    let found: Vec<String> = found.iter().map(|pattern| unquoted(pattern)).map(|pattern| pattern.strip_suffix("/**").unwrap_or(pattern).to_string()).filter(|pattern| !pattern.is_empty()).collect();
    if found.iter().all(|pattern| pattern == "**") { Vec::new() } else { found }
}

/// The YAML value before a ` # note`.
fn without_note(value: &str) -> &str {
    let value = value.trim();
    match value.chars().next() {
        Some('#') => "",
        Some(quote @ ('"' | '\''))
            if let Some(end) = value[1..].find(quote)
                && value[end + 2..].trim_start().starts_with('#') =>
        {
            &value[..end + 2]
        }
        Some('"' | '\'') => value,
        _ => value.split_once(" #").map_or(value, |(value, _)| value.trim_end()),
    }
}

fn unquoted(value: &str) -> &str {
    let value = value.trim();
    ['"', '\''].into_iter().find_map(|quote| value.strip_prefix(quote)?.strip_suffix(quote)).unwrap_or(value).trim()
}

/// Splits on the commas outside `{ts,tsx}`; quotes around the whole list go first.
fn split_commas(list: &str) -> Vec<String> {
    let inner = unquoted(list);
    let list = if inner.contains(['"', '\'']) { list } else { inner };
    let (mut parts, mut depth) = (vec![String::new()], 0);
    for c in list.chars() {
        match c {
            ',' if depth == 0 => {
                parts.push(String::new());
                continue;
            }
            '{' => depth += 1,
            '}' => depth -= 1,
            _ => {}
        }
        parts.last_mut().unwrap().push(c);
    }
    parts
}

#[test]
fn rule_paths_read_every_yaml_form() {
    let cases: [(&str, &[&str]); 14] = [
        ("  - \"src/**/*.ts\"\n  - lib/*.rs # note", &["src/**/*.ts", "lib/*.rs"]),
        ("\n- a.py\n- 'b c.py'\nother: x", &["a.py", "b c.py"]),
        (" [\"*.rs\", 'src/**']", &["*.rs", "src"]),
        (" a.py, sub/*.{ts,tsx}", &["a.py", "sub/*.{ts,tsx}"]),
        (" \"a.py, b.py\"", &["a.py", "b.py"]),
        (" \"src/*.py\" # note", &["src/*.py"]),
        (" \"a#b.py\"", &["a#b.py"]),
        (" sub/deep/", &["sub/deep/"]),
        (" \"**\"", &[]),
        (" /**", &[]),
        (" []", &[]),
        ("", &[]),
        (" # todo", &[]),
        (" [unclosed", &["[unclosed"]),
    ];
    for (value, expected) in cases {
        let value = if value.starts_with("  -") { format!("\n{value}") } else { value.to_string() };
        assert_eq!(parse_paths(&format!("---\ntitle: x\npaths:{value}\n---\nbody")), expected, "{value}");
    }
    assert!(parse_paths("paths: a.py").is_empty());
}

#[test]
fn rule_patterns_cover_what_claude_code_2_1_357_covers() {
    let file = Path::new("sub/deep/x.py");
    for pattern in ["deep", "sub", "deep/", "sub/deep/**/*", "**/deep/*", "sub/*", "*.{py,rs}", "x.p?", "sub/deep/[xy].py", "sub/deep/[!a-w].py", "SUB", "/sub", "**/*", "sub/deep/x.py"] {
        assert!(covers(pattern, file), "{pattern}");
    }
    for pattern in ["deep/*.py", "./sub", "!x.py", "deep/x.py", "/*.py", "src/*.{ts,tsx}", "[unclosed", "sub/deep/[!x].py"] {
        assert!(!covers(pattern, file), "{pattern}");
    }
    assert!(covers(r"photos \[2024/*", Path::new("photos [2024/a.png")));
}
