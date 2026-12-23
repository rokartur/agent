//! `agent service` on Windows, which has no service manager it knows: it says what to run instead and changes nothing,
//! while `--on` still sets the service up on another computer.
#![cfg(windows)]
#![allow(clippy::disallowed_methods)] // The test plays the shell; no TUI shares its terminal.

use std::path::PathBuf;
use std::process::{Command, Output};

mod programs;

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Scratch {
        let root = std::env::temp_dir().join(format!("agent-service-windows-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("home")).unwrap();
        programs::install(&root.join("bin"), &["ssh"]);
        Scratch(root)
    }

    fn agent(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_agent")).args(args).env_remove("HOME").env("USERPROFILE", self.0.join("home")).env("PATH", self.0.join("bin")).output().unwrap()
    }

    fn calls(&self) -> String {
        programs::calls(&self.0.join("bin"))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn every_action_is_refused_with_the_command_to_run_instead() {
    let scratch = Scratch::new("refused");
    for args in [&["install"][..], &["status"], &["restart"], &["uninstall"], &["protect"], &["protect", "--yes"], &["protect", "--undo"], &["nope"], &[]] {
        let output = scratch.agent(&[&["service"], args].concat());
        let said = String::from_utf8_lossy(&output.stderr).into_owned();
        assert_eq!(output.status.code(), Some(1), "{args:?}");
        assert!(said.contains("agent service runs on macOS and Linux only; on Windows run `agent serve --tailnet` in a terminal that stays open."), "{args:?}: {said}");
    }
    assert!(!scratch.0.join("home/.agents/settings.json").exists(), "serve_tailnet stays off");
    assert_eq!(scratch.calls(), "");
}

#[test]
fn a_mac_or_linux_host_is_still_set_up_over_ssh() {
    let scratch = Scratch::new("on");
    let output = scratch.agent(&["service", "install", "--on", "studio"]);
    assert!(output.status.success() && String::from_utf8_lossy(&output.stdout).contains("Done on studio."), "{output:?}");
    let calls = scratch.calls();
    assert!(calls.starts_with("ssh -o BatchMode=yes studio sh -c '") && calls.contains("service install"), "{calls}");
    std::fs::write(scratch.0.join("bin/ssh.fails"), "").unwrap();
    let output = scratch.agent(&["service", "install", "--on", "studio"]);
    let said = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(output.status.code() == Some(1) && said.contains("agent service install failed on studio"), "{said}");
}
