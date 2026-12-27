use std::cell::RefCell;

use ade_host::onboarding::{AuthMethod, ProjectGit};
use ade_host::providers::{ModelSource, RunPath};
use gpui_kit::TestAppContext;

use super::*;

pub const NOW: u64 = 1_797_768_000_000;
pub const DAY: u64 = 24 * 60 * 60 * 1000;

pub fn entry(id: &str) -> ProviderEntry {
    let name = match id {
        "claudeAgent" => "Claude Code",
        "codex" => "Codex",
        "antigravity" => "Antigravity",
        "agent-serve" => "Agent",
        "pi" => "Pi",
        _ => id,
    };
    ProviderEntry {
        accent: String::new(),
        project_enabled: Default::default(),
        id: id.into(),
        name: name.into(),
        t3: Some(id.into()),
        custom: false,
        offered: true,
        run: RunPath::Acp,
        command: vec![id.into()],
        runs: vec![id.into()],
        program: id.into(),
        path: Some(format!("/usr/local/bin/{id}")),
        install: format!("npm install -g {id}"),
        enabled: true,
        accounts_supported: false,
        accounts: Vec::new(),
        default_account: String::new(),
        can_login: true,
        can_logout: true,
        login_methods: Vec::new(),
        models: ModelSource::Session,
        env: Vec::new(),
        note: String::new(),
    }
}

pub fn status(health: Health, auth: AuthState) -> ProviderStatus {
    ProviderStatus { checked_at: NOW, health, headline: "headline".into(), version: "1.0.0".into(), auth: Auth { state: auth, ..Default::default() }, ..Default::default() }
}

pub fn agent(id: &str, status: Option<ProviderStatus>) -> Agent {
    Agent { entry: entry(id), status, failure: None }
}

fn ready(id: &str) -> Agent {
    agent(id, Some(status(Health::Ready, AuthState::SignedIn)))
}

fn absent(id: &str) -> Agent {
    let mut agent = agent(id, None);
    agent.entry.path = None;
    agent
}

fn off(id: &str) -> Agent {
    let mut agent = agent(id, None);
    agent.entry.enabled = false;
    agent
}

fn failed(id: &str) -> Agent {
    Agent { failure: Some("probe failed".into()), ..agent(id, None) }
}

pub fn flow(phase: AuthPhase, interaction: Option<AuthInteraction>) -> AuthFlow {
    let method = |id: &str, name: &str| AuthMethod { id: id.into(), name: name.into() };
    let methods = vec![method("chatgpt", "ChatGPT account"), method("apiKey", "API key")];
    AuthFlow { id: "codex-1".into(), provider: "codex".into(), method: "chatgpt".into(), methods, phase, interaction, message: String::new() }
}

pub fn candidate(path: &str) -> ProjectCandidate {
    let name = path.rsplit('/').next().unwrap();
    ProjectCandidate {
        path: path.into(),
        title: name.into(),
        git: Some(ProjectGit { remote_key: Some(format!("github.com/me/{name}")), repository: Some(format!("me/{name}")) }),
        thread_count: 3,
        last_active_at: NOW - DAY,
        sources: vec!["codex".into()],
        added: false,
    }
}

fn keys(paths: &[&str]) -> HashSet<String> {
    paths.iter().map(|path| path.to_string()).collect()
}

#[test]
fn a_state_follows_the_catalog_entry_then_the_check() {
    use AgentState::*;
    assert_eq!(off("codex").state(), Disabled);
    assert_eq!(absent("codex").state(), Install);
    assert_eq!(agent("codex", None).state(), Checking);
    assert_eq!(failed("codex").state(), Attention);
    assert_eq!(agent("codex", Some(status(Health::Ready, AuthState::SignedOut))).state(), SignIn);
    assert_eq!(ready("codex").state(), Ready);
    assert_eq!(agent("codex", Some(status(Health::Warning, AuthState::Unknown))).state(), Attention);
    assert_eq!(agent("codex", Some(status(Health::Missing, AuthState::SignedIn))).state(), Install);
}

