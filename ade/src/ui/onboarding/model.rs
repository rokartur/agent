//! The welcome page's rules (`onboarding-model.ts`): which agents lead the page, what Set up does next for one, the
//! numbered steps of an open agent, which found projects start picked, where the page lands and what it reports, when
//! the star prompt asks, and the rows of the New session menu. Nothing here reads or writes; the page gives it what it
//! decides on.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};

use ade_host::onboarding::{AuthFlow, AuthInteraction, AuthPhase, CredentialField, ImportSelection, InstallPhase, InstallState, ProjectCandidate};
use ade_host::providers::{Auth, AuthState, Health, ProviderEntry, ProviderStatus};

/// Agent and Antigravity head the page whatever their state; Claude Code and Codex follow with `providers.showAll`.
const FIRST_CLASS: [&str; 4] = ["agent-serve", "antigravity", "claudeAgent", "codex"];

/// The agents whose sign-in runs on the page: their CLIs print a sign-in page and take its code.
const SIGNS_IN_HERE: [&str; 3] = ["claudeAgent", "codex", "antigravity"];

/// Claude Code and Codex report a missing sign-in, so a failed check there is not one.
const REPORTS_SIGNED_OUT: [&str; 2] = ["claudeAgent", "codex"];

/// An agent as the page knows it: its catalog entry, and its status once checked, or why the check failed.
#[derive(Clone, Debug)]
pub struct Agent {
    pub entry: ProviderEntry,
    pub status: Option<ProviderStatus>,
    pub failure: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentState {
    Disabled,
    Checking,
    Install,
    SignIn,
    Ready,
    Attention,
}

/// The next thing Set up does for an agent. `Wait` means its status is still being checked; `Done` means the page has
/// nothing left to do, and Settings → Providers handles anything that remains, such as an agent Agent cannot install.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetupStep {
    Wait,
    TurnOn,
    Install,
    SignIn,
    TerminalSignIn,
    Done,
}

impl Agent {
    pub fn id(&self) -> &str {
        &self.entry.id
    }

    /// Its state for new sessions.
    pub fn state(&self) -> AgentState {
        if !self.entry.enabled {
            return AgentState::Disabled;
        }
        if self.entry.path.is_none() {
            return AgentState::Install;
        }
        let Some(status) = &self.status else {
            return if self.failure.is_some() { AgentState::Attention } else { AgentState::Checking };
        };
        match (status.health, status.auth.state) {
            (Health::Disabled, _) => AgentState::Disabled,
            (Health::Missing, _) => AgentState::Install,
            (_, AuthState::SignedOut) => AgentState::SignIn,
            (Health::Ready, _) => AgentState::Ready,
            _ => AgentState::Attention,
        }
    }

    pub fn step(&self) -> SetupStep {
        let state = self.state();
        match state {
            AgentState::Disabled => return SetupStep::TurnOn,
            AgentState::Checking => return SetupStep::Wait,
            AgentState::Install => return if self.entry.install.trim().is_empty() { SetupStep::Done } else { SetupStep::Install },
            _ => {}
        }
        // Agents such as Antigravity check credentials only on first use, so an unverified install still gets a sign-in.
        let unproven = self.status.as_ref().is_some_and(|status| status.auth.state != AuthState::SignedIn) && !REPORTS_SIGNED_OUT.contains(&self.id());
        if state != AgentState::SignIn && !(state == AgentState::Attention && unproven) {
            SetupStep::Done
        } else if self.signs_in_here() {
            SetupStep::SignIn
        } else if self.entry.can_login {
            SetupStep::TerminalSignIn
        } else {
            SetupStep::Done
        }
    }

    pub fn signs_in_here(&self) -> bool {
        SIGNS_IN_HERE.contains(&self.id())
    }

    /// The line under its name in a list: the check's, else what settings and `PATH` already say.
    pub fn row_status(&self) -> String {
        if !self.entry.enabled {
            return "Turned off".into();
        }
        if self.entry.path.is_none() {
            return "Not installed".into();
        }
        self.status.as_ref().map(|status| status.headline.clone()).or_else(|| self.failure.clone()).unwrap_or_else(|| "Checking…".into())
    }

