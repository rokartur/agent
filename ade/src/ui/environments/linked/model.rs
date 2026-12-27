//! What the linked environments view means for the owner, as words and numbers the views draw: a link's state, its
//! access, pull request sharing on both sides, the weights of load balancing, and a linked session's records
//! (`linked-hosts-model.ts`). The map's layout is in `layout`.

use std::collections::BTreeMap;

use ade_host::linked_hosts::{Access, Forgotten, InboundView, InvitationView, LinkResult, LinkView, LinkedHostsView, Outcome, Pr, RequestState, RequestView, Status, There, normalize_address};
use serde_json::Value;

use crate::ui::environments::model::WEIGHTS;
use crate::ui::kit::badge::Tone;

pub const MINUTE: u64 = 60_000;
pub const HOUR: u64 = 60 * MINUTE;
pub const DAY: u64 = 24 * HOUR;

/// What every access picker says under the choice.
pub const ACCESS_NOTE: &str = "An agent never gets more access there than its own mode here. Below full access, it can change only sessions this link started, not that computer's own sessions, projects or settings.";

/// A line of the view with its color.
pub type Said = (Tone, String);

/// What a link's state means for the owner, in a sentence.
pub fn link_status(link: &LinkView) -> Said {
    let or = |none: &str| if link.detail.is_empty() { none.to_string() } else { link.detail.clone() };
    match link.status {
        Status::Expired => (Tone::Danger, "Expired. Link it again with a new pairing code.".into()),
        Status::Revoked => (Tone::Danger, or("Revoked on that computer. Link it again with a new pairing code.")),
        Status::Failing => (Tone::Danger, or("Its last call failed.")),
        Status::Unreachable => (Tone::Neutral, or("Not answering right now.")),
        Status::Unchecked => (Tone::Neutral, "Not checked yet.".into()),
        Status::Reachable => match link.expires_in_days {
            None => (Tone::Success, "Reachable".into()),
            Some(days) => (Tone::Warning, format!("Expires in {}. Link it again to renew.", plural(days.into(), "day"))),
        },
    }
}

/// A link that cannot be used until it is made again.
pub fn ended(link: &LinkView) -> bool {
    matches!(link.status, Status::Expired | Status::Revoked)
}

pub fn plural(count: u64, unit: &str) -> String {
    format!("{count} {unit}{}", if count == 1 { "" } else { "s" })
}

/// How long ago `at` was, in words.
pub fn since(at: u64, now: u64) -> String {
    let gone = now.saturating_sub(at);
    let ago = |by, unit| plural(gone / by, unit) + " ago";
    match gone {
        _ if at == 0 => "just now".into(),
        0..MINUTE => "just now".into(),
        MINUTE..HOUR => ago(MINUTE, "minute"),
        HOUR..DAY => ago(HOUR, "hour"),
        _ => ago(DAY, "day"),
    }
}

/// How long until `at`, in words; "now" once it passed.
pub fn until(at: u64, now: u64) -> String {
    let left = at.saturating_sub(now);
    let within = |by: u64, unit| format!("in {}", plural(left.div_ceil(by), unit));
    match left {
        0 => "now".into(),
        1..HOUR => within(MINUTE, "minute"),
        HOUR..DAY => within(HOUR, "hour"),
        _ => within(DAY, "day"),
    }
}

/// A computer linked to this one, in a line: its access, when it was last used and when it ends unused.
pub fn inbound_status(inbound: &InboundView, now: u64) -> String {
    let used = if inbound.used > inbound.created { format!("Last used {}", since(inbound.used, now)) } else { format!("Linked {}", since(inbound.created, now)) };
    let started = if inbound.started > 0 { format!(" · {} started here", plural(inbound.started.into(), "session")) } else { String::new() };
    format!("{} · {used}{started} · ends {} unless used", inbound.access.title(), until(inbound.expires, now))
}

/// An invitation's time left, for its row.
pub fn invitation_left(invitation: &InvitationView, now: u64) -> String {
    if invitation.expires > now { format!("Expires {}", until(invitation.expires, now)) } else { "Expired".into() }
}

