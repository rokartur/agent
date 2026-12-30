mod runner;
pub use runner::Shell;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;
#[cfg(any(windows, test))]
mod windows_tools;

#[cfg(unix)]
pub use unix::*;
#[cfg(windows)]
pub use windows::*;

use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

pub const SIGHUP: i32 = 1;
pub const SIGKILL: i32 = 9;
pub const SIGTERM: i32 = 15;

/// Set on every child, so a shell it starts interactively (`bash -i`, a tmux pane) keeps out of the user's history.
/// fish saves nothing when `fish_history` is empty; macOS' /etc/zshrc resets HISTFILE, so a zsh there still writes.
const NO_HISTORY: [(&str, &str); 2] = [("HISTFILE", "/dev/null"), ("fish_history", "")];

/// Runs a `command(..)` with stdout and stderr captured. Past `timeout` its group is killed and the result is None.
pub fn output_within(command: &mut Command, timeout: Duration) -> std::io::Result<Option<Output>> {
    let mut child = command.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    // Read while it runs: a child writing more than a pipe buffer (64 KiB) would otherwise block until the timeout.
    let stdout = read_in_background(child.stdout.take());
    let stderr = read_in_background(child.stderr.take());
    let Some(status) = wait_within(&mut child, timeout)? else { return Ok(None) };
    // A background child (`sleep 5 &`) keeps the pipes open, so the readers would wait for it. Killing the group
    // closes them on Unix; Windows' taskkill finds no tree under an exited parent, so there a grace period ends the wait.
    #[cfg(unix)]
    signal_group(child.id(), SIGKILL);
    let drained_by = cfg!(windows).then(|| Instant::now() + Duration::from_secs(1));
    Ok(Some(Output { status, stdout: collect(&stdout, drained_by), stderr: collect(&stderr, drained_by) }))
}

/// Waits for a `command(..)` child. Past `timeout` its group is killed and the result is None.
pub fn wait_within(child: &mut Child, timeout: Duration) -> std::io::Result<Option<ExitStatus>> {
    wait_unless(child, timeout, &AtomicBool::new(false))
}

/// `wait_within` that also kills the group and returns None once `stop` is set.
pub fn wait_unless(child: &mut Child, timeout: Duration, stop: &AtomicBool) -> std::io::Result<Option<ExitStatus>> {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(Some(status));
        }
        if stop.load(Ordering::Relaxed) || Instant::now() > deadline {
            signal_group(child.id(), SIGKILL);
            child.wait()?;
            return Ok(None);
        }
        // Short poll: callers such as the rtk rewrite sit on the bash tool's path.
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn read_in_background(pipe: Option<impl std::io::Read + Send + 'static>) -> mpsc::Receiver<Vec<u8>> {
    let mut pipe = pipe.expect("piped above");
    let (send, chunks) = mpsc::channel();
    std::thread::spawn(move || {
        let mut chunk = [0; 8192];
        // A read error ends the capture early; the caller still gets the exit status and what arrived.
        loop {
            let read = match pipe.read(&mut chunk) {
                Ok(0) => break,
                Ok(read) => read,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            };
            if send.send(chunk[..read].to_vec()).is_err() {
                break;
            }
        }
    });
    chunks
}

/// What a reader sent until its pipe closed or `deadline`, if any, passed.
fn collect(chunks: &mpsc::Receiver<Vec<u8>>, deadline: Option<Instant>) -> Vec<u8> {
    let Some(deadline) = deadline else { return chunks.iter().flatten().collect() };
    let mut bytes = Vec::new();
    while let Ok(chunk) = chunks.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
        bytes.extend(chunk);
    }
    bytes
}

/// `std::fs::canonicalize` without the `\\?\` prefix Windows adds, which git, shells and path comparisons do not expect.
#[allow(clippy::disallowed_methods)]
pub fn canonicalize(path: impl AsRef<std::path::Path>) -> std::io::Result<std::path::PathBuf> {
    let path = std::fs::canonicalize(path)?;
    #[cfg(windows)]
    if let Some(std::path::Component::Prefix(prefix)) = path.components().next() {
        use std::path::Prefix;
        let mut root = std::ffi::OsString::new();
        match prefix.kind() {
            Prefix::VerbatimDisk(drive) => root.push(format!(r"{}:\", drive as char)),
            Prefix::VerbatimUNC(server, share) => {
                for part in [r"\\".as_ref(), server, r"\".as_ref(), share, r"\".as_ref()] {
                    root.push(part);
                }
            }
            _ => return Ok(path),
        }
        let mut local = std::path::PathBuf::from(root);
        local.extend(path.components().skip(1));
        return Ok(local);
    }
    Ok(path)
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).expect("clock is after 1970").as_millis() as u64
}

/// `unix` seconds in the local time zone.
pub fn local_time(unix: u64) -> libc::tm {
    let time = unix as libc::time_t;
    // SAFETY: localtime_r and localtime_s only write the `tm` we own; a zeroed tm is a valid value of that C struct.
    unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        #[cfg(unix)]
        assert!(!libc::localtime_r(&time, &mut tm).is_null(), "localtime_r converts {unix}");
        #[cfg(windows)]
        assert_eq!(libc::localtime_s(&mut tm, &time), 0, "localtime_s converts {unix}");
        tm
    }
}

