//! `agent service`: runs `agent serve --tailnet` at login, as a launchd agent on macOS or a systemd user unit on
//! Linux, so a host accepts sessions with no terminal open on it. `~/.agents/service.env` gives that listener its
//! variables, `status` names what keeps it from running now or at boot, and `protect` keeps the computer reachable
//! when agents fill its memory.

mod env;
#[cfg(all(test, unix))]
mod fake;
mod health;
mod protect;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::process;

const LABEL: &str = "com.rokartur.agent.tailnet";
const UNIT: &str = "agent-tailnet.service";
const LOG: &str = ".agents/tailnet.log";
const LOG_LIMIT: u64 = 1 << 20;
/// launchd sends SIGTERM and SIGKILL after its 20 s ExitTimeOut.
const UNLOAD_TIMEOUT: Duration = Duration::from_secs(25);
const USAGE: &str = "Usage: agent service install [--on <host>]|status|restart|uninstall|protect [--undo] [--yes].";
const INSTALLER: &str = "https://agent.rokartur.com/install.sh";
/// Set in the startup file: a listener that finds it was started by launchd or systemd and takes `service.env`.
const MARKER: &str = "AGENT_SERVICE_UNIT";
/// Written before the restart an update asks for and removed by a restart that worked: while it is there, the
/// listener still runs the release from before the update.
const RESTART_PENDING: &str = ".agents/service-restart-pending";
const ROOT: &str = "agent service runs as your own user, never as root: a root listener would give every session root. Nothing was changed. Run the command again without sudo.";

#[derive(Clone, Copy, Debug, PartialEq)]
enum Manager {
    Launchd,
    Systemd,
}

/// What a service command sees of the computer. The tests give it a scratch home, either manager, another user,
/// fake tools and a scratch root, so no test reaches launchd, systemd or sudo.
struct Host {
    home: PathBuf,
    manager: Manager,
    /// The effective user id.
    uid: u32,
    /// `$XDG_CONFIG_HOME` when it is absolute: systemd reads user units from there instead of `~/.config`.
    config: Option<PathBuf>,
    /// Where `launchctl`, `systemctl`, `loginctl` and `sudo` are found instead of on PATH.
    tools: Option<PathBuf>,
    /// `/`: the parent of `etc/systemd/system`, `proc` and `sys/fs/cgroup`.
    root: PathBuf,
}

/// The listener as `status` found it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Listener {
    Running(u32),
    Stopped,
    NotLoaded,
}

pub fn command(args: &[String]) -> Result<(), String> {
    let home = crate::home()?;
    let host = Host::current(&home);
    match args {
        [action, on, target] if action == "install" && on == "--on" && !target.starts_with('-') => install_on(target),
        _ if cfg!(windows) => Err("agent service runs on macOS and Linux only; on Windows run `agent serve --tailnet` in a terminal that stays open.".into()),
        [action] if action == "install" => host.install(),
        [action] if action == "status" => {
            print!("{}", host.status());
            Ok(())
        }
        [action] if action == "restart" => host.restart_command(),
        [action] if action == "uninstall" => host.uninstall(),
        [action, flags @ ..] if action == "protect" => match protect::flags(flags) {
            Some(flags) => protect::command(&host, flags),
            None => Err(USAGE.into()),
        },
        _ => Err(USAGE.into()),
    }
}

/// After an update swapped the binary, so the listener runs the new release and clients of that release are let in.
pub fn restart_if_installed(home: &Path) -> Result<bool, String> {
    Host::current(home).restart_after_update()
}

/// The listener still runs the release from before an update.
pub fn restart_pending(home: &Path) -> bool {
    Host::current(home).pending().exists()
}

/// After an update whose restart was put off, for `status` to say.
pub fn leave_restart_pending(home: &Path) {
    let _ = std::fs::write(Host::current(home).pending(), "");
}

pub fn installed(home: &Path) -> bool {
    Host::current(home).file().exists()
}

