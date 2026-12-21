//! Reading and writing the Agent CLI's JSON files the way the CLI does: a broken file is an error and is never written
//! over, a write in `~/.agents` holds the CLI's `<file>.json.lock` lock, and every write goes through a temp file and a
//! rename so a crash never leaves half a file. Keys this page does not know pass through; keys are written in sorted order, as the CLI's own serde_json writes them.

use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

/// The JSON in `path`, `Null` when the file does not exist.
pub fn read(path: &Path) -> Result<Value, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => {
            let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
            if text.trim().is_empty() {
                return Ok(Value::Null);
            }
            serde_json::from_str(text).map_err(|e| format!("{} is broken: {e}. Agent left it unchanged; fix or remove it by hand, then try again.", path.display()))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Value::Null),
        Err(e) => Err(format!("Cannot read {}: {e}. Nothing was changed.", path.display())),
    }
}

/// How a file is written.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// A file in `~/.agents`: locked like the CLI locks it, and private to the user (it can hold tokens).
    Private,
    /// A file in a project: no lock file is left in the repository, and an existing file keeps its permissions.
    Project,
}

/// Runs `change` on the object in `path` and writes it back. The change sees an empty object for a missing file; a
/// file that holds something other than an object is refused.
pub fn update<T>(path: &Path, kind: Kind, change: impl FnOnce(&mut Map<String, Value>) -> Result<T, String>) -> Result<T, String> {
    let run = || {
        let mut object = match read(path)? {
            Value::Null => Map::new(),
            Value::Object(object) => object,
            _ => return Err(format!("{} does not hold a JSON object. Agent left it unchanged; fix it by hand, then try again.", path.display())),
        };
        let result = change(&mut object)?;
        write(path, kind, &format!("{:#}\n", Value::Object(object)))?;
        Ok(result)
    };
    match kind {
        Kind::Private => locked(path, run),
        Kind::Project => run(),
    }
}

/// Runs `change` holding `<path>.json.lock`, the lock every agent process takes before it writes `path`.
pub fn locked<T>(path: &Path, change: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    let lock_path = lock_path(path);
    let parent = lock_path.parent().ok_or_else(|| format!("{} has no folder.", path.display()))?;
    std::fs::create_dir_all(parent).map_err(|e| format!("Cannot create {}: {e}. Nothing was changed.", parent.display()))?;
    let lock = private_options().write(true).create(true).truncate(false).open(&lock_path).map_err(|e| format!("Cannot open {}: {e}. Nothing was changed.", lock_path.display()))?;
    lock.lock().map_err(|e| format!("Cannot lock {}: {e}. Nothing was changed.", lock_path.display()))?;
    change()
}

/// The CLI's `path.with_extension("json.lock")`.
pub fn lock_path(path: &Path) -> PathBuf {
    path.with_extension("json.lock")
}

/// Writes `text` to `path` through a temp file and a rename. A symlink keeps pointing where it did: the file it points
/// to is replaced.
pub fn write(path: &Path, kind: Kind, text: &str) -> Result<(), String> {
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let parent = path.parent().ok_or_else(|| format!("{} has no folder.", path.display()))?;
    std::fs::create_dir_all(parent).map_err(|e| format!("Cannot create {}: {e}. Nothing was changed.", parent.display()))?;
    let existing = std::fs::metadata(&path).ok().map(|meta| meta.permissions());
    // Per process, like the CLI: two writers sharing one temp name would rename each other's half-written file.
    let temp = path.with_extension(format!("json.{}.tmp", std::process::id()));
    let mut options = match kind {
        Kind::Private => private_options(),
        Kind::Project => File::options(),
    };
    let mut out = options.write(true).create(true).truncate(true).open(&temp).map_err(|e| format!("Cannot write {}: {e}. Nothing was changed.", temp.display()))?;
    let restricted = match (kind, existing) {
        #[cfg(unix)]
        (Kind::Private, _) => out.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o600)),
        (Kind::Project, Some(permissions)) => out.set_permissions(permissions),
        _ => Ok(()),
    };
    let written = restricted.and_then(|()| out.write_all(text.as_bytes())).and_then(|()| out.sync_all()).and_then(|()| std::fs::rename(&temp, &path));
    written.map_err(|e| {
        let _ = std::fs::remove_file(&temp);
        format!("Cannot write {}: {e}. The file kept its earlier contents.", path.display())
    })
}

fn private_options() -> std::fs::OpenOptions {
    let mut options = File::options();
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options
}

/// The strings of a JSON list; anything else is no list.
pub fn strings(value: &Value) -> Vec<String> {
    value.as_array().into_iter().flatten().filter_map(|item| Some(item.as_str()?.to_string())).collect()
}

/// `path` without Windows' `\\?\` prefix, which `std::fs::canonicalize` adds and the CLI strips.
pub fn canonical(path: &Path) -> PathBuf {
    let Ok(real) = std::fs::canonicalize(path) else { return path.to_path_buf() };
    #[cfg(windows)]
    {
        let text = real.to_string_lossy();
        if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
            return PathBuf::from(format!(r"\\{rest}"));
        }
        if let Some(rest) = text.strip_prefix(r"\\?\") {
            return PathBuf::from(rest);
        }
    }
    real
}
