//! T3 Code's welcome page and first run for Agent (WIN-26..40, `plans/ade-t3-evidence/onboarding.md`): whether a
//! launch shows the page, its agents' installs and sign-ins, the projects in the agents' session history and their
//! import, and the GitHub star prompt. The work is in the modules below, each tested on its own; this file holds the
//! window's commands.

mod auth;
mod clock;
mod history;
mod import;
mod install;
mod process;
pub(crate) mod scan;
mod star;
mod state;
mod types;
pub mod view;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::shell::AppHandle;
use ade_core::event::{Event, Record};
use ade_core::store::{self, SessionMeta, Store};
use serde_json::{Map, Value};

use history::Source;
pub use types::*;

/// What every window hears after the welcome state changed: the `OnboardingState`.
pub const EVENT: &str = "onboarding";
/// The most picked projects kept, and the longest key: a folder's path.
const MAX_SELECTION_KEYS: usize = 10_000;
const MAX_KEY_LENGTH: usize = 4_096;
const NO_HOME: &str = "Agent cannot find your home folder, so it cannot read the agents' history. Nothing was changed.";

/// What the welcome page runs.
#[derive(Default)]
pub struct Onboarding {
    installs: install::Installs,
    flows: auth::Flows,
    /// The last scan and the agents it read: an import reads its conversations from it, as T3 Code's reads its scan's.
    scan: Mutex<Option<(Vec<Source>, Arc<scan::Collection>)>>,
    /// One read and write of `onboarding.json` at a time.
    file: Mutex<()>,
}

/// Stops the installs and sign-ins the welcome page runs: Agent is quitting.
pub fn stop_all(app: &AppHandle) {
    if let Some(onboarding) = app.try_state::<Onboarding>() {
        onboarding.installs.stop_all();
        onboarding.flows.stop_all();
    }
    process::terminate_all();
}

/// A variable only the test harness sets: outside it, a user's environment never changes the welcome page.
pub(crate) fn harness_var(name: &str) -> Option<String> {
    if crate::harness() { std::env::var(name).ok() } else { None }
}

fn file_path(app: &AppHandle) -> PathBuf {
    app.state::<Mutex<Store>>().lock().unwrap().root.join(state::FILE)
}

fn read(path: &Path) -> Result<Map<String, Value>, String> {
    let unreadable = |why: &str| format!("Agent could not read its welcome state ({why}). Nothing was changed; fix or delete {}, then try again.", path.display());
    match store::read_json::<Value>(path) {
        Ok(None) => Ok(Map::new()),
        Ok(Some(Value::Object(state))) => Ok(state),
        Ok(Some(_)) => Err(unreadable("it is not a JSON object")),
        Err(error) => Err(unreadable(&error)),
    }
}

fn write(path: &Path, state: &Map<String, Value>) -> Result<(), String> {
    store::write_json(path, &Value::Object(state.clone())).map_err(|error| format!("Agent could not save its welcome state ({error}). Nothing else was changed; try again."))
}

fn facts(app: &AppHandle, state: &Map<String, Value>) -> state::Facts {
    let store = app.state::<Mutex<Store>>();
    let store = store.lock().unwrap();
    state::Facts {
        completed: state::completed_at(state).is_some(),
        harness_off: harness_var("ADE_ONBOARDING").as_deref() == Some("off"),
        bench: app.try_state::<crate::Launch>().is_some_and(|launch| launch.bench),
        projects: ade_core::projects::named(&store).len(),
        sessions: store.sessions().len(),
    }
}

fn view_of(state: &Map<String, Value>, decision: state::Decision) -> OnboardingState {
    OnboardingState {
        decision: if decision == state::Decision::Wizard { Decision::Wizard } else { Decision::App },
        completed_at: state::completed_at(state),
        star_dismissed: state::star_dismissed(state),
        selection: state::selection(state).map(|selection| ImportSelection { known_keys: selection.known_keys, keys: selection.keys, opted_out: selection.opted_out }),
    }
}

/// Reads `onboarding.json`, lets `change` edit it and writes it when it changed, which every window then hears.
fn update(app: &AppHandle, change: impl FnOnce(&mut Map<String, Value>) -> bool) -> Result<OnboardingState, String> {
    let onboarding = app.state::<Onboarding>();
    let _file = onboarding.file.lock().unwrap();
    let path = file_path(app);
    let mut state = read(&path)?;
    let changed = change(&mut state);
    if changed {
        write(&path, &state)?;
    }
    let view = view_of(&state, state::decide(facts(app, &state)));
    if changed {
        let _ = app.emit(EVENT, &view);
    }
    Ok(view)
}