/// The listener's first step, before it starts a thread: it trims its log and, when launchd or systemd started it,
/// takes the variables of `~/.agents/service.env` and drops the mark of a pending restart, since the release on disk
/// now runs. The names it took go to the log, the values never do.
pub fn listener_start(home: &Path) {
    trim(home);
    if std::env::var_os("AGENT_SERVICE_UNIT").is_none() {
        return;
    }
    let _ = std::fs::remove_file(home.join(RESTART_PENDING));
    let Some(loaded) = env::load(home) else { return };
    eprint!("{}", env::report(home, &loaded));
    for (name, value) in &loaded.variables {
        // SAFETY: the listener's first step; no other thread of this process runs yet.
        unsafe { std::env::set_var(name, value) };
    }
}

/// The name `tailnet::serve_command` calls the listener's first step by.
pub fn trim_log(home: &Path) {
    listener_start(home);
}

/// launchd never rotates the log, and while Tailscale is down every restart adds a line, one each 10 s.
/// launchd opens it with O_APPEND, so emptying it under the open descriptor is safe.
fn trim(home: &Path) {
    let log = home.join(LOG);
    if std::fs::metadata(&log).is_ok_and(|meta| meta.len() > LOG_LIMIT) {
        _ = std::fs::File::create(&log);
    }
}

#[cfg(unix)]
fn effective_uid() -> u32 {
    // SAFETY: geteuid takes no arguments and cannot fail.
    unsafe { libc::geteuid() }
}

/// Windows has no root to refuse and no launchd domain to name.
#[cfg(windows)]
fn effective_uid() -> u32 {
    1
}