    /// What a row says of an agent Set up has nothing left to do for: its check, else its catalog note.
    pub fn done_detail(&self) -> String {
        if self.entry.path.is_none() {
            return if self.entry.note.is_empty() { "Not installed".into() } else { self.entry.note.clone() };
        }
        let headline = self.status.as_ref().map(|status| status.headline.clone()).filter(|line| !line.is_empty());
        headline.or_else(|| self.failure.clone()).unwrap_or_default()
    }
}

/// One line of what a check found of the sign-in.
pub fn auth_text(auth: Option<&Auth>) -> String {
    let Some(auth) = auth else { return "Not checked yet".into() };
    match auth.state {
        AuthState::SignedOut => "Not signed in".into(),
        AuthState::Unknown => "The CLI does not say whether it is signed in".into(),
        AuthState::SignedIn => {
            let who = if !auth.email.is_empty() {
                format!("Signed in as {}", auth.email)
            } else if !auth.method.is_empty() {
                format!("Signed in with {}", auth.method)
            } else {
                "Signed in".into()
            };
            if auth.plan.is_empty() { who } else { format!("{who} · {}", auth.plan) }
        }
    }
}

/// The agents the page offers, Agent first. The rest of the list is there for the threads they began.
pub fn offered(entries: &[ProviderEntry]) -> Vec<ProviderEntry> {
    let mut offered: Vec<ProviderEntry> = entries.iter().filter(|entry| entry.offered).cloned().collect();
    if offered.len() < entries.len() {
        offered.sort_by_key(|entry| entry.id != "agent-serve");
    }
    offered
}

#[derive(Clone, Debug, Default)]
pub struct Groups {
    pub checking: bool,
    pub ready: usize,
    pub first_class: Vec<Agent>,
    /// The others already on the computer, by state, then name.
    pub found: Vec<Agent>,
    /// The ones to add, by name, with those still being checked, so a slow check drops none.
    pub available: Vec<Agent>,
}

pub fn group_agents(agents: Vec<Agent>) -> Groups {
    let mut groups = Groups::default();
    let mut first: [Option<Agent>; FIRST_CLASS.len()] = Default::default();
    for agent in agents {
        let state = agent.state();
        groups.ready += usize::from(state == AgentState::Ready);
        groups.checking |= state == AgentState::Checking;
        match FIRST_CLASS.iter().position(|id| *id == agent.id()) {
            Some(place) if first[place].is_none() => first[place] = Some(agent),
            _ if found_order(state).is_some() => groups.found.push(agent),
            _ => groups.available.push(agent),
        }
    }
    groups.first_class = first.into_iter().flatten().collect();
    groups.found.sort_by_key(|agent| (found_order(agent.state()), agent.entry.name.to_lowercase()));
    groups.available.sort_by_key(|agent| agent.entry.name.to_lowercase());
    groups
}

/// Ready agents first, then ones that need a sign-in or a look. Never ranked by vendor.
fn found_order(state: AgentState) -> Option<u8> {
    match state {
        AgentState::Ready => Some(0),
        AgentState::SignIn => Some(1),
        AgentState::Attention => Some(2),
        _ => None,
    }
}

pub fn installing(install: Option<&InstallState>) -> bool {
    install.is_some_and(|install| install.phase == InstallPhase::Running)
}

pub fn signing_in(flow: Option<&AuthFlow>) -> bool {
    flow.is_some_and(|flow| matches!(flow.phase, AuthPhase::Starting | AuthPhase::Waiting | AuthPhase::Verifying))
}

/// A sign-in that shows no page to open and no field yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignInStatus {
    Idle,
    Starting,
    Verifying,
    Failed,
    Stopped,
}

/// One numbered step of an open agent's setup. Install comes first; the sign-in steps follow its CLI's sign-in.
#[derive(Clone, Debug, PartialEq)]
pub enum AgentStep {
    Install,
    TerminalSignIn,
    SignIn { status: SignInStatus, message: Option<String> },
    /// The page the user opens, which the host opens on the click.
    OpenPage { host: String },
    PasteCode { host: String },
    Credentials { fields: Vec<CredentialField> },
}

