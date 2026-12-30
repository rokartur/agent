//! One session server per process. /reload execs a fresh server.
use crate::{agent::edit_hooks::shell_quote, process};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

static SOURCE: OnceLock<Snapshot> = OnceLock::new();
static ERROR: OnceLock<String> = OnceLock::new();
static PENDING: AtomicBool = AtomicBool::new(false);
static STOP: AtomicBool = AtomicBool::new(false);
const POLL: Duration = Duration::from_millis(5);

#[derive(Debug)]
struct Snapshot {
    source: String,
    path: String,
    dir: PathBuf,
}

impl Snapshot {
    fn script(&self, command: &str) -> String {
        // The login shell's PATH replaces the one `process::tool_command` set.
        let path = process::path_with_tools(self.path.as_ref(), process::blood()).and_then(|path| path.into_string().ok());
        let export = path.map(|path| format!("export PATH={}\n", shell_quote(&path))).unwrap_or_default();
        // Bash expands aliases when reading a line, so the command needs its own line.
        format!("{}\n{export}{command}", self.source)
    }
}

impl Drop for Snapshot {
    fn drop(&mut self) {
        remove_files(&self.dir);
    }
}

fn remove_files(dir: &Path) {
    for name in ["login.bash", "functions.zsh"] {
        let _ = std::fs::remove_file(dir.join(name));
    }
    let _ = std::fs::remove_dir(dir);
}

// Static values do not run Drop at exit or exec.
pub fn cleanup() {
    // At most 1 s: a panic in the capture thread itself runs this too, and PENDING then stays set.
    for _ in 0..200 {
        if !PENDING.load(Ordering::Acquire) {
            break;
        }
        STOP.store(true, Ordering::Relaxed);
        std::thread::sleep(POLL);
    }
    if let Some(snapshot) = SOURCE.get() {
        remove_files(&snapshot.dir);
    }
}

/// Starts the login shell and returns; `wait` comes before the first use of its environment.
pub fn start(enabled: bool, session: Option<&Path>) {
    let Some(shell) = std::env::var_os("SHELL").filter(|_| enabled).map(PathBuf::from) else { return };
    let Some(kind) = ["bash", "zsh", "fish"].into_iter().find(|kind| shell.file_name().is_some_and(|name| name == *kind)) else { return };
    let dir = session.map_or_else(super::spill_dir, |path| path.with_extension(""));
    PENDING.store(true, Ordering::Relaxed);
    // `panic = "abort"` skips every other cleanup, and the login shell runs in a session of its own.
    let previous_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        cleanup();
        previous_hook(info);
    }));
    std::thread::spawn(move || {
        match capture(process::command(shell), kind, Duration::from_secs(5), &dir) {
            Ok(snapshot) => _ = SOURCE.set(snapshot),
            Err(e) => _ = ERROR.set(format!("Shell snapshot failed ({kind}): {e}. Using the inherited environment.")),
        }
        PENDING.store(false, Ordering::Release);
    });
}

/// Blocks until the login shell is done, or refuses the command once `abort` is set or the agent is ending.
pub fn wait(abort: &AtomicBool) -> Result<(), String> {
    if !PENDING.load(Ordering::Acquire) {
        return Ok(());
    }
    while PENDING.load(Ordering::Acquire) && !abort.load(Ordering::Relaxed) {
        std::thread::sleep(POLL);
    }
    // SIGTERM ends the login shell too: a command let through here would run without its environment.
    if abort.load(Ordering::Relaxed) || STOP.load(Ordering::Relaxed) || process::exiting() {
        return Err(crate::agent::ABORTED.into());
    }
    Ok(())
}

/// Calls `report` once with why the snapshot failed, if it did.
pub fn on_error(report: impl FnOnce(String) + Send + 'static) {
    std::thread::spawn(move || {
        while PENDING.load(Ordering::Acquire) {
            std::thread::sleep(POLL);
        }
        if let Some(error) = ERROR.get()
            && !STOP.load(Ordering::Relaxed)
            && !process::exiting()
        {
            report(error.clone());
        }
    });
}

pub fn active() -> bool {
    SOURCE.get().is_some()
}

pub fn script(command: &str) -> String {
    SOURCE.get().map_or_else(|| command.to_owned(), |snapshot| snapshot.script(command))
}

const BASH: &str = r#"
# With job control each command of ~/.bashrc has a process group of its own, which outlives a kill of the shell's.
set +m
if [[ ! -f ~/.bash_profile && ! -f ~/.bash_login && ! -f ~/.profile && -r ~/.bashrc ]]; then
    source ~/.bashrc
