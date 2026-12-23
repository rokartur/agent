//! What keeps an installed listener from running now or at the next boot, as `agent service status` names it. Every
//! check only reads: none enables lingering, starts a unit or asks for more rights.

use super::{Host, LABEL, Listener, Manager, UNIT};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Problem {
    Root,
    UserManagerUnavailable,
    LingerUnavailable,
    LingerDisabled,
    ServiceDisabled,
    ServiceStopped,
    RestartPending,
}

/// What root runs for a user who may not turn lingering on.
pub(super) const LINGER: &str = "sudo loginctl enable-linger \"$(id -un)\"";

impl Problem {
    pub(super) fn name(self) -> &'static str {
        match self {
            Problem::Root => "root",
            Problem::UserManagerUnavailable => "user-manager-unavailable",
            Problem::LingerUnavailable => "linger-unavailable",
            Problem::LingerDisabled => "linger-disabled",
            Problem::ServiceDisabled => "service-disabled",
            Problem::ServiceStopped => "service-stopped",
            Problem::RestartPending => "restart-pending",
        }
    }

    /// What happened, what was kept and how to go on.
    pub(super) fn advice(self, host: &Host) -> String {
        match (self, host.manager) {
            (Problem::Root, _) => {
                "You are root, and agent service belongs to a normal user: this is root's own service, if any. Nothing was changed. Run agent service status as the user that runs the listener.".into()
            }
            (Problem::UserManagerUnavailable, _) => {
                format!(
                    "systemd's user manager does not answer, so the listener cannot be checked or started. The service file is kept. Log in as this user or run `{LINGER}`, then run agent service status again."
                )
            }
            (Problem::LingerUnavailable, _) => {
                format!(
                    "loginctl did not say whether lingering is on, so the listener may stop when your last login session ends. Nothing was changed. If `loginctl show-user \"$(id -un)\" --property=Linger` says no, run `{LINGER}`."
                )
            }
            (Problem::LingerDisabled, _) => {
                format!(
                    "Lingering is off: the listener stops when your last login session ends and does not start at boot. The service stays installed. Run `{LINGER}`, then agent service status again."
                )
            }
            (Problem::ServiceDisabled, Manager::Launchd) => {
                format!("launchd has the service disabled, so it does not start at login. The service file is kept. Run `launchctl enable {}`, then agent service install.", host.target())
            }
            (Problem::ServiceDisabled, Manager::Systemd) => "The unit is not enabled, so it does not start at login. The service file is kept. Run agent service install to enable it again.".into(),
            (Problem::ServiceStopped, Manager::Launchd) => {
                format!("launchd has the service loaded but the listener does not run. Sessions that run keep running. Run agent service restart; {} says why it stopped.", host.log())
            }
            (Problem::ServiceStopped, Manager::Systemd) => {
                format!("The unit is installed but not active. Sessions that run keep running. Run agent service restart; `{}` says why it stopped.", host.log())
            }
            (Problem::RestartPending, _) => "The listener still runs the release from before the last update. Sessions that run keep running. Run agent service restart.".into(),
        }
    }
}

pub(super) fn problems(host: &Host, listener: Listener) -> Vec<Problem> {
    let mut found = Vec::new();
    if host.uid == 0 {
        found.push(Problem::Root);
    }
    match host.manager {
        Manager::Systemd => {
            let manager = host.run("systemctl", &["--user", "show-environment"]).is_ok();
            if !manager {
                found.push(Problem::UserManagerUnavailable);
            }
            match host.run("loginctl", &["show-user", &host.uid.to_string(), "--property=Linger", "--value"]).as_deref().map(str::trim) {
                Ok("yes") => {}
                Ok("no") => found.push(Problem::LingerDisabled),
                _ => found.push(Problem::LingerUnavailable),
            }
            // A manager that does not answer cannot say either; its own line is the one to act on.
            if manager {
                if host.run("systemctl", &["--user", "is-enabled", UNIT]).as_deref().map(str::trim) != Ok("enabled") {
                    found.push(Problem::ServiceDisabled);
                }
                if host.run("systemctl", &["--user", "is-active", UNIT]).is_err() {
                    found.push(Problem::ServiceStopped);
                }
            }
        }
        Manager::Launchd => {
            if host.run("launchctl", &["print-disabled", &host.domain()]).is_ok_and(|text| disabled(&text)) {
                found.push(Problem::ServiceDisabled);
            }
            // A service that is not loaded already reads "agent service install loads it".
            if listener == Listener::Stopped {
                found.push(Problem::ServiceStopped);
            }
        }
    }
    if host.pending().exists() {
        found.push(Problem::RestartPending);
    }
    found
}

