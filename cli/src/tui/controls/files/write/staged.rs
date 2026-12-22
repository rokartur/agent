//! A save prepares and syncs a sibling of the selected file. Publication
//! rechecks both directory and file identities using live handles, so a change
//! of path, permission, contents or owner invalidates the selection.

#[cfg(unix)]
mod platform {
    use super::super::*;
    use std::ffi::CString;
    use std::os::fd::{AsRawFd, FromRawFd};
    use std::os::unix::fs::MetadataExt;

    fn identity(file: &File) -> Option<(u64, u64)> {
        let m = file.metadata().ok()?;
        Some((m.dev(), m.ino()))
    }
    pub fn root(cwd: &Path) -> Option<String> {
        identity(&open_component(cwd, "", true)?).map(|key| format!("{}:{}", key.0, key.1))
    }
    pub fn stamp(file: &File) -> Option<String> {
        let m = file.metadata().ok()?;
        // Never install a new owner or introduce an executable, special,
        // shared-inode or read-only file through the text editor.
        // SAFETY: geteuid has no preconditions and cannot fail.
        if !m.is_file() || m.nlink() != 1 || m.uid() != unsafe { libc::geteuid() } || m.mode() & 0o7111 != 0 || m.mode() & 0o600 != 0o600 {
            return None;
        }
        Some(format!("{}:{}:{}:{}:{}:{}:{}:{}:{}:{}", m.dev(), m.ino(), m.size(), m.uid(), m.gid(), m.mode(), m.ctime(), m.ctime_nsec(), m.mtime(), m.mtime_nsec()))
    }

    fn sibling(folder: &File, name: &CString) -> Option<File> {
        // SAFETY: the live directory descriptor and NUL-terminated single
        // component are valid throughout the call. No creation is requested.
        let fd = unsafe { libc::openat(folder.as_raw_fd(), name.as_ptr(), libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC) };
        if fd < 0 {
            return None;
        }
        // SAFETY: successful openat returns an owned descriptor.
        Some(unsafe { File::from_raw_fd(fd) })
    }

    /// Swaps two names of one directory in a single step. False when the system or the filesystem cannot.
    fn swap(folder: &File, one: &CString, other: &CString) -> std::io::Result<bool> {
        let fd = folder.as_raw_fd();
        // SAFETY: both names are NUL-terminated single components and the directory descriptor stays open for the call.
        #[cfg(target_os = "macos")]
        let failed = unsafe { libc::renameatx_np(fd, one.as_ptr(), fd, other.as_ptr(), libc::RENAME_SWAP) } != 0;
        // SAFETY: as above; 2 is RENAME_EXCHANGE.
        #[cfg(not(target_os = "macos"))]
        let failed = unsafe { libc::syscall(libc::SYS_renameat2, fd, one.as_ptr(), fd, other.as_ptr(), 2 as libc::c_uint) } != 0;
        if !failed {
            return Ok(true);
        }
        let error = std::io::Error::last_os_error();
        match error.raw_os_error() {
            Some(libc::EINVAL | libc::ENOSYS | libc::ENOTSUP) => Ok(false),
            _ => Err(error),
        }
    }

    /// A stamp without its change time, which the swap itself moves.
    fn settled(stamp: &str) -> Vec<&str> {
        stamp.split(':').enumerate().filter(|(at, _)| !matches!(at, 6 | 7)).map(|(_, part)| part).collect()
    }

    pub(in crate::tui::controls::files::write) struct Stage {
        folder: File,
        original: File,
        staged: File,
        temp: CString,
        name: CString,
        expected: String,
        ready: String,
    }