#[test]
fn the_first_class_agents_lead_and_the_others_sort_by_state_then_name() {
    let kiro = agent("kiro", Some(status(Health::Ready, AuthState::SignedOut)));
    let agents = vec![ready("zed"), absent("codex"), kiro, absent("antigravity"), ready("aider"), ready("claudeAgent"), absent("agent-serve"), absent("gemini"), agent("fx", None)];
    let groups = group_agents(agents);
    let ids = |agents: &[Agent]| agents.iter().map(|agent| agent.id().to_string()).collect::<Vec<_>>();
    assert_eq!(ids(&groups.first_class), ["agent-serve", "antigravity", "claudeAgent", "codex"]);
    assert_eq!(ids(&groups.found), ["aider", "zed", "kiro"]);
    // Not installed, and still being checked: with the ones to add, by name.
    assert_eq!(ids(&groups.available), ["fx", "gemini"]);
    assert_eq!((groups.ready, groups.checking), (3, true));
}

#[test]
fn only_the_offered_agents_show_with_agent_first() {
    let mut hidden = entry("codex");
    hidden.offered = false;
    let ids = |entries: &[ProviderEntry]| offered(entries).into_iter().map(|entry| entry.id).collect::<Vec<_>>();
    assert_eq!(ids(&[entry("antigravity"), hidden, entry("agent-serve")]), ["agent-serve", "antigravity"]);
    assert_eq!(ids(&[entry("antigravity"), entry("agent-serve")]), ["antigravity", "agent-serve"]);
}

#[test]
fn the_headline_counts_ready_agents() {
    assert_eq!(headline(0), ("Set up your agents.", "Install, sign in, paste a code.".into()));
    assert_eq!(headline(1), ("You're set.", "1 agent ready.".into()));
    assert_eq!(headline(2), ("You're set.", "2 agents ready.".into()));
}

#[test]
fn each_state_leads_to_its_step() {
    let signed_out = || Some(status(Health::Ready, AuthState::SignedOut));
    assert_eq!(off("codex").step(), SetupStep::TurnOn);
    assert_eq!(agent("codex", None).step(), SetupStep::Wait);
    assert_eq!(absent("codex").step(), SetupStep::Install);
    let mut no_line = absent("antigravity");
    no_line.entry.install = String::new();
    assert_eq!(no_line.step(), SetupStep::Done);
    assert_eq!(agent("codex", signed_out()).step(), SetupStep::SignIn);
    assert_eq!(agent("claudeAgent", signed_out()).step(), SetupStep::SignIn);
    assert_eq!(ready("codex").step(), SetupStep::Done);
}

#[test]
fn an_agent_that_checks_credentials_on_first_use_still_gets_a_sign_in() {
    let unproven = || Some(status(Health::Warning, AuthState::Unknown));
    assert_eq!(agent("antigravity", unproven()).step(), SetupStep::SignIn);
    assert_eq!(agent("goose", unproven()).step(), SetupStep::TerminalSignIn);
    let mut closed = agent("goose", unproven());
    closed.entry.can_login = false;
    assert_eq!(closed.step(), SetupStep::Done);
    // Claude Code and Codex say when they are signed out, so their failed check is not a missing sign-in.
    assert_eq!(agent("codex", Some(status(Health::Error, AuthState::Unknown))).step(), SetupStep::Done);
    // A check that failed altogether offers no sign-in either.
    assert_eq!(failed("antigravity").step(), SetupStep::Done);
}

fn page(accepts_code: bool) -> AuthFlow {
    flow(AuthPhase::Waiting, Some(AuthInteraction::Browser { url: "https://claude.ai/oauth".into(), host: "claude.ai".into(), accepts_code, opened: false }))
}

#[test]
fn install_is_step_one_and_the_page_and_its_code_follow() {
    let idle = AgentStep::SignIn { status: SignInStatus::Idle, message: None };
    assert_eq!(agent_steps(SetupStep::Install, None, false, true), (vec![AgentStep::Install, idle], 0));
    let starting = AgentStep::SignIn { status: SignInStatus::Starting, message: None };
    assert_eq!(agent_steps(SetupStep::SignIn, Some(&flow(AuthPhase::Starting, None)), false, true), (vec![AgentStep::Install, starting], 1));
    let (open, paste) = (AgentStep::OpenPage { host: "claude.ai".into() }, AgentStep::PasteCode { host: "claude.ai".into() });
    let steps = vec![AgentStep::Install, open.clone(), paste];
    assert_eq!(agent_steps(SetupStep::SignIn, Some(&page(true)), false, true), (steps.clone(), 1));
    // Opening the page moves on to its code; the user's click is the only thing that opens it.
    assert_eq!(agent_steps(SetupStep::SignIn, Some(&page(true)), true, true), (steps, 2));
    assert_eq!(agent_steps(SetupStep::SignIn, Some(&page(false)), true, true), (vec![AgentStep::Install, open], 1));
}

