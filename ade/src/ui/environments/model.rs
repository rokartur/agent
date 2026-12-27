//! What the interface says about a computer, a job on it and its weight. The host decides what is valid and what runs;
//! this only words what it reported.

use std::cmp::Ordering;
use std::time::{SystemTime, UNIX_EPOCH};

use ade_host::environments::{Backend, EnvironmentsView, HostKind, HostView, JobEvent, JobUpdate, Listener, LocalView, Service};

use crate::ui::kit::badge::Tone;

/// This computer, as an environment's id.
pub const LOCAL: &str = "local";
/// `default_environment` for the least loaded computer.
pub const AUTO: &str = "auto";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub label: String,
    pub tone: Tone,
    pub detail: String,
}

fn status(label: impl Into<String>, tone: Tone, detail: impl Into<String>) -> Status {
    Status { label: label.into(), tone, detail: detail.into() }
}

/// One line on a host's state, the most useful fact first.
pub fn host_status(host: &HostView, checked: bool) -> Status {
    if host.kind != HostKind::Tailnet {
        let Some(facts) = &host.facts else { return status("Not checked", Tone::Neutral, "Check it to see what it runs.") };
        if facts.agent.is_empty() {
            return status("No agent", Tone::Warning, "Set it up to install agent and its listener.");
        }
        if facts.tailscale.is_empty() {
            return status("No Tailscale", Tone::Warning, "Sessions reach a computer over your tailnet. Start Tailscale there, then check again.");
        }
        return status("Checked", Tone::Info, &facts.agent);
    }
    if !checked {
        return status("Not asked yet", Tone::Neutral, "Refresh asks Tailscale and the host.");
    }
    if !host.online {
        return status("Offline", Tone::Neutral, if host.saved { "Kept in the list while it is offline." } else { "It left the tailnet." });
    }
    match &host.listener {
        Listener::Up { sessions: 0, .. } => status("Ready", Tone::Success, "No session runs there."),
        Listener::Up { sessions, busy: 0 } => status("Ready", Tone::Success, format!("{sessions} running")),
        Listener::Up { sessions, busy } => status("Ready", Tone::Success, format!("{sessions} running, {busy} working")),
        Listener::Down { reason } => status("Not accepting", Tone::Warning, format!("Online, but its listener did not answer: {reason}")),
        Listener::Unknown => status("Online", Tone::Info, ""),
    }
}

/// Whether this computer accepts sessions, and the one thing to do when it does not.
pub fn local_status(local: &LocalView, platform: &str) -> Status {
    match &local.tailscale {
        None => return status("Not asked yet", Tone::Neutral, "Refresh reads Tailscale and the listener."),
        Some(Backend::Missing) => {
            let install = "Sessions move between your computers over Tailscale. Install it to use other computers or to accept sessions here.";
            return status("Tailscale not installed", Tone::Neutral, install);
        }
        Some(Backend::Stopped { state }) => return status(format!("Tailscale is {state}"), Tone::Warning, "Start Tailscale, then refresh."),
        Some(Backend::Failed { reason }) => return status("Tailscale failed", Tone::Danger, reason),
        Some(Backend::Running) => {}
    }
    if local.tagged {
        let belongs = "A tagged computer belongs to the tailnet, not to you: its listener admits no one and no listener admits it.";
        return status("Tagged device", Tone::Warning, belongs);
    }
    let port = local.port;
    if let Service::Running { pid } = local.service {
        return if local.listening {
            status("Accepting sessions", Tone::Success, format!("Listener runs, pid {pid}, on port {port}."))
        } else {
            status("Starting", Tone::Warning, format!("The listener runs, pid {pid}, and does not answer on port {port} yet. Refresh in a moment, or read its log."))
        };
    }
    if local.listening {
        return status("Accepting sessions", Tone::Warning, format!("A listener started by hand answers on port {port}. It stops with its terminal."));
    }
    match &local.service {
        _ if platform == "windows" => not_on_windows(),
        Service::Unsupported => not_on_windows(),
        Service::Stopped | Service::NotLoaded => status("Listener stopped", Tone::Warning, "Installed, not running. Restart it, or set it up again."),
        Service::Failed { reason } => status("Listener failed", Tone::Danger, reason),
        _ => status("Not accepting", Tone::Neutral, "No other computer can start a session here."),
    }
}