/// An open agent's numbered steps and the index of the current one: their count once all are done. `opened` says that
/// the user opened the sign-in page, which the agent's CLI cannot see.
pub fn agent_steps(step: SetupStep, flow: Option<&AuthFlow>, opened: bool, signs_in_here: bool) -> (Vec<AgentStep>, usize) {
    let installing = matches!(step, SetupStep::Wait | SetupStep::TurnOn | SetupStep::Install);
    let mut steps = vec![AgentStep::Install];
    if step == SetupStep::TerminalSignIn || installing && !signs_in_here {
        steps.push(AgentStep::TerminalSignIn);
    } else {
        steps.extend(sign_in_steps(flow));
    }
    let current = match step {
        SetupStep::Done => steps.len(),
        _ if installing => 0,
        _ if opened && steps.len() > 2 && matches!(steps[1], AgentStep::OpenPage { .. }) => 2,
        _ => 1,
    };
    (steps, current)
}

fn sign_in_steps(flow: Option<&AuthFlow>) -> Vec<AgentStep> {
    let plain = |status| vec![AgentStep::SignIn { status, message: None }];
    let Some(flow) = flow else { return plain(SignInStatus::Idle) };
    match flow.phase {
        // A finished sign-in waits for the agent's status to say so.
        AuthPhase::Succeeded => return plain(SignInStatus::Verifying),
        AuthPhase::Failed => return vec![AgentStep::SignIn { status: SignInStatus::Failed, message: Some(flow.message.clone()).filter(|message| !message.is_empty()) }],
        AuthPhase::Cancelled => return plain(SignInStatus::Stopped),
        _ => {}
    }
    match &flow.interaction {
        Some(AuthInteraction::Browser { host, accepts_code, .. }) => {
            let open = AgentStep::OpenPage { host: host.clone() };
            if *accepts_code { vec![open, AgentStep::PasteCode { host: host.clone() }] } else { vec![open] }
        }
        Some(AuthInteraction::Credentials { fields }) => vec![AgentStep::Credentials { fields: fields.clone() }],
        None => plain(if flow.phase == AuthPhase::Verifying { SignInStatus::Verifying } else { SignInStatus::Starting }),
    }
}

/// Adds agents to the Set up queue in the order given, keeping the ones already there first.
pub fn enqueue(queue: &mut Vec<String>, ids: &[String]) {
    for id in ids {
        if !queue.contains(id) {
            queue.push(id.clone());
        }
    }
}

struct Source {
    id: &'static str,
    name: &'static str,
    providers: &'static [&'static str],
}

/// The agents whose session history the scan reads, by the provider ids that run them.
const IMPORT_SOURCES: [Source; 3] = [
    Source { id: "claudeAgent", name: "Claude Code", providers: &["claudeAgent", "claude-terminal"] },
    Source { id: "codex", name: "Codex", providers: &["codex", "codex-terminal"] },
    Source { id: "pi", name: "Pi", providers: &["pi"] },
];

/// The ids of the histories, in the columns a row of the project list has for them.
pub fn source_ids() -> impl Iterator<Item = &'static str> {
    IMPORT_SOURCES.iter().map(|source| source.id)
}

/// The history the scan reads: each agent turned on.
pub fn import_sources(entries: &[ProviderEntry]) -> Vec<&'static str> {
    let on = |source: &&Source| entries.iter().any(|entry| entry.enabled && source.providers.contains(&entry.id.as_str()));
    IMPORT_SOURCES.iter().filter(on).map(|source| source.id).collect()
}

/// "Claude Code, Codex, and Pi": the sources in a sentence.
pub fn sources_label(sources: &[&str]) -> String {
    let names: Vec<&str> = IMPORT_SOURCES.iter().filter(|source| sources.contains(&source.id)).map(|source| source.name).collect();
    match names.as_slice() {
        [] => String::new(),
        [one] => one.to_string(),
        [one, two] => format!("{one} and {two}"),
        [first @ .., last] => format!("{}, and {last}", first.join(", ")),
    }
}