pub fn base36(mut n: u64) -> String {
    let mut digits = Vec::new();
    loop {
        digits.push(char::from_digit((n % 36) as u32, 36).expect("digit is below 36"));
        n /= 36;
        if n == 0 {
            break;
        }
    }
    digits.iter().rev().collect()
}

/// The file this program runs from. An update may have replaced it since the start, which Linux says by naming it
/// `<path> (deleted)`; the path itself then holds the new release.
pub fn own_program() -> Result<std::path::PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| format!("Cannot find the agent binary: {e}"))?;
    Ok(exe.to_str().and_then(|path| path.strip_suffix(" (deleted)")).map_or(exe.clone(), Into::into))
}

pub fn hash(text: &str) -> String {
    let digest = ring::digest::digest(&ring::digest::SHA256, text.as_bytes());
    let hex: String = digest.as_ref().iter().map(|b| format!("{b:02x}")).collect();
    format!("sha256:{hex}")
}

/// Whether Blood's bgrep, bfd, bdu, bjq and bawk stand in for rg, fd, du, jq and awk. Read for each command, so a change
/// in the settings holds for the next one.
pub fn blood() -> bool {
    std::env::var_os("BLOOD_SHIM_OFF").as_deref() != Some(std::ffi::OsStr::new("1")) && crate::home().and_then(|home| crate::settings::load(&home)).map_or(true, |settings| settings.blood)
}

/// Scope the installer-managed replacements to Agent's search and shell tools.
pub fn tool_command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let program = program.as_ref();
    // The rg call is the retry after bgrep failed. Never route it back to Blood.
    with_tools(command(program), program != "rg" && blood())
}

/// `cmd` with this program's own tools at the end of its PATH, and Blood's shims in front with `blood`.
pub fn with_tools(mut cmd: Command, blood: bool) -> Command {
    if let Some(path) = std::env::var_os("PATH").and_then(|path| path_with_tools(&path, blood)) {
        cmd.env("PATH", path);
    }
    cmd
}

pub fn path_with_tools(path: &std::ffi::OsStr, blood: bool) -> Option<std::ffi::OsString> {
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    tool_path(own_tools().as_deref(), home.as_deref(), path, blood)
}

/// ADE has its tools in `tools`, in Agent.app among the resources: codesign takes a script beside the program for code.
/// The CLI's installer puts them beside the program.
fn own_tools() -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let beside = exe.parent()?;
    let packaged = [beside.join("tools"), beside.with_file_name("Resources").join("tools")];
    Some(packaged.into_iter().find(|dir| dir.is_dir()).unwrap_or_else(|| beside.into()))
}

