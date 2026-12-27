//! A pasted key is sent to the local workspace as bytes, outside session events,
//! drafts and diagnostic payloads. The agent receives only a temporary file name.
use ade_core::store::Store;
use ring::rand::{SecureRandom, SystemRandom};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};
use tauri::{AppHandle, Manager};

const TTL: Duration = Duration::from_secs(24 * 3600);
const FAILED: &str = "Could not save this key privately on this computer.";
const FORGET_FAILED: &str = "Could not delete the private file of this key. It is deleted 24 hours after it was saved.";

fn directory(root: &Path, create: bool) -> Result<PathBuf, &'static str> {
    let mut path = ade_core::workspace::canonicalize(root).map_err(|_| FAILED)?;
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

/// A new file that only this user may open.
#[cfg(not(windows))]
fn create_private(path: &Path) -> std::io::Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.write(true).create_new(true).open(path)
}

/// A new file that only this user may open, whatever its directory's inherited ACL lets in: `create_owner_only` of
/// `cli/src/process/windows.rs`.
#[cfg(windows)]
fn create_private(path: &Path) -> std::io::Result<fs::File> {
    use std::ffi::{OsStr, c_void};
    use std::os::windows::{ffi::OsStrExt, io::FromRawHandle};
    #[repr(C)]
    struct SecurityAttributes {
        length: u32,
        descriptor: *mut c_void,
        inherit: i32,
    }
    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn ConvertStringSecurityDescriptorToSecurityDescriptorW(text: *const u16, revision: u32, descriptor: *mut *mut c_void, size: *mut u32) -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateFileW(name: *const u16, access: u32, share: u32, security: *const SecurityAttributes, disposition: u32, flags: u32, template: *mut c_void) -> *mut c_void;
        fn LocalFree(memory: *mut c_void) -> *mut c_void;
    }
    const GENERIC_WRITE: u32 = 0x4000_0000;
    const CREATE_NEW: u32 = 1;
    const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;
    // A protected DACL, so nothing is inherited, with one entry: full access for the file's owner.
    let sddl: Vec<u16> = OsStr::new("D:P(A;;FA;;;OW)").encode_wide().chain([0]).collect();
    let name: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut descriptor = std::ptr::null_mut();
    // SAFETY: the text is NUL-terminated and the size may be null; on success the system allocates the descriptor.
    if unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl.as_ptr(), 1, &mut descriptor, std::ptr::null_mut()) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    let security = SecurityAttributes { length: size_of::<SecurityAttributes>() as u32, descriptor, inherit: 0 };
    // SAFETY: the name is NUL-terminated, and the attributes and their descriptor outlive the call.
    let handle = unsafe { CreateFileW(name.as_ptr(), GENERIC_WRITE, 0, &security, CREATE_NEW, FILE_ATTRIBUTE_NORMAL, std::ptr::null_mut()) };
    let error = std::io::Error::last_os_error();
    // SAFETY: the descriptor came from the conversion above, which allocates it with LocalAlloc.
    unsafe { LocalFree(descriptor) };
    if handle as isize == -1 {
        return Err(error);
    }
    // SAFETY: a valid handle that nothing else owns.
    Ok(unsafe { fs::File::from_raw_handle(handle) })
}

/// The name `save` gives a file.
fn is_key(name: &str) -> bool {
    name.len() == 32 && name.bytes().all(|c| c.is_ascii_hexdigit())
}

fn sweep(root: &Path, now: SystemTime) {
    let Ok(dir) = directory(root, false) else { return };
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if !is_key(name) {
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
    if bytes.is_empty() || bytes.len() > 16384 || bytes.iter().any(|b| b.is_ascii_control()) {
        return Err(FAILED);
    }
    let mut random = [0u8; 16];
    SystemRandom::new().fill(&mut random).map_err(|_| FAILED)?;
    let path = directory(root, true)?.join(format!("{:032x}", u128::from_be_bytes(random)));
    let name = path.to_str().filter(|s| !s.contains(['\n', '\r', '`'])).ok_or(FAILED)?;
    let mut file = create_private(&path).map_err(|_| FAILED)?;
    if file.write_all(bytes).and_then(|_| file.sync_all()).is_err() {
        drop(file);
        let _ = fs::remove_file(path);
        return Err(FAILED);
    }
    Ok(name.to_owned())
}

/// Deletes the file `name` before its day is over; one that is gone already is no error.
fn forget(root: &Path, name: &str) -> Result<(), &'static str> {
    if !is_key(name) {
        return Err(FORGET_FAILED);
    }
    let path = directory(root, false).map_err(|_| FORGET_FAILED)?.join(name);
    match fs::remove_file(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(FORGET_FAILED),
        _ => Ok(()),
    }
}

