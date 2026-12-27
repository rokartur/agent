//! "Machine over SSH": another macOS or Linux machine's simulators and emulators, driven with the same programs as
//! on this computer through the user's own `ssh`, keys and agent. Nothing is installed there: listing, the screen and
//! input run `xcrun`, `adb`, `emulator` and `axe` or `idb` where they already are.
//!
//! "Test connection" logs in once without a prompt and asks what the machine can run. Saving takes only a test that
//! passed (`HostTest::ticket`), so a host whose test failed is never saved.

use std::path::{Path, PathBuf};
use std::time::Duration;

use super::config;
use super::discover::{self, Probe};
use super::exec::{Exec, Local, Output, Remote};
use super::model::{HostCheck, HostConfig, HostTest, Platform};

const TEST_LIMIT: Duration = Duration::from_secs(45);

pub fn exec_for(host: &HostConfig, local: &Local, control: Option<PathBuf>) -> Exec {
    match host {
        HostConfig::Ssh { target, identity_file, port, .. } => Exec::Ssh(Remote { target: target.clone(), port: *port, identity: identity_file.clone(), local: local.clone(), control }),
    }
}

/// What an `ssh` that exited 255 said went wrong, in words that say what to do.
pub fn explain(target: &str, out: &Output) -> Option<String> {
    if out.code != Some(255) {
        return None;
    }
    let lines: Vec<&str> = out.stderr.lines().map(str::trim).collect();
    let find = |test: &dyn Fn(&str) -> bool| lines.iter().find(|line| test(line)).map(|line| line.trim_end_matches('.').to_string());
    if find(&|line| line.contains("REMOTE HOST IDENTIFICATION HAS CHANGED")).is_some() {
        return Some(format!(
            "SSH encountered a changed host key while connecting to {target} from this computer. Connect once with ssh from here to identify the affected host. If the change is expected, remove that host's old key with `ssh-keygen -R`, then verify and accept its new key."
        ));
    }
    if find(&|line| line == "Host key verification failed.").is_some() {
        return Some(format!(
            "SSH encountered an untrusted host key while connecting to {target} from this computer. Connect once with ssh from here to identify the host and verify its key before accepting it."
        ));
    }
    if let Some(detail) = find(&|line| line.contains(": Permission denied (") || line.contains("No supported authentication methods") || line.ends_with(": Too many authentication failures")) {
        return Some(format!("SSH login failed while connecting to {target}: {detail}. SSH from this computer must log in without a prompt: add your key to the ssh agent or name it under Key file."));
    }
    if let Some(detail) = find(&|line| line.starts_with("ssh: Could not resolve hostname ")) {
        return Some(format!("Could not resolve the host name {target} from this computer: {detail}."));
    }
    if let Some(detail) = find(&|line| line.starts_with("ssh: connect to host ")) {
        return Some(format!("Could not reach {target} from this computer: {detail}. Check that the host is on, its SSH server is running, and the address and port are right."));
    }
    None
}

