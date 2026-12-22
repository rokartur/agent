//! Saved workflow scripts: the Agent CLI's Workflow scripts (`export const meta = { ... }` and a body that runs
//! subagents), kept as files in `<app data>/automations/workflows/`. This module only lists, reads, writes and deletes
//! them and reads `meta` as text; a script runs in the session server's sandbox, never here. The folder is read on
//! every call, so an edit made with any editor shows at once.

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use super::crypto;
use super::model::{Definition, DefinitionText};

/// The largest script the editor saves.
pub const MAX_BYTES: usize = 512 * 1024;
const MISSING: &str = "The script must begin with `export const meta = { name, description }` as a literal.";

/// A file name: letters, digits, `-`, `_` and `.`, ending in `.js` or `.ts`, and no dot-file.
pub fn check_name(file: &str) -> Result<(), String> {
    let plain = !file.is_empty() && file.len() <= 96 && file.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'));
    if !plain || file.starts_with('.') || !(file.ends_with(".js") || file.ends_with(".ts")) {
        return Err(format!("\"{file}\" is not a workflow file name. Use letters, digits, \"-\", \"_\" and \".\", ending in .js or .ts, such as release.js."));
    }
    Ok(())
}

#[derive(Debug, Default, PartialEq)]
pub struct Meta {
    pub name: String,
    pub description: String,
    pub phases: Vec<String>,
}

/// Reads the `meta` literal's `name`, `description` and `phases` where they are plain string literals. The session
/// server evaluates the block when the script runs; this is only what the list shows.
pub fn parse_meta(script: &str) -> Result<Meta, String> {
    let rest = script.trim_start().strip_prefix("export const meta").ok_or(MISSING)?;
    let literal = rest.trim_start().strip_prefix('=').ok_or(MISSING)?.trim_start();
    let mut reader = Reader { text: literal, at: 0 };
    let mut meta = Meta::default();
    reader.expect(b'{').ok_or(MISSING)?;
    loop {
        reader.skip();
        if reader.take(b'}') {
            break;
        }
        let key = reader.key().ok_or("Bad `meta` block: a field name was expected.")?;
        reader.skip();
        reader.expect(b':').ok_or("Bad `meta` block: a \":\" was expected.")?;
        reader.skip();
        match key.as_str() {
            "name" => meta.name = reader.string().ok_or("`meta.name` must be a plain string.")?.trim().to_string(),
            "description" => meta.description = reader.string().ok_or("`meta.description` must be a plain string.")?.trim().to_string(),
            "phases" => meta.phases = reader.phases().ok_or("`meta.phases` must be a list of strings or of { title }.")?,
            _ => reader.value().ok_or("Bad `meta` block: a field's value does not end.")?,
        }
        reader.skip();
        if !reader.take(b',') {
            reader.skip();
            reader.expect(b'}').ok_or("Bad `meta` block: a \",\" or \"}\" was expected.")?;
            break;
        }
    }
    if meta.name.is_empty() {
        return Err("`meta` needs a `name`.".into());
    }
    if meta.description.is_empty() {
        return Err("`meta` needs a `description`.".into());
    }
    Ok(meta)
}

struct Reader<'a> {
    text: &'a str,
    at: usize,
}

