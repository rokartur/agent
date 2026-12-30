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