pub fn source_name(id: &str) -> &str {
    IMPORT_SOURCES.iter().find(|source| source.id == id).map_or(id, |source| source.name)
}

const RECENT: u64 = 30 * 24 * 60 * 60 * 1000;
const ENOUGH_THREADS: u32 = 3;

/// Git repositories active in the last 30 days with at least three conversations: the ones picked by default.
pub fn recent(candidate: &ProjectCandidate, now: u64) -> bool {
    candidate.git.is_some() && candidate.thread_count >= ENOUGH_THREADS && candidate.last_active_at >= now.saturating_sub(RECENT) && candidate.last_active_at <= now
}

/// A path as project folders are compared: without a trailing separator.
fn normalized(path: &str) -> &str {
    let trimmed = path.trim_end_matches(['/', '\\']);
    if trimmed.is_empty() { path } else { trimmed }
}

/// Whether a found folder is not a project yet. The live project list decides, once there is one: the scan can be
/// minutes old.
pub fn is_new<'a>(candidate: &ProjectCandidate, projects: Option<impl IntoIterator<Item = &'a str>>) -> bool {
    match projects {
        Some(projects) => !projects.into_iter().any(|path| normalized(path) == normalized(&candidate.path)),
        None => !candidate.added,
    }
}

/// Whether a kept selection says anything: that a project was listed, or that the user opted out.
pub fn says_something(selection: &ImportSelection) -> bool {
    !selection.known_keys.is_empty() || selection.opted_out
}

/// The picked projects: none once the user opted out; else the picks among the projects they saw, and the recent new
/// ones among those found later. A project's key is its path.
pub fn selected<'a>(candidates: &'a [ProjectCandidate], recent: &HashSet<String>, selection: Option<&ImportSelection>) -> Vec<&'a ProjectCandidate> {
    let nothing = ImportSelection::default();
    let selection = selection.unwrap_or(&nothing);
    if selection.opted_out {
        return Vec::new();
    }
    let (known, picked): (HashSet<&String>, HashSet<&String>) = (selection.known_keys.iter().collect(), selection.keys.iter().collect());
    candidates.iter().filter(|candidate| if known.contains(&candidate.path) { picked.contains(&candidate.path) } else { recent.contains(&candidate.path) }).collect()
}

/// What the master checkbox picks: recent new projects, else any new ones, else everything listed.
pub fn default_keys(candidates: &[ProjectCandidate], recent: &HashSet<String>, new: &HashSet<String>) -> HashSet<String> {
    [recent, new].into_iter().find(|keys| !keys.is_empty()).cloned().unwrap_or_else(|| candidates.iter().map(|candidate| candidate.path.clone()).collect())
}

#[derive(Debug)]
pub struct ProjectGroup {
    pub key: String,
    pub label: String,
    pub candidates: Vec<ProjectCandidate>,
    pub threads: u32,
    pub last_active_at: u64,
}

/// Checkouts of one repository go together, newest first; folders outside Git come beside them.
pub fn group_projects(candidates: &[ProjectCandidate]) -> (Vec<ProjectGroup>, Vec<ProjectCandidate>) {
    let (mut groups, mut other) = (Vec::<ProjectGroup>::new(), Vec::new());
    for candidate in candidates {
        let Some(git) = &candidate.git else {
            other.push(candidate.clone());
            continue;
        };
        let key = git.remote_key.as_ref().map_or_else(|| format!("path:{}", candidate.path), |remote| format!("remote:{remote}"));
        match groups.iter_mut().find(|group| group.key == key) {
            Some(group) => {
                group.candidates.push(candidate.clone());
                group.threads += candidate.thread_count;
                group.last_active_at = group.last_active_at.max(candidate.last_active_at);
            }
            None => groups.push(ProjectGroup {
                key,
                label: git.repository.clone().unwrap_or_else(|| candidate.title.clone()),
                candidates: vec![candidate.clone()],
                threads: candidate.thread_count,
                last_active_at: candidate.last_active_at,
            }),
        }
    }
    groups.sort_by_key(|group| (std::cmp::Reverse(group.last_active_at), group.label.to_lowercase()));
    (groups, other)
}