    impl Stage {
        pub(in crate::tui::controls::files::write) fn new(cwd: &Path, name: &str, expected: &str, bytes: &[u8]) -> Result<Self, String> {
            let (parent, leaf) = name.rsplit_once('/').unwrap_or(("", name));
            let folder = open_component(cwd, parent, true).ok_or(CHANGED)?;
            let name = CString::new(leaf).map_err(|_| NOT_EDITABLE)?;
            let original = sibling(&folder, &name).ok_or(CHANGED)?;
            original.try_lock().map_err(|_| CHANGED)?;
            if stamp(&original).as_deref() != Some(expected) {
                return Err(CHANGED.into());
            }
            let temp = CString::new(format!(".agent-edit-{}", crate::api::oauth::random_hex(16))).map_err(|_| FAILED_SAVE)?;
            let flags = libc::O_RDWR | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_CLOEXEC;
            // SAFETY: openat uses the pinned directory, a generated single
            // component and an explicit private mode, never an existing file.
            let fd = unsafe { libc::openat(folder.as_raw_fd(), temp.as_ptr(), flags, 0o600 as libc::c_uint) };
            if fd < 0 {
                return Err(FAILED_SAVE.into());
            }
            // SAFETY: successful openat returns a newly owned descriptor.
            let staged = unsafe { File::from_raw_fd(fd) };
            let mut out = Self { folder, original, staged, temp, name, expected: expected.to_owned(), ready: String::new() };
            let info = out.original.metadata().map_err(|_| CHANGED)?;
            if info.gid() != out.staged.metadata().map_err(|_| FAILED_SAVE)?.gid() {
                return Err(NOT_EDITABLE.into());
            }
            out.staged.write_all(bytes).and_then(|_| out.staged.sync_all()).map_err(|_| FAILED_SAVE)?;
            out.ready = stamp(&out.staged).ok_or(FAILED_SAVE)?;
            Ok(out)
        }

        pub(in crate::tui::controls::files::write) fn replace(&mut self, cwd: &Path, path: &str) -> Result<String, String> {
            let parent = path.rsplit_once('/').map_or("", |p| p.0);
            let folder = open_component(cwd, parent, true).ok_or(CHANGED)?;
            if identity(&folder).ok_or(CHANGED)? != identity(&self.folder).ok_or(CHANGED)?
                || stamp(&sibling(&self.folder, &self.temp).ok_or(CHANGED)?).as_deref() != Some(&self.ready)
                || stamp(&sibling(&self.folder, &self.name).ok_or(CHANGED)?).as_deref() != Some(&self.expected)
            {
                return Err(CHANGED.into());
            }
            // Until the second permission check in the session event loop, a
            // pending edit stays private even in a shared project directory.
            let permissions = self.original.metadata().map_err(|_| CHANGED)?.permissions();
            self.staged.set_permissions(permissions).map_err(|_| FAILED_SAVE)?;
            self.publish()?;
            let _ = self.folder.sync_all();
            stamp(&self.staged).ok_or_else(|| CHANGED.into())
        }

        /// The file can still change after the check above, so the swap keeps what it displaced until that proves to be
        /// the file the edit started from, and puts anything else back.
        pub(super) fn publish(&self) -> Result<(), String> {
            let fd = self.folder.as_raw_fd();
            if swap(&self.folder, &self.temp, &self.name).map_err(|_| FAILED_SAVE)? {
                let displaced = sibling(&self.folder, &self.temp).and_then(|file| stamp(&file));
                if displaced.as_deref().map(settled) != Some(settled(&self.expected)) {
                    let _ = swap(&self.folder, &self.temp, &self.name);
                    return Err(CHANGED.into());
                }
                // SAFETY: a NUL-terminated single component in the pinned directory, just checked to be the old file.
                unsafe { libc::unlinkat(fd, self.temp.as_ptr(), 0) };
                return Ok(());
            }
            // SAFETY: both names are NUL-terminated single components, both
            // descriptors are borrowed from the same open directory, and the
            // operation never follows the destination as a symlink.
            if unsafe { libc::renameat(fd, self.temp.as_ptr(), fd, self.name.as_ptr()) } != 0 {
                return Err(FAILED_SAVE.into());
            }
            Ok(())
        }
    }

    #[cfg(test)]
    impl Stage {
        pub(super) fn duplicate_original(&self) -> File {
            self.original.try_clone().unwrap()
        }
    }