fn tool_path(own: Option<&std::path::Path>, home: Option<&std::path::Path>, path: &std::ffi::OsStr, blood: bool) -> Option<std::ffi::OsString> {
    let mut paths = Vec::new();
    if let Some(root) = own.map(|dir| dir.join(".agent-blood")) {
        for dir in [root.join("shims"), root.join("bin")] {
            if dir.is_dir() {
                paths.push(dir);
            }
        }
    }
    if let Some(home) = home {
        let shims = home.join(".blood/shims");
        if shims.is_absolute() && shims.is_dir() {
            paths.push(shims);
        }
    }
    let managed = paths.len();
    for dir in std::env::split_paths(path) {
        if !paths[..managed].contains(&dir) {
            paths.push(dir);
        }
    }
    if !blood {
        paths.drain(..managed);
    }
    #[cfg(target_os = "macos")]
    {
        let brew = std::path::PathBuf::from("/opt/homebrew/bin");
        if !paths.contains(&brew) && brew.is_dir() {
            paths.push(brew);
        }
    }
    // Last, so the user's own rg or fd comes first.
    if let Some(own) = own.map(std::path::Path::to_path_buf)
        && !paths.contains(&own)
    {
        paths.push(own);
    }
    std::env::join_paths(paths).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_child_gets_no_variable_meant_for_its_parent_alone() {
        let removed: Vec<_> = command("true").get_envs().filter(|(_, value)| value.is_none()).map(|(name, _)| name.to_owned()).collect();
        assert!(removed.contains(&crate::acp::SESSION_ENV.into()) && removed.contains(&crate::mcp::CLIENT_SERVERS_ENV.into()), "{removed:?}");
    }

    #[test]
    fn installed_finds_only_executables_on_path() {
        assert!(installed("git"));
        assert!(!installed("agent-no-such-binary"));
    }

    #[test]
    #[cfg(windows)]
    fn an_owner_only_file_is_new_writable_and_replaces_another() {
        use std::io::Write;
        let dir = std::env::temp_dir().join(format!("agent-owner-only-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (path, temp) = (dir.join("kept.txt"), dir.join("pending"));
        std::fs::write(&path, "before").unwrap();
        let mut file = create_owner_only(&temp).unwrap();
        file.write_all(b"after").unwrap();
        drop(file);
        assert_eq!(create_owner_only(&temp).unwrap_err().kind(), std::io::ErrorKind::AlreadyExists);
        let access = |path: &std::path::Path| String::from_utf8_lossy(&command("icacls").arg(path).output().unwrap().stdout).into_owned();
        assert!(!access(&temp).contains("(I)"), "{}", access(&temp));
        replace_with(&path, &temp).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "after");
        assert!(access(&path).contains("(I)"), "{}", access(&path));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn private_dir_refuses_a_file_in_its_place() {
        let path = std::env::temp_dir().join(format!("agent-private-file-{}", std::process::id()));
        std::fs::write(&path, "").unwrap();
        let refused = private_dir(&path);
        std::fs::remove_file(&path).unwrap();
        assert!(refused.unwrap_err().contains("not a private directory"));
    }

    #[test]
    #[cfg(unix)]
    fn private_dir_refuses_an_existing_shared_directory() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("agent-private-{}", std::process::id()));
        private_dir(&dir).unwrap();
        private_dir(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        let shared = private_dir(&dir);
        std::fs::remove_dir(&dir).unwrap();
        assert!(shared.unwrap_err().contains("not a private directory"));
    }

    #[test]
    fn output_within_returns_the_output_or_kills_a_late_command() {
        let sh = || command(shell("sh").unwrap());
        let output = output_within(sh().args(["-c", "echo hi"]), Duration::from_secs(5)).unwrap().unwrap();
        assert_eq!(output.stdout, b"hi\n");
        let started = Instant::now();
        assert!(output_within(sh().args(["-c", "sleep 5; echo late"]), Duration::from_millis(100)).unwrap().is_none());
        assert!(started.elapsed() < Duration::from_secs(2));
        let started = Instant::now();
        let output = output_within(sh().args(["-c", "echo hi; sleep 5 &"]), Duration::from_secs(5)).unwrap().unwrap();
        assert_eq!(output.stdout, b"hi\n");
        assert!(started.elapsed() < Duration::from_secs(3), "a leftover child holding the pipe was waited for");
        let output = output_within(sh().args(["-c", "head -c 200000 /dev/zero"]), Duration::from_secs(5)).unwrap().expect("more than a pipe buffer is read while it runs");
        assert_eq!(output.stdout.len(), 200_000);
    }

    #[test]
    #[cfg(unix)]
    fn an_interactive_shell_writes_no_history() {
        let home = std::env::temp_dir().join(format!("agent-history-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        let mut child = command(shell("bash").unwrap()).args(["--norc", "-i"]).env("HOME", &home).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
        std::io::Write::write_all(&mut child.stdin.take().unwrap(), b"echo secret\nexit\n").unwrap();
        child.wait().unwrap();
        let written = home.join(".bash_history").exists();
        std::fs::remove_dir_all(&home).unwrap();
        assert!(!written, "bash -i saved its history");
    }

    #[test]
    #[cfg(windows)]
    fn canonicalize_drops_the_verbatim_prefix() {
        let path = canonicalize(std::env::temp_dir()).unwrap();
        assert!(!path.to_string_lossy().starts_with(r"\\?\"), "{}", path.display());
        assert!(path.is_dir());
    }

    #[test]
    fn wait_unreaped_reports_the_exit_and_leaves_the_child_to_reap() {
        let mut scripts = vec!["exit 3"];
        if cfg!(unix) {
            scripts.push("kill -9 $$");
        }
        for script in scripts {
            let mut child = command(shell("sh").unwrap()).args(["-c", script]).spawn().unwrap();
            let unreaped = wait_unreaped(child.id()).unwrap();
            assert_eq!(unreaped, child.wait().unwrap());
        }
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn a_zombie_is_not_alive() {
        let mut child = command("true").spawn().unwrap();
        wait_unreaped(child.id()).unwrap();
        assert!(!alive(child.id()), "nobody has reaped it, and it runs no more");
        child.wait().unwrap();
        assert!(alive(std::process::id()));
    }

    #[test]
    fn blood_shims_come_first_and_the_own_tools_last_each_once() {
        let own = std::env::temp_dir().join(format!("agent-blood-test-{}", std::process::id()));
        let blood = own.join(".agent-blood");
        let (shims, bin, users) = (blood.join("shims"), blood.join("bin"), own.join("users"));
        std::fs::create_dir_all(&shims).unwrap();
        std::fs::create_dir_all(&bin).unwrap();
        let split = |path: &std::ffi::OsStr| std::env::split_paths(path).collect::<Vec<_>>();
        let path = tool_path(Some(&own), None, users.as_os_str(), true).unwrap();
        let paths = split(&path);
        assert_eq!((&paths[..3], paths.last()), (&[shims, bin, users.clone()][..], Some(&own)));
        assert_eq!(tool_path(Some(&own), None, &path, true).unwrap(), path);
        let off = split(&tool_path(Some(&own), None, &path, false).unwrap());
        assert_eq!((off.first(), off.last()), (Some(&users), Some(&own)));
        std::fs::remove_dir_all(own).unwrap();
    }
}