/// Where the page lands: the first picked project that got history, else the first one finished.
pub fn landing(selection: &[String], with_history: &HashMap<String, String>, finished: &HashMap<String, String>) -> Option<String> {
    [with_history, finished].into_iter().find_map(|projects| selection.iter().find_map(|key| projects.get(key))).cloned()
}

fn plural(count: usize, one: &str, other: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { other })
}

fn threads(count: usize) -> String {
    plural(count, "thread", "threads")
}

/// What an import that left something behind says. Empty when every picked project and its history came in.
pub fn import_warning(imported: usize, skipped: usize, complete: bool) -> String {
    let left = format!("{} could not be imported.", threads(skipped));
    match (imported, skipped) {
        _ if complete => String::new(),
        (0, 0) => "Could not import thread history.".into(),
        (0, _) => left,
        (_, 0) => format!("Imported {}. Some thread history could not be imported.", threads(imported)),
        _ => format!("Imported {}. {left}", threads(imported)),
    }
}

pub fn imported_title(count: usize) -> String {
    format!("Imported {}", threads(count))
}

/// The Start button's words.
pub fn start_label(importing: bool, selected: usize, new: usize) -> String {
    match (importing, selected, new) {
        (true, 0, _) => "Starting…".into(),
        (true, ..) => "Importing…".into(),
        (_, _, 1..) => format!("Import {} and start", plural(new, "project", "projects")),
        (_, 1.., _) => "Import threads and start".into(),
        _ => "Start".into(),
    }
}

/// The headline: a bright first sentence and a muted second one.
pub fn headline(ready: usize) -> (&'static str, String) {
    match ready {
        0 => ("Set up your agents.", "Install, sign in, paste a code.".into()),
        _ => ("You're set.", format!("{} ready.", plural(ready, "agent", "agents"))),
    }
}

/// The master checkbox's line.
pub fn import_label(selected: usize) -> String {
    match selected {
        0 => "Import projects and their threads".into(),
        _ => format!("Import {}", plural(selected, "project and its threads", "projects and their threads")),
    }
}

pub fn folder_count(count: usize) -> String {
    plural(count, "folder", "folders")
}

/// A folder path as a muted parent and its name, which stays whole when the row is narrow: `(parent, name)`.
pub fn split_path(path: &str) -> (&str, &str) {
    let slash = |letter: char| letter == '/' || letter == '\\';
    let trimmed = path.trim_end_matches(slash);
    let letters = trimmed.as_bytes();
    let drive = trimmed.len() < path.len() && letters.len() == 2 && letters[0].is_ascii_alphabetic() && letters[1] == b':';
    // `\\server\share`, the root of a network drive.
    let share = path.starts_with(slash) && path[1..].starts_with(slash) && {
        let parts: Vec<&str> = trimmed[2.min(trimmed.len())..].split(slash).collect();
        parts.len() == 2 && parts.iter().all(|part| !part.is_empty())
    };
    if trimmed.is_empty() || drive || share {
        return ("", path);
    }
    trimmed.split_at(trimmed.rfind(slash).map_or(0, |at| at + 1))
}

/// How long ago, as the project list shows it: now, 5m, 3h, 12d.
pub fn age_label(at: u64, now: u64) -> String {
    match now.saturating_sub(at) / 1000 {
        0..60 => "now".into(),
        seconds @ 60..3_600 => format!("{}m", seconds / 60),
        seconds @ 3_600..86_400 => format!("{}h", seconds / 3_600),
        seconds => format!("{}d", seconds / 86_400),
    }
}

/// The star prompt asks once more than this many prompts were sent.
const PROMPTS_BEFORE_ASKING: u32 = 5;

/// Where the star prompt keeps its count and a dismissal: separate keys, so a count never undoes a dismissal.
const STAR_SENT_KEY: &str = "agent:github-star-prompt:sent";
pub const STAR_DISMISSED_KEY: &str = "agent:github-star-prompt:dismissed";