/// A stored weight as one of the four a picker offers.
pub fn fold_weight(weight: u8) -> u8 {
    match weight {
        0 => 0,
        1..50 => 25,
        50 => 50,
        _ => 100,
    }
}

pub fn weight_title(weight: u8) -> &'static str {
    let folded = fold_weight(weight);
    WEIGHTS.iter().find(|(value, _)| *value == folded).map_or("Normal", |(_, title)| title)
}

/// Load balancing in a line: off, or the computers that do not weigh as the rest.
pub fn weight_summary(view: &LinkedHostsView) -> String {
    if !view.balancing {
        return "Off".into();
    }
    let links = view.links.iter().filter(|link| !ended(link)).map(|link| (link.label.as_str(), link.weight));
    let parts: Vec<String> =
        std::iter::once(("This computer", view.local_weight)).chain(links).filter(|(_, weight)| fold_weight(*weight) != 50).map(|(label, weight)| format!("{label}: {}", weight_title(weight))).collect();
    if parts.is_empty() { "Every computer weighs the same.".into() } else { parts.join(" · ") }
}

pub const PR_NOTE: &str = "Computers you trust here can read pull request data through each other's source control access. Turn it on on both computers. Read and act may use broader permissions than the computer that owns them. Its tokens never leave it.";

/// Pull request sharing with a linked computer, both sides at once: nothing goes through unless both allow it.
pub fn pr_sharing(link: &LinkView) -> Said {
    let label = &link.label;
    match (link.pr, link.pr.min(link.remote_pr)) {
        (Pr::Off, _) => (Tone::Neutral, "Off".into()),
        (_, Pr::Off) => (Tone::Warning, format!("On here. {label} does not share pull requests yet: turn it on there too.")),
        (Pr::Act, Pr::Read) => (Tone::Warning, format!("Reading only: {label} allows reading, not acting.")),
        (_, Pr::Act) => (Tone::Success, format!("Read and act through {label}.")),
        (_, Pr::Read) => (Tone::Success, format!("Read through {label}.")),
    }
}

/// Pull request sharing in a line: the computers at each permission.
pub fn pr_summary(view: &LinkedHostsView) -> String {
    let parts: Vec<String> = [Pr::Read, Pr::Act]
        .into_iter()
        .filter_map(|pr| {
            let links = view.links.iter().filter(|link| link.pr == pr).map(|link| link.label.as_str());
            let inbound = view.inbound.iter().filter(|inbound| inbound.pr == pr).map(|inbound| inbound.label.as_str());
            let mut names: Vec<&str> = Vec::new();
            for name in links.chain(inbound) {
                if !names.contains(&name) {
                    names.push(name);
                }
            }
            (!names.is_empty()).then(|| format!("{}: {}", pr.title(), names.join(", ")))
        })
        .collect();
    if parts.is_empty() { "Off".into() } else { parts.join(" · ") }
}

/// A line of "Link several…", in words and color.
pub fn outcome(outcome: &Outcome) -> (Tone, &'static str) {
    match outcome {
        Outcome::Linked => (Tone::Success, "Linked"),
        Outcome::Kept => (Tone::Success, "Already linked"),
        Outcome::Unreachable => (Tone::Neutral, "Not reachable"),
        Outcome::CodeRefused => (Tone::Danger, "Code refused"),
        Outcome::WrongEnvironment => (Tone::Danger, "Another computer answered"),
        Outcome::Failed => (Tone::Danger, "Failed"),
    }
}

/// The title of an agent's request to link a computer: the agent here asks to work there, never the other way.
pub fn request_title(request: &RequestView) -> String {
    let name = [request.name.trim(), request.address.trim()].into_iter().find(|name| !name.is_empty());
    format!("An agent asks to work on {}", name.unwrap_or("another computer"))
}

/// What became of a request, for its card once it was answered.
pub fn request_outcome(request: &RequestView) -> String {
    match request.state {
        RequestState::Pending => String::new(),
        _ if !request.outcome.is_empty() => request.outcome.clone(),
        RequestState::Declined => "Declined. The agent was told.".into(),
        RequestState::Linked => "Linked. The agent can use it now.".into(),
    }
}

