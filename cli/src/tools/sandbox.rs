//! OS-level sandboxing for shell commands (macOS Seatbelt `sandbox-exec`, Linux `bwrap`).
//! Never silently runs unconfined when a sandbox mode is enabled on an unsupported platform.

use std::path::{Path, PathBuf};
use std::process::Command;

pub const MODES: [&str; 3] = ["off", "workspace-write", "read-only"];

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Mode {
    #[default]
    Off,
    WorkspaceWrite,
    ReadOnly,
}

impl Mode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::WorkspaceWrite => "workspace-write",
            Self::ReadOnly => "read-only",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "off" | "none" | "disabled" => Some(Self::Off),
            "workspace-write" | "workspace" | "on" => Some(Self::WorkspaceWrite),
            "read-only" | "readonly" | "ro" => Some(Self::ReadOnly),
            _ => None,
        }
    }
}

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Config {
    pub mode: Mode,
    pub network: bool,
    pub allow_write: Vec<String>,
    pub allow_domains: Vec<String>,
}

impl Config {
    pub fn enabled(&self) -> bool {
        self.mode != Mode::Off
    }
}

#[allow(dead_code)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Backend {
    Seatbelt,
    Bubblewrap,
    Unsupported(&'static str),
}

impl Backend {
    pub fn label(self) -> String {
        match self {
            Self::Seatbelt => "macOS Seatbelt (sandbox-exec)".into(),
            Self::Bubblewrap => "Linux bubblewrap (bwrap)".into(),
            Self::Unsupported(reason) => format!("unsupported ({reason})"),
        }
    }
}