/// Whether "/" shows the welcome page, with what the page keeps. A store already in use counts as set up and is
/// recorded so, as T3 Code records it for a server that has projects.
#[tauri::command]
pub fn onboarding_state(app: AppHandle) -> Result<OnboardingState, String> {
    let onboarding = app.state::<Onboarding>();
    let _file = onboarding.file.lock().unwrap();
    let path = file_path(&app);
    let mut state = read(&path)?;
    let decision = state::decide(facts(&app, &state));
    if decision == (state::Decision::App { persist: true }) && state::complete(&mut state, &clock::iso(store::now_ms())) {
        // The workspace opens either way, and the next launch decides the same from the same store.
        let _ = write(&path, &state);
    }
    Ok(view_of(&state, decision))
}

/// Records the welcome page as done; the first time stays.
#[tauri::command]
pub fn onboarding_complete(app: AppHandle, keep_choices: Option<bool>) -> Result<OnboardingState, String> {
    update(&app, |state| state::finish(state, &clock::iso(store::now_ms()), keep_choices.unwrap_or(true)))
}

/// Keeps which found projects the user picked to import, so a later visit shows them picked.
#[tauri::command]
pub fn onboarding_selection_save(app: AppHandle, selection: ImportSelection) -> Result<OnboardingState, String> {
    let keys = || selection.keys.iter().chain(&selection.known_keys);
    if selection.keys.len().max(selection.known_keys.len()) > MAX_SELECTION_KEYS || keys().any(|key| key.len() > MAX_KEY_LENGTH) {
        return Err("Agent could not keep the picked projects: the list is too long. Nothing was changed; pick fewer projects.".into());
    }
    let selection = state::Selection { known_keys: selection.known_keys, keys: selection.keys, opted_out: selection.opted_out };
    update(&app, |state| state::save_selection(state, &selection))
}

fn sources(ids: &[String]) -> Result<Vec<Source>, String> {
    let mut sources = Vec::new();
    for id in ids {
        let source = Source::from_id(id).ok_or_else(|| format!("{id} keeps no history Agent can import. Pick Claude Code, Codex or Pi."))?;
        if !sources.contains(&source) {
            sources.push(source);
        }
    }
    Ok(sources)
}

/// The folders the agents of `sources` keep their sessions in: each agent entry's config directory in Agent's
/// settings, else the process's variable or the default, and the directories of the agent's accounts.
fn homes(store: &Store, home: &Path, sources: &[Source]) -> Vec<scan::Home> {
    let settings = store.settings(None);
    let accounts_root = store.accounts();
    let accounts_root = accounts_root.as_path();
    let env = |name: &str| std::env::var(name).ok();
    let mut homes = Vec::new();
    for &source in sources {
        let (agents, variable): (&[&str], &str) = match source {
            Source::Claude => (&["Claude Code", "Claude Code in a terminal"], "CLAUDE_CONFIG_DIR"),
            Source::Codex => (&["Codex", "Codex in a terminal"], "CODEX_HOME"),
            Source::Pi => (&[], ""),
        };
        let entries: Vec<(&str, &store::AgentSettings)> = agents.iter().filter_map(|name| settings.agents.get(*name).map(|agent| (*name, agent))).collect();
        let configured: Vec<Option<String>> = entries.iter().map(|(_, agent)| agent.env.get(variable).cloned()).collect();
        let accounts: Vec<(String, PathBuf)> =
            entries.iter().flat_map(|&(name, agent)| agent.accounts.iter().map(move |account| (account.clone(), ade_core::agents::account_dir(accounts_root, name, account)))).collect();
        homes.extend(scan::homes(source, home, &env, &configured, &accounts));
    }
    homes
}

fn exclusions(store: &Store, home: &Path) -> scan::Exclusions {
    scan::Exclusions::new(home, &std::env::temp_dir(), &store.root)
}

