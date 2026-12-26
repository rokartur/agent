//! Chromium ends without a word where the system gives it no sandbox, as Ubuntu 23.10 and later do to an app unpacked in a
//! home folder. The app asks first and says how to allow one. It never runs without: its browser opens any page.

use std::os::unix::fs::MetadataExt as _;

const HELP: &str = "https://github.com/rokartur/agent/blob/main/docs/desktop.md#install-on-linux";

pub fn available() -> bool {
    namespaces() || helper().unwrap_or(false)
}

/// Whether this process may use user namespaces. When that cannot be told, Chromium has the last word.
fn namespaces() -> bool {
    // SAFETY: the child makes three system calls and ends, and the parent waits for it.
    unsafe {
        let child = libc::fork();
        if child == 0 {
            // Ubuntu's AppArmor allows the first call and refuses the second, which needs the rights the first should give.
            let usable = libc::unshare(libc::CLONE_NEWUSER) == 0 && libc::unshare(libc::CLONE_NEWPID) == 0;
            libc::_exit(if usable { 0 } else { 1 });
        }
        let mut status = 0;
        child < 0 || libc::waitpid(child, &mut status, 0) != child || status == 0
    }
}

/// Whether Chromium takes the `chrome-sandbox` beside the app: root's, setuid and executable by everyone.
fn helper() -> std::io::Result<bool> {
    let file = std::env::current_exe()?.with_file_name("chrome-sandbox").metadata()?;
    Ok(file.uid() == 0 && file.mode() & 0o4001 == 0o4001)
}

/// Says why Agent does not start, in the terminal, the log and a dialog of its own.
pub fn explain() {
    use gtk4::{AlertDialog, gio, glib};

    ade_core::log::last_words(&format!("ade: Agent cannot start: this system does not allow Chromium's sandbox. How to allow it: {HELP}"));
    if gtk4::init().is_err() {
        return;
    }
    let shown = glib::MainLoop::new(None, false);
    let closed = shown.clone();
    let dialog = AlertDialog::builder()
        .message("Agent cannot start")
        .detail("This system does not allow the sandbox that keeps web pages away from your files. You can allow it for Agent with one command.")
        .buttons(["Close", "Show how"])
        .cancel_button(0)
        .default_button(1)
        .build();
    dialog.choose(None::<&gtk4::Window>, gio::Cancellable::NONE, move |answer| {
        if matches!(answer, Ok(1))
            && let Err(error) = crate::outside::open(HELP)
        {
            eprintln!("ade: {HELP}: {error}");
        }
        closed.quit();
    });
    shown.run();
}

#[cfg(test)]
mod tests {
    #[test]
    fn namespaces_are_usable_when_unshare_can_use_them() {
        let unshare = std::process::Command::new("unshare").args(["--user", "--map-root-user", "--pid", "--fork", "true"]).status().unwrap();
        assert_eq!(super::namespaces(), unshare.success());
    }
}