fn not_on_windows() -> Status {
    let run = "On Windows run `agent serve --tailnet` in a terminal that stays open. This computer can still use the others.";
    status("Not accepting", Tone::Neutral, run)
}

pub const WEIGHTS: [(u8, &str); 4] = [(100, "Prefer"), (50, "Normal"), (25, "Less often"), (0, "Manual only")];

/// `studio prefer · mini manual only`, the computers whose weight is not Normal; empty when all are.
pub fn weight_summary(view: &EnvironmentsView) -> String {
    let hosts = view.hosts.iter().filter(|host| host.name.is_some()).map(|host| (host.label.as_str(), host.weight));
    let rows = std::iter::once(("This computer", view.local.weight)).chain(hosts).filter(|(_, weight)| *weight != 50);
    let word = |weight| WEIGHTS.iter().find(|(value, _)| *value == weight).map(|(_, label)| label.to_lowercase()).unwrap_or_default();
    rows.map(|(label, weight)| format!("{label} {}", word(weight))).collect::<Vec<_>>().join(" · ")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenPrompt {
    pub prompt: String,
    pub text: String,
    pub secret: bool,
    pub confirm: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Line {
    pub seq: u64,
    pub text: String,
    pub error: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct JobState {
    pub lines: Vec<Line>,
    /// The questions `ssh` still waits on, oldest first.
    pub prompts: Vec<OpenPrompt>,
    /// Whether it went well, and what happened.
    pub end: Option<(bool, String)>,
}

/// `known` with `more`, each event once and in order: a replay after a reload and the live events overlap.
pub fn merge_job_events(known: &mut Vec<JobEvent>, more: Vec<JobEvent>) {
    for event in more {
        match known.binary_search_by_key(&event.seq, |known| known.seq) {
            Ok(at) => known[at] = event,
            Err(at) => known.insert(at, event),
        }
    }
}

/// What a job's events, in order, add up to.
pub fn fold_job(events: &[JobEvent]) -> JobState {
    let mut state = JobState::default();
    for event in events {
        match &event.update {
            JobUpdate::Line { text, error } => state.lines.push(Line { seq: event.seq, text: text.clone(), error: *error }),
            JobUpdate::Prompt { prompt, text, secret, confirm } => state.prompts.push(OpenPrompt { prompt: prompt.clone(), text: text.clone(), secret: *secret, confirm: *confirm }),
            JobUpdate::PromptClosed { prompt } => state.prompts.retain(|open| open.prompt != *prompt),
            JobUpdate::End { ok, message } => {
                state.prompts.clear();
                state.end = Some((*ok, message.clone()));
            }
        }
    }
    state
}

/// What a field would be refused for, so the form says it before the host does; the host checks again.
pub fn name_problem(name: &str) -> String {
    let name = name.trim();
    let inner = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'-';
    if name.is_empty() {
        String::new()
    } else if name.len() > 63 || !name.bytes().all(inner) || name.starts_with('-') || name.ends_with('-') {
        "Use the machine name `tailscale status` shows, such as studio: letters, digits and hyphens.".into()
    } else if [LOCAL, AUTO].contains(&name.to_lowercase().as_str()) {
        format!("{name} is reserved.")
    } else {
        String::new()
    }
}

pub fn target_problem(target: &str) -> &'static str {
    let target = target.trim();
    let allowed = |byte: u8| byte.is_ascii_alphanumeric() || b"._-@:[]%+".contains(&byte);
    let fine = target.len() <= 255 && target.bytes().all(allowed) && !target.starts_with(['-', '@']) && !target.ends_with('@');
    if target.is_empty() || fine { "" } else { "Use an alias from ~/.ssh/config or user@host." }
}

/// `3 min ago` for when the hosts were last asked, both in Unix milliseconds.
pub fn ago(then: u64, now: u64) -> String {
    let round = |value: u64, by: u64| (value + by / 2) / by;
    let seconds = round(now.saturating_sub(then), 1000);
    if seconds < 45 {
        return "just now".into();
    }
    let minutes = round(seconds, 60);
    if minutes < 60 {
        return format!("{minutes} min ago");
    }
    let hours = round(minutes, 60);
    if hours < 24 { format!("{hours} h ago") } else { format!("{} d ago", round(hours, 24)) }
}

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |now| now.as_millis() as u64)
}