#[test]
fn a_key_a_failure_a_stop_and_a_finished_sign_in_show_as_such() {
    let second = |flow: AuthFlow| agent_steps(SetupStep::SignIn, Some(&flow), false, true).0.remove(1);
    let fields = vec![CredentialField { name: "apiKey".into(), label: "OpenAI API key".into(), secret: true }];
    assert_eq!(second(flow(AuthPhase::Waiting, Some(AuthInteraction::Credentials { fields: fields.clone() }))), AgentStep::Credentials { fields });
    let sign_in = |status, message: Option<&str>| AgentStep::SignIn { status, message: message.map(Into::into) };
    let stopped = AuthFlow { message: "Codex stopped.".into(), ..flow(AuthPhase::Failed, None) };
    assert_eq!(second(stopped), sign_in(SignInStatus::Failed, Some("Codex stopped.")));
    assert_eq!(second(flow(AuthPhase::Cancelled, None)), sign_in(SignInStatus::Stopped, None));
    assert_eq!(second(flow(AuthPhase::Succeeded, None)), sign_in(SignInStatus::Verifying, None));
    assert_eq!(agent_steps(SetupStep::Done, None, false, true).1, 2);
}

#[test]
fn an_agent_that_signs_in_from_a_terminal_shows_that_step_from_the_start() {
    assert_eq!(agent_steps(SetupStep::Install, None, false, false).0, [AgentStep::Install, AgentStep::TerminalSignIn]);
}

#[test]
fn set_up_all_queues_in_order_after_what_is_queued() {
    let mut queue = vec!["codex".to_string()];
    enqueue(&mut queue, &["claudeAgent", "codex", "antigravity"].map(String::from));
    assert_eq!(queue, ["codex", "claudeAgent", "antigravity"]);
}

#[test]
fn the_scan_reads_the_history_of_the_agents_that_are_on() {
    let off = |id: &str| ProviderEntry { enabled: false, ..entry(id) };
    assert_eq!(import_sources(&[entry("claudeAgent"), off("codex"), entry("codex-terminal"), off("pi")]), ["claudeAgent", "codex"]);
    assert_eq!(sources_label(&["claudeAgent", "codex", "pi"]), "Claude Code, Codex, and Pi");
    assert_eq!(sources_label(&["claudeAgent", "codex"]), "Claude Code and Codex");
    assert_eq!(sources_label(&["codex"]), "Codex");
}

#[test]
fn git_repositories_active_lately_with_three_threads_are_recent() {
    assert!(recent(&candidate("/w/app"), NOW));
    assert!(!recent(&ProjectCandidate { thread_count: 2, ..candidate("/w/two-threads") }, NOW));
    assert!(!recent(&ProjectCandidate { last_active_at: NOW - 31 * DAY, ..candidate("/w/old") }, NOW));
    assert!(!recent(&ProjectCandidate { git: None, ..candidate("/w/plain") }, NOW));
    assert!(!recent(&ProjectCandidate { last_active_at: NOW + DAY, ..candidate("/w/future") }, NOW));
}

#[test]
fn the_picks_are_the_recent_ones_then_the_users_and_none_after_opting_out() {
    let candidates = ["/w/a", "/w/b", "/w/c"].map(candidate);
    let picks = |recent: &[&str], selection: Option<&ImportSelection>| selected(&candidates, &keys(recent), selection).into_iter().map(|found| found.path.clone()).collect::<Vec<_>>();
    assert_eq!(picks(&["/w/a", "/w/b"], None), ["/w/a", "/w/b"]);
    let saw = ImportSelection { known_keys: vec!["/w/a".into(), "/w/b".into()], keys: vec!["/w/b".into()], opted_out: false };
    // /w/c was found after the user chose, so it gets the default.
    assert_eq!(picks(&["/w/a", "/w/b", "/w/c"], Some(&saw)), ["/w/b", "/w/c"]);
    assert_eq!(picks(&["/w/a", "/w/b"], Some(&saw)), ["/w/b"]);
    let out = ImportSelection { opted_out: true, ..Default::default() };
    assert!(picks(&["/w/a"], Some(&out)).is_empty());
    assert!(says_something(&out) && says_something(&saw) && !says_something(&ImportSelection::default()));
}

