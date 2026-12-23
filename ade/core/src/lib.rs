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
pub mod instance;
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
pub mod wake;
#[cfg(windows)]
pub mod windows;
pub mod workspace;

/// CEF can open inheritable file descriptors after startup. ADE passes child I/O explicitly
/// as stdio, so no socket above stderr should survive exec. Do not close anything here:
/// the live application and other threads still own these descriptors.
#[cfg(target_os = "macos")]
pub(crate) fn prepare_spawn() {
    close_fds::set_fds_cloexec(3, &[]);
}