impl Host {
    fn current(home: &Path) -> Host {
        let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|dir| dir.is_absolute());
        let manager = if cfg!(target_os = "macos") { Manager::Launchd } else { Manager::Systemd };
        Host { home: home.to_path_buf(), manager, uid: effective_uid(), config, tools: None, root: PathBuf::from("/") }
    }

    fn launchd(&self) -> bool {
        self.manager == Manager::Launchd
    }

    /// systemd's directory of this user's units.
    fn user_units(&self) -> PathBuf {
        self.config.clone().unwrap_or_else(|| self.home.join(".config")).join("systemd/user")
    }

    fn file(&self) -> PathBuf {
        if self.launchd() { self.home.join(format!("Library/LaunchAgents/{LABEL}.plist")) } else { self.user_units().join(UNIT) }
    }

    fn log(&self) -> String {
        if self.launchd() { self.home.join(LOG).display().to_string() } else { format!("journalctl --user -u {UNIT}") }
    }

    fn pending(&self) -> PathBuf {
        self.home.join(RESTART_PENDING)
    }

    fn domain(&self) -> String {
        format!("gui/{}", self.uid)
    }

    fn target(&self) -> String {
        format!("{}/{LABEL}", self.domain())
    }

    /// `name` on PATH, or in the tests' directory of fakes.
    fn program(&self, name: &str) -> PathBuf {
        self.tools.as_ref().map_or_else(|| PathBuf::from(name), |tools| tools.join(name))
    }

    fn run(&self, program: &str, args: &[&str]) -> Result<String, String> {
        let output = process::command(self.program(program)).args(args).output().map_err(|e| format!("Cannot run {program}: {e}"))?;
        if !output.status.success() {
            let said = String::from_utf8_lossy(&output.stderr);
            return Err(format!("{program} {} failed: {}.", args.join(" "), said.trim().trim_end_matches('.')));
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }

    /// A service of root would start every session as root, and lingering for root is never what an install means.
    fn refuse_root(&self) -> Result<(), String> {
        if self.uid == 0 { Err(ROOT.into()) } else { Ok(()) }
    }

    /// Writes the startup file anew and reloads it, so running it again also repairs a moved binary or a changed PATH.
    fn install(&self) -> Result<(), String> {
        self.refuse_root()?;
        let home = &self.home;
        let exe = std::env::current_exe().map_err(|e| format!("Cannot find the agent binary: {e}"))?;
        let exe = exe.to_str().ok_or("The agent binary's path is not UTF-8.")?;
        // Sessions get the listener's environment, so they find the same tools as the shell that installs it.
        let path = std::env::var("PATH").map_err(|_| "PATH is not set.")?;
        let settings = crate::settings::load(home)?;
        if !settings.serve_tailnet {
            // Installing the listener is the opt-in to a network port.
            let after = crate::settings::Settings { serve_tailnet: true, ..settings.clone() };
            crate::settings::save_change(home, &settings, &after)?;
            println!("Turned on \"serve_tailnet\" in ~/.agents/settings.json.");
        }
        let file = self.file();
        let text = if self.launchd() { plist(exe, &path, &self.log()) } else { unit(exe, &path) };
        let dir = file.parent().expect("the startup file sits in a directory");
        std::fs::create_dir_all(dir).map_err(|e| format!("Cannot create {}: {e}", dir.display()))?;
        std::fs::create_dir_all(home.join(".agents")).map_err(|e| format!("Cannot create {}: {e}", home.join(".agents").display()))?;
        std::fs::write(&file, text).map_err(|e| format!("Cannot write {}: {e}", file.display()))?;
        if self.launchd() {
            self.unload()?;
            self.run("launchctl", &["bootstrap", &self.domain(), &file.to_string_lossy()])
                .map_err(|e| format!("{e} A launchd agent needs this user logged in on the screen; a headless Mac needs automatic login."))?;
        } else {
            self.run("systemctl", &["--user", "daemon-reload"])?;
            self.run("systemctl", &["--user", "enable", UNIT])?;
            self.run("systemctl", &["--user", "restart", UNIT])?;
        }
        // The listener that just started runs the release on disk.
        let _ = std::fs::remove_file(self.pending());
        // Lingering starts the user's units at boot, before anyone logs in, and keeps them after the last logout.
        // A computer without polkit, as a small server or a container, leaves that to root, and refuses this user even
        // when root has already turned it on.
        if !self.launchd() && self.lingers() != Some(true) {
            self.run("loginctl", &["enable-linger"])
                .map_err(|e| format!("{e} The listener is installed and runs until your last logout; to keep it running after that and start it at boot, run `{}`.", health::LINGER))?;
        }
        println!("Installed {}. The listener runs now and after every login; its log: {}.", file.display(), self.log());
        Ok(())
    }

    /// Whether the user's units run without a login; `None` when loginctl does not say.
    fn lingers(&self) -> Option<bool> {
        match self.run("loginctl", &["show-user", &self.uid.to_string(), "--property=Linger", "--value"]).ok()?.trim() {
            "yes" => Some(true),
            "no" => Some(false),
            _ => None,
        }
    }

    /// What `agent service status` prints. It only reads: no file is written, nothing is enabled and no tool that
    /// asks for more rights runs.
    fn status(&self) -> String {
        let file = self.file();
        if !file.exists() {
            return "Not installed. agent service install starts the listener at login.\n".into();
        }
        let answer = if self.launchd() { self.run("launchctl", &["print", &self.target()]) } else { self.run("systemctl", &["--user", "show", UNIT, "--property=MainPID"]) };
        let (line, listener) = match answer {
            Ok(text) => match pid(&text) {
                Some(pid) => (format!("Running, pid {pid}."), Listener::Running(pid)),
                None => ("Installed, not running.".to_string(), Listener::Stopped),
            },
            Err(_) => (format!("Installed in {}, not loaded; agent service install loads it.", file.display()), Listener::NotLoaded),
        };
        let mut text = format!("{line}\nLog: {}\n", self.log());
        if let Some(loaded) = env::load(&self.home) {
            text += &env::report(&self.home, &loaded);
            text += &env::warnings(&self.home);
            // A startup file from before `service.env` existed starts a listener that never reads it.
            if !std::fs::read_to_string(&file).is_ok_and(|startup| startup.contains(MARKER)) {
                text += "[service-env] This service was installed by an older agent, whose listener does not read the file. Nothing was changed. Run agent service install again.\n";
            }
        }
        for problem in health::problems(self, listener) {
            text += &format!("[{}] {}\n", problem.name(), problem.advice(self));
        }
        text + &protect::status(self, listener)
    }

    fn restart_command(&self) -> Result<(), String> {
        self.refuse_root()?;
        if !self.file().exists() {
            return Err("The service is not installed; run agent service install.".into());
        }
        self.restart()?;
        println!("Restarted the listener.");
        Ok(())
    }

    fn restart(&self) -> Result<(), String> {
        if self.launchd() { self.run("launchctl", &["kickstart", "-k", &self.target()]) } else { self.run("systemctl", &["--user", "restart", UNIT]) }?;
        let _ = std::fs::remove_file(self.pending());
        Ok(())
    }

    /// Until the restart works the listener runs the release from before the update, which `status` then says.
    fn restart_after_update(&self) -> Result<bool, String> {
        if !self.file().exists() {
            return Ok(false);
        }
        let _ = std::fs::write(self.pending(), "");
        self.restart().map(|()| true)
    }

    fn uninstall(&self) -> Result<(), String> {
        self.refuse_root()?;
        let file = self.file();
        if !file.exists() {
            println!("Not installed.");
            return Ok(());
        }
        if self.launchd() {
            self.unload()?;
        } else {
            self.run("systemctl", &["--user", "disable", "--now", UNIT])?;
        }
        std::fs::remove_file(&file).map_err(|e| format!("Cannot remove {}: {e}", file.display()))?;
        if !self.launchd() {
            self.run("systemctl", &["--user", "daemon-reload"])?;
        }
        let _ = std::fs::remove_file(self.pending());
        println!("Uninstalled. The listener stopped and no longer starts at login; running sessions keep running.");
        if protect::installed(self) {
            println!("The memory protection of agent service protect stays; agent service protect --undo removes it.");
        }
        Ok(())
    }

    /// bootout returns while the listener still stops, and a bootstrap before it is gone fails with "5: Input/output error".
    fn unload(&self) -> Result<(), String> {
        let loaded = || self.run("launchctl", &["print", &self.target()]).is_ok();
        if !loaded() {
            return Ok(());
        }
        // A job that finishes stopping between the two calls makes bootout fail with "3: No such process", so the
        // loop below, not its answer, decides.
        let _ = self.run("launchctl", &["bootout", &self.target()]);
        let deadline = Instant::now() + UNLOAD_TIMEOUT;
        while loaded() {
            if Instant::now() > deadline {
                return Err(format!("launchd still runs {LABEL} {} s after bootout.", UNLOAD_TIMEOUT.as_secs()));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Ok(())
    }
}

/// `agent service install --on <host>`: over one `ssh <host>`, installs agent there when it is missing, then runs
/// `agent service install` there. The host's output shows here, and its exit status is this command's.
fn install_on(host: &str) -> Result<(), String> {
    println!("Connecting to {host} over ssh...");
    // BatchMode: from Windows ssh runs on a hidden console, where a password or host key prompt would wait unseen.
    let status = process::command("ssh").args(["-o", "BatchMode=yes", host, &remote_install()]).stdin(std::process::Stdio::inherit()).status().map_err(|e| format!("Cannot run ssh: {e}"))?;
    match status.code() {
        Some(0) => {
            println!("Done on {host}.");
            Ok(())
        }
        // ssh exits 255 for its own failures, which it has printed.
        Some(255) => Err(format!("ssh {host} failed. agent service install --on needs `ssh {host}` to work from this computer.")),
        // A Windows host's ssh runs cmd, which cannot run the script.
        _ => Err(format!("agent service install failed on {host}: {status}. If {host} runs Windows, it runs no agent service; run agent serve --tailnet there.")),
    }
}

/// The script `ssh` runs on the host. Through `sh -c`, so a fish or other login shell runs it the same way; the final
/// install runs in the login shell again, since the PATH it records is the one sessions there get. A release older
/// than `agent service` would take `service install` as a message and run an agent turn, so it is refused first.
fn remote_install() -> String {
    let script = format!(
        r#"os=$(uname -s 2>/dev/null)
  arch=$(uname -m 2>/dev/null)
  case "$os:$arch" in
    Linux:x86_64|Linux:aarch64|Linux:arm64|Darwin:arm64|Darwin:aarch64|Darwin:x86_64) ;;
    *) echo "Unsupported Agent host ($os $arch). Choose macOS or Linux on arm64 or x86_64. Nothing was downloaded." >&2; exit 1 ;;
  esac
bin=$(command -v agent || echo "$HOME/.local/bin/agent"); if [ ! -x "$bin" ]; then echo "Installing agent..."; curl -fsSL {INSTALLER} | sh || exit 1; bin="$HOME/.local/bin/agent"; fi; if ! "$bin" --help | grep -q "service install"; then echo "$("$bin" --version) here has no agent service; run agent update here, then try again." >&2; exit 1; fi; echo "Found $("$bin" --version) at $bin; installing the listener..."; exec "${{SHELL:-/bin/sh}}" -lc "'$bin' service install""#
    );
    format!("sh -c '{}'", script.replace('\'', r"'\''"))
}