/// The hosts a session can start on or move to, ready ones first.
pub fn startable(view: &EnvironmentsView) -> Vec<&HostView> {
    let rank = |host: &HostView| match host.listener {
        Listener::Up { .. } => 0,
        _ if host.online => 1,
        _ => 2,
    };
    let mut hosts: Vec<&HostView> = view.hosts.iter().filter(|host| host.name.is_some()).collect();
    hosts.sort_by(|a, b| rank(a).cmp(&rank(b)).then_with(|| by_name(&a.label, &b.label)));
    hosts
}

/// The order of names in a list, whatever their case; `localeCompare` in the web.
pub fn by_name(a: &str, b: &str) -> Ordering {
    a.to_lowercase().cmp(&b.to_lowercase()).then_with(|| b.cmp(a))
}

#[cfg(any(test, feature = "driver"))]
pub mod tests {
    #[cfg(test)]
    use ade_host::environments::{Facts, Route};

    use super::*;

    pub fn host(id: &str) -> HostView {
        HostView {
            id: id.into(),
            name: Some(id.into()),
            label: id.into(),
            icon: String::new(),
            kind: HostKind::Tailnet,
            online: true,
            saved: true,
            discovered: false,
            is_default: false,
            listener: Listener::Unknown,
            route: None,
            weight: 50,
            often_offline: false,
            facts: None,
        }
    }

    #[cfg(test)]
    fn routed(id: &str) -> HostView {
        HostView { id: format!("ssh:{id}"), name: None, kind: HostKind::Ssh, route: Some(Route::Ssh { target: id.into() }), ..host(id) }
    }

    pub fn local() -> LocalView {
        LocalView {
            name: "laptop".into(),
            login: "me@example.com".into(),
            tailscale: Some(Backend::Running),
            addresses: vec!["100.64.0.1".into()],
            tagged: false,
            serve_tailnet: true,
            port: 24368,
            service: Service::NotInstalled,
            service_log: String::new(),
            listening: false,
            weight: 50,
        }
    }

    pub fn view(hosts: Vec<HostView>) -> EnvironmentsView {
        EnvironmentsView {
            platform: "macos".into(),
            checked: Some(1),
            agent: "agent 0.1.149".into(),
            local: local(),
            default_environment: LOCAL.into(),
            balancing: false,
            remote_only: false,
            hosts,
            devices: Vec::new(),
            notices: Vec::new(),
        }
    }

    #[cfg(test)]
    fn event(seq: u64, update: JobUpdate) -> JobEvent {
        JobEvent { job: "j".into(), seq, update }
    }

    #[cfg(test)]
    fn line(seq: u64, text: &str) -> JobEvent {
        event(seq, JobUpdate::Line { text: text.into(), error: false })
    }

    #[test]
    fn a_host_says_what_was_asked_of_it() {
        assert_eq!(host_status(&host("studio"), false).label, "Not asked yet");
        let up = HostView { listener: Listener::Up { sessions: 3, busy: 1 }, ..host("studio") };
        assert_eq!(host_status(&up, true), status("Ready", Tone::Success, "3 running, 1 working"));
        let down = HostView { listener: Listener::Down { reason: "refused".into() }, ..host("studio") };
        assert_eq!(host_status(&down, true).label, "Not accepting");
        assert_eq!(host_status(&HostView { online: false, ..host("studio") }, true).label, "Offline");
    }

    #[test]
    fn a_host_known_by_its_route_needs_a_check_then_agent_then_tailscale() {
        let mut box_ = routed("box");
        assert_eq!(host_status(&box_, true).label, "Not checked");
        box_.facts = Some(Facts { os: "Linux".into(), arch: "x86_64".into(), ..Facts::default() });
        assert_eq!(host_status(&box_, true).label, "No agent");
        box_.facts = Some(Facts { agent: "agent 0.1.149".into(), ..Facts::default() });
        assert_eq!(host_status(&box_, true).label, "No Tailscale");
    }

