pub mod accent;
pub mod activity;
pub mod agents;
pub mod awake;
#[cfg(target_os = "macos")]
pub mod badge;
pub mod bots;
pub mod cli_journal;
pub mod document;
pub mod event;
pub mod fake;
pub mod file_watch;
pub mod files;
pub mod forge;
pub mod ghostty;
pub mod instance;
pub mod json_schema;
pub mod keychain;
pub mod layout;
pub mod link;
pub mod local_socket;
pub mod log;
pub mod placement;
pub mod policy;
pub mod ports;
pub mod projects;
pub mod prompt;
pub mod review;
pub mod settings_page;
pub mod sidebar;
pub mod snap;
pub mod sound;
pub mod store;
pub mod terminal;
pub mod turn;
pub mod waits;
pub mod wake;
#[cfg(windows)]
pub mod windows;
pub mod workspace;

/// Code outside std, a system framework or a web view, can open inheritable file descriptors after startup. ADE
/// passes child I/O explicitly
/// as stdio, so no socket above stderr should survive exec. Do not close anything here:
/// the live application and other threads still own these descriptors.
/// Call it before starting an app that outlives Agent, such as the system's browser: with an inherited
/// socket it keeps the port and the profile's files after Agent quits.
#[cfg(unix)]
pub fn prepare_spawn() {
    close_fds::set_fds_cloexec(3, &[]);
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::fd::AsRawFd as _;

    #[test]
    fn an_app_started_outside_gets_no_inherited_socket() {
        let socket = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        // SAFETY: dup returns a new descriptor with CLOEXEC clear, like a socket opened outside std.
        let inherited = unsafe { libc::dup(socket.as_raw_fd()) };
        assert!(inherited > 2);
        super::prepare_spawn();
        // Only the state after it: other tests of this process call it too, at any moment.
        // SAFETY: the descriptor dup returned above; F_GETFD takes no third argument.
        assert_ne!(unsafe { libc::fcntl(inherited, libc::F_GETFD) } & libc::FD_CLOEXEC, 0);
        // SAFETY: the same descriptor, closed once.
        unsafe { libc::close(inherited) };
    }
}