/// The listener's pid in `launchctl print` (`pid = 42`) or `systemctl show` (`MainPID=42`, 0 when stopped).
fn pid(text: &str) -> Option<u32> {
    text.lines().find_map(|line| line.trim().strip_prefix("pid = ").or_else(|| line.strip_prefix("MainPID="))?.parse().ok()).filter(|&pid| pid > 0)
}

/// `KeepAlive` starts it again when it exits, as it does while Tailscale is not up yet after a login.
fn plist(exe: &str, path: &str, log: &str) -> String {
    let [label, exe, path, log] = [LABEL, exe, path, log].map(xml);
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>{label}</string>
  <key>ProgramArguments</key>
  <array><string>{exe}</string><string>serve</string><string>--tailnet</string></array>
  <key>EnvironmentVariables</key>
  <dict><key>PATH</key><string>{path}</string><key>{MARKER}</key><string>{label}</string></dict>
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key><true/>
  <key>StandardOutPath</key><string>{log}</string>
  <key>StandardErrorPath</key><string>{log}</string>
</dict>
</plist>
"#
    )
}

/// `KillMode=process`: a restart ends only the listener, not the session servers it started in its cgroup.
fn unit(exe: &str, path: &str) -> String {
    let [exe, path] = [exe, &format!("PATH={path}")].map(quoted);
    format!(
        "[Unit]
Description=agent sessions over Tailscale
After=network-online.target tailscaled.service

[Service]
ExecStart={exe} serve --tailnet
Environment={path}
Environment=\"{MARKER}={UNIT}\"
Restart=always
RestartSec=5
KillMode=process

[Install]
WantedBy=default.target
"
    )
}