fi
builtin printf '\0BEGIN\0'
/usr/bin/env -0 || exit 1
builtin printf '\0'
# Bash needs extglob while parsing completion functions, even before they run.
builtin shopt -p extglob || :
builtin declare -f
builtin alias -p
builtin printf '\0END\0'
"#;

const ZSH: &str = r#"
builtin printf '\0BEGIN\0'
/usr/bin/env -0 || exit 1
builtin printf '\0'
builtin typeset -f
builtin printf '\0'
for name in ${(k)functions}; do builtin printf '%s\0' "$name"; done
for name in ${(k)aliases}; do builtin printf '%s=%s\0' "$name" "$aliases[$name]"; done
builtin printf '\0END\0'
"#;

const FISH: &str = r#"
builtin printf '\0BEGIN\0'
/usr/bin/env -0; or exit 1
builtin printf '\0\0END\0'
"#;

fn capture(mut shell: Command, kind: &str, timeout: Duration, dir: &Path) -> Result<Snapshot, String> {
    let script = match kind {
        "bash" => BASH,
        "zsh" => ZSH,
        _ => FISH,
    };
    shell.arg("-l");
    if kind != "fish" {
        shell.arg("-i");
    }
    // A daemon started by an rc file can hold a pipe open indefinitely.
    let (file, path) = super::private_file("login", "tmp")?;
    let result = (|| {
        let mut child = shell.args(["-c", script]).env("TERM", "dumb").stdout(file).stderr(Stdio::null()).spawn().map_err(|e| e.to_string())?;
        let status = process::wait_unless(&mut child, timeout, &STOP).map_err(|e| e.to_string())?.ok_or("login timed out")?;
        if !status.success() {
            return Err(status.to_string());
        }
        // Bound memory even if a background process keeps writing startup messages.
        let mut bytes = Vec::new();
        std::fs::File::open(&path).and_then(|f| f.take(16 << 20).read_to_end(&mut bytes)).map_err(|e| e.to_string())?;
        let data = String::from_utf8_lossy(&bytes);
        let (_, data) = data.split_once("\0BEGIN\0").ok_or("missing login marker")?;
        let (data, _) = data.split_once("\0END\0").ok_or("incomplete login output")?;
        snapshot(kind, data, dir)
    })();
    let _ = std::fs::remove_file(path);
    result
}

fn save(path: PathBuf, contents: &str) -> Result<String, String> {
    let mut file = process::private_file().write(true).create_new(true).open(&path).map_err(|e| e.to_string())?;
    file.write_all(contents.as_bytes()).map_err(|e| e.to_string())?;
    Ok(shell_quote(path.to_str().ok_or("invalid snapshot path")?))
}

fn snapshot(kind: &str, data: &str, dir: &Path) -> Result<Snapshot, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let dir = dir.join(format!("shell-{}", crate::api::oauth::random_hex(8)));
    process::private_dir(&dir)?;
    let mut snapshot = Snapshot { dir, path: String::new(), source: String::new() };
    let (env, definitions) = data.split_once("\0\0").ok_or("missing environment")?;
    let mut script = String::new();
    for entry in env.split('\0') {
        let Some((key, value)) = entry.split_once('=') else { continue };
        if key == "PATH" {
            snapshot.path = value.into();
        }
        if !identifier(key) || matches!(key, "PWD" | "OLDPWD" | "SHLVL" | "_" | "TERM" | "HISTFILE" | "fish_history" | "BASHOPTS" | "SHELLOPTS" | "UID" | "EUID" | "PPID") {
            continue;
        }
        if std::env::var(key).as_deref() != Ok(value) {
            script.push_str(&format!("export {key}={}\n", shell_quote(value)));
        }
    }
    if kind == "bash" {
        script.push_str(definitions);
    } else if kind == "zsh" {
        // Keep Bash syntax for tool commands. Zsh function bodies can contain
        // syntax Bash cannot even parse, so invoke them in a clean zsh. Even that one has the aliases run-help and
        // which-command; with aliases on, a function of such a name, as Debian's zshrc makes, stops the whole file.
        let (bodies, rest) = definitions.split_once('\0').ok_or("missing zsh functions")?;
        let file = save(snapshot.dir.join("functions.zsh"), bodies)?;
        for name in rest.split('\0').filter(|name| !name.is_empty() && name.bytes().all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c)) && !matches!(*name, "." | ".." | "-")) {
            script.push_str(&format!("function {name} {{ command zsh -f -o no_aliases -c 'source \"$1\"; shift; {name} \"$@\"' -- {file} \"$@\"; }}\n"));
        }
        for alias in rest.split('\0').filter(|a| a.contains('=')) {
            script.push_str(&format!("builtin alias -- {}\n", shell_quote(alias)));
        }
    }
    script.push_str("\nshopt -s expand_aliases\n");
    snapshot.source = format!("builtin source {}", save(snapshot.dir.join("login.bash"), &script)?);
    Ok(snapshot)
}