/// A pairing code as typed: letters and digits, with or without dashes, as client access shows them.
pub fn looks_like_code(text: &str) -> bool {
    let code: Vec<char> = text.chars().filter(|char| !char.is_whitespace() && *char != '-').map(|char| char.to_ascii_uppercase()).collect();
    code.len() == 12 && code.iter().all(|char| "23456789ABCDEFGHJKLMNPQRSTUVWXYZ".contains(*char))
}

/// Why the host would refuse an address, empty for one it takes or none typed yet.
pub fn address_problem(text: &str) -> String {
    if text.trim().is_empty() { String::new() } else { normalize_address(text).err().unwrap_or_default() }
}

/// What kind of line a linked session's record makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    User,
    Agent,
    Tool,
    Turn,
    Error,
    Title,
    Waits,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub kind: Kind,
    pub text: String,
}

/// The lines of a session by their place in it, each once.
pub type Lines = BTreeMap<u64, Line>;

/// The lines of a linked session's transcript, as `linked_hosts_records` returns it, and whether a turn runs there.
/// Only text is taken from what the other computer sent; anything else in a record is left out.
pub fn read_transcript(transcript: &Value) -> (Lines, bool) {
    let records: Vec<&Value> = transcript["records"].as_array().into_iter().flatten().collect();
    (records.iter().filter_map(|record| line_of(record)).collect(), turn_runs(&records).unwrap_or(transcript["working"] == true))
}

/// The records of `session` in an `updates` event of a followed session, as lines, and whether a turn runs after them:
/// None when they neither start nor end one. What does not read is left out.
pub fn read_updates(data: &str, session: &str) -> (Lines, Option<bool>) {
    let updates: Value = serde_json::from_str(data).unwrap_or_default();
    let records: Vec<&Value> = updates.as_array().into_iter().flatten().filter(|update| update["session"] == session).map(|update| &update["record"]).collect();
    (records.iter().filter_map(|record| line_of(record)).collect(), turn_runs(&records))
}

fn turn_runs(records: &[&Value]) -> Option<bool> {
    records.iter().rev().find_map(|record| match record["event"]["type"].as_str()? {
        "turn_start" => Some(true),
        "turn_end" => Some(false),
        _ => None,
    })
}

fn line_of(record: &Value) -> Option<(u64, Line)> {
    const MAX: usize = 20_000;
    let (seq, event) = (record["seq"].as_u64()?, &record["event"]);
    let text = |name: &str| {
        let text = event[name].as_str().unwrap_or_default();
        match text.char_indices().nth(MAX) {
            Some((at, _)) => format!("{}…", &text[..at]),
            None => text.to_string(),
        }
    };
    let (kind, text) = match event["type"].as_str()? {
        "user" => (Kind::User, text("text")),
        "agent_text" => (Kind::Agent, text("text")),
        "tool_call" => (Kind::Tool, ["title", "name", "kind"].map(text).into_iter().find(|text| !text.is_empty()).unwrap_or("Tool call".into())),
        "turn_end" => (Kind::Turn, text("stop_reason")),
        "error" => (Kind::Error, text("message")),
        "title" => (Kind::Title, text("title")),
        "permission" | "question" => (Kind::Waits, "Waits for an answer from that computer's owner.".into()),
        _ => return None,
    };
    Some((seq, Line { kind, text }))
}

/// A session of a linked computer, as the link reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteSession {
    pub id: String,
    pub title: String,
    pub folder: String,
    /// This computer started it.
    pub started: bool,
}

