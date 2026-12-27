//! The real shell of a device's terminal: the owner's login shell on a PTY, started the way the window's terminals
//! are (`term.rs`). A device never names a program: `LoginShell` is the only `Spawn` the app has, and it takes
//! none.

use std::io::Read;
#[cfg(unix)]
use std::io::Write;
use std::path::Path;
use std::sync::{Arc, Mutex};

use portable_pty::{ChildKiller, CommandBuilder, MasterPty, PtySize, native_pty_system};

use super::registry::{Control, Shell, Sink, Spawn};

pub struct LoginShell;

impl Spawn for LoginShell {
    fn spawn(&self, folder: &Path, cols: u16, rows: u16, sink: Sink) -> Result<Shell, String> {
        start(CommandBuilder::new_default_prog(), folder, cols, rows, sink)
    }
}

fn size(cols: u16, rows: u16) -> PtySize {
    PtySize { rows, cols, pixel_width: 0, pixel_height: 0 }
}

/// Starts `builder`'s program in `folder` on a new PTY. A thread reads what it writes into `sink`, and tells it how
/// the program ended after its last output.
fn start(mut builder: CommandBuilder, folder: &Path, cols: u16, rows: u16, sink: Sink) -> Result<Shell, String> {
    let pair = native_pty_system().openpty(size(cols, rows)).map_err(|error| error.to_string())?;
    builder.cwd(folder);
    builder.env("TERM", "xterm-256color");
    #[cfg(unix)]
    let (mut reader, input, stop) = ade_core::terminal::pty_io(&*pair.master).map_err(|error| error.to_string())?;
    #[cfg(unix)]
    let input: Box<dyn Write + Send> = Box::new(input);
    #[cfg(windows)]
    let mut reader = pair.master.try_clone_reader().map_err(|error| error.to_string())?;
    #[cfg(windows)]
    let input = pair.master.take_writer().map_err(|error| error.to_string())?;
    let mut child = ade_core::terminal::spawn_pty(&pair, builder)?;
    drop(pair.slave);
    let killer = child.clone_killer();
    let reaped = Arc::new(Mutex::new(false));
    // ConPTY keeps the output open until the pseudoconsole closes, so on Windows the read never ends at the exit.
    #[cfg(windows)]
    {
        let (sink, reaped) = (sink.clone(), reaped.clone());
        std::thread::spawn(move || {
            let how = how_it_ended(child.wait());
            *reaped.lock().unwrap() = true;
            sink.ended(how);
        });
    }
    #[cfg(unix)]
    let waits = reaped.clone();
    std::thread::spawn(move || {
        let mut buffer = vec![0; 64 * 1024];
        while let Ok(read) = reader.read(&mut buffer) {
            if read == 0 {
                break;
            }
            sink.output(&buffer[..read]);
        }
        drop(reader);
        #[cfg(unix)]
        {
            // From the wait on, the shell's process id may be another program's: no signal goes to it after this.
            *waits.lock().unwrap() = true;
            sink.ended(how_it_ended(child.wait()));
        }
    });
    Ok(Shell {
        input,
        control: Box::new(Master {
            master: pair.master,
            killer,
            reaped,
            #[cfg(unix)]
            _stop: stop,
        }),
    })
}

fn how_it_ended(status: std::io::Result<portable_pty::ExitStatus>) -> String {
    match status {
        Ok(status) => match status.signal() {
            Some(signal) => format!("Ended by {signal}."),
            None => format!("Exited with code {}.", status.exit_code()),
        },
        Err(error) => error.to_string(),
    }
}

/// The PTY master of a running shell, and its input end's way out.
struct Master {
    master: Box<dyn MasterPty + Send>,
    killer: Box<dyn ChildKiller + Send + Sync>,
    /// The shell was waited for, or is about to be.
    reaped: Arc<Mutex<bool>>,
    /// Dropped with the master, it wakes the reader out of an idle read.
    #[cfg(unix)]
    _stop: std::os::unix::net::UnixStream,
}

impl Control for Master {
    fn resize(&mut self, cols: u16, rows: u16) -> Result<(), String> {
        self.master.resize(size(cols, rows)).map_err(|error| error.to_string())
    }
}