fn identifier(name: &str) -> bool {
    !name.is_empty() && !name.as_bytes()[0].is_ascii_digit() && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn login(kind: &str, rc: &str, timeout: Duration) -> Result<Snapshot, String> {
        let home = std::env::temp_dir().join(format!("agent-558-{}", crate::api::oauth::random_hex(8)));
        fs::create_dir_all(home.join("fish")).unwrap();
        let file = match kind {
            "fish" => "fish/config.fish",
            "bash" => ".bashrc",
            _ => ".zshrc",
        };
        fs::write(home.join(file), rc).unwrap();
        fs::write(home.join(".zprofile"), "export SNAP_PROFILE=yes").unwrap();
        let mut shell = process::command(kind);
        shell.env("HOME", &home).env("ZDOTDIR", &home).env("XDG_CONFIG_HOME", &home).current_dir(&home);
        let source = capture(shell, kind, timeout, &super::super::spill_dir());
        fs::remove_dir_all(home).unwrap();
        source
    }

    fn run(snapshot: &Snapshot, command: &str) -> String {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(snapshot.dir.join("login.bash")).unwrap().permissions().mode() & 0o777, 0o600);
        let source = &snapshot.source;
        let out = process::command("bash").arg("-c").arg(format!("{source}\n{command}")).output().unwrap();
        assert!(out.status.success() && out.stderr.is_empty(), "{}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8(out.stdout).unwrap()
    }

    #[test]
    fn a_command_finds_the_own_tools_behind_the_login_path() {
        let snapshot = login("bash", "export PATH=\"/test/bin:$PATH\"", Duration::from_secs(5)).unwrap();
        let out = process::command("bash").arg("-c").arg(snapshot.script("printf %s \"$PATH\"")).output().unwrap();
        let path = String::from_utf8(out.stdout).unwrap();
        let own = std::env::current_exe().unwrap().parent().unwrap().to_str().unwrap().to_owned();
        assert!(path.contains("/test/bin:") && path.ends_with(&format!(":{own}")), "{path}");
    }

    #[test]
    fn login_rc_is_silent_and_reusable() {
        for kind in ["bash", "zsh"] {
            if !process::installed(kind) {
                continue;
            }
            let source = login(
                kind,
                r#"echo welcome
export SNAP_VALUE="it's
literal \$(false)"
export PATH="/test/bin:$PATH"
alias say='printf "%s"'
say-hello() { printf '%s' "$1"; }
unalias run-help 2>/dev/null
run-help() { printf helped; }
"#,
                Duration::from_secs(5),
            )
            .unwrap();
            assert_eq!(run(&source, r#"say "$SNAP_VALUE""#), "it's\nliteral $(false)");
            assert_eq!(run(&source, r#"say-hello "${PATH%%:*}""#), "/test/bin");
            assert_eq!(run(&source, "run-help"), "helped", "zsh starts with an alias of this name");
            if kind == "zsh" {
                assert_eq!(run(&source, "say \"$SNAP_PROFILE\""), "yes");
            }
        }
    }

    #[test]
    fn bash_restores_extended_globs_before_parsing_functions() {
        let rc = r#"shopt -s extglob
match_path() { case "$1" in /..?(/*)) printf matched ;; esac; }
"#;
        let source = login("bash", rc, Duration::from_secs(5)).unwrap();
        assert_eq!(run(&source, "match_path /../foo"), "matched");
    }

    #[test]
    fn fish_exports_path() {
        if !process::installed("fish") {
            return;
        }
        let source = login("fish", "echo welcome; set -gx PATH /fish/bin $PATH", Duration::from_secs(5)).unwrap();
        assert_eq!(run(&source, r#"printf %s "${PATH%%:*}""#), "/fish/bin");
    }

    /// The snapshot is one per process, so `name` runs again in its own, where this returns true.
    fn in_own_process(name: &str, rc: &str) -> bool {
        if std::env::var_os("AGENT_TEST_SNAPSHOT").is_some() {
            return true;
        }
        let home = std::env::temp_dir().join(format!("agent-snapshot-{}", crate::api::oauth::random_hex(8)));
        fs::create_dir_all(&home).unwrap();
        fs::write(home.join(".bashrc"), rc).unwrap();
        let name = format!("tools::shell_snapshot::tests::{name}");
        let output =
            process::command(std::env::current_exe().unwrap()).args(["--exact", &name, "--nocapture"]).envs([("AGENT_TEST_SNAPSHOT", "1"), ("SHELL", "bash")]).env("HOME", &home).output().unwrap();
        fs::remove_dir_all(home).unwrap();
        assert!(output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"), "{output:?}");
        false
    }

    fn bash(command: &str) -> Result<String, String> {
        let input = serde_json::json!({"command": command, "timeout": 1500});
        super::super::bash(&input, &std::env::temp_dir(), &super::super::rtk::Rtk::OFF, &AtomicBool::new(false), None)
    }

    #[test]
    fn start_returns_at_once_and_the_first_commands_wait() {
        if !in_own_process("start_returns_at_once_and_the_first_commands_wait", "sleep 2; export SNAP=ready") {
            return;
        }
        let started = std::time::Instant::now();
        start(true, None);
        assert!(started.elapsed() < Duration::from_secs(1), "{:?}", started.elapsed());
        // The rc takes longer than the timeout of these commands, which counts from their own start.
        let together = [(); 2].map(|()| std::thread::spawn(|| bash("echo $SNAP")));
        for command in together {
            assert_eq!(command.join().unwrap().unwrap().trim(), "ready");
        }
        super::super::remove_spills();
        assert!(!super::super::spill_dir().exists());
    }

    #[test]
    fn a_failed_login_is_reported_once_and_commands_still_run() {
        if !in_own_process("a_failed_login_is_reported_once_and_commands_still_run", "exit 3") {
            return;
        }
        start(true, None);
        let (send, reports) = std::sync::mpsc::channel();
        on_error(move |error| send.send(error).unwrap());
        assert_eq!(bash("echo ran").unwrap().trim(), "ran");
        let reports: Vec<_> = reports.iter().collect();
        assert!(reports.len() == 1 && reports[0].contains("Shell snapshot failed (bash): exit status: 3"), "{reports:?}");
    }

    const HANGS: &str = "sh -c 'echo $PPID $$ > ~/pids.new; mv ~/pids.new ~/pids; exec sleep 30'";

    /// The login shell and the command its `HANGS` rc waits for.
    fn hanging() -> Vec<u32> {
        let pids = crate::home().unwrap().join("pids");
        while !pids.exists() {
            std::thread::sleep(POLL);
        }
        fs::read_to_string(pids).unwrap().split_whitespace().map(|pid| pid.parse().unwrap()).collect()
    }

    fn assert_gone(pids: &[u32]) {
        // The command's zombie is there until init reaps it.
        for _ in 0..200 {
            if !pids.iter().any(|&pid| process::alive(pid)) {
                return;
            }
            std::thread::sleep(POLL);
        }
        panic!("still running: {pids:?}");
    }

    #[test]
    fn a_panic_during_the_login_ends_its_shell() {
        if !in_own_process("a_panic_during_the_login_ends_its_shell", HANGS) {
            return;
        }
        start(true, None);
        let pids = hanging();
        assert!(std::thread::spawn(|| panic!("crash")).join().is_err());
        assert_gone(&pids);
    }

    #[test]
    fn an_exit_during_the_login_leaves_nothing_behind() {
        if !in_own_process("an_exit_during_the_login_leaves_nothing_behind", HANGS) {
            return;
        }
        start(true, None);
        let (send, reports) = std::sync::mpsc::channel::<String>();
        on_error(move |error| send.send(error).unwrap());
        let waiting = std::thread::spawn(|| bash("echo ran"));
        let pids = hanging();
        super::super::remove_spills();
        assert_gone(&pids);
        assert_eq!(waiting.join().unwrap().unwrap_err(), crate::agent::ABORTED);
        assert!(!super::super::spill_dir().exists());
        assert_eq!(reports.iter().count(), 0, "the exit is no failure to report");
    }

    #[test]
    fn stuck_login_times_out() {
        assert!(login("bash", "sleep 30", Duration::from_millis(200)).unwrap_err().contains("timed out"));
    }
}