/// The sessions `linked_hosts_sessions` returned: that computer's list, its private sessions left out there.
pub fn read_sessions(value: &Value) -> Vec<RemoteSession> {
    let ours: Vec<&str> = value["started"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let text = |session: &Value, name: &str| session[name].as_str().unwrap_or_default().to_string();
    let sessions = value["sessions"].as_array().into_iter().flatten().filter_map(|session| {
        let id = text(session, "id");
        let folder = ["folder", "cwd"].map(|name| text(session, name)).into_iter().find(|folder| !folder.is_empty()).unwrap_or_default();
        (!id.is_empty()).then(|| RemoteSession { started: ours.contains(&id.as_str()), id, title: text(session, "title"), folder })
    });
    sessions.collect()
}

impl RemoteSession {
    /// Its name in a list: its title, or what it is when it has none yet.
    pub fn name(&self) -> &str {
        if self.title.trim().is_empty() { "Untitled session" } else { self.title.trim() }
    }
}

/// What forgetting a link did, on both sides, and whether that needs the owner's eye.
pub fn forgotten_notice(forgotten: &Forgotten) -> Said {
    let label = &forgotten.label;
    match forgotten.there {
        There::Ended => (Tone::Success, format!("Forgot {label}. It ended the link there too.")),
        There::AlreadyEnded => (Tone::Success, format!("Forgot {label} here. The link had already ended there.")),
        There::NotTold => (
            Tone::Warning,
            format!("Forgot {label} here. Linked environments are off here, so {label} was not told: the link there ends once it goes unused, or when revoked there."),
        ),
        There::NoAnswer => (Tone::Warning, format!("Forgot {label} here. It did not answer, so the link ends there at its next call, or once it goes unused.")),
    }
}

/// What linking did: linked, linked again, and the link back when it was asked for.
pub fn linked_notice(result: &LinkResult, here: &str, asked_back: bool) -> Said {
    let (label, access) = (&result.linked.label, result.linked.access.title());
    let made = format!("Linked {label}{}, with {access}.", if result.linked.renewed { " again" } else { "" });
    match (asked_back, result.back.is_empty()) {
        (false, _) => (Tone::Success, made),
        (true, false) => (Tone::Warning, format!("{made} Could not link {label} back to {here}: {}", result.back)),
        (true, true) => (Tone::Success, format!("Linked {here} and {label} both ways.")),
    }
}

/// "Link several…" as the map's selection starts it: a line for each computer whose address is known, waiting for its
/// code, and a comment for the rest. Nothing is linked until the owner adds the codes.
pub fn several_draft(view: &LinkedHostsView, ids: &[String]) -> String {
    let mut lines = Vec::new();
    for id in ids {
        if let Some(link) = view.links.iter().find(|link| link.id == *id) {
            let label = &link.label;
            match link.routes.first() {
                _ if !ended(link) => lines.push(format!("# {label} is already linked.")),
                Some(route) => lines.extend([format!("# {label}: add a pairing code made on it after its address."), format!("{} ", route.origin)]),
                None => lines.push(format!("# {label}: its address, then a pairing code made on it.")),
            }
        } else if let Some(inbound) = view.inbound.iter().find(|inbound| id.strip_prefix("in:") == Some(&inbound.id)) {
            lines.push(format!("# {}: its address, then a pairing code made on it.", inbound.label));
        }
    }
    lines.join("\n")
}

/// How often the settings read the view again, in milliseconds: an invitation's time left shows in it. A switch or a
/// policy that changed is told by an event, so a disabled host is never polled.
pub fn interval(view: Option<&LinkedHostsView>) -> Option<u64> {
    let view = view.filter(|view| view.enabled && view.locked.is_empty())?;
    Some(if view.invitations.is_empty() { MINUTE } else { 5000 })
}

/// What turning linked environments off ends, asked before it is done.
pub fn off_note(view: &LinkedHostsView) -> String {
    let (out, into) = (view.links.iter().filter(|link| !ended(link)).count(), view.inbound.len());
    let mut parts = Vec::new();
    if out > 0 {
        parts.push(format!("agents here stop working on {out} linked {}", if out == 1 { "computer" } else { "computers" }));
    }
    if into > 0 {
        parts.push(format!("{into} {} refused", if into == 1 { "computer linked to this one is" } else { "computers linked to this one are" }));
    }
    format!("Until it is on again, {}. The links stay, and can be forgotten or revoked at any time.", parts.join(", and "))
}

/// What forgetting a link does, for the question asked before it.
pub fn forget_note(label: &str) -> String {
    format!(
        "Forget {label}? Agents here stop working there, and the link ends on {label} too if it answers. If it does not, it ends there at its next call, or after it goes unused."
    )
}

/// What revoking a computer's link to this one does.
pub fn revoke_note(label: &str) -> String {
    format!("Revoke {label}? Agents there stop working here at once, and its row under Authorized clients goes too. Sessions it started here stay, as yours.")
}

/// Its made-up computers are what the pieces draw too.
#[cfg(any(test, feature = "driver"))]
#[cfg_attr(not(test), allow(dead_code, unused_imports))]
pub mod tests {
    use ade_host::linked_hosts::{InvitationTicket, Linked, RouteView, Sharing};
    use serde_json::json;

    use super::*;

    pub const NOW: u64 = 1_800_000_000_000;

    /// A computer this one links to, reachable, linked two days ago. No real computer, address or code is in here.
    pub fn link() -> LinkView {
        LinkView {
            id: "l1".into(),
            environment: "env-studio".into(),
            label: "Studio".into(),
            own_label: "Studio".into(),
            icon: "server".into(),
            routes: vec![RouteView { origin: "https://studio.example.ts.net".into(), in_use: true, refused: false }],
            access: Access::Ask,
            pr: Pr::Off,
            remote_pr: Pr::Off,
            weight: 50,
            status: Status::Reachable,
            detail: String::new(),
            created: NOW - 2 * DAY,
            reached: NOW - 5 * MINUTE,
            expires: NOW + 28 * DAY,
            expires_in_days: None,
            often_offline: false,
            busy: 0,
            started: 0,
        }
    }

    pub fn inbound() -> InboundView {
        InboundView {
            id: "i1".into(),
            client: "c9".into(),
            environment: "env-laptop".into(),
            label: "Laptop".into(),
            access: Access::Ask,
            pr: Pr::Off,
            settings: false,
            created: NOW - DAY,
            used: NOW - DAY,
            expires: NOW + 29 * DAY,
            started: 0,
        }
    }

    pub fn invitation() -> InvitationView {
        InvitationView { id: "p1".into(), label: "Laptop".into(), access: Access::Ask, pr: Pr::Off, settings: false, expires: NOW + 4 * MINUTE }
    }

    pub fn ticket() -> InvitationTicket {
        InvitationTicket {
            id: "p1".into(),
            code: "WXYZ-2345-6789".into(),
            label: "Laptop".into(),
            access: Access::Ask,
            pr: Pr::Off,
            settings: false,
            addresses: vec!["https://desk.example.ts.net".into()],
            expires: NOW + 5 * MINUTE,
        }
    }

    pub fn request() -> RequestView {
        RequestView {
            id: "r1".into(),
            session: "s1".into(),
            name: "Build box".into(),
            address: "https://build.example.ts.net".into(),
            access: Access::Auto,
            reason: "Run the slow test suite there.".into(),
            created: NOW - MINUTE,
            state: RequestState::Pending,
            outcome: String::new(),
            link: String::new(),
        }
    }

    /// Linked environments on, one computer linked each way, client access on.
    pub fn linked() -> LinkedHostsView {
        LinkedHostsView {
            enabled: true,
            locked: String::new(),
            environment: "env-desk".into(),
            name: "Desk".into(),
            links: vec![link()],
            inbound: vec![inbound()],
            invitations: Vec::new(),
            requests: Vec::new(),
            balancing: false,
            local_weight: 50,
            local_busy: 0,
            accesses: Vec::new(),
            icons: ["", "laptop", "desktop", "server", "cloud", "terminal", "home", "box"].map(String::from).to_vec(),
            sharing: Sharing { on: true, addresses: vec!["https://desk.example.ts.net".into()] },
            link_days: 30,
            now: NOW,
        }
    }

    #[test]
    fn each_status_says_what_it_means_and_what_to_do() {
        let of = |status, detail: &str| link_status(&LinkView { status, detail: detail.into(), ..link() });
        assert_eq!(link_status(&link()), (Tone::Success, "Reachable".into()));
        assert_eq!(link_status(&LinkView { expires_in_days: Some(1), ..link() }), (Tone::Warning, "Expires in 1 day. Link it again to renew.".into()));
        assert_eq!(of(Status::Expired, "").1, "Expired. Link it again with a new pairing code.");
        assert!(of(Status::Revoked, "").1.starts_with("Revoked on that computer"));
        assert_eq!(of(Status::Failing, "It refused the call."), (Tone::Danger, "It refused the call.".into()));
        assert_eq!(of(Status::Unreachable, ""), (Tone::Neutral, "Not answering right now.".into()));
        assert_eq!(of(Status::Unchecked, "").1, "Not checked yet.");
        let gone = |status| ended(&LinkView { status, ..link() });
        assert!([Status::Expired, Status::Revoked].into_iter().all(gone));
        assert!(![Status::Reachable, Status::Unreachable, Status::Failing, Status::Unchecked].into_iter().any(gone));
    }

    #[test]
    fn times_read_as_words_both_ways() {
        assert_eq!([since(NOW - 30_000, NOW), since(0, NOW), since(NOW - 5 * MINUTE, NOW), since(NOW - 2 * DAY, NOW)], ["just now", "just now", "5 minutes ago", "2 days ago"]);
        assert_eq!([until(NOW + 30_000, NOW), until(NOW + 3 * DAY, NOW), until(NOW - 1, NOW)], ["in 1 minute", "in 3 days", "now"]);
    }

    #[test]
    fn a_computer_linked_to_this_one_says_its_access_its_use_and_its_end() {
        assert_eq!(inbound_status(&InboundView { started: 2, ..inbound() }, NOW), "Supervised · Linked 1 day ago · 2 sessions started here · ends in 29 days unless used");
        assert!(inbound_status(&InboundView { used: NOW - 5 * MINUTE, ..inbound() }, NOW).contains("Last used 5 minutes ago"));
        assert_eq!(invitation_left(&invitation(), NOW), "Expires in 4 minutes");
        assert_eq!(invitation_left(&InvitationView { expires: NOW, ..invitation() }, NOW), "Expired");
    }

    #[test]
    fn an_address_says_why_it_is_refused_once_something_is_typed() {
        assert_eq!([address_problem(" "), address_problem("https://box.example.com"), address_problem("http://localhost:4000")], ["", "", ""]);
        assert!(address_problem("studio").contains("not an address"));
        assert!(address_problem("http://studio.example.com").contains("plain http"));
    }

    #[test]
    fn a_pairing_code_is_twelve_letters_and_digits() {
        assert!(looks_like_code("WXYZ-2345-6789") && looks_like_code("wxyz 2345 6789"));
        assert!(!looks_like_code("WXYZ-2345-678"));
        assert!(!looks_like_code("WXYZ-2345-678O"), "no O, which reads as zero");
    }

    #[test]
    fn the_weight_summary_names_only_the_computers_that_do_not_weigh_as_the_rest() {
        assert_eq!([100, 80, 50, 49, 1, 0].map(fold_weight), [100, 100, 50, 25, 25, 0]);
        assert_eq!([100, 50, 25, 0].map(weight_title), ["Prefer", "Normal", "Less often", "Manual only"]);
        assert_eq!(weight_summary(&linked()), "Off");
        assert_eq!(weight_summary(&LinkedHostsView { balancing: true, ..linked() }), "Every computer weighs the same.");
        let gone = LinkView { id: "l2".into(), label: "Old".into(), weight: 25, status: Status::Expired, ..link() };
        let view = LinkedHostsView { balancing: true, local_weight: 0, links: vec![LinkView { weight: 100, ..link() }, gone], ..linked() };
        assert_eq!(weight_summary(&view), "This computer: Manual only · Studio: Prefer");
    }

    #[test]
    fn pull_requests_go_through_only_as_far_as_both_computers_allow() {
        let sharing = |pr, remote_pr| pr_sharing(&LinkView { pr, remote_pr, ..link() });
        assert_eq!(sharing(Pr::Off, Pr::Act), (Tone::Neutral, "Off".into()));
        assert_eq!(sharing(Pr::Read, Pr::Off).1, "On here. Studio does not share pull requests yet: turn it on there too.");
        assert_eq!(sharing(Pr::Act, Pr::Read).1, "Reading only: Studio allows reading, not acting.");
        assert_eq!(sharing(Pr::Act, Pr::Act), (Tone::Success, "Read and act through Studio.".into()));
        assert_eq!(sharing(Pr::Read, Pr::Act), (Tone::Success, "Read through Studio.".into()));
        assert_eq!(pr_summary(&linked()), "Off");
        let twice = vec![InboundView { pr: Pr::Act, ..inbound() }, InboundView { id: "i2".into(), pr: Pr::Act, ..inbound() }];
        assert_eq!(pr_summary(&LinkedHostsView { links: vec![LinkView { pr: Pr::Read, ..link() }], inbound: twice, ..linked() }), "Read PRs: Studio · Read and act: Laptop");
    }

    #[test]
    fn a_request_says_that_the_agent_here_asks_to_work_there() {
        let named = |name: &str, address: &str| request_title(&RequestView { name: name.into(), address: address.into(), ..request() });
        assert_eq!(request_title(&request()), "An agent asks to work on Build box");
        assert_eq!(named("", "https://gpu.example.ts.net"), "An agent asks to work on https://gpu.example.ts.net");
        assert_eq!(named(" ", ""), "An agent asks to work on another computer");
        assert_eq!(request_outcome(&request()), "");
        assert_eq!(request_outcome(&RequestView { state: RequestState::Declined, ..request() }), "Declined. The agent was told.");
        let linked = RequestView { state: RequestState::Linked, outcome: "The user linked Build box.".into(), ..request() };
        assert_eq!(request_outcome(&linked), "The user linked Build box.");
    }

    #[test]
    fn forgetting_and_linking_say_how_it_went_on_both_computers() {
        let forgot = |there| forgotten_notice(&Forgotten { label: "Studio".into(), there });
        assert_eq!(forgot(There::Ended), (Tone::Success, "Forgot Studio. It ended the link there too.".into()));
        assert_eq!(forgot(There::NotTold).0, Tone::Warning);
        assert!(forgot(There::NoAnswer).1.contains("It did not answer"));
        let result = |renewed, back: &str| LinkResult { linked: Linked { id: "l1".into(), label: "Studio".into(), access: Access::Auto, renewed }, back: back.into() };
        assert_eq!(linked_notice(&result(false, ""), "Desk", false), (Tone::Success, "Linked Studio, with Auto.".into()));
        assert_eq!(linked_notice(&result(true, ""), "Desk", false).1, "Linked Studio again, with Auto.");
        assert_eq!(linked_notice(&result(false, ""), "Desk", true).1, "Linked Desk and Studio both ways.");
        let half = linked_notice(&result(false, "Turn on client access first."), "Desk", true);
        assert_eq!(half, (Tone::Warning, "Linked Studio, with Auto. Could not link Studio back to Desk: Turn on client access first.".into()));
    }

    #[test]
    fn link_several_from_the_map_writes_what_it_knows_and_leaves_each_code_to_the_owner() {
        let old = RouteView { origin: "https://old.example.ts.net".into(), in_use: false, refused: false };
        let expired = LinkView { id: "l2".into(), label: "Old box".into(), status: Status::Expired, routes: vec![old], ..link() };
        let gone = LinkView { id: "l3".into(), label: "Gone".into(), status: Status::Revoked, routes: Vec::new(), ..link() };
        let view = LinkedHostsView { links: vec![link(), expired, gone], ..linked() };
        let draft = several_draft(&view, &["l1", "l2", "l3", "in:i1", "nothing"].map(String::from));
        assert_eq!(
            draft.split('\n').collect::<Vec<_>>(),
            [
                "# Studio is already linked.",
                "# Old box: add a pairing code made on it after its address.",
                "https://old.example.ts.net ",
                "# Gone: its address, then a pairing code made on it.",
                "# Laptop: its address, then a pairing code made on it.",
            ]
        );
    }

    #[test]
    fn a_transcript_keeps_only_the_text_of_what_it_knows() {
        let record = |seq: u64, event: Value| json!({"seq": seq, "at": NOW, "event": event});
        let transcript = json!({"records": [
            record(1, json!({"type": "user", "text": "Run the tests"})),
            record(2, json!({"type": "turn_start"})),
            record(3, json!({"type": "agent_text", "text": "<img src=x>"})),
            record(4, json!({"type": "tool_call", "title": "cargo test", "input": {"secret": "kept there"}})),
            record(5, json!({"type": "permission", "tool": "Bash"})),
            record(6, json!({"type": "something_new", "text": "?"})),
            {"seq": "7", "event": {"type": "user", "text": "no seq"}},
            null,
        ]});
        let (lines, working) = read_transcript(&transcript);
        assert!(working);
        let said: Vec<_> = lines.iter().map(|(seq, line)| (*seq, line.kind, line.text.as_str())).collect();
        assert_eq!(said, [(1, Kind::User, "Run the tests"), (3, Kind::Agent, "<img src=x>"), (4, Kind::Tool, "cargo test"), (5, Kind::Waits, "Waits for an answer from that computer's owner.")]);
        assert!(!read_transcript(&json!({"working": true, "records": [record(1, json!({"type": "turn_end"}))]})).1);
        assert_eq!(read_transcript(&Value::Null), (Lines::new(), false));
        let long = read_transcript(&json!({"records": [record(1, json!({"type": "agent_text", "text": "ł".repeat(30_000)}))]}));
        assert_eq!(long.0[&1].text.chars().count(), 20_001);
    }

    #[test]
    fn updates_take_the_followed_sessions_records_only() {
        let data = json!([
            {"session": "s1", "record": {"seq": 9, "event": {"type": "agent_text", "text": "done"}}},
            {"session": "s2", "record": {"seq": 10, "event": {"type": "agent_text", "text": "another session"}}},
            {"session": "s1", "record": {"seq": 11, "event": {"type": "turn_end", "stop_reason": "end_turn"}}},
        ]);
        let (lines, working) = read_updates(&data.to_string(), "s1");
        assert_eq!((lines.keys().copied().collect::<Vec<_>>(), working), (vec![9, 11], Some(false)));
        assert_eq!(read_updates("not json", "s1"), (Lines::new(), None));
    }

    #[test]
    fn the_session_list_takes_text_only_and_marks_the_sessions_this_computer_started() {
        let sessions = read_sessions(&json!({
            "sessions": [{"id": "a", "title": "Fix CI", "cwd": "/Users/me/app"}, {"id": "b", "title": 42, "folder": "/srv/build"}, {"id": "", "title": "no id"}, "nonsense"],
            "started": ["b", 7],
        }));
        let session = |id: &str, title: &str, folder: &str, started| RemoteSession { id: id.into(), title: title.into(), folder: folder.into(), started };
        assert_eq!(sessions, [session("a", "Fix CI", "/Users/me/app", false), session("b", "", "/srv/build", true)]);
        assert_eq!(sessions[1].name(), "Untitled session");
        assert!(read_sessions(&Value::Null).is_empty());
    }

    #[test]
    fn a_policy_or_the_switch_stops_the_reading_even_while_an_invitation_waits() {
        let waiting = LinkedHostsView { invitations: vec![invitation()], ..linked() };
        assert_eq!(interval(None), None);
        assert_eq!(interval(Some(&LinkedHostsView { locked: "Managed by policy".into(), ..waiting.clone() })), None);
        assert_eq!(interval(Some(&LinkedHostsView { enabled: false, ..waiting.clone() })), None);
        assert_eq!((interval(Some(&waiting)), interval(Some(&linked()))), (Some(5000), Some(MINUTE)));
    }
}