impl Reader<'_> {
    fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.at).copied()
    }

    /// Past white space and comments.
    fn skip(&mut self) {
        loop {
            let rest = &self.text[self.at..];
            let trimmed = rest.trim_start();
            self.at += rest.len() - trimmed.len();
            if trimmed.starts_with("//") {
                self.at += trimmed.find('\n').unwrap_or(trimmed.len());
            } else if trimmed.starts_with("/*") {
                self.at += trimmed.find("*/").map_or(trimmed.len(), |end| end + 2);
            } else {
                return;
            }
        }
    }

    fn take(&mut self, byte: u8) -> bool {
        let found = self.peek() == Some(byte);
        if found {
            self.at += 1;
        }
        found
    }

    fn expect(&mut self, byte: u8) -> Option<()> {
        self.take(byte).then_some(())
    }

    fn key(&mut self) -> Option<String> {
        if matches!(self.peek(), Some(b'"' | b'\'')) {
            return self.string();
        }
        let rest = &self.text[self.at..];
        let end = rest.find(|ch: char| !(ch.is_alphanumeric() || ch == '_' || ch == '$')).unwrap_or(rest.len());
        self.at += end;
        (end > 0).then(|| rest[..end].to_string())
    }

    /// A quoted string; a template string only when it has no `${`.
    fn string(&mut self) -> Option<String> {
        let quote = self.peek().filter(|byte| matches!(byte, b'"' | b'\'' | b'`'))?;
        let mut out = String::new();
        let mut chars = self.text[self.at + 1..].char_indices();
        while let Some((index, ch)) = chars.next() {
            match ch {
                _ if ch as u32 == u32::from(quote) => {
                    self.at += 1 + index + 1;
                    return Some(out);
                }
                '\\' => match chars.next()?.1 {
                    'n' => out.push('\n'),
                    't' => out.push('\t'),
                    '\n' => {}
                    other => out.push(other),
                },
                '$' if quote == b'`' && self.text[self.at + 1 + index..].starts_with("${") => return None,
                '\n' if quote != b'`' => return None,
                _ => out.push(ch),
            }
        }
        None
    }

    fn phases(&mut self) -> Option<Vec<String>> {
        self.expect(b'[')?;
        let mut phases = Vec::new();
        loop {
            self.skip();
            if self.take(b']') {
                return Some(phases);
            }
            if self.peek() == Some(b'{') {
                let start = self.at;
                self.value()?;
                // `{ title: '...' }`: read the one field the list shows.
                let mut inner = Reader { text: &self.text[start..self.at], at: 1 };
                loop {
                    inner.skip();
                    let Some(key) = inner.key() else { break };
                    inner.skip();
                    inner.expect(b':')?;
                    inner.skip();
                    if key == "title" {
                        phases.push(inner.string()?);
                        break;
                    }
                    inner.value()?;
                    inner.skip();
                    if !inner.take(b',') {
                        break;
                    }
                }
            } else {
                phases.push(self.string()?);
            }
            self.skip();
            if !self.take(b',') {
                self.skip();
                self.expect(b']')?;
                return Some(phases);
            }
        }
    }

    /// Past one value of any kind: to the next `,` or closing bracket at this depth.
    fn value(&mut self) -> Option<()> {
        let mut depth = 0usize;
        while let Some(byte) = self.peek() {
            match byte {
                b'"' | b'\'' | b'`' => {
                    let quote = byte;
                    self.at += 1;
                    while self.peek()? != quote {
                        self.at += if self.peek() == Some(b'\\') { 2 } else { 1 };
                    }
                }
                b'{' | b'[' | b'(' => depth += 1,
                b'}' | b']' | b')' if depth == 0 => return Some(()),
                b'}' | b']' | b')' => depth -= 1,
                b',' if depth == 0 => return Some(()),
                _ => {}
            }
            self.at += 1;
        }
        None
    }
}

fn definition(file: &str, text: &str, modified: u64) -> Definition {
    let (meta, problem) = if let Some(name) = file.strip_suffix(".ts") {
        (Meta { name: name.into(), description: "TypeScript workflow".into(), phases: vec![] }, None)
    } else {
        match parse_meta(text) {
            Ok(meta) => (meta, None),
            Err(problem) => (Meta::default(), Some(problem)),
        }
    };
    Definition { file: file.to_string(), name: meta.name, description: meta.description, phases: meta.phases, problem, hash: crypto::hex(&crypto::sha256(text.as_bytes())), modified }
}

fn modified(path: &Path) -> u64 {
    std::fs::metadata(path).and_then(|meta| meta.modified()).ok().and_then(|time| time.duration_since(UNIX_EPOCH).ok()).map_or(0, |since| since.as_millis() as u64)
}

