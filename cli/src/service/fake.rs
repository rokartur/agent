//! A scratch computer for the service tests: a home, a root with `etc`, `proc` and `sys`, and fake `launchctl`,
//! `systemctl`, `loginctl` and `sudo` that answer from flag files beside them and log each call. Nothing here reaches
//! the real launchd, systemd or sudo: a `Host` made by `Scratch::host` finds its tools in the scratch alone.

use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use super::{Host, Manager};

const LAUNCHCTL: &str = r#"#!/bin/sh
dir=${0%/*}
echo "launchctl $*" >> "$dir/calls.log"
case "$1" in
  print)
    [ -f "$dir/loaded" ] || { echo "Could not find service" >&2; exit 113; }
    [ ! -f "$dir/pid" ] || printf 'job = {\n\tpid = %s\n}\n' "$(/bin/cat "$dir/pid")" ;;
  print-disabled) [ ! -f "$dir/print-disabled" ] || /bin/cat "$dir/print-disabled" ;;
  kickstart) [ ! -f "$dir/restart-fails" ] || { echo "Could not kickstart service" >&2; exit 1; } ;;
esac
exit 0
"#;

const SYSTEMCTL: &str = r#"#!/bin/sh
dir=${0%/*}
echo "systemctl $*" >> "$dir/calls.log"
if [ "$1" = --user ] && [ -f "$dir/no-user-manager" ]; then echo "Failed to connect to bus: No medium found" >&2; exit 1; fi
case "$*" in
  "--user is-enabled "*) if [ -f "$dir/unit-disabled" ]; then echo disabled; exit 1; fi; echo enabled ;;
  "--user is-active "*) if [ -f "$dir/unit-stopped" ]; then echo inactive; exit 3; fi; echo active ;;
  "--user show "*"--property=MainPID") if [ -f "$dir/unit-stopped" ]; then echo MainPID=0; else echo MainPID=4242; fi ;;
  "--user restart "*) [ ! -f "$dir/restart-fails" ] || { echo "Job for agent-tailnet.service failed" >&2; exit 1; } ;;
  "show --property=Id,LoadState "*) [ ! -f "$dir/remote-units" ] || /bin/cat "$dir/remote-units" ;;
  "show --property=MainPID --value "*) echo 4242 ;;
  "show --property=OOMScoreAdjust --value "*) if [ -f "$dir/oom-score" ]; then /bin/cat "$dir/oom-score"; else echo 0; fi ;;
esac
exit 0
"#;

const LOGINCTL: &str = r#"#!/bin/sh
dir=${0%/*}
echo "loginctl $*" >> "$dir/calls.log"
[ ! -f "$dir/loginctl-fails" ] || { echo "Failed to get user: No such process" >&2; exit 1; }
if [ "$1" = show-user ]; then if [ -f "$dir/linger" ]; then /bin/cat "$dir/linger"; else echo yes; fi; fi
exit 0
"#;

/// Runs what it is given as the test's own user, or refuses as a wrong password does.
const SUDO: &str = r#"#!/bin/sh
dir=${0%/*}
echo "sudo $1 $2" >> "$dir/calls.log"
[ ! -f "$dir/sudo-refuses" ] || { echo "sudo: a password is required" >&2; exit 1; }
exec "$@"
"#;

pub(super) struct Scratch {
    dir: PathBuf,
}

impl Scratch {
    pub(super) fn new(name: &str) -> Scratch {
        let dir = std::env::temp_dir().join(format!("agent-service-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for part in ["home/.agents", "bin", "root/etc/systemd/system", "root/proc/4242", "root/sys/fs/cgroup"] {
            std::fs::create_dir_all(dir.join(part)).unwrap();
        }
        std::fs::write(dir.join("root/proc/4242/oom_score_adj"), "0\n").unwrap();
        std::fs::write(dir.join("root/sys/fs/cgroup/cgroup.controllers"), "cpuset cpu io memory pids\n").unwrap();
        for (tool, script) in [("launchctl", LAUNCHCTL), ("systemctl", SYSTEMCTL), ("loginctl", LOGINCTL), ("sudo", SUDO)] {
            std::fs::write(dir.join("bin").join(tool), script).unwrap();
            std::fs::set_permissions(dir.join("bin").join(tool), std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        Scratch { dir }
    }

    /// User 1000 on the scratch computer.
    pub(super) fn host(&self, manager: Manager) -> Host {
        Host { home: self.dir.join("home"), manager, uid: 1000, config: None, tools: Some(self.dir.join("bin")), root: self.dir.join("root") }
    }

    /// The startup file as `agent service install` leaves it, written by hand: an install records this process's PATH.
    pub(super) fn install(&self, host: &Host) {
        let file = host.file();
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let text = if host.launchd() { super::plist("/opt/agent", "/usr/bin", &host.log()) } else { super::unit("/opt/agent", "/usr/bin") };
        std::fs::write(file, text).unwrap();
    }

    /// Sets what a fake answers next: `linger`, `unit-stopped`, `sudo-refuses` and the like.
    pub(super) fn flag(&self, name: &str, text: &str) {
        std::fs::write(self.dir.join("bin").join(name), text).unwrap();
    }

    pub(super) fn clear(&self, name: &str) {
        let _ = std::fs::remove_file(self.dir.join("bin").join(name));
    }

    pub(super) fn calls(&self) -> String {
        std::fs::read_to_string(self.dir.join("bin/calls.log")).unwrap_or_default()
    }

    pub(super) fn root(&self) -> PathBuf {
        self.dir.join("root")
    }

    /// Every directory and file of the home and the root, with its bytes: "nothing changed" is one comparison.
    pub(super) fn tree(&self) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
        let mut found = BTreeMap::new();
        for top in ["home", "root"] {
            walk(&self.dir, &self.dir.join(top), &mut found);
        }
        found
    }
}

fn walk(base: &Path, dir: &Path, found: &mut BTreeMap<PathBuf, Option<Vec<u8>>>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.strip_prefix(base).unwrap().to_path_buf();
        if path.is_dir() {
            found.insert(name, None);
            walk(base, &path, found);
        } else {
            found.insert(name, Some(std::fs::read(&path).unwrap()));
        }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
