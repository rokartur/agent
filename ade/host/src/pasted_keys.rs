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
    let mut path = ade_core::workspace::canonicalize(root).map_err(|_| FAILED)?;
    for segment in ["secrets", "files"] {
        path.push(segment);
        if create {
            #[cfg_attr(windows, allow(unused_mut))]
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

fn sweep(root: &Path, now: SystemTime) {
    let Ok(dir) = directory(root, false) else { return };
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if !named_key(name) {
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

fn named_key(name: &str) -> bool {
    name.len() == 32 && name.bytes().all(|c| c.is_ascii_hexdigit())
}

const REFUSED: &str = "This is not a saved secret.";

/// `path`, when it is where `save` put a secret.
fn kept<'a>(root: &Path, path: &'a str) -> Result<&'a Path, &'static str> {
    let path = Path::new(path);
    let name = path.file_name().and_then(|name| name.to_str()).filter(|name| named_key(name)).ok_or(REFUSED)?;
    let Ok(dir) = directory(root, false) else { return Err(REFUSED) };
    if path == dir.join(name) { Ok(path) } else { Err(REFUSED) }
}

/// The secret in a file `save` wrote, for the app itself to use. The file stays until `forget`.
pub(crate) fn read(root: &Path, path: &str) -> Result<String, &'static str> {
    let path = kept(root, path)?;
    if !path.symlink_metadata().is_ok_and(|meta| meta.is_file() && meta.len() <= 16384) {
        return Err(REFUSED);
    }
    fs::read_to_string(path).map_err(|_| REFUSED)
}

/// Deletes the file of a secret that no message carries any more; one that is gone is deleted already.
pub(crate) fn forget(root: &Path, path: &str) -> Result<(), &'static str> {
    match fs::remove_file(kept(root, path)?) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err("Could not delete the saved secret. It is deleted within 24 hours."),
        _ => Ok(()),
    }
}

/// The store's folder, for a session whose agent runs on this computer and can read a file here.
pub(crate) fn root_for(store: &Mutex<Store>, id: &str) -> Result<PathBuf, String> {
    let store = store.lock().unwrap();
    let session = store.session(id).ok_or("The thread is closed.")?;
    if ade_core::agents::attach::host(&session.command).is_some() {
        return Err("Secure the key on the destination computer.".into());
    }
    Ok(store.root.clone())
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

#[tauri::command]
pub fn secure_pasted_key(store: crate::shell::State<Mutex<Store>>, key: crate::shell::Upload) -> Result<String, String> {
    let id = key.note("agent-session").ok_or(FAILED)?;
    let root = root_for(&store, id)?;
    save(&root, &key.bytes).map_err(str::to_string)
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
        let outside = root.path().join("0123456789abcdef0123456789abcdef");
        fs::write(&outside, b"mine").unwrap();
        assert!(forget(root.path(), outside.to_str().unwrap()).is_err(), "no key was saved yet");
        let path = save(root.path(), b"example-value").unwrap();
        let notes = Path::new(&path).with_file_name("notes");
        fs::write(&notes, b"other").unwrap();
        let climbing = format!("{}/../files/{}", Path::new(&path).parent().unwrap().display(), outside.file_name().unwrap().to_str().unwrap());
        for refused in [outside.to_str().unwrap(), notes.to_str().unwrap(), &climbing, "", "secrets"] {
            assert!(read(root.path(), refused).is_err() && forget(root.path(), refused).is_err(), "{refused}");
        }
        assert!(outside.exists() && notes.exists());
        assert_eq!(read(root.path(), &path).unwrap(), "example-value");
        forget(root.path(), &path).unwrap();
        assert!(!Path::new(&path).exists());
        forget(root.path(), &path).expect("forgetting it again changes nothing");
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