/// The path of `file` in `dir`, when its name is one a workflow may have.
pub fn path(dir: &Path, file: &str) -> Result<PathBuf, String> {
    check_name(file)?;
    Ok(dir.join(file))
}

/// The scripts in `dir`, by file name. Dot-files, subfolders, links and other extensions are not workflows.
pub fn list(dir: &Path) -> Result<Vec<Definition>, String> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("Cannot read {}: {error}", dir.display())),
    };
    let mut found = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if check_name(&name).is_err() || !entry.file_type().is_ok_and(|kind| kind.is_file()) {
            continue;
        }
        match read(dir, &name) {
            Ok(script) => found.push(script.definition),
            Err(error) => found.push(Definition {
                file: name,
                name: String::new(),
                description: String::new(),
                phases: Vec::new(),
                problem: Some(format!("Cannot read the file: {error}")),
                hash: String::new(),
                modified: 0,
            }),
        }
    }
    found.sort_by(|a, b| a.file.cmp(&b.file));
    Ok(found)
}

pub(super) fn t3_directory(home: &Path) -> Result<PathBuf, String> {
    let mut path = home.to_owned();
    for component in [".t3", "workflows"] {
        path.push(component);
        match std::fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_dir() => {}
            Ok(_) => return Err("The T3 Code workflow folder must be a regular directory.".into()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok(path)
}

pub(super) fn t3_names(dir: &Path) -> Result<Vec<String>, String> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(e.to_string()),
    };
    let mut names = vec![];
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.ends_with(".ts") && check_name(&name).is_ok() && entry.file_type().is_ok_and(|t| t.is_file()) {
            names.push(name);
        }
    }
    names.sort();
    Ok(names)
}

pub fn read(dir: &Path, file: &str) -> Result<DefinitionText, String> {
    let path = path(dir, file)?;
    let meta = std::fs::symlink_metadata(&path).map_err(|error| format!("Cannot read {file}: {error}"))?;
    if !meta.is_file() || meta.len() > MAX_BYTES as u64 {
        return Err(format!("Choose a regular script of at most {} KiB.", MAX_BYTES / 1024));
    }
    use std::io::Read as _;
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let input = options.open(&path).map_err(|error| format!("Cannot read {file}: {error}"))?;
    if !input.metadata().is_ok_and(|m| m.is_file()) {
        return Err("Choose a regular script file.".into());
    }
    let mut text = String::new();
    input.take(MAX_BYTES as u64 + 1).read_to_string(&mut text).map_err(|error| format!("Cannot read {file}: {error}"))?;
    if text.len() > MAX_BYTES {
        return Err("The workflow exceeds 512 KiB.".into());
    }
    Ok(DefinitionText { definition: definition(file, &text, modified(&path)), text })
}

/// An external editor may have replaced a definition since the task was scheduled.
pub fn runnable(dir: &Path, file: &str) -> Result<(), String> {
    let source = read(dir, file)?;
    if let Some(problem) = source.definition.problem {
        return Err(format!("{file}: {problem}"));
    }
    Ok(())
}

/// Writes `text` as `file`. `expected` is the hash the editor read, or None for a new file: a file that changed or
/// appeared since is not written over, and the text in the editor stays.
#[cfg(test)]
pub fn save(dir: &Path, file: &str, text: &str, expected: Option<&str>) -> Result<Definition, String> {
    save_checked(dir, file, text, expected, false).map(|pair| pair.0)
}

