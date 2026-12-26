//! portable-pty uses pre_exec to call setsid and TIOCSCTTY. In a CEF process, fork can
//! deadlock in Apple's XPC handlers before pre_exec runs. Start a clean copy of the
//! executable with posix_spawn, set up its controlling terminal there, then exec in place.

use std::ffi::{OsStr, OsString};
use std::fs::{File, OpenOptions};
use std::io::{self, IsTerminal, Read, Write};
use std::net::Shutdown;
use std::os::fd::{AsFd, AsRawFd, OwnedFd};
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use portable_pty::{CommandBuilder, MasterPty, PtyPair};
use serde::{Deserialize, Serialize};

const HELPER: &str = "--ade-pty-child";
const TIMEOUT: Duration = Duration::from_secs(10);
static REGISTERED: AtomicBool = AtomicBool::new(false);

/// Call before initializing the window or handing off arguments to an existing instance.
pub fn prepare_pty() {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() == Some(OsStr::new(HELPER)) {
        if args.next().is_none() {
            run_child();
        }
        std::process::exit(127);
    }
    REGISTERED.store(true, Ordering::Release);
}

pub(super) fn registered() -> bool {
    REGISTERED.load(Ordering::Acquire)
}

// Keep arguments and environment out of the helper's command line and startup
// environment. In particular a terminal program can have its own --type= option.
#[derive(Serialize, Deserialize)]
struct Program {
    shell: String,
    args: Vec<OsString>,
    dir: PathBuf,
    env: Vec<(String, String)>,
}

pub(super) fn open_slave(master: &dyn MasterPty) -> io::Result<File> {
    let slave = master.tty_name().ok_or_else(|| io::Error::other("Missing PTY device name"))?;
    OpenOptions::new().read(true).write(true).custom_flags(libc::O_NOCTTY).open(slave)
}

pub(super) fn spawn(pair: &PtyPair, mut builder: CommandBuilder) -> io::Result<Child> {
    let tty = open_slave(&*pair.master)?;
    let dir = builder.get_cwd().map(PathBuf::from).filter(|dir| dir.is_dir()).or_else(|| builder.get_env("HOME").map(PathBuf::from)).or_else(std::env::home_dir).unwrap_or_else(|| PathBuf::from("/"));
    let program = Program {
        shell: builder.get_shell(),
        args: std::mem::take(builder.get_argv_mut()),
        dir,
        env: builder.iter_extra_env_as_str().map(|(key, value)| (key.to_owned(), value.to_owned())).collect(),
    };
    let request = serde_json::to_vec(&program)?;
    let (mut control, peer) = UnixStream::pair()?;
    control.set_read_timeout(Some(TIMEOUT))?;
    control.set_write_timeout(Some(TIMEOUT))?;
    let mut helper = Command::new(std::env::current_exe()?);
    #[cfg(not(test))]
    helper.arg(HELPER);
    #[cfg(test)]
    helper.args(["--exact", tests::TEST, "--nocapture"]).env(tests::ROLE, "child");
    crate::prepare_spawn();
    let mut child = helper.stdin(OwnedFd::from(peer)).stdout(Stdio::null()).stderr(tty).spawn()?;
    // Drop Command's copy of the socket before waiting for EOF.
    drop(helper);
    if let Err(error) = launch(&mut control, &request) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(error);
    }
    Ok(child)
}

fn launch(control: &mut UnixStream, request: &[u8]) -> io::Result<()> {
    control.write_all(request)?;
    control.shutdown(Shutdown::Write)?;
    let mut result = Vec::new();
    control.read_to_end(&mut result)?;
    match result.as_slice() {
        // The helper marks readiness and exec closes the socket. An exec error follows the marker.
        [0] => Ok(()),
        [] => Err(io::Error::other("The terminal helper stopped before starting the program")),
        bytes => Err(io::Error::other(String::from_utf8_lossy(bytes.strip_prefix(&[0]).unwrap_or(bytes)).trim().to_owned())),
    }
}

fn run_child() -> ! {
    // Neither command-line arguments nor ordinary stdin can launch a terminal command.
    // Only the app's unnamed socket pair and a PTY on stderr make up a valid request.
    if io::stderr().is_terminal()
        && let Ok(fd) = io::stdin().as_fd().try_clone_to_owned()
    {
        let mut control = UnixStream::from(fd);
        if from_parent(&control)
            && let Err(error) = start_program(&mut control)
        {
            let _ = writeln!(control, "{error}");
        }
    }
    std::process::exit(127);
}

