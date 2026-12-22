//! A clear creates a new journal. A small private receipt pins the old and
//! new journal prefixes without copying an old message into the new context.
//! Imports and clones have no such receipt, even when they reuse an old id.

use super::*;
use std::fs::File;
use std::io::{Read, Write};

const MAX_ROWS: usize = 250;
const MAX_CHARS: usize = 128 * 1024;
const STALE: &str = "The earlier conversation is unavailable or has changed. Open the saved session from /resume instead.";

impl App {
    pub(super) fn previous_history(&self, client: u64, control: &Value) -> Result<Action, String> {
        self.check_window_mode(client)?;
        if !self.stream.watcher(client).is_some_and(|watcher| watcher.previous_history) {
            return Err("Reconnect with previous_history to view the earlier conversation.".into());
        }
        if control.as_object().is_none_or(|object| object.keys().any(|key| !matches!(key.as_str(), "method" | "id"))) {
            return Err("Only the earlier conversation linked by /clear can be shown.".into());
        }
        let Some(path) = self.session_path.as_deref().map(PathBuf::from) else { return Ok(Reply(json!({"previous":null}))) };
        let home = self.home.clone();
        let settings = self.settings.clone();
        Ok(Action::Background(Box::new(move || read(&path, &home, &settings).map(|view| json!({"previous":view})))))
    }
}

fn open(path: &Path) -> Result<File, String> {
    if !path.symlink_metadata().is_ok_and(|info| info.is_file()) {
        return Err(STALE.into());
    }
    let mut options = File::options();
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(&mut options, libc::O_NOFOLLOW | libc::O_NONBLOCK);
    let file = options.read(true).open(path).map_err(|_| STALE)?;
    let meta = file.metadata().map_err(|_| STALE)?;
    if !meta.is_file() {
        return Err(STALE.into());
    }
    #[cfg(unix)]
    if std::os::unix::fs::MetadataExt::nlink(&meta) != 1 {
        return Err(STALE.into());
    }
    Ok(file)
}

fn prefix(path: &Path, boundary: Option<&Value>) -> Result<String, String> {
    let file = open(path)?;
    let len = file.metadata().map_err(|_| STALE)?.len();
    let limit = match boundary {
        Some(entry) => entry["bytes"].as_u64().filter(|n| *n > 0 && *n <= len).ok_or(STALE)?,
        None => len,
    };
    let mut text = String::new();
    file.take(limit).read_to_string(&mut text).map_err(|_| STALE)?;
    if text.len() as u64 != limit || !text.ends_with('\n') || boundary.is_some_and(|entry| entry["digest"] != crate::process::hash(&text)) {
        return Err(STALE.into());
    }
    Ok(text)
}

fn boundary(path: &Path) -> Result<Value, String> {
    let text = prefix(path, None)?;
    Ok(json!({"bytes":text.len(),"digest":crate::process::hash(&text)}))
}

pub(super) fn link(agent: &Agent, target: &Session) -> Result<Value, String> {
    let source = &agent.session;
    let old = source.path.as_deref().ok_or(STALE)?;
    let new = target.path.as_deref().ok_or(STALE)?;
    if old.parent() != new.parent() || crate::move_thread::constrained(old)? {
        return Err(STALE.into());
    }
    let previous = json!({"session":source.id,"cwd":agent.cwd});
    let archive = agent.snapshots.as_ref().and_then(|store| store.archive_name());
    let record = json!({"previous":previous,"from":boundary(old)?,"to":boundary(new)?,"archive":archive});
    let path = new.with_extension("previous");
    let mut file = crate::process::private_file().write(true).create_new(true).open(&path).map_err(|_| STALE)?;
    if writeln!(file, "{record}").and_then(|_| file.sync_all()).is_err() {
        drop(file);
        let _ = std::fs::remove_file(path);
        return Err(STALE.into());
    }
    Ok(previous)
}

fn read(path: &Path, home: &Path, settings: &Settings) -> Result<Value, String> {
    let receipt = path.with_extension("previous");
    if !receipt.try_exists().map_err(|_| STALE)? {
        return Ok(Value::Null);
    }
    let record: Value = serde_json::from_reader(open(&receipt)?.take(16 * 1024)).map_err(|_| STALE)?;
    let id = record["previous"]["session"].as_str().filter(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric())).ok_or(STALE)?;
    let cwd = record["previous"]["cwd"].as_str().filter(|p| Path::new(p).is_absolute()).ok_or(STALE)?;
    let old = path.with_file_name(format!("{id}.jsonl"));
    if old == path || crate::move_thread::constrained(&old)? || crate::move_thread::constrained(path)? {
        return Err(STALE.into());
    }
    prefix(path, Some(&record["to"]))?;
    let text = prefix(&old, Some(&record["from"]))?;
    let saved = Session::decode_history(&old, &text).map_err(|_| STALE)?;
    let (rows, truncated) = rows(&saved.history.display_messages());
    let mut previous = json!({"session":id,"cwd":cwd,"rows":rows,"truncated":truncated});
    if !saved.history.checkpoints.is_empty() || !saved.history.file_checkpoints.is_empty() {
        previous["changes"] = changes(home, Path::new(cwd), settings, record["archive"].as_str(), &saved.history);
    }
    Ok(previous)
}