pub fn save_checked(dir: &Path, file: &str, text: &str, expected: Option<&str>, enable: bool) -> Result<(Definition, Vec<(String, super::model::Trigger)>), String> {
    let path = path(dir, file)?;
    if text.len() > MAX_BYTES {
        return Err(format!("The script is larger than {} KiB. Nothing was saved.", MAX_BYTES / 1024));
    }
    let triggers = if file.ends_with(".ts") {
        super::durable::inspect(text)?
    } else {
        parse_meta(text).map_err(|problem| format!("{problem} Nothing was saved."))?;
        vec![]
    };
    if enable && triggers.is_empty() {
        return Err("The definition has no triggers. Choose Save workflow.".into());
    }
    let current = match std::fs::symlink_metadata(&path) {
        Ok(meta) if !meta.is_file() => return Err(format!("{file} is not a regular file. Nothing was saved.")),
        Ok(_) => Some(crypto::hex(&crypto::sha256(&std::fs::read(&path).map_err(|error| format!("Cannot read {file}: {error}"))?))),
        Err(_) => None,
    };
    match (current.as_deref(), expected) {
        (None, None) => {}
        (Some(current), Some(expected)) if current == expected => {}
        (Some(_), None) => return Err(format!("{file} already exists. Open it to edit it, or pick another name. Nothing was saved.")),
        (None, Some(_)) => return Err(format!("{file} was deleted outside this window. Save it under a name again to keep your text.")),
        (Some(_), Some(_)) => return Err(format!("{file} changed outside this window. Your text is kept here; reload to see the other version before saving.")),
    }
    std::fs::create_dir_all(dir).map_err(|error| format!("Cannot create {}: {error}", dir.display()))?;
    super::store::write_text(&path, text, expected.is_some())?;
    Ok((definition(file, text, modified(&path)), if enable { triggers } else { vec![] }))
}

pub fn delete(dir: &Path, file: &str) -> Result<(), String> {
    let path = path(dir, file)?;
    match std::fs::symlink_metadata(&path) {
        Ok(meta) if meta.is_file() => std::fs::remove_file(&path).map_err(|error| format!("Cannot delete {file}: {error}")),
        Ok(_) => Err(format!("{file} is not a regular file. Nothing was deleted.")),
        Err(_) => Ok(()),
    }
}

