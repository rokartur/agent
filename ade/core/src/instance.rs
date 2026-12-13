//! One app per user: a later launch hands its arguments to the running one over a socket and exits.

use std::io::{BufRead as _, Write as _};
use std::path::{Path, PathBuf};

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

/// Takes `socket` over and calls `launched` with each later launch, on a thread of its own.
// shortcut: two first launches in the same instant both bind and the later one wins the socket; CEF's own profile lock
// still stops the second window, add a lock file if that race shows up.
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
    fn a_later_launch_reaches_the_running_one() {
        let socket = std::env::temp_dir().join(format!("ade-499-instance-{}.sock", std::process::id()));
        let launch = || Launch { args: vec!["agent://new?prompt=hi".into()], cwd: "/tmp".into() };
        assert!(!hand_off(&socket, &launch()), "nobody listens yet");
        let (sender, received) = std::sync::mpsc::channel();
        listen(&socket, move |launch| sender.send(launch).unwrap()).unwrap();
        assert!(hand_off(&socket, &launch()));
        assert_eq!(received.recv_timeout(std::time::Duration::from_secs(5)).unwrap(), launch());
        let _ = std::fs::remove_file(&socket);
    }
}