/// What the star prompt reads and does.
pub trait StarPrompt {
    fn stored(&self, key: &str) -> Option<String>;
    fn store(&self, key: &str, value: String);
    /// Whether Agent recorded a dismissal, which all windows share; None when it cannot say.
    async fn dismissal(&self) -> Option<bool>;
    /// Whether the GitHub CLI's account starred Agent already, which Agent then records as a dismissal; None when it
    /// cannot tell.
    async fn starred(&self) -> Option<bool>;
    /// Ends once the focused window went a while without input.
    async fn idle(&self);
    /// Shows the prompt; false when no window can show it now.
    fn show(&self) -> bool;
}

/// The star prompt's rules: counts sent prompts and, after more than five, asks once per launch when the user is idle.
/// Never asks once the prompt was dismissed here, in another window or on an earlier run, once the GitHub CLI's account
/// starred Agent, or when any of that cannot be read.
#[derive(Default)]
pub struct StarSession {
    shown: Cell<bool>,
    asking: Cell<bool>,
    dismissed: Cell<bool>,
}

impl StarSession {
    pub fn is_dismissed(&self, prompt: &impl StarPrompt) -> bool {
        self.dismissed.get() || prompt.stored(STAR_DISMISSED_KEY).as_deref() == Some("true")
    }

    /// For the rest of this launch, whatever the storage says.
    pub fn note_dismissal(&self) {
        self.dismissed.set(true);
    }

    fn dismiss(&self, prompt: &impl StarPrompt) {
        self.note_dismissal();
        prompt.store(STAR_DISMISSED_KEY, "true".into());
    }

    /// Reads the latest answer each time: another window can dismiss meanwhile.
    async fn may_ask(&self, prompt: &impl StarPrompt) -> bool {
        if self.is_dismissed(prompt) {
            return false;
        }
        let stored = prompt.dismissal().await;
        if stored == Some(true) {
            self.dismiss(prompt);
        }
        stored == Some(false)
    }

    pub async fn prompt_sent(&self, prompt: &impl StarPrompt) {
        if self.shown.get() || self.asking.get() || self.is_dismissed(prompt) {
            return;
        }
        let sent = prompt.stored(STAR_SENT_KEY).and_then(|sent| sent.parse::<u32>().ok()).unwrap_or(0).saturating_add(1);
        prompt.store(STAR_SENT_KEY, sent.to_string());
        if sent > PROMPTS_BEFORE_ASKING {
            self.asking.set(true);
            self.ask(prompt).await;
            self.asking.set(false);
        }
    }

    async fn ask(&self, prompt: &impl StarPrompt) {
        if !self.may_ask(prompt).await {
            return;
        }
        match prompt.starred().await {
            None => return,
            Some(true) => return self.dismiss(prompt),
            Some(false) => {}
        }
        prompt.idle().await;
        if self.may_ask(prompt).await && prompt.show() {
            self.shown.set(true);
        }
    }
}

/// A row of the New session menu: a project, or No project, which starts in a scratch folder.
#[derive(Clone, Debug, PartialEq)]
pub struct NewSessionEntry {
    pub id: String,
    pub label: String,
    pub description: String,
    pub keywords: Vec<String>,
    /// The folder the session starts in; empty for No project.
    pub path: String,
}

const NO_PROJECT: &str = "new-session:no-project";

/// The New session menu's rows: the projects, `(name, path)`, in their order, and No project after the first of them.
pub fn new_session_entries<'a>(projects: impl IntoIterator<Item = (&'a str, &'a str)>) -> Vec<NewSessionEntry> {
    let row = |(name, path): (&str, &str)| NewSessionEntry {
        id: format!("project:{path}"),
        label: if name.is_empty() { split_path(path).1.into() } else { name.into() },
        description: path.into(),
        keywords: vec![path.into()],
        path: path.into(),
    };
    let mut rows: Vec<NewSessionEntry> = projects.into_iter().map(row).collect();
    let none = NewSessionEntry {
        id: NO_PROJECT.into(),
        label: "No project".into(),
        description: "Starts in a scratch folder".into(),
        keywords: ["no project", "without project", "none"].map(Into::into).into(),
        path: String::new(),
    };
    rows.insert(rows.len().min(1), none);
    rows
}

#[cfg(test)]
#[path = "model_tests.rs"]
pub mod tests;