/// Reads the session history of the agents in `sources` (`claudeAgent`, `codex`, `pi`) for the folders worked in,
/// newest first. Only what the user asked to look at is read, and nothing leaves the computer.
#[tauri::command]
pub async fn onboarding_scan(app: AppHandle, sources: Vec<String>) -> Result<ProjectScan, String> {
    let sources = self::sources(&sources)?;
    let home = std::env::home_dir().ok_or(NO_HOME)?;
    let (homes, exclusions, projects) = {
        let store = app.state::<Mutex<Store>>();
        let store = store.lock().unwrap();
        let projects: Vec<PathBuf> = ade_core::projects::named(&store).into_iter().map(|(_, path)| PathBuf::from(path)).collect();
        (homes(&store, &home, &sources), exclusions(&store, &home), projects)
    };
    crate::shell::task::spawn_blocking(move || {
        let collection = Arc::new(scan::collect(homes));
        let truncated = collection.truncated || collection.metadata_truncated;
        let candidates = scan::candidates(&collection, &exclusions, &home, &projects).into_iter().map(view::candidate).collect();
        *app.state::<Onboarding>().scan.lock().unwrap() = Some((sources, collection));
        ProjectScan { candidates, truncated }
    })
    .await
    .map_err(|error| error.to_string())
}

/// The command line each provider's sessions start with, by provider id, as the providers page has it.
fn commands(app: &AppHandle) -> Vec<(String, Vec<String>)> {
    crate::providers::providers_view(app.state()).providers.into_iter().map(|entry| (entry.id, entry.command)).collect()
}

/// Adds the folder at `path` as a project and brings in its conversations of the last 30 days from the agents in
/// `sources`, each as an Agent thread that resumes the agent's own session by its id.
#[tauri::command]
pub async fn onboarding_import(app: AppHandle, path: String, sources: Vec<String>) -> Result<ImportOutcome, String> {
    let sources = self::sources(&sources)?;
    let home = std::env::home_dir().ok_or(NO_HOME)?;
    let root = PathBuf::from(&path);
    if !root.is_absolute() || !root.is_dir() {
        return Err(format!("{path} is not a folder on this computer. Nothing was imported; scan again to see the folders as they are now."));
    }
    let commands = commands(&app);
    let (homes, exclusions) = {
        let store = app.state::<Mutex<Store>>();
        let store = store.lock().unwrap();
        (homes(&store, &home, &sources), exclusions(&store, &home))
    };
    let cached = app.state::<Onboarding>().scan.lock().unwrap().as_ref().filter(|(scanned, _)| sources.iter().all(|source| scanned.contains(source))).map(|(_, collection)| collection.clone());
    crate::shell::task::spawn_blocking(move || {
        let collection = cached.unwrap_or_else(|| Arc::new(scan::collect(homes)));
        let known: HashSet<String> = app.state::<Mutex<Store>>().lock().unwrap().sessions().into_iter().map(|meta| meta.agent_session).filter(|id| !id.is_empty()).collect();
        let found = import::collect(&collection, &root, &exclusions, &home, store::now_ms(), &|id| known.contains(id));
        let store = app.state::<Mutex<Store>>();
        let mut store = store.lock().unwrap();
        let added = ade_core::projects::add(&mut store, &path)?;
        // Read again under the lock this import writes under: a session another import just brought in counts as had.
        let had: HashSet<String> = store.sessions().into_iter().map(|meta| meta.agent_session).filter(|id| !id.is_empty()).collect();
        let (mut imported, mut skipped, mut already) = (0u32, found.skipped, found.already);
        for thread in &found.threads {
            if had.contains(&thread.thread.session_id) {
                already += 1;
                continue;
            }
            let command = commands.iter().find(|(id, _)| id == thread.source.id()).map(|(_, command)| command.clone()).unwrap_or_default();
            match save_thread(&mut store, &root, thread, command) {
                Ok(()) => imported += 1,
                Err(_) => skipped += 1,
            }
        }
        let count = |count: usize| u32::try_from(count).unwrap_or(u32::MAX);
        Ok(ImportOutcome { project: path, added, imported, skipped: count(skipped), already: count(already) })
    })
    .await
    .map_err(|error| error.to_string())?
}