#[test]
fn the_master_checkbox_picks_recent_projects_else_new_ones_else_everything() {
    let candidates = ["/w/a", "/w/b"].map(candidate);
    assert_eq!(default_keys(&candidates, &keys(&["/w/a"]), &keys(&["/w/b"])), keys(&["/w/a"]));
    assert_eq!(default_keys(&candidates, &keys(&[]), &keys(&["/w/b"])), keys(&["/w/b"]));
    assert_eq!(default_keys(&candidates, &keys(&[]), &keys(&[])), keys(&["/w/a", "/w/b"]));
}

#[test]
fn the_live_project_list_says_what_is_new_whatever_the_scan_said() {
    let added = |path| ProjectCandidate { added: true, ..candidate(path) };
    assert!(!is_new(&candidate("/w/a"), Some(["/w/a/"])));
    assert!(is_new(&added("/w/b"), Some(["/w/a/"])));
    assert!(!is_new(&added("/w/b"), None::<[&str; 0]>));
}

#[test]
fn checkouts_of_one_repository_group_together_newest_first() {
    let app = |path, threads, days| ProjectCandidate {
        git: Some(ProjectGit { remote_key: Some("github.com/me/app".into()), repository: Some("me/app".into()) }),
        thread_count: threads,
        last_active_at: NOW - days * DAY,
        ..candidate(path)
    };
    let lib = ProjectCandidate { git: Some(ProjectGit { remote_key: None, repository: None }), last_active_at: NOW - 2 * DAY, ..candidate("/w/lib") };
    let (groups, other) = group_projects(&[app("/w/app", 3, 3), app("/w/app-2", 4, 1), lib, ProjectCandidate { git: None, ..candidate("/w/notes") }]);
    let rows: Vec<_> = groups.iter().map(|group| (group.label.as_str(), group.candidates.len(), group.threads)).collect();
    assert_eq!(rows, [("me/app", 2, 7), ("lib", 1, 3)]);
    assert_eq!(other.iter().map(|found| found.path.as_str()).collect::<Vec<_>>(), ["/w/notes"]);
}

#[test]
fn rows_show_the_parent_and_name_of_a_folder_and_how_long_ago_it_was_active() {
    assert_eq!(split_path("/Users/me/work/app/"), ("/Users/me/work/", "app"));
    assert_eq!(split_path("C:\\"), ("", "C:\\"));
    assert_eq!(split_path("\\\\server\\share"), ("", "\\\\server\\share"));
    assert_eq!(split_path("app"), ("", "app"));
    assert_eq!(split_path("/"), ("", "/"));
    let ago = [30_000, 5 * 60_000, 3 * 3_600_000, 12 * DAY].map(|ago| age_label(NOW - ago, NOW));
    assert_eq!(ago, ["now", "5m", "3h", "12d"]);
}

#[test]
fn the_words_of_the_import_and_start() {
    assert_eq!([0, 1, 2].map(import_label), ["Import projects and their threads", "Import 1 project and its threads", "Import 2 projects and their threads"]);
    assert_eq!(start_label(false, 0, 0), "Start");
    assert_eq!(start_label(false, 2, 1), "Import 1 project and start");
    assert_eq!(start_label(false, 2, 2), "Import 2 projects and start");
    assert_eq!(start_label(false, 1, 0), "Import threads and start");
    assert_eq!(start_label(true, 1, 1), "Importing…");
    assert_eq!(start_label(true, 0, 0), "Starting…");
}

#[test]
fn what_was_left_behind_is_said_with_what_came_in() {
    assert_eq!(import_warning(4, 0, true), "");
    assert_eq!(import_warning(4, 2, false), "Imported 4 threads. 2 threads could not be imported.");
    assert_eq!(import_warning(0, 1, false), "1 thread could not be imported.");
    assert_eq!(import_warning(1, 0, false), "Imported 1 thread. Some thread history could not be imported.");
    assert_eq!(import_warning(0, 0, false), "Could not import thread history.");
}

#[test]
fn the_page_lands_in_the_first_picked_project_with_history() {
    let projects = |list: &[(&str, &str)]| list.iter().map(|(key, project)| (key.to_string(), project.to_string())).collect::<HashMap<_, _>>();
    let (history, finished) = (projects(&[("/w/b", "B")]), projects(&[("/w/a", "A"), ("/w/b", "B")]));
    let picked = ["/w/a", "/w/b"].map(String::from);
    assert_eq!(landing(&picked, &history, &finished).as_deref(), Some("B"));
    assert_eq!(landing(&picked, &HashMap::new(), &finished).as_deref(), Some("A"));
    assert_eq!(landing(&["/w/c".into()], &history, &finished), None);
}