/// Where the keys of session `id` go. Its agent has to run on this computer to read them.
fn root_of(store: &Mutex<Store>, id: &str) -> Result<PathBuf, String> {
    let store = store.lock().unwrap();
    let session = store.session(id).ok_or("The session is closed.")?;
    if ade_core::agents::attach::host(&session.command).is_some() {
        return Err("Secure the key on the destination computer.".into());
    }
    Ok(store.root.clone())
}

#[tauri::command]
pub fn secure_pasted_key(store: tauri::State<Mutex<Store>>, request: tauri::ipc::Request) -> Result<String, String> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else { return Err(FAILED.into()) };
    let id = request.headers().get("agent-session").and_then(|v| v.to_str().ok()).ok_or(FAILED)?;
    save(&root_of(&store, id)?, bytes).map_err(str::to_string)
}

/// Saves the value a `keychain:` or `op://` reference names, read here so that it never reaches the page.
#[tauri::command]
pub async fn secure_secret_reference(app: AppHandle, id: String, name: String, reference: String) -> Result<String, String> {
    let root = root_of(&app.state::<Mutex<Store>>(), &id)?;
    tauri::async_runtime::spawn_blocking(move || {
        let read = ade_core::agents::secrets(&[(name, reference)])?;
        save(&root, read[0].1.as_bytes()).map_err(str::to_string)
    })
    .await
    .map_err(|_| FAILED)?
}

#[tauri::command]
pub fn forget_pasted_key(store: tauri::State<Mutex<Store>>, key: &str) -> Result<(), String> {
    let root = store.lock().unwrap().root.clone();
    forget(&root, key).map_err(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_expired_keys_are_removed() {
        let root = tempfile::tempdir().unwrap();
        let path = PathBuf::from(save(root.path(), b"example-value").unwrap());
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&path.metadata().unwrap().permissions()) & 0o777, 0o600);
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
    fn only_a_saved_key_can_be_forgotten() {
        let root = tempfile::tempdir().unwrap();
        let path = PathBuf::from(save(root.path(), b"example-value").unwrap());
        let other = path.with_file_name("notes");
        fs::write(&other, b"other").unwrap();
        for name in ["notes", "../files/notes", ""] {
            assert_eq!(forget(root.path(), name), Err(FORGET_FAILED), "{name:?}");
        }
        assert!(path.exists() && other.exists());
        let name = path.file_name().unwrap().to_str().unwrap();
        assert_eq!((forget(root.path(), name), path.exists()), (Ok(()), false));
        assert_eq!(forget(root.path(), name), Ok(()), "it expired in the meantime");
    }
    #[test]
    #[cfg(windows)]
    fn on_windows_only_the_owner_may_open_a_key_and_its_name_is_plain() {
        let root = tempfile::tempdir().unwrap();
        let path = save(root.path(), b"example-value").unwrap();
        assert!(!path.starts_with(r"\\?\"), "{path}");
        let access = String::from_utf8_lossy(&std::process::Command::new("icacls").arg(&path).output().unwrap().stdout).into_owned();
        // One entry on the file's own line, for the owner, and none that the directory passed down.
        let entries: Vec<_> = access.lines().filter(|line| line.contains(":(")).collect();
        assert!(entries.len() == 1 && entries[0].contains(":(F)") && !access.contains("(I)"), "{access}");
        assert_eq!(create_private(Path::new(&path)).unwrap_err().kind(), std::io::ErrorKind::AlreadyExists);
    }
    #[test]
    #[cfg(unix)]
    fn never_follow_a_redirected_key_directory() {
        let root = tempfile::tempdir().unwrap();
        let target = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(target.path(), root.path().join("secrets")).unwrap();
        assert_eq!(save(root.path(), b"example-value"), Err(FAILED));
        assert_eq!(fs::read_dir(target.path()).unwrap().count(), 0);
    }
}