pub fn detect_backend() -> Backend {
    #[cfg(target_os = "macos")]
    {
        if Path::new("/usr/bin/sandbox-exec").is_file() { Backend::Seatbelt } else { Backend::Unsupported("/usr/bin/sandbox-exec not found") }
    }
    #[cfg(target_os = "linux")]
    {
        if crate::process::command("bwrap").args(["--ro-bind", "/", "/", "true"]).output().is_ok_and(|o| o.status.success()) {
            Backend::Bubblewrap
        } else {
            Backend::Unsupported("bubblewrap (bwrap) not found or unprivileged user namespaces disabled")
        }
    }
    #[cfg(windows)]
    {
        Backend::Unsupported("Windows OS sandbox is not supported yet")
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    {
        Backend::Unsupported("OS sandbox is not supported on this platform")
    }
}

/// True when the sandbox is both enabled in settings and backed by a working OS backend.
pub fn is_active(cfg: &Config) -> bool {
    cfg.enabled() && !matches!(detect_backend(), Backend::Unsupported(_))
}

/// Human-readable status report for `/sandbox`.
pub fn status_report(cfg: &Config, cwd: &Path) -> String {
    let backend = detect_backend();
    let mut lines = vec![format!("mode: {}", cfg.mode.label()), format!("backend: {}", backend.label()), format!("network: {}", if cfg.network { "allowed" } else { "blocked" })];
    if !cfg.allow_domains.is_empty() {
        lines.push(format!("allow_domains: {} (not enforced: the network is open or blocked as a whole)", cfg.allow_domains.join(", ")));
    }
    if cfg.mode == Mode::WorkspaceWrite {
        let mut writable = vec![cwd.display().to_string(), "/tmp".into(), "~/.agents/cache".into()];
        writable.extend(cfg.allow_write.iter().cloned());
        lines.push(format!("writable: {} (.git read-only)", writable.join(", ")));
    } else if cfg.mode == Mode::ReadOnly {
        lines.push("writable: none (read-only filesystem)".into());
    }
    if cfg.enabled()
        && let Backend::Unsupported(reason) = backend
    {
        lines.push(format!("warning: sandbox is enabled but unavailable ({reason}); shell commands will refuse to run unconfined until `/sandbox off`."));
    }
    lines.push("usage: /sandbox [off | workspace-write | read-only | network on|off]".into());
    lines.join("\n")
}

/// Builds a macOS Seatbelt SBPL profile for `cfg` in `cwd`.
pub fn seatbelt_profile(cfg: &Config, cwd: &Path, home: &Path) -> String {
    let mut rules = vec![
        "(version 1)".to_string(),
        "(deny default)".to_string(),
        "(allow process*)".to_string(),
        "(allow sysctl-read)".to_string(),
        "(allow mach-lookup)".to_string(),
        "(allow signal (target same-sandbox))".to_string(),
        "(allow file-read*)".to_string(),
        "(allow file-ioctl)".to_string(),
        "(allow file-write* (literal \"/dev/null\") (literal \"/dev/zero\") (literal \"/dev/tty\") (regex #\"^/dev/fd/\"))".to_string(),
    ];
    if cfg.network {
        rules.push("(allow network*)".to_string());
    }
    if cfg.mode == Mode::WorkspaceWrite {
        let mut write_roots: Vec<PathBuf> = vec![cwd.to_path_buf(), PathBuf::from("/tmp"), PathBuf::from("/private/tmp"), home.join(".agents/cache")];
        if let Ok(canon) = crate::process::canonicalize(cwd)
            && canon != cwd
        {
            write_roots.push(canon);
        }
        if let Ok(tmpdir) = std::env::var("TMPDIR")
            && !tmpdir.is_empty()
        {
            let p = PathBuf::from(tmpdir);
            write_roots.push(p.clone());
            if let Ok(canon) = crate::process::canonicalize(&p) {
                write_roots.push(canon);
            }
        }
        for extra in &cfg.allow_write {
            let expanded = if let Some(rest) = extra.strip_prefix("~/") { home.join(rest) } else { PathBuf::from(extra) };
            write_roots.push(expanded.clone());
            if let Ok(canon) = crate::process::canonicalize(&expanded) {
                write_roots.push(canon);
            }
        }
        write_roots.sort();
        write_roots.dedup();
        for root in &write_roots {
            rules.push(format!("(allow file-write* (subpath \"{}\"))", sbpl_escape(&root.display().to_string())));
        }
        // Keep .git metadata read-only (in SBPL, last matching rule wins).
        let git_dir = cwd.join(".git");
        rules.push(format!("(deny file-write* (subpath \"{}\"))", sbpl_escape(&git_dir.display().to_string())));
        if let Ok(canon) = crate::process::canonicalize(cwd)
            && canon != cwd
        {
            let canon_git = canon.join(".git");
            rules.push(format!("(deny file-write* (subpath \"{}\"))", sbpl_escape(&canon_git.display().to_string())));
        }
    }
    rules.join("\n")
}

fn sbpl_escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

/// Builds a sandboxed `Command` running `script` under `shell`.
/// Returns an error if sandbox is enabled but no OS backend is available (never silently runs unconfined).
pub fn wrap_shell(cfg: &Config, cwd: &Path, home: &Path, shell: crate::process::Shell, script: &str) -> Result<Command, String> {
    if !cfg.enabled() {
        return shell.command(script, false);
    }
    match detect_backend() {
        Backend::Seatbelt => {
            let profile = seatbelt_profile(cfg, cwd, home);
            let mut cmd = crate::process::command("/usr/bin/sandbox-exec");
            cmd.arg("-p").arg(profile).arg("--");
            let (prog, args) = shell_argv(shell, script);
            cmd.arg(prog).args(args);
            Ok(cmd)
        }
        Backend::Bubblewrap => {
            let mut cmd = crate::process::command("bwrap");
            cmd.args(["--ro-bind", "/", "/", "--dev", "/dev", "--proc", "/proc"]);
            if cfg.mode == Mode::WorkspaceWrite {
                let cwd_str = cwd.display().to_string();
                cmd.args(["--bind", &cwd_str, &cwd_str]);
                cmd.args(["--bind", "/tmp", "/tmp"]);
                let cache = home.join(".agents/cache");
                if cache.is_dir() {
                    let s = cache.display().to_string();
                    cmd.args(["--bind", &s, &s]);
                }
                for extra in &cfg.allow_write {
                    let expanded = if let Some(rest) = extra.strip_prefix("~/") { home.join(rest) } else { PathBuf::from(extra) };
                    if expanded.exists() {
                        let s = expanded.display().to_string();
                        cmd.args(["--bind", &s, &s]);
                    }
                }
                let git = cwd.join(".git");
                if git.exists() {
                    let s = git.display().to_string();
                    cmd.args(["--ro-bind", &s, &s]);
                }
            }
            if !cfg.network {
                cmd.arg("--unshare-net");
            }
            cmd.arg("--chdir").arg(cwd).arg("--");
            let (prog, args) = shell_argv(shell, script);
            cmd.arg(prog).args(args);
            Ok(cmd)
        }
        Backend::Unsupported(reason) => Err(format!("Sandbox mode `{}` is enabled, but OS sandboxing is unavailable: {reason}. Run `/sandbox off` to run unconfined.", cfg.mode.label())),
    }
}

fn shell_argv(shell: crate::process::Shell, script: &str) -> (&'static str, Vec<&str>) {
    match shell {
        crate::process::Shell::Bash => ("/bin/bash", vec!["-c", script]),
        crate::process::Shell::Pwsh => ("pwsh", vec!["-NoProfile", "-Command", script]),
        crate::process::Shell::WindowsPs51 => ("powershell", vec!["-NoProfile", "-Command", script]),
        crate::process::Shell::Cmd => ("cmd", vec!["/C", script]),
    }
}

/// Hint appended to a failed sandboxed command when its output looks like an OS sandbox denial.
pub fn denial_hint(cfg: &Config, output: &str) -> Option<String> {
    if !cfg.enabled() {
        return None;
    }
    let lower = output.to_ascii_lowercase();
    if lower.contains("operation not permitted") || lower.contains("read-only file system") || lower.contains("permission denied") {
        Some(format!("[blocked by sandbox ({}) — run `/sandbox off` or add paths to `sandbox.allow_write` to run outside]", cfg.mode.label()))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn seatbelt_profile_allows_workspace_and_protects_git() {
        let cfg = Config { mode: Mode::WorkspaceWrite, network: false, allow_write: vec!["~/extra".into()], allow_domains: Vec::new() };
        let profile = seatbelt_profile(&cfg, Path::new("/tmp/ws"), Path::new("/Users/tester"));
        assert!(profile.contains("(deny default)"));
        assert!(profile.contains("(allow file-write* (subpath \"/tmp/ws\"))"));
        assert!(profile.contains("(allow file-write* (subpath \"/Users/tester/extra\"))"));
        assert!(profile.contains("(deny file-write* (subpath \"/tmp/ws/.git\"))"));
        assert!(!profile.contains("(allow network*)"));
    }

    #[test]
    fn seatbelt_profile_read_only_has_no_workspace_write_and_honors_network() {
        let cfg = Config { mode: Mode::ReadOnly, network: true, allow_write: Vec::new(), allow_domains: Vec::new() };
        let profile = seatbelt_profile(&cfg, Path::new("/tmp/ws"), Path::new("/Users/tester"));
        assert!(!profile.contains("/tmp/ws"));
        assert!(profile.contains("(allow network*)"));
    }

    /// macOS always has Seatbelt; Linux runs this where `bwrap` works.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[test]
    fn a_sandboxed_command_writes_only_where_its_mode_allows_and_reaches_the_network_only_when_told() {
        if detect_backend() != Backend::Seatbelt && detect_backend() != Backend::Bubblewrap {
            return;
        }
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap();
        let ws = std::env::temp_dir().join(format!("agent-sb-test-{}", std::process::id()));
        let outside = home.join(format!(".agent-sb-should-fail-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&ws);
        std::fs::create_dir_all(ws.join(".git")).unwrap();
        let _ = std::fs::remove_file(&outside);
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let connect = format!("exec 3<>/dev/tcp/127.0.0.1/{}", listener.local_addr().unwrap().port());
        let run = |mode: Mode, network: bool, script: &str| {
            let cfg = Config { mode, network, allow_write: Vec::new(), allow_domains: Vec::new() };
            wrap_shell(&cfg, &ws, &home, crate::process::Shell::Bash, script).unwrap().current_dir(&ws).output().unwrap()
        };
        let touch = |path: &Path| format!("touch '{}'", path.display());

        let written = run(Mode::WorkspaceWrite, false, &touch(&ws.join("ok.txt")));
        assert!(written.status.success() && ws.join("ok.txt").exists(), "{}", String::from_utf8_lossy(&written.stderr));
        for refused in [outside.clone(), ws.join(".git/config")] {
            assert!(!run(Mode::WorkspaceWrite, false, &touch(&refused)).status.success() && !refused.exists(), "wrote {}", refused.display());
        }
        assert!(!run(Mode::ReadOnly, false, &touch(&ws.join("no.txt"))).status.success() && !ws.join("no.txt").exists());
        for mode in [Mode::WorkspaceWrite, Mode::ReadOnly] {
            assert_eq!([false, true].map(|network| run(mode, network, &connect).status.success()), [false, true], "{mode:?}");
        }
        let _ = std::fs::remove_dir_all(&ws);
        let _ = std::fs::remove_file(&outside);
    }

    #[cfg(windows)]
    #[test]
    fn without_a_backend_an_enabled_sandbox_refuses_the_command() {
        let cfg = |mode| Config { mode, network: false, allow_write: Vec::new(), allow_domains: Vec::new() };
        let wrap = |mode| wrap_shell(&cfg(mode), Path::new("."), Path::new("."), crate::process::Shell::Cmd, "ver");
        for mode in [Mode::WorkspaceWrite, Mode::ReadOnly] {
            assert!(wrap(mode).unwrap_err().contains("OS sandboxing is unavailable"));
        }
        assert!(wrap(Mode::Off).is_ok());
    }

    #[test]
    fn status_report_shows_mode_and_backend() {
        let cfg = Config { mode: Mode::WorkspaceWrite, network: false, allow_write: Vec::new(), allow_domains: Vec::new() };
        let report = status_report(&cfg, Path::new("/tmp/ws"));
        assert!(report.contains("mode: workspace-write"));
        assert!(report.contains("network: blocked"));
        assert!(report.contains(".git read-only"));
        assert!(!report.contains("allow_domains"));
        // The setting reads like a filter, so the report must not leave that impression.
        let cfg = Config { allow_domains: vec!["example.com".into()], ..cfg };
        assert!(status_report(&cfg, Path::new("/tmp/ws")).contains("allow_domains: example.com (not enforced"));
    }
}
