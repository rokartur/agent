//! A pasted key is sent to the local workspace as bytes, outside session events,
//! drafts and diagnostic payloads. The agent receives only a temporary file name.
use ade_core::store::Store;
use ring::rand::{SecureRandom, SystemRandom};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

const TTL: Duration = Duration::from_secs(24 * 3600);
const FAILED: &str = "Could not save this key privately on this computer.";

fn directory(root: &Path, create: bool) -> Result<PathBuf, &'static str> {
    let mut path = root.canonicalize().map_err(|_| FAILED)?;
    for segment in ["secrets", "files"] {
        path.push(segment);
        if create {
            let mut builder = fs::DirBuilder::new();
            #[cfg(unix)]
            std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
            if let Err(e) = builder.create(&path)
                && e.kind() != std::io::ErrorKind::AlreadyExists
            {
                return Err(FAILED);
            }
        }
        let meta = path.symlink_metadata().map_err(|_| FAILED)?;
        if !meta.is_dir() || meta.is_symlink() {
            return Err(FAILED);
        }
        #[cfg(unix)]
        if std::os::unix::fs::PermissionsExt::mode(&meta.permissions()) & 0o077 != 0 {
            return Err(FAILED);
        }
    }
    Ok(path)
}

fn sweep(root: &Path, now: SystemTime) {
    let Ok(dir) = directory(root, false) else { return };
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if name.len() != 32 || !name.bytes().all(|c| c.is_ascii_hexdigit()) {
            continue;
        }
        let Ok(meta) = entry.path().symlink_metadata() else { continue };
        if meta.is_file() && meta.modified().ok().and_then(|time| now.duration_since(time).ok()).is_some_and(|age| age >= TTL) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

pub fn start(root: PathBuf) {
    let _ = std::thread::Builder::new().name("key-expiry".into()).spawn(move || {
        loop {
            sweep(&root, SystemTime::now());
            std::thread::sleep(Duration::from_secs(900));
        }
    });
}

/// Writes a secret to a file only this user can read, which `sweep` deletes after a day.
pub(crate) fn save(root: &Path, bytes: &[u8]) -> Result<String, &'static str> {
    if !cfg!(unix) || bytes.is_empty() || bytes.len() > 16384 || bytes.iter().any(|b| b.is_ascii_control()) {
        return Err(FAILED);
    }
    let mut random = [0u8; 16];
    SystemRandom::new().fill(&mut random).map_err(|_| FAILED)?;
    let path = directory(root, true)?.join(format!("{:032x}", u128::from_be_bytes(random)));
    let name = path.to_str().filter(|s| !s.contains(['\n', '\r', '`'])).ok_or(FAILED)?;
    let mut options = fs::OpenOptions::new();
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.write(true).create_new(true).open(&path).map_err(|_| FAILED)?;
    if file.write_all(bytes).and_then(|_| file.sync_all()).is_err() {
        drop(file);
        let _ = fs::remove_file(path);
        return Err(FAILED);
    }
    Ok(name.to_owned())
}

#[tauri::command]
pub fn secure_pasted_key(store: tauri::State<Mutex<Store>>, request: tauri::ipc::Request) -> Result<String, String> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else { return Err(FAILED.into()) };
    let id = request.headers().get("agent-session").and_then(|v| v.to_str().ok()).ok_or(FAILED)?;
    let store = store.lock().unwrap();
    let session = store.session(id).ok_or("The session is closed.")?;
    if ade_core::agents::attach::host(&session.command).is_some() {
        return Err("Secure the key on the destination computer.".into());
    }
    let root = store.root.clone();
    drop(store);
    save(&root, bytes).map_err(str::to_string)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};
    #[test]
    fn only_expired_keys_are_removed() {
        let root = tempfile::tempdir().unwrap();
        let path = PathBuf::from(save(root.path(), b"example-value").unwrap());
        assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(fs::read(&path).unwrap(), b"example-value");
        let other = path.with_file_name("notes");
        fs::write(&other, b"other").unwrap();
        let time = path.metadata().unwrap().modified().unwrap();
        sweep(root.path(), time + TTL - Duration::from_secs(1));
        assert!(path.exists());
        sweep(root.path(), time + TTL);
        assert!(!path.exists() && other.exists());
    }
    #[test]
    fn never_follow_a_redirected_key_directory() {
        let root = tempfile::tempdir().unwrap();
        let target = tempfile::tempdir().unwrap();
        symlink(target.path(), root.path().join("secrets")).unwrap();
        assert_eq!(save(root.path(), b"example-value"), Err(FAILED));
        assert_eq!(fs::read_dir(target.path()).unwrap().count(), 0);
    }
}
