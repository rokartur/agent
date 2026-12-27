//! Writing a project file: whole or not at all, never over a file that moved since it was reviewed, never through a
//! link.

use std::io::Write as _;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Debug, PartialEq)]
pub enum WriteError {
    /// The file is not what the review saw. Nothing was written.
    Stale(String),
    Failed(String),
}

impl std::fmt::Display for WriteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WriteError::Stale(text) | WriteError::Failed(text) => f.write_str(text),
        }
    }
}

/// The name of a file's content; `None` is a file that is not there.
pub fn hash(bytes: Option<&[u8]>) -> String {
    let digest = match bytes {
        Some(bytes) => ring::digest::digest(&ring::digest::SHA256, bytes),
        None => ring::digest::digest(&ring::digest::SHA256, b"absent"),
    };
    let hex: String = digest.as_ref().iter().map(|byte| format!("{byte:02x}")).collect();
    // A present file and a missing one never share a name, whatever the file holds.
    format!("{}{hex}", if bytes.is_some() { "f:" } else { "-:" })
}

/// One writer at a time in this process.
static WRITER: Mutex<()> = Mutex::new(());
static TEMPORARY: AtomicU64 = AtomicU64::new(0);

/// Replaces `path` with `bytes` when its content still hashes to `expected`. One writer at a time in this process;
/// the file is checked again right before it is swapped in, so a change by another program in between is the only
/// thing that can still slip through, and only inside that last instant.
pub fn write(path: &Path, expected: &str, bytes: &[u8]) -> Result<(), WriteError> {
    let _one = WRITER.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let failed = |error: &dyn std::fmt::Display| WriteError::Failed(format!("Cannot write {}: {error}. The file is unchanged; fix that and save again.", path.display()));
    let existing = current(path, expected)?;
    let parent = path.parent().ok_or_else(|| failed(&"it has no folder"))?;
    let temporary = parent.join(format!(".{name}.agent-{}-{}.tmp", std::process::id(), TEMPORARY.fetch_add(1, Ordering::SeqCst)));
    let result = (|| {
        let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&temporary).map_err(|error| failed(&error))?;
        file.write_all(bytes).map_err(|error| failed(&error))?;
        if let Some(permissions) = existing {
            file.set_permissions(permissions).map_err(|error| failed(&error))?;
        }
        file.sync_all().map_err(|error| failed(&error))?;
        drop(file);
        current(path, expected)?;
        if expected == hash(None) {
            // A link fails when the name is taken: a file that appeared meanwhile is never replaced.
            std::fs::hard_link(&temporary, path).map_err(|error| if error.kind() == std::io::ErrorKind::AlreadyExists { stale(path) } else { failed(&error) })
        } else {
            std::fs::rename(&temporary, path).map_err(|error| failed(&error))
        }
    })();
    let _ = std::fs::remove_file(&temporary);
    #[cfg(unix)]
    {
        if result.is_ok()
            && let Ok(folder) = std::fs::File::open(parent)
        {
            let _ = folder.sync_all();
        }
    }
    result
}

fn stale(path: &Path) -> WriteError {
    WriteError::Stale(format!("{} changed since you reviewed it. Nothing was changed; review the change again.", path.display()))
}

/// The file as it is now: its permissions when it is a plain file whose content has the `expected` name. A link or a
/// folder is refused, a file that moved is stale.
fn current(path: &Path, expected: &str) -> Result<Option<std::fs::Permissions>, WriteError> {
    let failed = |error: &dyn std::fmt::Display| WriteError::Failed(format!("Cannot read {}: {error}. The file is unchanged.", path.display()));
    match std::fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            if expected != hash(None) {
                return Err(stale(path));
            }
            Ok(None)
        }
        Err(error) => Err(failed(&error)),
        Ok(meta) if meta.file_type().is_symlink() => {
            Err(WriteError::Failed(format!("{} is a link. Agent does not write through links; the file is unchanged. Replace the link with a file, or edit its target by hand.", path.display())))
        }
        Ok(meta) if !meta.is_file() => Err(WriteError::Failed(format!("{} is not a file. It is unchanged.", path.display()))),
        Ok(meta) => {
            let bytes = std::fs::read(path).map_err(|error| failed(&error))?;
            if hash(Some(&bytes)) != expected {
                return Err(stale(path));
            }
            Ok(Some(meta.permissions()))
        }
    }
}
