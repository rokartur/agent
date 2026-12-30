//! Child processes the welcome page starts (installers, sign-ins, the GitHub CLI) run in a process group of their own,
//! so stopping one stops what it started too, and a quit stops every group still running.

use std::ops::{Deref, DerefMut};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How long a stopped process may take to exit before it is killed.
#[cfg(unix)]
const STOP_GRACE: Duration = Duration::from_secs(3);

/// The groups running now. Their own process group keeps them from the signals a quit sends Agent's, so the quit
/// stops them itself.
static RUNNING: Mutex<Vec<u32>> = Mutex::new(Vec::new());

/// A child that leads a process group of its own, listed in `RUNNING` while the value lives. Whoever holds it stops
/// or reaps it before dropping it.
pub struct Group(Child);

impl Deref for Group {
    type Target = Child;
    fn deref(&self) -> &Child {
        &self.0
    }
}

impl DerefMut for Group {
    fn deref_mut(&mut self) -> &mut Child {
        &mut self.0
    }
}

impl Drop for Group {
    fn drop(&mut self) {
        let id = self.0.id();
        RUNNING.lock().unwrap().retain(|running| *running != id);
    }
}

/// Starts `command` in a new process group.
pub fn spawn(command: &mut Command) -> std::io::Result<Group> {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    // Listed under the lock it spawns under: a quit in between still finds it.
    let mut running = RUNNING.lock().unwrap();
    let child = command.spawn()?;
    running.push(child.id());
    Ok(Group(child))
}

/// Asks every group still running to stop, without waiting for any: Agent is quitting.
pub fn terminate_all() {
    let groups = RUNNING.lock().unwrap().clone();
    terminate(&groups);
}

fn terminate(groups: &[u32]) {
    for group in groups {
        #[cfg(unix)]
        signal(*group, "TERM");
        #[cfg(windows)]
        let _ = Command::new("taskkill").args(["/T", "/F", "/PID", &group.to_string()]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    }
}

/// Stops `child` and its process group: a polite signal, then a kill once `STOP_GRACE` has passed.
pub fn stop(child: &mut Child) {
    #[cfg(unix)]
    {
        let group = child.id();
        signal(group, "TERM");
        let deadline = Instant::now() + STOP_GRACE;
        while Instant::now() < deadline && matches!(child.try_wait(), Ok(None)) {
            std::thread::sleep(Duration::from_millis(50));
        }
        // What the group started may outlive its leader.
        signal(group, "KILL");
    }
    #[cfg(windows)]
    {
        let _ = Command::new("taskkill").args(["/T", "/F", "/PID", &child.id().to_string()]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(unix)]
fn signal(group: u32, name: &str) {
    let _ = Command::new("/bin/kill").args([format!("-{name}"), "--".into(), format!("-{group}")]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
}

/// Waits for `child` up to `limit`; None when it is still running then.
pub fn wait_for(child: &mut Child, limit: Duration) -> Option<std::process::ExitStatus> {
    let deadline = Instant::now() + limit;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(50)),
            _ => return None,
        }
    }
}

/// `text` without terminal escape sequences (CSI and OSC) and with only what a carriage return left last on its line.
pub fn plain_line(text: &str) -> String {
    let text = text.rsplit('\r').find(|part| !part.is_empty()).unwrap_or("");
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(char) = chars.next() {
        if char != '\u{1b}' {
            out.push(char);
            continue;
        }
        match chars.peek() {
            Some('[') => {
                chars.next();
                // Parameters and intermediates, then one final byte in @..~.
                for next in chars.by_ref() {
                    if ('@'..='~').contains(&next) {
                        break;
                    }
                }
            }
            Some(']') => {
                chars.next();
                while let Some(next) = chars.next() {
                    if next == '\u{7}' {
                        break;
                    }
                    if next == '\u{1b}' && chars.peek() == Some(&'\\') {
                        chars.next();
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    out
}