/// Writes one imported conversation as a thread of project `root`: its rows first, then its entry in the index, so a
/// listed thread always has its rows.
fn save_thread(store: &mut Store, root: &Path, found: &import::Found, command: Vec<String>) -> Result<(), String> {
    if command.is_empty() {
        return Err(format!("Agent has no way to run {}.", view::agent_name(found.source)));
    }
    let id = crate::ipc::new_id();
    let (mut log, stored) = store.open_session(&id)?;
    let first = stored.last().map_or(0, |record| record.seq + 1);
    let records: Vec<Record> = (first..).zip(view::rows(&found.thread, found.source)).map(|(seq, (row, at))| Record { seq, at, event: event_of(row) }).collect();
    log.append(&records)?;
    log.sync()?;
    // A conversation in a folder below the project, or in a worktree of its repository, is listed under the project.
    let project = if Path::new(&found.cwd) == root { String::new() } else { root.to_string_lossy().into_owned() };
    let meta = SessionMeta {
        id,
        cwd: found.cwd.clone(),
        project,
        command,
        agent_session: found.thread.session_id.clone(),
        title: found.thread.title.clone(),
        updated: found.modified,
        account: found.account.clone(),
        ..SessionMeta::default()
    };
    store.save_session(meta)
}

fn event_of(row: view::Row) -> Event {
    match row {
        view::Row::User(text) => Event::User { text, attachments: Vec::new() },
        view::Row::TurnStart => Event::TurnStart,
        view::Row::Agent(text) => Event::AgentText { text },
        view::Row::TurnEnd => Event::TurnEnd { stop_reason: "end_turn".into(), tokens: None },
        view::Row::Notice(text) => Event::Notice { text },
    }
}

fn provider(app: &AppHandle, id: &str) -> Result<crate::providers::ProviderEntry, String> {
    let view = crate::providers::providers_view(app.state());
    view.providers.into_iter().find(|entry| entry.id == id).ok_or_else(|| format!("Agent has no provider {id}. Reopen the welcome page to see the agents as they are now."))
}

/// Runs provider `id`'s install line, the one Settings → Providers shows, from Agent's catalog.
#[tauri::command]
pub fn onboarding_install_start(app: AppHandle, id: String) -> Result<InstallState, String> {
    let entry = provider(&app, &id)?;
    if entry.install.trim().is_empty() {
        return Err(format!("Agent has no install command for {}. Install it as its site says, then check again.", entry.name));
    }
    let onboarding = app.state::<Onboarding>();
    // Antigravity has no install line: Agent downloads the official release itself, as Settings → Providers does.
    if id == "antigravity" {
        let handle = app.clone();
        return Ok(onboarding.installs.start_task(&id, "Downloads the official CLI from Google", move |stopped| crate::providers::antigravity::install(&handle, stopped)));
    }
    Ok(onboarding.installs.start(&id, &entry.install, ade_core::log::redact))
}

#[tauri::command]
pub fn onboarding_install_state(app: AppHandle, id: String) -> Option<InstallState> {
    app.state::<Onboarding>().installs.state(&id)
}

#[tauri::command]
pub fn onboarding_install_cancel(app: AppHandle, id: String) -> Option<InstallState> {
    app.state::<Onboarding>().installs.cancel(&id)
}

/// Starts one Antigravity session after its sign-in, as T3 Code does: Google can accept an account that Antigravity
/// then refuses.
fn antigravity_answers(app: &AppHandle, account: &str) -> Result<(), String> {
    crate::providers::antigravity_auth::unverified(&app.state::<Mutex<Store>>().lock().unwrap(), account)?;
    let status = crate::shell::task::block_on(crate::providers::provider_status(app.clone(), auth::ANTIGRAVITY.into(), account.into(), true, true))?;
    match status.steps.iter().find(|step| step.name == "Models") {
        Some(step) if step.ok => Ok(()),
        Some(failed) => Err(format!("Antigravity authenticated, but could not initialize a session or load models: {}", failed.detail)),
        None => Err("Antigravity authenticated, but its access was not checked. Turn on Provider update checks in Settings → Providers, then sign in again.".into()),
    }
}

