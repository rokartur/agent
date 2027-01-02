//! One app per user: a later launch hands its arguments to the running one over a socket and exits. A lock on a file
//! beside the socket says who runs, also while it starts and before it listens.

use std::fs::{File, TryLockError};
use std::io::{BufRead as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct Launch {
    pub args: Vec<String>,
    /// Where the launch ran, for its relative paths.
    pub cwd: PathBuf,
}

/// Sends `launch` to the app listening on `socket`; false when none listens there.
pub fn hand_off(socket: &Path, launch: &Launch) -> bool {
    let Ok(mut stream) = crate::local_socket::connect(socket) else { return false };
    let line = serde_json::to_string(launch).expect("a launch serializes");
    writeln!(stream, "{line}").is_ok()
}

const LOCK: &str = "instance.lock";

/// Makes this process the one app on the store under `root`, until it ends; false while another one is.
pub fn claim(root: &Path) -> bool {
    static HELD: OnceLock<File> = OnceLock::new();
    match lock(root) {
        Ok(Some(file)) => HELD.set(file).is_ok(),
        Ok(None) => false,
        // A store that cannot be written says so itself, and some network folders have no locks.
        Err(error) => {
            eprintln!("ade: no lock on {}: {error}", root.display());
            true
        }
    }
}

/// The locked file, empty; None while another holder has it.
fn lock(root: &Path) -> std::io::Result<Option<File>> {
    let file = File::options().create(true).truncate(false).write(true).open(root.join(LOCK))?;
    match file.try_lock() {
        Ok(()) => file.set_len(0).map(|()| Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(error)) => Err(error),
    }
}

/// Notes the port of an app that runs without a window, for a later launch of the window.
pub fn note_port(root: &Path, port: u16) -> std::io::Result<()> {
    std::fs::write(root.join(LOCK), port.to_string())
}

/// The port the running app serves without a window; None when it has one.
pub fn noted_port(root: &Path) -> Option<u16> {
    std::fs::read_to_string(root.join(LOCK)).ok()?.parse().ok()
}

/// Takes `socket` over and calls `launched` with each later launch, on a thread of its own.
pub fn listen(socket: &Path, launched: impl Fn(Launch) + Send + 'static) -> std::io::Result<()> {
    // A socket file left by a crash refuses connections, so `hand_off` found nobody and it is safe to replace.
    let _ = std::fs::remove_file(socket);
    let listener = crate::local_socket::bind(socket)?;
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut line = String::new();
            let read = stream.and_then(|stream| std::io::BufReader::new(stream).read_line(&mut line));
            match read.map_err(|error| error.to_string()).and_then(|_| serde_json::from_str(&line).map_err(|error| error.to_string())) {
                Ok(launch) => launched(launch),
                Err(error) => eprintln!("ade: a later launch: {error}"),
            }
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_holder_at_a_time_and_the_next_one_forgets_the_port_of_the_last() {
        let root = tempfile::tempdir().unwrap();
        let first = lock(root.path()).unwrap().unwrap();
        #[cfg(unix)]
        {
            note_port(root.path(), 4000).unwrap();
            assert_eq!(noted_port(root.path()), Some(4000));
        }
        assert!(lock(root.path()).unwrap().is_none());
        // Not `drop`: a child another test forks at this moment holds a copy of the file, and the lock with it.
        first.unlock().unwrap();
        let _second = lock(root.path()).unwrap().unwrap();
        assert_eq!(noted_port(root.path()), None);
    }
}