/// `launchctl print-disabled` lists `"label" => disabled`, or `=> true` on older systems; other labels do not count.
fn disabled(text: &str) -> bool {
    let label = format!("\"{LABEL}\"");
    text.lines().filter_map(|line| line.trim().strip_prefix(label.as_str())).any(|state| matches!(state.trim().strip_prefix("=>").map(str::trim), Some("disabled" | "true")))
}

#[cfg(all(test, unix))]
mod tests {
    use super::super::fake::Scratch;
    use super::*;

    fn names(status: &str) -> Vec<&str> {
        status.lines().filter_map(|line| line.strip_prefix('[')?.split_once(']').map(|(name, _)| name)).collect()
    }

    #[test]
    fn a_healthy_service_reports_no_problem_and_status_changes_nothing() {
        let scratch = Scratch::new("healthy");
        let host = scratch.host(Manager::Systemd);
        scratch.install(&host);
        let before = scratch.tree();
        let status = host.status();
        assert!(status.starts_with("Running, pid 4242.\nLog: journalctl --user -u agent-tailnet.service\n"), "{status}");
        assert_eq!(names(&status), Vec::<&str>::new(), "{status}");
        assert_eq!(scratch.tree(), before, "status writes nothing");
        let calls = scratch.calls();
        assert!(!calls.contains("sudo") && !calls.contains(" enable") && !calls.contains("restart") && !calls.contains("daemon-reload"), "status only reads: {calls}");
    }

    #[test]
    fn systemd_status_tells_each_problem_apart() {
        let scratch = Scratch::new("systemd-problems");
        let host = scratch.host(Manager::Systemd);
        scratch.install(&host);
        let with = |flags: &[(&str, &str)]| {
            for (flag, text) in flags {
                scratch.flag(flag, text);
            }
            let status = host.status();
            for (flag, _) in flags {
                scratch.clear(flag);
            }
            status
        };
        assert_eq!(names(&with(&[("linger", "no\n")])), ["linger-disabled"]);
        assert_eq!(names(&with(&[("linger", "\n")])), ["linger-unavailable"]);
        assert_eq!(names(&with(&[("loginctl-fails", "")])), ["linger-unavailable"]);
        assert_eq!(names(&with(&[("unit-disabled", "")])), ["service-disabled"]);
        let stopped = with(&[("unit-stopped", "")]);
        assert!(stopped.starts_with("Installed, not running.\n"), "{stopped}");
        assert_eq!(names(&stopped), ["service-stopped"]);
        // No login session and no lingering: the manager is gone and loginctl has nothing to say about it.
        let gone = with(&[("no-user-manager", ""), ("linger", "no\n")]);
        assert!(gone.starts_with("Installed in "), "{gone}");
        assert_eq!(names(&gone), ["user-manager-unavailable", "linger-disabled"]);
        std::fs::write(host.pending(), "").unwrap();
        let pending = host.status();
        assert_eq!(names(&pending), ["restart-pending"]);
        for said in [&gone, &pending, &stopped] {
            for line in said.lines().filter(|line| line.starts_with('[')) {
                assert!(line.contains("Run ") || line.contains("run "), "each problem says how to go on: {line}");
            }
        }
        assert!(with(&[("linger", "no\n")]).contains("sudo loginctl enable-linger \"$(id -un)\""));
        assert!(!scratch.calls().contains("enable-linger"), "status names the command and never runs it");
    }

    #[test]
    fn launchd_status_reports_a_disabled_service_and_a_pending_restart() {
        let scratch = Scratch::new("launchd-problems");
        let host = scratch.host(Manager::Launchd);
        scratch.install(&host);
        scratch.flag("loaded", "");
        scratch.flag("pid", "77\n");
        // Another label that is disabled, and this one named as enabled, are no problem.
        scratch.flag("print-disabled", "disabled services = {\n\t\"com.apple.other\" => disabled\n\t\"com.rokartur.agent.tailnet\" => enabled\n\t\"com.rokartur.agent.tailnet.old\" => disabled\n}\n");
        let healthy = host.status();
        assert_eq!(healthy, format!("Running, pid 77.\nLog: {}\n", host.log()));
        for state in ["disabled", "true"] {
            scratch.flag("print-disabled", &format!("disabled services = {{\n\t\"com.rokartur.agent.tailnet\" => {state}\n}}\n"));
            let status = host.status();
            assert_eq!(names(&status), ["service-disabled"], "{status}");
            assert!(status.contains("launchctl enable gui/1000/com.rokartur.agent.tailnet"), "{status}");
        }
        scratch.clear("print-disabled");
        scratch.clear("pid");
        std::fs::write(host.pending(), "").unwrap();
        assert_eq!(names(&host.status()), ["service-stopped", "restart-pending"]);
        scratch.clear("loaded");
        let unloaded = host.status();
        assert!(unloaded.starts_with("Installed in ") && unloaded.contains("agent service install loads it."), "{unloaded}");
        assert_eq!(names(&unloaded), ["restart-pending"]);
    }
}