/// Use immutable Git trees only. In contrast with /changes, never take a new
/// snapshot, follow a path supplied by the requester or touch the working tree.
fn changes(home: &Path, cwd: &Path, settings: &Settings, archive: Option<&str>, history: &agent::History) -> Value {
    const PARTIAL: &str = "Some earlier changes are unavailable, private or too large to display.";
    let unavailable = || json!({"text":PARTIAL,"truncated":true});
    let Some(name) = archive.filter(|name| !name.is_empty() && !name.starts_with('.') && !name.contains(['/', '\\', ':'])) else { return unavailable() };
    let dir = home.join(".agents/snapshots").join(name);
    if !dir.symlink_metadata().is_ok_and(|info| info.is_dir()) {
        return unavailable();
    }
    // Git names files from the top of the checkout, which the session may have started below.
    let real = crate::process::canonicalize(cwd).unwrap_or_else(|_| cwd.to_path_buf());
    let Some(root) = real.ancestors().find(|dir| agent::store_name(dir) == name) else { return unavailable() };
    let Ok(fresh) = settings::load_in(home, cwd, settings.trusts(cwd)) else {
        return unavailable();
    };
    let diff = |from: &str, to: &str, path: Option<&str>| -> Option<String> {
        if [from, to].iter().any(|id| !matches!(id.len(), 40 | 64) || !id.bytes().all(|b| b.is_ascii_hexdigit())) {
            return None;
        }
        let mut git = crate::move_thread::git_command(&dir);
        git.arg("--git-dir").arg(&dir).args(["--literal-pathspecs", "diff", "--no-color", "--no-renames", "--no-ext-diff", "--no-textconv"]);
        if let Some(path) = path {
            git.args([from, to, "--", path]);
        } else {
            git.args(["--name-only", "-z", from, to]);
        }
        let (bytes, cut) = files::scan(&mut git).ok()?;
        if cut {
            return None;
        }
        String::from_utf8(bytes).ok()
    };
    let mut changed = std::collections::BTreeMap::new();
    let mut truncated = !history.file_checkpoints.is_empty();
    let deadline = Instant::now() + Duration::from_secs(4);
    for checkpoint in &history.checkpoints {
        if Instant::now() > deadline {
            return unavailable();
        }
        let Some(paths) = diff(&checkpoint.before, &checkpoint.after, None) else {
            return unavailable();
        };
        for path in paths.split_terminator('\0') {
            let file = root.join(path);
            if !files::safe_name(path) || !file.to_str().is_some_and(|file| [settings, &fresh].iter().all(|rules| files::allowed(rules, cwd, file))) {
                truncated = true;
                continue;
            }
            let pair = changed.entry(path.to_owned()).or_insert((&checkpoint.before, &checkpoint.after));
            pair.1 = &checkpoint.after;
        }
    }
    let mut text = String::new();
    for (name, (before, after)) in changed {
        if Instant::now() > deadline {
            truncated = true;
            break;
        }
        let Some(patch) = diff(before, after, Some(&name)) else {
            truncated = true;
            continue;
        };
        if patch.is_empty() {
            continue;
        }
        let masked = privacy::masked(&patch);
        truncated |= masked != patch.trim_end_matches('\n');
        if text.len() + masked.len() + 2 + PARTIAL.len() > MAX_CHARS {
            truncated = true;
            break;
        }
        text.push_str(&masked);
        text.push_str("\n\n");
    }
    if truncated {
        text.push_str(PARTIAL);
    }
    if text.is_empty() {
        text.push_str("No files changed in the previous conversation.");
    }
    json!({"text":text,"truncated":truncated})
}

fn rows(messages: &[Value]) -> (Vec<Value>, bool) {
    let mut rows = Vec::new();
    let mut remaining = MAX_CHARS;
    let mut truncated = false;
    for message in messages.iter().rev() {
        let Some((role, text)) = privacy::conversation_text(message) else { continue };
        if text.is_empty() {
            continue;
        }
        if rows.len() == MAX_ROWS || remaining == 0 {
            truncated = true;
            break;
        }
        let text = privacy::masked(&text);
        let count = text.chars().count();
        let text = if count > remaining {
            truncated = true;
            text.chars().take(remaining).collect()
        } else {
            text
        };
        remaining = remaining.saturating_sub(count);
        rows.push(json!({"role":role,"text":text}));
    }
    rows.reverse();
    (rows, truncated)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_last_250_visible_rows_fit_within_the_character_budget() {
        let mut messages = (0..251).map(|n| json!({"role":"user","content":n.to_string()})).collect::<Vec<_>>();
        messages.push(json!({"role":"user","content":[{"type":"tool_result","content":"hidden"},{"type":"text","text":"internal"}]}));
        let (lines, truncated) = rows(&messages);
        assert!(truncated);
        assert_eq!(lines.len(), 250);
        assert_eq!(lines[0]["text"], "1");
        assert_eq!(lines.last().unwrap()["text"], "250");
        messages.last_mut().unwrap()["steered"] = json!(["visible steering"]);
        let (lines, _) = rows(&messages);
        assert_eq!(lines.last().unwrap()["text"], "visible steering");
        messages.push(json!({"role":"assistant","content":"ą".repeat(MAX_CHARS+3)}));
        let (lines, truncated) = rows(&messages);
        assert!(truncated);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0]["text"].as_str().unwrap().chars().count(), MAX_CHARS);
    }
}