fn xml(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// A double-quoted systemd word; `%` starts a specifier there, so it doubles.
fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\"").replace('%', "%%"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn only_absolute_xdg_config_paths_move_the_user_units() {
        if let Ok(expected) = std::env::var("AGENT_TEST_UNIT_DIR") {
            assert_eq!(Host::current(Path::new("/home/test")).user_units(), PathBuf::from(expected));
            return;
        }
        for (config, expected) in [("/custom", "/custom/systemd/user"), ("relative", "/home/test/.config/systemd/user"), ("", "/home/test/.config/systemd/user")] {
            let child = crate::process::command(std::env::current_exe().unwrap())
                .args(["--exact", "service::tests::only_absolute_xdg_config_paths_move_the_user_units"])
                .env("XDG_CONFIG_HOME", config)
                .env("AGENT_TEST_UNIT_DIR", expected)
                .output()
                .unwrap();
            assert!(child.status.success() && String::from_utf8_lossy(&child.stdout).contains("1 passed"), "{child:?}");
        }
    }

    #[test]
    fn the_plist_runs_the_listener_at_login_and_keeps_it_alive() {
        let text = plist("/Users/a&b/bin/agent", "/opt/homebrew/bin:/usr/bin", "/Users/a&b/.agents/tailnet.log");
        assert!(text.contains("<array><string>/Users/a&amp;b/bin/agent</string><string>serve</string><string>--tailnet</string></array>"));
        assert!(text.contains("<key>PATH</key><string>/opt/homebrew/bin:/usr/bin</string>"));
        assert!(text.contains("<key>RunAtLoad</key><true/>") && text.contains("<key>KeepAlive</key><true/>"));
        assert!(text.contains("<key>StandardErrorPath</key><string>/Users/a&amp;b/.agents/tailnet.log</string>"));
    }

    #[test]
    fn the_unit_quotes_its_paths_and_spares_the_sessions_on_restart() {
        let text = unit("/home/a b/100%/agent", "/home/a b/bin:/usr/bin");
        assert!(text.contains("ExecStart=\"/home/a b/100%%/agent\" serve --tailnet\n"));
        assert!(text.contains("Environment=\"PATH=/home/a b/bin:/usr/bin\"\n"));
        assert!(text.contains("Restart=always\n") && text.contains("KillMode=process\n") && text.contains("WantedBy=default.target\n"));
    }

    #[test]
    fn the_pid_comes_from_launchctl_or_systemctl() {
        assert_eq!(pid("gui/501/com.rokartur.agent.tailnet = {\n\tactive count = 1\n\tstate = running\n\tpid = 4242\n}"), Some(4242));
        assert_eq!(pid("gui/501/com.rokartur.agent.tailnet = {\n\tstate = not running\n\tlast exit code = 1\n}"), None);
        assert_eq!(pid("MainPID=4242\n"), Some(4242));
        assert_eq!(pid("MainPID=0\n"), None);
    }

    #[test]
    fn a_log_past_its_limit_is_emptied_under_the_appending_writer() {
        use std::io::Write;
        let home = std::env::temp_dir().join(format!("agent-service-log-{}", std::process::id()));
        std::fs::create_dir_all(home.join(".agents")).unwrap();
        let log = home.join(LOG);
        let mut writer = std::fs::OpenOptions::new().create(true).append(true).open(&log).unwrap();
        writer.write_all(&vec![b'x'; LOG_LIMIT as usize]).unwrap();
        trim_log(&home);
        assert_eq!(std::fs::metadata(&log).unwrap().len(), LOG_LIMIT, "a log at its limit stays");
        writer.write_all(b"x").unwrap();
        trim_log(&home);
        writer.write_all(b"after\n").unwrap();
        let text = std::fs::read_to_string(&log).unwrap();
        std::fs::remove_dir_all(&home).unwrap();
        assert_eq!(text, "after\n");
    }

    #[cfg(unix)]
    #[test]
    fn unsupported_hosts_are_rejected_before_download() {
        let home = std::env::temp_dir().join(format!("agent-service-platform-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        for (name, script) in [("uname", r#"case "$1" in -s) echo "$OS_TEST";; -m) echo "$ARCH_TEST";; esac"#), ("curl", r#"echo attempted > "$HOME/download"; exit 1"#)] {
            let path = home.join(name);
            std::fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
            std::fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        }
        std::os::unix::fs::symlink("/bin/sh", home.join("sh")).unwrap();
        for (os, arch) in [("FreeBSD", "x86_64"), ("Linux", "riscv64"), ("Darwin", "unknown")] {
            let out = crate::process::command("/bin/sh")
                .args(["-c", &remote_install()])
                .env_clear()
                .env("PATH", &home)
                .env("HOME", &home)
                .env("SHELL", "/bin/false")
                .env("OS_TEST", os)
                .env("ARCH_TEST", arch)
                .output()
                .unwrap();
            assert!(!out.status.success());
            assert!(String::from_utf8_lossy(&out.stderr).contains(&format!("Unsupported Agent host ({os} {arch})")));
            assert!(!home.join("download").exists());
        }
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    #[cfg(unix)]
    fn the_remote_install_runs_the_hosts_agent_in_its_login_shell_and_refuses_an_old_release() {
        let home = std::env::temp_dir().join(format!("agent-service-remote-{}", std::process::id()));
        let bin = home.join(".local/bin");
        std::fs::create_dir_all(&bin).unwrap();
        // The command line ssh hands the host's login shell, run here by sh with no agent on PATH.
        let run_with = |help: &str| {
            std::fs::write(bin.join("agent"), format!("#!/bin/sh\ncase \"$1\" in --help) echo '{help}';; --version) echo 'agent 0.0.1';; *) echo \"ran: $*\";; esac\n")).unwrap();
            std::fs::set_permissions(bin.join("agent"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
            process::command("/bin/sh").args(["-c", &remote_install()]).env("HOME", &home).env("PATH", "/usr/bin:/bin").env("SHELL", "/bin/sh").output().unwrap()
        };
        let current = run_with("  service install   Run serve --tailnet");
        let old = run_with("  attach [id]");
        std::fs::remove_dir_all(&home).unwrap();
        let found = format!("Found agent 0.0.1 at {}; installing the listener...\nran: service install\n", bin.join("agent").display());
        assert_eq!(String::from_utf8_lossy(&current.stdout), found, "{}", String::from_utf8_lossy(&current.stderr));
        assert!(current.status.success());
        assert_eq!(String::from_utf8_lossy(&old.stdout), "");
        assert_eq!(String::from_utf8_lossy(&old.stderr), "agent 0.0.1 here has no agent service; run agent update here, then try again.\n");
        assert!(!old.status.success());
    }

    #[test]
    fn the_startup_files_mark_the_listener_as_the_service() {
        let plist = plist("/opt/agent", "/usr/bin", "/Users/ada/.agents/tailnet.log");
        assert!(plist.contains("<dict><key>PATH</key><string>/usr/bin</string><key>AGENT_SERVICE_UNIT</key><string>com.rokartur.agent.tailnet</string></dict>"), "{plist}");
        let unit = unit("/opt/agent", "/usr/bin");
        assert!(unit.contains("Environment=\"PATH=/usr/bin\"\nEnvironment=\"AGENT_SERVICE_UNIT=agent-tailnet.service\"\nRestart=always\n"), "{unit}");
        assert!(unit.contains("ExecStart=\"/opt/agent\" serve --tailnet\n") && !unit.contains("OOM"), "the unit itself is as it was: {unit}");
    }

    #[test]
    #[cfg(unix)]
    fn root_is_refused_before_anything_is_written() {
        let scratch = fake::Scratch::new("root");
        for manager in [Manager::Launchd, Manager::Systemd] {
            let user = scratch.host(manager);
            scratch.install(&user);
            let root = Host { uid: 0, ..scratch.host(manager) };
            let before = scratch.tree();
            for refused in [root.install(), root.restart_command(), root.uninstall()] {
                assert_eq!(refused, Err(ROOT.to_string()));
            }
            assert!(root.file().exists(), "the service file is kept");
            assert_eq!(scratch.tree(), before);
            let status = root.status();
            assert!(status.contains("\n[root] You are root") && status.contains("Nothing was changed"), "{status}");
        }
        let calls = scratch.calls();
        assert!(!calls.contains("bootstrap") && !calls.contains("bootout") && !calls.contains(" enable") && !calls.contains("disable --now"), "{calls}");
    }

    #[test]
    #[cfg(unix)]
    fn a_failed_restart_after_an_update_stays_pending_until_one_succeeds() {
        let scratch = fake::Scratch::new("pending");
        for manager in [Manager::Launchd, Manager::Systemd] {
            let host = scratch.host(manager);
            assert_eq!(host.restart_after_update(), Ok(false), "no service, nothing to restart");
            assert!(!host.pending().exists());
            scratch.install(&host);
            scratch.flag("loaded", "");
            scratch.flag("pid", "77\n");
            scratch.flag("restart-fails", "");
            assert!(host.restart_after_update().is_err());
            assert!(host.pending().exists());
            assert!(host.status().contains("\n[restart-pending] The listener still runs the release from before the last update."), "{}", host.status());
            assert!(host.restart_command().is_err() && host.pending().exists(), "a restart that fails leaves the mark");
            scratch.clear("restart-fails");
            assert_eq!(host.restart_after_update(), Ok(true));
            assert!(!host.pending().exists());
            assert!(!host.status().contains("restart-pending"));
            std::fs::remove_file(host.file()).unwrap();
        }
    }

    #[test]
    #[cfg(unix)]
    fn an_old_startup_file_is_told_to_install_again_once_service_env_exists() {
        let scratch = fake::Scratch::new("old-file");
        let host = scratch.host(Manager::Systemd);
        scratch.install(&host);
        let old = std::fs::read_to_string(host.file()).unwrap().replace("Environment=\"AGENT_SERVICE_UNIT=agent-tailnet.service\"\n", "");
        std::fs::write(host.file(), old).unwrap();
        assert!(!host.status().contains("service-env"), "no file, nothing to say");
        std::fs::write(env::path(&host.home), "FOO=1\n").unwrap();
        let status = host.status();
        assert!(status.contains("sets 1 variable: FOO.\n") && status.contains("[service-env] This service was installed by an older agent"), "{status}");
        scratch.install(&host);
        assert!(!host.status().contains("older agent"));
    }
}