    impl Drop for Stage {
        fn drop(&mut self) {
            if let Some(file) = sibling(&self.folder, &self.temp)
                && let Some(id) = identity(&file)
                && identity(&self.staged) == Some(id)
            {
                // SAFETY: the private staging name and descriptor are owned
                // by this Stage, and the name still refers to our open file.
                unsafe {
                    libc::unlinkat(self.folder.as_raw_fd(), self.temp.as_ptr(), 0);
                }
            }
            // A concurrent fork can retain a duplicate until exec, even with O_CLOEXEC.
            // End the edit lock here instead of waiting for that last descriptor to close.
            let _ = self.original.unlock();
        }
    }
}

#[cfg(windows)]
mod platform {
    use super::super::*;
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    use std::os::windows::io::AsRawHandle;

    const NO_FOLLOW: u32 = 0x0020_0000;
    const DIRECTORY: u32 = 0x0200_0000;
    const REPARSE: u32 = 0x400;

    #[repr(C)]
    #[derive(Default)]
    struct Information {
        attributes: u32,
        created: [u32; 2],
        accessed: [u32; 2],
        written: [u32; 2],
        volume: u32,
        size_high: u32,
        size_low: u32,
        links: u32,
        index_high: u32,
        index_low: u32,
    }
    unsafe extern "system" {
        fn GetFileInformationByHandle(file: *mut std::ffi::c_void, info: *mut Information) -> i32;
    }

    fn info(file: &File) -> Option<Information> {
        let mut info = Information::default();
        // SAFETY: the live file handle and an initialized, writable
        // BY_HANDLE_FILE_INFORMATION remain valid throughout the call.
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 || info.attributes & REPARSE != 0 {
            return None;
        }
        Some(info)
    }

    fn identity(file: &File) -> Option<String> {
        let i = info(file)?;
        Some(format!("{}:{}:{}", i.volume, i.index_high, i.index_low))
    }

    fn folder(path: &Path) -> Option<File> {
        // FILE_SHARE_READ | FILE_SHARE_WRITE, without FILE_SHARE_DELETE, pins
        // each directory until the replacement (including ACL merge) ends.
        // FILE_TRAVERSE | FILE_READ_ATTRIBUTES: a parent need not be listable,
        // and a handle for attributes alone would pin nothing.
        let file = File::options().access_mode(0x20 | 0x80).share_mode(3).custom_flags(NO_FOLLOW | DIRECTORY).open(path).ok()?;
        let meta = file.metadata().ok()?;
        (meta.is_dir() && meta.file_attributes() & REPARSE == 0).then_some(file)
    }

    pub fn root(cwd: &Path) -> Option<String> {
        identity(&folder(cwd)?)
    }

    pub fn stamp(file: &File) -> Option<String> {
        let m = file.metadata().ok()?;
        let i = info(file)?;
        if !m.is_file() || m.permissions().readonly() || i.links != 1 {
            return None;
        }
        Some(format!("{}:{}:{}:{}:{}", identity(file)?, m.len(), m.creation_time(), m.last_write_time(), i.attributes))
    }

    pub(in crate::tui::controls::files::write) struct Stage {
        _parents: Vec<File>,
        _original: File,
        dest: PathBuf,
        temp: PathBuf,
        ready: Option<String>,
        expected: String,
    }

    impl Stage {
        pub(in crate::tui::controls::files::write) fn new(cwd: &Path, name: &str, expected: &str, bytes: &[u8]) -> Result<Self, String> {
            let dest = cwd.join(name);
            let dir = dest.parent().ok_or(NOT_EDITABLE)?;
            let mut parents = Vec::new();
            for path in dir.ancestors().collect::<Vec<_>>().into_iter().rev() {
                parents.push(folder(path).ok_or(NOT_EDITABLE)?);
            }
            if crate::process::canonicalize(&dest).map_err(|_| CHANGED)? != dest {
                return Err(CHANGED.into());
            }
            let original = File::options().read(true).share_mode(5).custom_flags(NO_FOLLOW).open(&dest).map_err(|_| CHANGED)?;
            if stamp(&original).as_deref() != Some(expected) {
                return Err(CHANGED.into());
            }
            let temp = dir.join(format!(".agent-edit-{}", crate::api::oauth::random_hex(16)));
            // The checkout's own ACL can let others read. ReplaceFileW gives the published file the ACL it had.
            let mut file = crate::process::create_owner_only(&temp).map_err(|_| FAILED_SAVE)?;
            let mut out = Self { _parents: parents, _original: original, dest, temp, ready: identity(&file), expected: expected.to_string() };
            file.write_all(bytes).and_then(|_| file.sync_all()).map_err(|_| FAILED_SAVE)?;
            drop(file);
            out.ready = identity(&File::open(&out.temp).map_err(|_| FAILED_SAVE)?);
            if out.ready.is_none() {
                return Err(FAILED_SAVE.into());
            }
            Ok(out)
        }