/// What a session is told to start the workflow: the Agent CLI's own wording for a saved workflow, with the script's
/// path, since the script is saved in the app's folder and not among the CLI's `/` commands.
pub fn start_prompt(path: &Path, input: &str) -> String {
    let call = format!("Run the saved workflow at `{0}` now: call the Workflow tool with scriptPath \"{0}\".", path.display());
    if input.trim().is_empty() {
        return call;
    }
    format!("{call} Pass this input as `args`, as structured data where it is a list or has fields:\n\n{}", input.trim())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::automations::store::scratch;

    const SCRIPT: &str = "export const meta = {\n  // what it is\n  name: 'release-notes',\n  description: \"Draft the notes, then check them\",\n  phases: ['Draft', { title: `Check`, detail: 'x' }],\n  extra: { nested: [1, 2, '}'] },\n};\nconst notes = await agent('Draft');\nreturn notes;\n";

    #[test]
    fn meta_is_read_as_text() {
        assert_eq!(parse_meta(SCRIPT), Ok(Meta { name: "release-notes".into(), description: "Draft the notes, then check them".into(), phases: vec!["Draft".into(), "Check".into()] }));
        assert_eq!(parse_meta("export const meta = {name:'a',description:'b'}").unwrap().phases, Vec::<String>::new());
        assert_eq!(parse_meta("const x = 1;").unwrap_err(), MISSING);
        assert_eq!(parse_meta("export const meta = { description: 'only' }").unwrap_err(), "`meta` needs a `name`.");
        assert_eq!(parse_meta("export const meta = { name: 'a' }").unwrap_err(), "`meta` needs a `description`.");
        assert!(parse_meta("export const meta = { name: `a${b}`, description: 'd' }").unwrap_err().contains("plain string"));
        assert!(parse_meta("export const meta = { name: 'a', description: 'd'").is_err(), "a block that never closes");
    }

    #[test]
    fn a_file_name_cannot_leave_the_folder_or_hide() {
        for good in ["release.js", "nightly-triage_2.js", "a.b.js", "notes.ts"] {
            assert!(check_name(good).is_ok(), "{good}");
        }
        for bad in ["", ".js", ".hidden.js", "../escape.js", "a/b.js", "a\\b.js", ".ts", "spaces in.js", "żółć.js", "a.js\0"] {
            assert!(check_name(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn the_folder_lists_only_scripts_and_reports_a_bad_meta() {
        let dir = scratch("defs");
        std::fs::write(dir.join("b.js"), "not a workflow").unwrap();
        std::fs::write(dir.join("a.js"), SCRIPT).unwrap();
        std::fs::write(dir.join(".secret.js"), SCRIPT).unwrap();
        std::fs::write(dir.join("notes.md"), "x").unwrap();
        std::fs::create_dir(dir.join("helpers.js")).unwrap();
        let found = list(&dir).unwrap();
        assert_eq!(found.iter().map(|definition| definition.file.as_str()).collect::<Vec<_>>(), ["a.js", "b.js"]);
        assert_eq!((found[0].name.as_str(), found[0].phases.len(), found[0].problem.as_deref()), ("release-notes", 2, None));
        assert_eq!(found[1].problem.as_deref(), Some(MISSING));
        assert!(list(&dir.join("missing")).unwrap().is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_save_never_writes_over_what_it_did_not_read() {
        let dir = scratch("save");
        let made = save(&dir, "release.js", SCRIPT, None).unwrap();
        assert_eq!(read(&dir, "release.js").unwrap().text, SCRIPT);
        assert!(save(&dir, "release.js", SCRIPT, None).unwrap_err().contains("already exists"));
        let edited = SCRIPT.replace("Draft the notes", "Write the notes");
        let saved = save(&dir, "release.js", &edited, Some(&made.hash)).unwrap();
        assert_ne!(saved.hash, made.hash);
        let error = save(&dir, "release.js", SCRIPT, Some(&made.hash)).unwrap_err();
        assert!(error.contains("changed outside this window"), "{error}");
        assert_eq!(read(&dir, "release.js").unwrap().text, edited, "the file on disk is untouched");
        assert!(save(&dir, "release.js", "return 1", Some(&saved.hash)).unwrap_err().ends_with("Nothing was saved."));
        assert!(save(&dir, "../release.js", SCRIPT, None).is_err());
        delete(&dir, "release.js").unwrap();
        assert!(save(&dir, "release.js", SCRIPT, Some(&saved.hash)).unwrap_err().contains("was deleted outside"));
        delete(&dir, "release.js").unwrap();
        assert!(delete(&dir, "../../etc/passwd").is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_neither_listed_written_through_nor_deleted() {
        let dir = scratch("links");
        let outside = scratch("links-outside").join("target.js");
        std::fs::write(&outside, SCRIPT).unwrap();
        std::os::unix::fs::symlink(&outside, dir.join("link.js")).unwrap();
        assert!(list(&dir).unwrap().is_empty());
        assert!(save(&dir, "link.js", SCRIPT, None).unwrap_err().contains("not a regular file"));
        assert!(delete(&dir, "link.js").unwrap_err().contains("not a regular file"));
        assert_eq!(std::fs::read_to_string(&outside).unwrap(), SCRIPT);
        std::fs::remove_dir_all(dir).unwrap();
        std::fs::remove_dir_all(outside.parent().unwrap()).unwrap();
    }

    #[test]
    fn the_start_prompt_names_the_script_and_carries_the_input() {
        let path = Path::new("/data/automations/workflows/release.js");
        assert_eq!(
            start_prompt(path, " "),
            "Run the saved workflow at `/data/automations/workflows/release.js` now: call the Workflow tool with scriptPath \"/data/automations/workflows/release.js\"."
        );
        assert!(start_prompt(path, "{\"name\":\"1.2\"}").ends_with("has fields:\n\n{\"name\":\"1.2\"}"));
    }
}