/// Logs in once and reports what the host can run. Changes nothing there or here.
pub fn test(host: &HostConfig, local: &Local, control: Option<PathBuf>) -> (HostTest, Option<Probe>) {
    let failed = |checks: Vec<HostCheck>, error: String| (HostTest { ok: false, checks, platforms: vec![], ticket: None, error: Some(error) }, None);
    if let Err(error) = config::validate_host(host) {
        return failed(vec![], error);
    }
    let HostConfig::Ssh { target, identity_file, .. } = host;
    let mut checks = Vec::new();
    if let Some(file) = identity_file {
        let path = match file.strip_prefix("~/") {
            Some(rest) => std::env::home_dir().unwrap_or_default().join(rest),
            None => PathBuf::from(file),
        };
        if !Path::new(&path).is_file() {
            let error = format!("The key file {file} does not exist on this computer.");
            checks.push(HostCheck { name: "Key file".into(), ok: false, detail: error.clone() });
            return failed(checks, error);
        }
    }
    if local.which("ssh").is_none() {
        let error = "ssh was not found on this computer. Install OpenSSH, then test again.".to_string();
        checks.push(HostCheck { name: "SSH".into(), ok: false, detail: error.clone() });
        return failed(checks, error);
    }
    let exec = exec_for(host, local, control);
    let out = match exec.run_script(discover::PROBE_SCRIPT, TEST_LIMIT) {
        Ok(out) => out,
        Err(error) => {
            checks.push(HostCheck { name: "SSH".into(), ok: false, detail: error.clone() });
            return failed(checks, error);
        }
    };
    if !out.ok() {
        let error = explain(target, &out).unwrap_or_else(|| format!("SSH to {target} failed: {}.", out.reason()));
        checks.push(HostCheck { name: "SSH".into(), ok: false, detail: error.clone() });
        return failed(checks, error);
    }
    checks.push(HostCheck { name: "SSH".into(), ok: true, detail: format!("Logged in to {target} without a prompt.") });
    let probe = discover::parse_probe(&out.text());
    let os_ok = matches!(probe.os.as_str(), "Darwin" | "Linux");
    let os_detail = match probe.os.as_str() {
        "Darwin" => "macOS".to_string(),
        "Linux" => "Linux".to_string(),
        "Windows" => "Connected over SSH, but this host runs Windows, and SSH device hosts need macOS or Linux. To use its devices, run Agent on it.".to_string(),
        "" => "The host did not say which system it runs.".to_string(),
        other => format!("{other} is not macOS or Linux."),
    };
    checks.push(HostCheck { name: "System".into(), ok: os_ok, detail: os_detail.clone() });
    let platforms = probe.platforms();
    if os_ok {
        for availability in &platforms {
            let name = match availability.platform {
                Platform::Ios => "iOS Simulators",
                Platform::Android => "Android SDK",
            };
            checks.push(HostCheck { name: name.into(), ok: availability.available, detail: availability.reason.clone().unwrap_or_else(|| "Ready.".into()) });
        }
        if probe.available(Platform::Android) {
            checks.push(HostCheck {
                name: "Android Emulator".into(),
                ok: probe.emulator,
                detail: if probe.emulator { "Ready.".into() } else { "Not installed: connected phones only. Install the Android Emulator in Android Studio's SDK Manager for emulators.".into() },
            });
        }
        if probe.available(Platform::Ios) {
            checks.push(HostCheck {
                name: "iOS input".into(),
                ok: probe.ios_input.is_some(),
                detail: match &probe.ios_input {
                    Some(tool) => format!("Taps and typing through {tool}."),
                    None => "Not installed: simulators are view only. Install AXe there (brew install cameroncooke/axe/axe).".into(),
                },
            });
        }
    }
    let usable = os_ok && platforms.iter().any(|availability| availability.available);
    let error = if !os_ok {
        Some(os_detail)
    } else if !usable {
        Some("Connected, but the host has neither Xcode nor the Android SDK Platform-Tools on its non-interactive PATH. Install one there, then test again.".into())
    } else {
        None
    };
    (HostTest { ok: usable, checks, platforms, ticket: None, error }, usable.then_some(probe))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::devices::exec::tests::fake_tools;

    fn host(target: &str) -> HostConfig {
        HostConfig::Ssh { id: "mini".into(), label: "Mac mini".into(), target: target.into(), identity_file: None, port: None }
    }

    /// An `ssh` that answers as the other machine would, or fails as `ssh` does.
    fn fake_ssh(behaviour: &str) -> (tempfile::TempDir, Local) {
        fake_tools(&[("ssh", behaviour)])
    }

    #[test]
    fn a_host_that_logs_in_and_has_xcode_passes() {
        // The fake answers the probe as a Mac with xcrun and axe on its PATH would, after reading the whole script.
        let (_dir, local) = fake_ssh("/bin/cat >/dev/null; printf 'os=Darwin\\nxcrun=1\\naxe=1\\n'");
        let (result, probe) = test(&host("me@mini"), &local, None);
        assert!(result.ok && result.error.is_none(), "{result:?}");
        assert_eq!(probe.unwrap().ios_input.as_deref(), Some("axe"));
        assert!(result.checks.iter().any(|check| check.name == "SSH" && check.ok));
        assert!(result.checks.iter().any(|check| check.name == "Android SDK" && !check.ok), "a missing platform is reported, not fatal");
    }

    #[test]
    fn a_login_that_needs_a_prompt_fails_with_what_to_do() {
        let (_dir, local) = fake_ssh("/bin/cat >/dev/null; echo 'me@mini: Permission denied (publickey,password).' >&2; exit 255");
        let (result, probe) = test(&host("me@mini"), &local, None);
        assert!(!result.ok && probe.is_none() && result.ticket.is_none());
        assert!(result.error.as_deref().unwrap().contains("must log in without a prompt"), "{result:?}");
    }

    #[test]
    fn host_key_and_network_failures_are_told_apart() {
        let out = |stderr: &str| Output { code: Some(255), stdout: vec![], stderr: stderr.into(), timed_out: false };
        assert!(explain("mini", &out("Host key verification failed.")).unwrap().contains("untrusted host key"));
        assert!(explain("mini", &out("@@@\n@    WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED!     @\n")).unwrap().contains("ssh-keygen -R"));
        assert!(explain("mini", &out("ssh: Could not resolve hostname mini: nodename nor servname provided")).unwrap().contains("Could not resolve"));
        assert!(explain("mini", &out("ssh: connect to host mini port 22: Connection refused")).unwrap().contains("Could not reach"));
        assert!(explain("mini", &Output { code: Some(1), stdout: vec![], stderr: "x".into(), timed_out: false }).is_none(), "only ssh's own failures");
    }

    #[test]
    fn a_windows_host_or_one_without_tools_fails() {
        let (_dir, local) = fake_ssh("/bin/cat >/dev/null; printf 'os=MINGW64_NT-10.0\\n'");
        let (result, _) = test(&host("me@pc"), &local, None);
        assert!(!result.ok && result.error.as_deref().unwrap().contains("runs Windows"));
        let (_dir, local) = fake_ssh("/bin/cat >/dev/null; printf 'os=Linux\\n'");
        let (result, _) = test(&host("me@box"), &local, None);
        assert!(!result.ok && result.error.as_deref().unwrap().contains("neither Xcode nor the Android SDK"));
    }

    #[test]
    fn a_bad_destination_or_missing_key_never_runs_ssh() {
        let log = tempfile::NamedTempFile::new().unwrap().into_temp_path().keep().unwrap();
        let (_dir, local) = fake_ssh(&format!("echo ran >> '{}'", log.display()));
        assert!(!test(&host("-oProxyCommand=x"), &local, None).0.ok);
        let keyed = HostConfig::Ssh { id: "mini".into(), label: "Mini".into(), target: "mini".into(), identity_file: Some("/nonexistent/key".into()), port: None };
        assert!(test(&keyed, &local, None).0.error.unwrap().contains("does not exist"));
        assert_eq!(std::fs::read_to_string(&log).unwrap(), "");
    }
}