#[test]
fn the_new_session_menu_lists_no_project_after_the_first() {
    let rows = new_session_entries([("web", "/w/web"), ("", "/w/api/")]);
    let rows: Vec<_> = rows.iter().map(|row| (row.id.as_str(), row.label.as_str(), row.path.as_str())).collect();
    assert_eq!(rows, [("project:/w/web", "web", "/w/web"), (NO_PROJECT, "No project", ""), ("project:/w/api/", "api", "/w/api/")]);
    assert_eq!(new_session_entries([]).len(), 1);
}

/// A star prompt over fakes: storage, Agent's record, the GitHub CLI's answer, the idle wait and the toast.
struct Star {
    session: StarSession,
    items: RefCell<HashMap<String, String>>,
    calls: RefCell<Vec<&'static str>>,
    dismissed: Cell<Option<bool>>,
    starred: Option<bool>,
    dismiss_while_idle: bool,
    mounted: Cell<bool>,
}

impl Default for Star {
    fn default() -> Star {
        Star {
            session: StarSession::default(),
            items: RefCell::default(),
            calls: RefCell::default(),
            dismissed: Cell::new(Some(false)),
            starred: Some(false),
            dismiss_while_idle: false,
            mounted: Cell::new(true),
        }
    }
}

impl StarPrompt for Star {
    fn stored(&self, key: &str) -> Option<String> {
        self.items.borrow().get(key).cloned()
    }

    fn store(&self, key: &str, value: String) {
        self.items.borrow_mut().insert(key.into(), value);
    }

    async fn dismissal(&self) -> Option<bool> {
        self.calls.borrow_mut().push("stored");
        self.dismissed.get()
    }

    async fn starred(&self) -> Option<bool> {
        self.calls.borrow_mut().push("check");
        self.starred
    }

    async fn idle(&self) {
        self.calls.borrow_mut().push("idle");
        if self.dismiss_while_idle {
            self.dismissed.set(Some(true));
        }
    }

    fn show(&self) -> bool {
        self.calls.borrow_mut().push("show");
        self.mounted.get()
    }
}

impl Star {
    async fn send(&self, times: usize) -> Vec<&'static str> {
        for _ in 0..times {
            self.session.prompt_sent(self).await;
        }
        self.calls.borrow().clone()
    }
}

#[gpui_kit::test]
async fn the_star_prompt_asks_once_after_the_sixth_prompt(_: &mut TestAppContext) {
    let star = Star::default();
    assert!(star.send(5).await.is_empty());
    assert_eq!(star.stored(STAR_SENT_KEY).as_deref(), Some("5"));
    let asked = ["stored", "check", "idle", "stored", "show"];
    assert_eq!(star.send(1).await, asked);
    assert_eq!(star.send(3).await, asked);
}

#[gpui_kit::test]
async fn an_account_that_starred_agent_is_never_asked(_: &mut TestAppContext) {
    let star = Star { starred: Some(true), ..Star::default() };
    assert_eq!(star.send(10).await, ["stored", "check"]);
    assert_eq!(star.stored(STAR_DISMISSED_KEY).as_deref(), Some("true"));
}

#[gpui_kit::test]
async fn a_dismissal_elsewhere_keeps_it_from_asking(_: &mut TestAppContext) {
    let before = Star { dismissed: Cell::new(Some(true)), ..Star::default() };
    assert_eq!(before.send(6).await, ["stored"]);
    assert!(before.session.is_dismissed(&before));
    let during = Star { dismiss_while_idle: true, ..Star::default() };
    assert_eq!(during.send(6).await, ["stored", "check", "idle", "stored"]);
    assert!(during.session.is_dismissed(&during));
}

#[gpui_kit::test]
async fn it_never_asks_when_the_star_or_the_record_cannot_be_read(_: &mut TestAppContext) {
    let unknown = Star { starred: None, ..Star::default() };
    assert_eq!(unknown.send(6).await, ["stored", "check"]);
    assert!(!unknown.session.is_dismissed(&unknown));
    let unreadable = Star { dismissed: Cell::new(None), ..Star::default() };
    assert_eq!(unreadable.send(6).await, ["stored"]);
}

#[gpui_kit::test]
async fn a_prompt_no_window_could_show_asks_on_a_later_one(_: &mut TestAppContext) {
    let star = Star { mounted: Cell::new(false), ..Star::default() };
    star.send(6).await;
    assert!(!star.session.shown.get());
    star.mounted.set(true);
    star.send(1).await;
    assert!(star.session.shown.get());
}