fn from_parent(control: &UnixStream) -> bool {
    let mut pid: libc::pid_t = 0;
    let mut len = size_of_val(&pid) as libc::socklen_t;
    // SAFETY: LOCAL_PEERPID writes one pid_t into the buffer of the supplied size.
    // A socketpair records the creating process as the peer at both ends.
    control.local_addr().is_ok_and(|addr| addr.is_unnamed())
        && unsafe { libc::getsockopt(control.as_raw_fd(), libc::SOL_LOCAL, libc::LOCAL_PEERPID, (&raw mut pid).cast(), &mut len) == 0 && pid == libc::getppid() }
}

fn start_program(control: &mut UnixStream) -> io::Result<()> {
    control.set_read_timeout(Some(TIMEOUT))?;
    let mut request = Vec::new();
    control.read_to_end(&mut request)?;
    let program: Program = serde_json::from_slice(&request)?;
    let mut command = match program.args.split_first() {
        Some((exe, args)) => {
            let mut command = Command::new(exe);
            command.args(args);
            command
        }
        None => {
            let mut command = Command::new(&program.shell);
            let name = program.shell.rsplit('/').next().unwrap_or(&program.shell);
            command.arg0(format!("-{name}"));
            command
        }
    };
    command.current_dir(program.dir).env("SHELL", program.shell).envs(program.env);
    // SAFETY: this is the dedicated child. Descriptor 2 is the open slave. The
    // control socket is a separate close-on-exec duplicate above standard I/O.
    unsafe {
        if libc::setsid() == -1 || libc::ioctl(2, libc::TIOCSCTTY.into(), 0) == -1 || libc::dup2(2, 0) == -1 || libc::dup2(2, 1) == -1 {
            return Err(io::Error::last_os_error());
        }
        for signal in [libc::SIGCHLD, libc::SIGHUP, libc::SIGINT, libc::SIGQUIT, libc::SIGTERM, libc::SIGALRM] {
            if libc::signal(signal, libc::SIG_DFL) == libc::SIG_ERR {
                return Err(io::Error::last_os_error());
            }
        }
        let mut empty = 0;
        if libc::sigemptyset(&mut empty) != 0 || libc::sigprocmask(libc::SIG_SETMASK, &empty, std::ptr::null_mut()) != 0 {
            return Err(io::Error::last_os_error());
        }
    }
    crate::prepare_spawn();
    control.write_all(&[0])?;
    Err(command.exec())
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::os::unix::net::UnixStream;
    use std::process::{Command, Stdio};
    use std::sync::atomic::{AtomicUsize, Ordering};

    use portable_pty::{CommandBuilder, PtySize, native_pty_system};

    use crate::terminal::spawn_pty;

    pub(super) const TEST: &str = "terminal::macos::tests::a_pty_has_job_control_and_resizes_without_forking_the_window";
    pub(super) const ROLE: &str = "ADE_PTY_TEST_ROLE";
    static FORKS: AtomicUsize = AtomicUsize::new(0);

    unsafe extern "C" fn count_fork() {
        FORKS.fetch_add(1, Ordering::Relaxed);
    }

    #[test]
    fn a_pty_has_job_control_and_resizes_without_forking_the_window() {
        if std::env::var(ROLE).as_deref() == Ok("child") {
            super::run_child();
        }
        // atfork handlers are process-wide and cannot be removed. Isolate this probe from parallel tests.
        if std::env::var_os(ROLE).is_none() {
            let result = Command::new(std::env::current_exe().unwrap()).args(["--exact", TEST, "--nocapture"]).env(ROLE, "parent").output().unwrap();
            assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
            assert!(String::from_utf8_lossy(&result.stdout).contains("1 passed"));
            return;
        }
        super::prepare_pty();
        // SAFETY: count_fork has static lifetime and performs just a lock-free atomic increment.
        assert_eq!(unsafe { libc::pthread_atfork(Some(count_fork), None, None) }, 0);
        let pair = native_pty_system().openpty(PtySize::default()).unwrap();
        let mut builder = CommandBuilder::new("sh");
        builder.env("MARKER", "from environment");
        builder.args([
            "-c",
            r#"test -t 0 && test -t 1 && test -t 2 && : </dev/tty && stty -echo || exit 17
printf '%s %s\n' "$MARKER" "$1"
read -r line && stty size
exit 19"#,
            "sh",
            "--type=not-a-cef-argument",
        ]);
        let (mut probe, peer) = UnixStream::pair().unwrap();
        probe.set_read_timeout(Some(std::time::Duration::from_secs(2))).unwrap();
        // SAFETY: dup returns a new descriptor with CLOEXEC clear, like a socket opened by CEF.
        let raw = unsafe { libc::dup(peer.as_raw_fd()) };
        assert!(raw >= 0);
        // SAFETY: raw is the new descriptor, owned here exactly once.
        let inherited = unsafe { OwnedFd::from_raw_fd(raw) };
        drop(peer);
        let mut child = spawn_pty(&pair, builder).unwrap();
        drop(inherited);
        assert_eq!(probe.read(&mut [0]).unwrap(), 0, "the running PTY must not keep CEF sockets alive");
        drop(pair.slave);
        let pid = child.process_id().unwrap() as libc::pid_t;
        let mut reader = BufReader::new(pair.master.try_clone_reader().unwrap());
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        assert_eq!(line.trim(), "from environment --type=not-a-cef-argument");
        // SAFETY: pid belongs to our child, which is waiting for input.
        assert_eq!(unsafe { libc::getsid(pid) }, pid);
        assert_eq!(pair.master.process_group_leader(), Some(pid));
        pair.master.resize(PtySize { rows: 31, cols: 107, ..PtySize::default() }).unwrap();
        pair.master.take_writer().unwrap().write_all(b"continue\n").unwrap();
        line.clear();
        reader.read_line(&mut line).unwrap();
        assert_eq!(line.trim(), "31 107");
        assert_eq!(child.wait().unwrap().exit_code(), 19);
        // SAFETY: this is a nonblocking query for the child we just reaped.
        assert_eq!(unsafe { libc::waitpid(pid, std::ptr::null_mut(), libc::WNOHANG) }, -1);
        assert_eq!(std::io::Error::last_os_error().raw_os_error(), Some(libc::ECHILD));
        assert_eq!(FORKS.load(Ordering::Relaxed), 0, "the application ran an atfork handler");
    }

    #[test]
    fn the_default_shell_is_a_login_shell_in_the_selected_directory() {
        let home = std::env::temp_dir().join(format!("ade-t3-pty-{}", std::process::id()));
        std::fs::create_dir(&home).unwrap();
        let pair = native_pty_system().openpty(PtySize::default()).unwrap();
        let mut builder = CommandBuilder::new_default_prog();
        builder.cwd(&home);
        builder.env("HOME", &home);
        builder.env("SHELL", "/bin/sh");
        builder.env("TERM", "xterm-256color");
        let mut child = super::spawn(&pair, builder).unwrap();
        drop(pair.slave);
        let mut writer = pair.master.take_writer().unwrap();
        writer
            .write_all(
                br#"test "$0" = -sh && test "$TERM" = xterm-256color && test . -ef "$HOME" && exit 23 || exit 29
"#,
            )
            .unwrap();
        // Darwin drains outstanding terminal output as the shell exits.
        std::io::copy(&mut pair.master.try_clone_reader().unwrap(), &mut std::io::sink()).unwrap();
        let status = child.wait().unwrap();
        std::fs::remove_dir_all(&home).unwrap();
        assert_eq!(status.code(), Some(23));
    }

    #[test]
    fn an_exec_error_reaches_the_caller_before_a_terminal_is_returned() {
        let pair = native_pty_system().openpty(PtySize::default()).unwrap();
        let error = super::spawn(&pair, CommandBuilder::new("/no-such-ade-test-program")).unwrap_err();
        assert!(error.to_string().contains("os error 2"), "{error}");
    }

    #[test]
    fn a_terminal_on_its_own_cannot_invoke_the_helper() {
        let pair = native_pty_system().openpty(PtySize::default()).unwrap();
        let tty = std::fs::OpenOptions::new().write(true).open(pair.master.tty_name().unwrap()).unwrap();
        let status = Command::new(std::env::current_exe().unwrap()).args(["--exact", TEST, "--nocapture"]).env(ROLE, "child").stdin(Stdio::null()).stdout(Stdio::null()).stderr(tty).status().unwrap();
        assert_eq!(status.code(), Some(127));
    }
}