    #[test]
    fn this_computer_names_the_missing_piece_most_basic_first() {
        let label = |local: LocalView| local_status(&local, "macos").label;
        assert_eq!(label(LocalView { tailscale: None, ..local() }), "Not asked yet");
        assert_eq!(label(LocalView { tailscale: Some(Backend::Missing), ..local() }), "Tailscale not installed");
        assert_eq!(local_status(&LocalView { tailscale: Some(Backend::Stopped { state: "Stopped".into() }), ..local() }, "macos").tone, Tone::Warning);
        assert_eq!(label(LocalView { tagged: true, ..local() }), "Tagged device");
        assert_eq!(label(local()), "Not accepting");
        let running = LocalView { service: Service::Running { pid: 7 }, ..local() };
        assert_eq!(label(running.clone()), "Starting");
        let answers = local_status(&LocalView { listening: true, ..running }, "macos");
        assert_eq!((answers.label.as_str(), answers.tone), ("Accepting sessions", Tone::Success));
        let by_hand = local_status(&LocalView { listening: true, ..local() }, "macos");
        assert_eq!((by_hand.label.as_str(), by_hand.tone), ("Accepting sessions", Tone::Warning));
    }

    #[test]
    fn a_replay_and_the_live_events_merge_once_and_in_order() {
        let mut events = Vec::new();
        merge_job_events(&mut events, vec![line(3, "c"), line(2, "b")]);
        merge_job_events(&mut events, vec![line(1, "a"), line(2, "b")]);
        assert_eq!(events.iter().map(|event| event.seq).collect::<Vec<_>>(), [1, 2, 3]);
    }

    #[test]
    fn a_question_stays_open_until_it_closes_or_the_job_ends() {
        let prompt = event(2, JobUpdate::Prompt { prompt: "p1".into(), text: "Password:".into(), secret: true, confirm: false });
        let open = OpenPrompt { prompt: "p1".into(), text: "Password:".into(), secret: true, confirm: false };
        assert_eq!(fold_job(&[line(1, "a"), prompt.clone()]).prompts, [open]);
        assert!(fold_job(&[prompt.clone(), event(3, JobUpdate::PromptClosed { prompt: "p1".into() })]).prompts.is_empty());
        let ended = fold_job(&[prompt, event(3, JobUpdate::End { ok: false, message: "Canceled.".into() })]);
        assert_eq!(ended, JobState { end: Some((false, "Canceled.".into())), ..JobState::default() });
    }

    #[test]
    fn a_name_is_one_dns_label_and_not_a_reserved_word() {
        assert_eq!([name_problem("studio"), name_problem(" mac-mini ")], ["", ""]);
        assert!(!name_problem("-o ProxyCommand=x").is_empty());
        assert!(!name_problem("studio.tail.ts.net").is_empty());
        assert_eq!(name_problem("Local"), "Local is reserved.");
    }

    #[test]
    fn an_ssh_target_cannot_start_an_option_or_carry_a_space() {
        assert_eq!([target_problem("me@box"), target_problem("[fe80::1%en0]")], ["", ""]);
        for bad in ["-oProxyCommand=x", "box; rm -rf /", "@box"] {
            assert!(!target_problem(bad).is_empty(), "{bad}");
        }
    }

    #[test]
    fn weights_other_than_normal_are_summed_up() {
        let hosts = vec![HostView { weight: 100, ..host("studio") }, HostView { weight: 0, ..host("mini") }, HostView { weight: 25, ..routed("box") }];
        assert_eq!(weight_summary(&view(hosts)), "studio prefer · mini manual only");
        assert_eq!(weight_summary(&view(vec![host("studio")])), "");
    }

    #[test]
    fn ready_hosts_come_first_and_routes_without_a_name_never() {
        let ready = HostView { listener: Listener::Up { sessions: 0, busy: 0 }, ..host("studio") };
        let view = view(vec![HostView { online: false, ..host("zed") }, host("mini"), routed("box"), ready]);
        assert_eq!(startable(&view).iter().map(|host| host.id.as_str()).collect::<Vec<_>>(), ["studio", "mini", "zed"]);
    }

    #[test]
    fn ago_rounds_to_the_unit_a_glance_needs() {
        let said = [10_000, 180_000, 2 * 3_600_000, 3 * 86_400_000].map(|now| ago(0, now));
        assert_eq!(said, ["just now", "3 min ago", "2 h ago", "3 d ago"]);
    }
}
