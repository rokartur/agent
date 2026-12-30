//! keybindings.json itself, apart from the app: read, compare and replace, and watch.

use std::fs;
use std::io::{self, Read};
use std::path::Path;
use std::time::{Duration, SystemTime};

use serde::Serialize;
use serde_json::Value;

/// Past this the file is no keybindings file: the window keeps its defaults rather than read it.
const MAX_BYTES: u64 = 1 << 20;

/// How often the watch looks at the file.
pub const POLL: Duration = Duration::from_millis(400);

/// Every this many looks the watch compares the text even when the size and time say nothing changed, for a file
/// system whose times are coarse.
const FULL_EVERY: u32 = 10;

/// The start of the error when the file changed since the editor read it; the window then reads it again.
pub const CHANGED_ON_DISK: &str = "keybindings.json changed on disk";

/// keybindings.json as the window reads it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct KeyFile {
    pub path: String,
    /// The text, or none when there is no file.
    pub text: Option<String>,
    /// Why the file cannot be read: the window keeps its default keys meanwhile, and writes nothing over it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// The text now, without a byte order mark; none for no file.
fn text(path: &Path) -> Result<Option<String>, String> {
    let file = match fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("Cannot read {}: {error}", path.display())),
    };
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes).map_err(|error| format!("Cannot read {}: {error}", path.display()))?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(format!("{} is larger than 1 MiB, so it is not read.", path.display()));
    }
    let text = String::from_utf8(bytes).map_err(|_| format!("{} is not UTF-8 text.", path.display()))?;
    Ok(Some(text.strip_prefix('\u{feff}').map(str::to_owned).unwrap_or(text)))
}

/// The file now, or why it cannot be read.
pub fn read(path: &Path) -> KeyFile {
    let (text, error) = match text(path) {
        Ok(text) => (text, None),
        Err(error) => (None, Some(error)),
    };
    KeyFile { path: path.display().to_string(), text, error }
}

/// The document `text` holds, when it is one the window or Agent 0.1.138 keeps there: an object of command ids without
/// a version, or T3 Code's array of rules.
fn document(text: &str) -> Result<Value, String> {
    if text.len() as u64 > MAX_BYTES {
        return Err("Not saved: the new keybindings.json would be larger than 1 MiB.".into());
    }
    let value: Value = serde_json::from_str(text).map_err(|error| format!("Not saved: the new keybindings.json is not valid JSON: {error}"))?;
    match &value {
        Value::Array(_) => Ok(value),
        Value::Object(map) if !map.contains_key("version") && !map.contains_key("schema_version") => Ok(value),
        _ => Err("Not saved: keybindings.json holds an object of command ids or an array of rules.".into()),
    }
}

/// Replaces the file with `text` while it still holds `expected` (none: there was no file), under the lock the older
/// `set_keybinding` takes too, through a temporary file and a rename; never over a link. Answers the file as written.
pub fn write(path: &Path, expected: Option<&str>, text: &str) -> Result<KeyFile, String> {
    let value = document(text)?;
    let _guard = ade_core::store::edit_guard(path)?;
    if self::text(path)?.as_deref() != expected {
        return Err(format!("{CHANGED_ON_DISK} since it was read, so this change is not saved. Try it again on the file as it is now."));
    }
    ade_core::store::write_json(path, &value)?;
    Ok(read(path))
}

/// Writes an empty object where there is no file, for an editor to open; leaves anything already there, a link included.
pub fn create_if_missing(path: &Path) -> Result<(), String> {
    if let Some(parent) = path.parent().filter(|parent| !parent.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(|error| format!("Cannot create {}: {error}", parent.display()))?;
    }
    let _guard = ade_core::store::edit_guard(path)?;
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => ade_core::store::write_json(path, &Value::Object(serde_json::Map::new())),
        Err(error) => Err(format!("Cannot read {}: {error}", path.display())),
    }
}

/// What tells a change cheaply: the file the path leads to, its size and its time.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Stamp {
    len: u64,
    modified: Option<SystemTime>,
    node: u64,
}

fn stamp(path: &Path) -> Option<Stamp> {
    // Through a link, as reading goes.
    let metadata = fs::metadata(path).ok()?;
    #[cfg(unix)]
    let node = std::os::unix::fs::MetadataExt::ino(&metadata);
    #[cfg(not(unix))]
    let node = 0;
    Some(Stamp { len: metadata.len(), modified: metadata.modified().ok(), node })
}

/// The file as the windows last saw it, to tell when it changes: an editor saving it, a checkout, a link moved.
pub struct Watch {
    stamp: Option<Stamp>,
    seen: KeyFile,
    looks: u32,
}

impl Watch {
    pub fn new(path: &Path) -> Self {
        Self { stamp: stamp(path), seen: read(path), looks: 0 }
    }

    /// Whether the file reads otherwise than at the last look.
    pub fn changed(&mut self, path: &Path) -> bool {
        self.looks = self.looks.wrapping_add(1);
        let stamp = stamp(path);
        if stamp == self.stamp && !self.looks.is_multiple_of(FULL_EVERY) {
            return false;
        }
        self.stamp = stamp;
        let now = read(path);
        if now == self.seen {
            return false;
        }
        self.seen = now;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file() -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("keybindings.json");
        (dir, path)
    }

    #[test]
    fn a_write_replaces_only_the_text_the_editor_read() {
        let (_dir, path) = file();
        let first = write(&path, None, "{\"ade::ToggleSidebar\": \"cmd-shift-u\"}\n").unwrap();
        let written: Value = serde_json::from_str(first.text.as_deref().unwrap()).unwrap();
        assert_eq!(written, serde_json::json!({"ade::ToggleSidebar": "cmd-shift-u"}));
        // An edit by hand meanwhile: the stale write is refused and the hand edit stays.
        fs::write(&path, "[{\"key\":\"mod+k\",\"command\":\"commandPalette.toggle\"}]").unwrap();
        let stale = write(&path, first.text.as_deref(), "{}").unwrap_err();
        assert!(stale.starts_with(CHANGED_ON_DISK), "{stale}");
        assert_eq!(fs::read_to_string(&path).unwrap(), "[{\"key\":\"mod+k\",\"command\":\"commandPalette.toggle\"}]");
        // None expects no file.
        assert!(write(&path, None, "{}").unwrap_err().starts_with(CHANGED_ON_DISK));
        let current = read(&path).text;
        let rules = "[{\"key\":\"mod+k\",\"command\":\"commandPalette.toggle\"},{\"key\":\"mod+b\",\"command\":\"ade::ToggleSidebar\",\"when\":\"!terminalFocus\"}]";
        let saved = write(&path, current.as_deref(), rules).unwrap();
        let saved: Value = serde_json::from_str(saved.text.as_deref().unwrap()).unwrap();
        assert_eq!(saved, serde_json::from_str::<Value>(rules).unwrap());
    }
}