impl Drop for Master {
    /// Dropping the master hangs the shell up once every descriptor of it is closed, and the thread that types may
    /// hold one in a write the program does not take. The signal does not wait for that. It is sent with the lock
    /// held, so the reader cannot reap the shell, and free its process id, in between.
    fn drop(&mut self) {
        let reaped = self.reaped.lock().unwrap();
        if !*reaped {
            let _ = self.killer.kill();
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::time::{Duration, Instant};

    use super::super::policy::{Gone, Refusal};
    use super::super::registry::{Follower, Owner, Registry, Step};
    use super::*;

    const PHONE: Owner<'static> = Owner { id: "phone", label: "Phone" };
    const SOON: Duration = Duration::from_secs(20);

    /// `/bin/sh` in place of the login shell, so the test does not depend on whose shell it is.
    struct Sh;

    impl Spawn for Sh {
        fn spawn(&self, folder: &Path, cols: u16, rows: u16, sink: Sink) -> Result<Shell, String> {
            start(CommandBuilder::new("/bin/sh"), folder, cols, rows, sink)
        }
    }

    fn registry(spawn: Arc<dyn Spawn>) -> Registry {
        let ids = std::sync::atomic::AtomicU64::new(1);
        Registry::new(spawn, Arc::new(|| 0), Arc::new(move || Ok(format!("{:032x}", ids.fetch_add(1, std::sync::atomic::Ordering::SeqCst)))), Arc::new(|| {}))
    }

    /// Reads the stream until its output holds `mark`, and gives everything read.
    fn read_until(follower: &mut Follower, mark: &str) -> String {
        let until = Instant::now() + SOON;
        let mut text = String::new();
        while !text.contains(mark) {
            assert!(Instant::now() < until, "no {mark:?} in {text:?}");
            if let Step::Output { bytes, .. } = follower.next(Duration::from_millis(200)) {
                text.push_str(&String::from_utf8_lossy(&bytes));
            }
        }
        text
    }

    fn gone(pid: &str) -> bool {
        !std::process::Command::new("kill").args(["-0", pid]).stderr(std::process::Stdio::null()).status().unwrap().success()
    }

    fn eventually(what: &str, done: impl Fn() -> bool) {
        let until = Instant::now() + SOON;
        while !done() {
            assert!(Instant::now() < until, "{what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn a_real_shell_runs_what_is_typed_in_the_sessions_folder_and_says_how_it_ended() {
        let folder = tempfile::tempdir().unwrap();
        let registry = registry(Arc::new(Sh));
        let terminal = registry.open(PHONE, "open", folder.path(), 80, 24).unwrap().terminal;
        let (mut follower, hello) = registry.follow("phone", &terminal, None).unwrap();
        assert_eq!((hello.status, hello.cols, hello.rows), ("running", 80, 24));
        // The echo of what is typed holds `%s`; only the program's own output holds the sum.
        registry.write("phone", &terminal, b"pwd; printf 'sum-%s\\n' $((40+2))\r").unwrap();
        let shown = read_until(&mut follower, "sum-42");
        assert!(shown.contains(folder.path().file_name().unwrap().to_str().unwrap()), "{shown}");
        registry.write("phone", &terminal, b"exit 3\r").unwrap();
        let until = Instant::now() + SOON;
        loop {
            assert!(Instant::now() < until, "the shell did not end");
            if let Step::Exited { how, .. } = follower.next(Duration::from_millis(200)) {
                assert_eq!(how, "Exited with code 3.");
                break;
            }
        }
        assert_eq!(registry.write("phone", &terminal, b"ls\r"), Err(Refusal::Over));
        assert_eq!(registry.list("phone", "open")[0].how.as_deref(), Some("Exited with code 3."));
    }

    #[test]
    fn a_resize_reaches_the_program() {
        let folder = tempfile::tempdir().unwrap();
        let registry = registry(Arc::new(Sh));
        let terminal = registry.open(PHONE, "open", folder.path(), 80, 24).unwrap().terminal;
        let (mut follower, _) = registry.follow("phone", &terminal, None).unwrap();
        // Keep the same foreground command across the resize. An interactive shell can restore
        // its saved terminal settings while drawing the next prompt.
        let probe = b"printf 'was-%s\\n' \"$(stty size)\"; read -r line && printf 'now-%s\\n' \"$(stty size)\"\r";
        registry.write("phone", &terminal, probe).unwrap();
        assert!(read_until(&mut follower, "was-24 80").contains("was-24 80"));
        registry.resize("phone", &terminal, 100, 30).unwrap();
        registry.write("phone", &terminal, b"continue\r").unwrap();
        assert!(read_until(&mut follower, "now-30 100").contains("now-30 100"));
    }

    #[test]
    fn closing_and_revoking_hang_up_the_shell_and_what_runs_in_it() {
        for revoked in [false, true] {
            let folder = tempfile::tempdir().unwrap();
            let registry = registry(Arc::new(Sh));
            let terminal = registry.open(PHONE, "open", folder.path(), 80, 24).unwrap().terminal;
            let (mut follower, _) = registry.follow("phone", &terminal, None).unwrap();
            registry.write("phone", &terminal, b"printf 'shell-%s-\\n' $$; sleep 600\r").unwrap();
            let shown = read_until(&mut follower, "-\r\n");
            let pid = shown.rsplit_once("shell-").unwrap().1.split('-').next().unwrap().to_string();
            assert!(pid.parse::<u32>().is_ok() && !gone(&pid), "{shown}");
            if revoked {
                assert_eq!(registry.drop_client("phone", Gone::Revoked), 1);
            } else {
                registry.close("phone", &terminal).unwrap();
            }
            let step = follower.next(SOON);
            assert_eq!(step, Step::Closed(if revoked { Gone::Revoked } else { Gone::Closed }));
            eventually("the shell is gone", || gone(&pid));
        }
    }

    #[test]
    fn a_shell_that_cannot_start_is_said_so() {
        struct Nothing;
        impl Spawn for Nothing {
            fn spawn(&self, folder: &Path, cols: u16, rows: u16, sink: Sink) -> Result<Shell, String> {
                start(CommandBuilder::new("/nonexistent/shell-of-nobody"), folder, cols, rows, sink)
            }
        }
        let folder = tempfile::tempdir().unwrap();
        let registry = registry(Arc::new(Nothing));
        let refused = registry.open(PHONE, "open", folder.path(), 80, 24).unwrap_err();
        assert!(matches!(refused, Refusal::Unavailable(_)), "{refused:?}");
        assert!(registry.view().is_empty());
    }

    #[test]
    fn the_login_shell_starts_and_is_hung_up() {
        let folder = tempfile::tempdir().unwrap();
        let registry = registry(Arc::new(LoginShell));
        let terminal = registry.open(PHONE, "open", folder.path(), 80, 24).unwrap().terminal;
        assert_eq!(registry.list("phone", "open")[0].status, "running");
        let (mut follower, _) = registry.follow("phone", &terminal, None).unwrap();
        registry.close("phone", &terminal).unwrap();
        assert_eq!(follower.next(SOON), Step::Closed(Gone::Closed));
    }
}
