//! Sockets between processes of this user on this computer: Unix domain sockets, which Windows 10 1803 and later
//! also has, but which Rust's std offers there only on nightly.
//! A copy of `cli/src/local_socket.rs`, so ADE and `agent` meet on the same sockets: change both together. `pair` is
//! ADE's own, for its tests.

#[cfg(unix)]
pub use std::os::unix::net::{UnixListener as Listener, UnixStream as Stream};

#[cfg(unix)]
pub fn bind(path: &std::path::Path) -> std::io::Result<Listener> {
    with_socket_path(path, |path| Listener::bind(path))
}

#[cfg(unix)]
pub fn connect(path: &std::path::Path) -> std::io::Result<Stream> {
    with_socket_path(path, |path| Stream::connect(path))
}

/// Unix limits the byte length of sockaddr_un, even with a perfectly valid home
/// folder. A private, temporary alias shortens only the parent passed to the OS.
/// The socket itself always lives at the requested path. No cwd change or
/// shared fallback endpoint is involved.
#[cfg(unix)]
fn with_socket_path<T>(path: &std::path::Path, use_path: impl FnOnce(&std::path::Path) -> std::io::Result<T>) -> std::io::Result<T> {
    use std::fs;
    use std::io::{Error, ErrorKind};
    use std::os::unix::fs::{DirBuilderExt as _, symlink};
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let limit = if cfg!(target_os = "linux") { 107 } else { 103 };
    if path.as_os_str().len() <= limit {
        return use_path(path);
    }
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else { return use_path(path) };
    let parent = std::path::absolute(parent)?;
    struct Alias(std::path::PathBuf);
    impl Drop for Alias {
        fn drop(&mut self) {
            let _ = fs::remove_file(self.0.join("d"));
            let _ = fs::remove_dir(&self.0);
        }
    }
    for _ in 0..64 {
        let dir = std::path::Path::new("/tmp").join(format!("agent-sock-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        match fs::DirBuilder::new().mode(0o700).create(&dir) {
            Ok(()) => {}
            Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
        let alias = Alias(dir);
        let link = alias.0.join("d");
        symlink(&parent, &link)?;
        return use_path(&link.join(name));
    }
    Err(Error::new(ErrorKind::AlreadyExists, "Could not create a private directory for this socket."))
}

#[cfg(windows)]
pub use windows::{Stream, bind, connect};

#[cfg(windows)]
mod windows {
    use std::ffi::c_void;
    use std::io;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::os::windows::io::{AsRawSocket, FromRawSocket, OwnedSocket, RawSocket};
    use std::path::{Path, PathBuf};

    /// An AF_UNIX stream socket. Reads, writes, timeouts, shutdown and `try_clone` work on it as on TCP, which std
    /// does through the same Winsock calls; only addresses differ, and no caller asks for one.
    pub type Stream = std::net::TcpStream;

    pub struct Listener(OwnedSocket);

    type Socket = usize;
    const INVALID_SOCKET: Socket = usize::MAX;
    const AF_UNIX: i32 = 1;
    const SOCK_STREAM: i32 = 1;
    const WSA_FLAG_OVERLAPPED: u32 = 0x01;
    const WSA_FLAG_NO_HANDLE_INHERIT: u32 = 0x80;
    const BACKLOG: i32 = 128;
    const HANDLE_FLAG_INHERIT: u32 = 0x01;

    #[repr(C)]
    struct SockaddrUn {
        family: u16,
        path: [u8; 108],
    }

    #[link(name = "ws2_32")]
    unsafe extern "system" {
        fn WSAStartup(version: u16, data: *mut c_void) -> i32;
        fn WSASocketW(af: i32, kind: i32, protocol: i32, info: *const c_void, group: u32, flags: u32) -> Socket;
        fn WSAGetLastError() -> i32;
        #[link_name = "bind"]
        fn bind_socket(socket: Socket, address: *const SockaddrUn, length: i32) -> i32;
        fn listen(socket: Socket, backlog: i32) -> i32;
        fn accept(socket: Socket, address: *mut c_void, length: *mut i32) -> Socket;
        #[link_name = "connect"]
        fn connect_socket(socket: Socket, address: *const SockaddrUn, length: i32) -> i32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetHandleInformation(handle: *mut c_void, mask: u32, flags: u32) -> i32;
        fn GetShortPathNameW(long: *const u16, short: *mut u16, length: u32) -> u32;
    }

    pub fn bind(path: &Path) -> io::Result<Listener> {
        let (socket, address) = (new_socket()?, address(path)?);
        // SAFETY: `address` lives across both calls and its size is passed with it.
        if unsafe { bind_socket(socket.as_raw_socket() as Socket, &address, size_of::<SockaddrUn>() as i32) } != 0 || unsafe { listen(socket.as_raw_socket() as Socket, BACKLOG) } != 0 {
            return Err(last_error());
        }
        Ok(Listener(socket))
    }

    pub fn connect(path: &Path) -> io::Result<Stream> {
        let (socket, address) = (new_socket()?, address(path)?);
        // SAFETY: as in `bind`.
        if unsafe { connect_socket(socket.as_raw_socket() as Socket, &address, size_of::<SockaddrUn>() as i32) } != 0 {
            return Err(last_error());
        }
        Ok(Stream::from(socket))
    }

    impl Listener {
        pub fn incoming(&self) -> impl Iterator<Item = io::Result<Stream>> + '_ {
            std::iter::repeat_with(|| self.accept())
        }

        fn accept(&self) -> io::Result<Stream> {
            // SAFETY: null address and length ask accept for no peer address.
            let socket = unsafe { accept(self.0.as_raw_socket() as Socket, std::ptr::null_mut(), std::ptr::null_mut()) };
            if socket == INVALID_SOCKET {
                return Err(last_error());
            }
            // SAFETY: accept returned a new socket that nothing else owns.
            let socket = unsafe { OwnedSocket::from_raw_socket(socket as RawSocket) };
            // An accepted socket would otherwise leak into every process the agent starts.
            // SAFETY: a socket is a handle.
            if unsafe { SetHandleInformation(socket.as_raw_socket() as *mut c_void, HANDLE_FLAG_INHERIT, 0) } == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(Stream::from(socket))
        }
    }

    fn new_socket() -> io::Result<OwnedSocket> {
        let mut data = [0u64; 64];
        // SAFETY: `data` is larger than WSADATA. Winsock counts startups, so a second one beside std's is harmless.
        unsafe { WSAStartup(0x0202, data.as_mut_ptr().cast()) };
        // SAFETY: plain integers and a null protocol info.
        let socket = unsafe { WSASocketW(AF_UNIX, SOCK_STREAM, 0, std::ptr::null(), 0, WSA_FLAG_OVERLAPPED | WSA_FLAG_NO_HANDLE_INHERIT) };
        if socket == INVALID_SOCKET {
            return Err(last_error());
        }
        // SAFETY: WSASocketW returned a new socket that nothing else owns.
        Ok(unsafe { OwnedSocket::from_raw_socket(socket as RawSocket) })
    }

    fn address(path: &Path) -> io::Result<SockaddrUn> {
        let mut address = SockaddrUn { family: AF_UNIX as u16, path: [0; 108] };
        // One byte stays for the terminating NUL.
        let limit = address.path.len() - 1;
        let short = if path.as_os_str().len() > limit { short_folder(path) } else { None };
        let bytes = short.as_deref().unwrap_or(path).to_str().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "socket path is not UTF-8"))?.as_bytes();
        if bytes.len() > limit {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("socket path {} is longer than {limit} bytes", path.display())));
        }
        address.path[..bytes.len()].copy_from_slice(bytes);
        Ok(address)
    }

    /// `path` with its folder under its 8.3 name: the same file, so the end that binds and the one that connects still
    /// meet. A volume without 8.3 names, as other volumes than the system's often are, answers with the long name.
    fn short_folder(path: &Path) -> Option<PathBuf> {
        let folder: Vec<u16> = path.parent()?.as_os_str().encode_wide().chain([0]).collect();
        let mut short = [0u16; 260];
        // SAFETY: `folder` ends with a NUL, and the length of the live out buffer is passed with it.
        let length = unsafe { GetShortPathNameW(folder.as_ptr(), short.as_mut_ptr(), short.len() as u32) } as usize;
        // 0 is an error; a length past the buffer is the one it would need.
        let short = short.get(..length).filter(|short| !short.is_empty())?;
        Some(PathBuf::from(std::ffi::OsString::from_wide(short)).join(path.file_name()?))
    }

    fn last_error() -> io::Error {
        // SAFETY: reads this thread's last Winsock error.
        io::Error::from_raw_os_error(unsafe { WSAGetLastError() })
    }
}