        pub(in crate::tui::controls::files::write) fn replace(&mut self, cwd: &Path, path: &str) -> Result<String, String> {
            if self.dest != cwd.join(path)
                || stamp(&open(cwd, path).ok_or(CHANGED)?).as_deref() != Some(self.expected.as_str())
                || identity(&File::options().read(true).custom_flags(NO_FOLLOW).open(&self.temp).map_err(|_| CHANGED)?) != self.ready
            {
                return Err(CHANGED.into());
            }
            crate::process::replace_with(&self.dest, &self.temp).map_err(|_| FAILED_SAVE)?;
            self.ready = None;
            stamp(&open(cwd, path).ok_or(CHANGED)?).ok_or_else(|| CHANGED.into())
        }
    }

    impl Drop for Stage {
        fn drop(&mut self) {
            if let Some(expected) = &self.ready
                && let Ok(file) = File::options().read(true).custom_flags(NO_FOLLOW).open(&self.temp)
                && identity(&file).as_ref() == Some(expected)
            {
                let _ = fs::remove_file(&self.temp);
            }
        }
    }
}

pub(super) use platform::{Stage, root, stamp};

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::tui::controls::files::write::{CHANGED, fs, open};

    #[test]
    fn a_directory_switch_or_competing_editor_after_staging_preserves_both_files() {
        use std::os::unix::fs::PermissionsExt;
        let project = std::env::temp_dir().join(format!("agent-test-ade-staged-{}", crate::api::oauth::random_hex(6)));
        let folder = project.join("folder");
        fs::create_dir_all(&folder).unwrap();
        let project = crate::process::canonicalize(project).unwrap();
        let name = "folder/report.txt";
        let file = project.join(name);
        fs::write(&file, b"original").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
        let stage = || {
            let version = stamp(&open(&project, name).unwrap()).unwrap();
            Stage::new(&project, name, &version, b"remote edit").unwrap()
        };
        let mut first = stage();
        let temporary = fs::read_dir(&folder).unwrap().flatten().find(|item| item.file_name().to_string_lossy().starts_with(".agent-edit-")).unwrap();
        assert_eq!(temporary.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        fs::write(&file, b"local edit").unwrap();
        assert_eq!(first.replace(&project, name).unwrap_err(), CHANGED);
        let inherited = first.duplicate_original();
        drop(first);
        assert_eq!(fs::read(&file).unwrap(), b"local edit");
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
        // A save that lands between the check and the publication is put back, and the edit cleans up after itself.
        let late = stage();
        let other = folder.join("other");
        fs::write(&other, b"late edit").unwrap();
        fs::rename(&other, &file).unwrap();
        assert_eq!(late.publish().unwrap_err(), CHANGED);
        drop(late);
        assert_eq!(fs::read(&file).unwrap(), b"late edit");
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
        let saved = stage();
        saved.publish().unwrap();
        drop(saved);
        assert_eq!(fs::read(&file).unwrap(), b"remote edit");
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
        fs::write(&file, b"local edit").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
        let mut second = stage();
        drop(inherited);
        let saved = project.join("earlier");
        fs::rename(&folder, &saved).unwrap();
        fs::create_dir(&folder).unwrap();
        fs::write(&file, b"replacement").unwrap();
        assert_eq!(second.replace(&project, name).unwrap_err(), CHANGED);
        drop(second);
        assert_eq!(fs::read_dir(&saved).unwrap().count(), 1);
        assert_eq!(fs::read(&file).unwrap(), b"replacement");
        assert_eq!(fs::read(saved.join("report.txt")).unwrap(), b"local edit");
        fs::remove_dir_all(project).unwrap();
    }
}