/// Starts signing provider `id` in with `method` (its first way when None), under `account` or the one new sessions use.
#[tauri::command]
pub fn onboarding_auth_start(app: AppHandle, id: String, method: Option<String>, account: Option<String>) -> Result<AuthFlow, String> {
    let entry = provider(&app, &id)?;
    if id == auth::COPILOT {
        let (command, launch) = crate::providers::copilot::server(&app.state::<Mutex<Store>>().lock().unwrap())?;
        let home = std::env::home_dir().ok_or("Agent cannot find your home folder. Check the HOME setting, then sign in again.")?;
        let launch = auth::Launch { program: command[0].clone(), args: command[1..].to_vec(), env: launch.env, home };
        return app.state::<Onboarding>().flows.start_checked(&id, method.as_deref(), launch, || Ok(()), || Ok(()));
    }
    let account = account.unwrap_or_else(|| entry.default_account.clone());
    let command = crate::providers::provider_auth_command(app.state(), app.state(), app.state(), id.clone(), account.clone(), crate::providers::AuthAction::Login, None)?;
    let home = std::env::home_dir().ok_or("Agent cannot find your home folder. Sign in from Settings → Providers instead.")?;
    let launch = view::launch(&command.command, &home).ok_or_else(|| format!("{} signs in from a terminal here: use Open terminal.", entry.name))?;
    let handle = app.clone();
    let (marking, marked) = (app.clone(), account.clone());
    let sending = move || crate::providers::antigravity_auth::unverified(&marking.state::<Mutex<Store>>().lock().unwrap(), &marked);
    app.state::<Onboarding>().flows.start_checked(&id, method.as_deref(), launch, sending, move || antigravity_answers(&handle, &account))
}

#[tauri::command]
pub fn onboarding_auth_state(app: AppHandle, flow: String) -> Option<AuthFlow> {
    app.state::<Onboarding>().flows.state(&flow)
}

/// Opens the sign-in page the agent's CLI gave, on the user's click: only the link Rust holds opens.
#[tauri::command]
pub fn onboarding_auth_open(app: AppHandle, flow: String) -> Result<AuthFlow, String> {
    app.state::<Onboarding>().flows.open(&flow, &open_url)
}

/// Gives a waiting sign-in the code its page showed, or a key. Neither is kept or written anywhere but to the CLI.
#[tauri::command]
pub fn onboarding_auth_submit(app: AppHandle, flow: String, input: AuthInput) -> Result<AuthFlow, String> {
    app.state::<Onboarding>().flows.submit(&flow, input)
}

#[tauri::command]
pub fn onboarding_auth_cancel(app: AppHandle, flow: String) -> Option<AuthFlow> {
    app.state::<Onboarding>().flows.cancel(&flow)
}

/// Opens `url` in the user's browser. Under the test harness, `ADE_FAKE_BROWSER` names a file that gets the link
/// instead, so a test sees what would open and nothing does.
pub(crate) fn open_url(url: &str) -> Result<(), String> {
    if let Some(file) = harness_var("ADE_FAKE_BROWSER").filter(|file| !file.is_empty()) {
        use std::io::Write;
        let mut file = std::fs::OpenOptions::new().create(true).append(true).open(&file).map_err(|error| error.to_string())?;
        return writeln!(file, "{url}").map_err(|error| error.to_string());
    }
    crate::outside::open(url).map_err(|error| error.to_string())
}

/// The star prompt's check, its Star and its Dismiss. A star found, a star made and the page opened all close the
/// prompt for good, in every window.
#[tauri::command]
pub async fn onboarding_star(app: AppHandle, action: StarAction) -> Result<StarOutcome, String> {
    let closed = |starred: bool, opened: bool| StarOutcome { dismissed: true, starred, opened };
    match action {
        StarAction::Dismiss => {
            update(&app, state::dismiss_star)?;
            Ok(closed(false, false))
        }
        StarAction::Check => match crate::shell::task::spawn_blocking(|| star::starred("gh")).await.map_err(|error| error.to_string())? {
            Some(true) => {
                update(&app, state::dismiss_star)?;
                Ok(closed(true, false))
            }
            Some(false) => Ok(StarOutcome { dismissed: false, starred: false, opened: false }),
            None => Err("The GitHub CLI could not say whether Agent is starred, so the prompt does not ask.".into()),
        },
        StarAction::Star => {
            if crate::shell::task::spawn_blocking(|| star::star("gh")).await.map_err(|error| error.to_string())? {
                update(&app, state::dismiss_star)?;
                return Ok(closed(true, false));
            }
            open_url(star::PAGE).map_err(|error| format!("Could not open {} ({error}). Star Agent there when you like.", star::PAGE))?;
            update(&app, state::dismiss_star)?;
            Ok(closed(false, true))
        }
    }
}