/// Two connected ends, as `UnixStream::pair` gives on Unix only.
#[cfg(any(test, feature = "test-support"))]
pub fn pair() -> (Stream, Stream) {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let next = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("ade-pair-{}-{next}.sock", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let listener = bind(&path).unwrap();
    let client = connect(&path).unwrap();
    let server = listener.incoming().next().unwrap().unwrap();
    let _ = std::fs::remove_file(&path);
    (client, server)
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Write};

    #[cfg(unix)]
    #[test]
    fn short_aliases_are_private_and_cleaned_even_on_failure() {
        use std::os::unix::fs::PermissionsExt as _;
        let base = std::env::temp_dir().join("long-name".repeat(16));
        let path = base.join("devices.sock");
        let mut alias = None;
        let result = super::with_socket_path(&path, |short| {
            let link = short.parent().unwrap();
            let private = link.parent().unwrap();
            assert_eq!(std::fs::read_link(link).unwrap(), base);
            assert_eq!(std::fs::metadata(private).unwrap().permissions().mode() & 0o777, 0o700);
            alias = Some(private.to_path_buf());
            Err::<(), _>(std::io::Error::other("simulated error"))
        });
        assert!(result.is_err());
        assert!(!alias.unwrap().exists());
    }

    #[cfg(unix)]
    #[test]
    fn long_home_directories_keep_the_socket_in_the_original_folder() {
        use std::os::unix::fs::FileTypeExt as _;
        let base = std::env::temp_dir().join(format!("ade-long-socket-{}-{}", std::process::id(), "ę".repeat(75)));
        std::fs::create_dir(&base).unwrap();
        let path = base.join("instance.sock");
        let listener = super::bind(&path).unwrap();
        assert!(std::fs::symlink_metadata(&path).unwrap().file_type().is_socket());
        assert_eq!(super::bind(&path).unwrap_err().kind(), std::io::ErrorKind::AddrInUse);
        let mut client = super::connect(&path).unwrap();
        let server = listener.incoming().next().unwrap().unwrap();
        client.write_all(b"message\n").unwrap();
        assert_eq!(BufReader::new(server).lines().next().unwrap().unwrap(), "message");
        std::fs::remove_file(&path).unwrap();
        assert_eq!(super::connect(&path).unwrap_err().kind(), std::io::ErrorKind::NotFound);
        std::fs::remove_dir(&base).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn a_path_past_the_limit_is_reached_through_its_folders_short_name() {
        // The profile's volume keeps 8.3 names; a runner's temporary folder can sit on one that does not.
        let base = std::env::home_dir().unwrap().join(format!("agent-long-socket-{}-{}", std::process::id(), "ę".repeat(60)));
        std::fs::create_dir(&base).unwrap();
        let path = base.join("instance.sock");
        let listener = super::bind(&path).unwrap();
        assert!(std::fs::symlink_metadata(&path).is_ok(), "the socket sits at the path asked for");
        assert!(super::bind(&path).is_err(), "the address is taken");
        let mut client = super::connect(&path).unwrap();
        let server = listener.incoming().next().unwrap().unwrap();
        client.write_all(b"message\n").unwrap();
        assert_eq!(BufReader::new(server).lines().next().unwrap().unwrap(), "message");
        drop((listener, client));
        std::fs::remove_file(&path).unwrap();
        assert!(super::connect(&path).is_err());
        std::fs::remove_dir(&base).unwrap();
        // Without its folder there is no short name to take, and the error names the path as it was given.
        let error = super::bind(&path).err().unwrap().to_string();
        assert!(error.contains(path.to_str().unwrap()) && error.contains("longer than 107 bytes"), "{error}");
    }

    #[cfg(windows)]
    #[test]
    fn a_folder_without_a_short_name_gives_the_limit() {
        let base = std::env::home_dir().unwrap().join(format!("agent-no-short-name-{}-{}", std::process::id(), "a".repeat(100)));
        std::fs::create_dir(&base).unwrap();
        let path = base.join("instance.sock");
        let before = super::bind(&path).map(drop);
        // What a volume without 8.3 names has: the folder with its long name alone. Only an administrator may take the short one.
        let taken = std::process::Command::new("fsutil").args(["file", "setshortname"]).arg(&base).arg("").output().unwrap();
        let after = super::bind(&path).map(drop);
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_dir_all(&base);
        if !taken.status.success() && std::env::var_os("CI").is_none() {
            return;
        }
        before.unwrap();
        let error = after.unwrap_err().to_string();
        assert!(error.contains(path.to_str().unwrap()) && error.contains("longer than 107 bytes"), "{error}, fsutil: {taken:?}");
    }

    #[test]
    fn clones_of_both_ends_carry_lines_each_way() {
        let path = std::env::temp_dir().join(format!("agent-socket-{}.sock", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let listener = super::bind(&path).unwrap();
        let client = super::connect(&path).unwrap();
        let server = listener.incoming().next().unwrap().unwrap();
        let read_line = |stream: &super::Stream| {
            let mut line = String::new();
            BufReader::new(stream.try_clone().unwrap()).read_line(&mut line).unwrap();
            line
        };
        server.try_clone().unwrap().write_all(b"to client\n").unwrap();
        assert_eq!(read_line(&client), "to client\n");
        client.try_clone().unwrap().write_all(b"to server\n").unwrap();
        assert_eq!(read_line(&server), "to server\n");
        drop((listener, client, server));
        std::fs::remove_file(&path).unwrap();
    }
}
