//! Forks and side chats: a session that starts from a copy of another's conversation. What each must do, and at
//! which edges, is in `plans/ade-t3-evidence/side-chat.md`.
//!
//! A fork holds its source up to a chosen reply and works in a worktree of its own. A side chat holds all of it and
//! works in the same folder, beside the session it was opened from. Either starts a new agent session, so its first
//! prompt carries the copied history (mechanic 16), and it reports back to none. The source is only read.
//!
//! The page names the source, the prompts to keep and the last of them as it saw it. What is copied, where it runs
//! and with which agent, account and permission limit is read from the store here. A private session has no
//! transcript, and nothing here writes one.

mod copy;
mod served;

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use ade_core::agents;
use ade_core::event::{self, Event, Record};
use ade_core::store::{self, Layers, SessionMeta, Store};
use ade_core::workspace::plan::Pick;
use ade_core::workspace::{self, Script, pull_request};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{AppHandle, Manager, State};

use crate::ipc::Sessions;
use copy::{ORIGIN, Origin};

/// How a prompt names another session, as the page's thread view reads it.
pub(crate) const MENTION: &str = "ade://session/";

const CLOSED: &str = "The source session was closed. Reopen it and try again.";
const EXISTS: &str = "That session already exists. Open it instead of creating it again.";
const PRIVATE: &str = "This session is private: no transcript is written, so there is nothing to copy. Ask a side question with /btw instead.";
const RUNNING: &str = "Wait for the current turn to finish, then fork again. Nothing was created.";
const NOT_STARTED_FORK: &str = "Nothing to fork yet. Send a message first.";
const NOT_STARTED_SIDE: &str = "Side chats start after the first message.";
const FROM_SIDE: &str = "Side chats cannot start side chats.";
const FROM_CHILD: &str = "Subagent threads cannot start side chats.";
const NOT_READY: &str = "Side chats are not ready yet. Try again in a moment.";
const SERVED_RUNNING: &str = "Wait for the current turn to finish before starting a side chat. Ask with /btw to get an answer now.";
const NO_SUMMARY: &str = "This agent cannot write a summary. Fork with the full history instead.";
const SAME_FOLDER: &str = "This folder is not a Git repository, so the fork works in the same folder.";
const LIMITED: &str = "This session has a permission limit a new worktree cannot carry yet, so the fork works in the same folder.";
const UNCOMMITTED: &str = "The fork starts from the last commit. Uncommitted changes stay in the original folder.";
const NOT_A_SIDE_CHAT: &str = "Only a side chat can be changed here. The session is unchanged.";
const BEFORE_FIRST: &str = "Available after the first message.";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum BranchKind {
    Fork,
    Side,
}

/// A fork or a side chat that was just made.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct Branch {
    /// The session to open. A session server names its own copy, so this may differ from the id that was asked for.
    pub id: String,
    pub kind: BranchKind,
    pub source: String,
    pub title: String,
    pub cwd: String,
    /// It works in a worktree of its own. The session's setup status says how making it went.
    pub worktree: bool,
    /// The prompts it holds.
    pub turns: u32,
    pub served: bool,
    /// What the user should know about it, or empty.
    pub note: String,
}

/// What a session can branch into, each with the reason it cannot, empty when it can.
#[derive(Clone, Debug, Default, PartialEq, Serialize, specta::Type)]
pub struct BranchOptions {
    /// What the session itself is, when it is a fork or a side chat.
    pub kind: Option<BranchKind>,
    /// The session it was made from.
    pub source: String,
    pub fork: String,
    pub side_chat: String,
    pub summary: String,
    /// A session server's: the server makes the copy.
    pub served: bool,
}

/// A fork as the page asks for it.
#[derive(Clone, Debug, Deserialize, specta::Type)]
pub struct ForkArguments {
    pub source: String,
    /// The new session's id, chosen once for an attempt, so that a retry cannot make a second fork.
    pub id: String,
    /// The prompts to keep; more than there are keeps the whole conversation.
    pub turns: u32,
    /// The last kept prompt as the page showed it, or none when there is no position to check.
    pub expected: Option<String>,
    /// Start from the agent's summary of the kept part, not from the part itself.
    pub summary: bool,
    /// Opens as the fork's draft, unsent.
    pub quote: Option<String>,
    /// The exact setup script the user approved, or none to make the worktree without running it.
    pub consent: Option<String>,
}

/// A setup script the user approves before a new worktree runs it, and the file that asks for it.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct BranchSetup {
    pub script: String,
    pub file: String,
}

/// Where a fork of a session would work.
#[derive(Clone, Debug, Default, PartialEq, Serialize, specta::Type)]
pub struct ForkPlan {
    pub worktree: bool,
    /// The commit its worktree starts from.
    pub base: String,
    /// The setup script to approve first, when the user has not approved it in this text.
    pub setup: Option<BranchSetup>,
    pub note: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct Related {
    pub id: String,
    pub title: String,
    pub kind: BranchKind,
    pub archived: bool,
    /// Someone wrote in it. A side chat nobody wrote in is deleted when its tab closes.
    pub used: bool,
    /// It has a prompt of its own, so it can be added to its source's next message.
    pub prompted: bool,
    /// The session is gone; only its id is left.
    pub missing: bool,
}

/// A session's place among forks and side chats.
#[derive(Clone, Debug, Default, PartialEq, Serialize, specta::Type)]
pub struct Relations {
    /// The session it was made from: "Context from".
    pub context: Option<Related>,
    pub side_chats: Vec<Related>,
    pub forks: Vec<Related>,
}

/// A side chat as its source's next message names it.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct Mention {
    pub parent: String,
    pub link: String,
    pub title: String,
}

/// The pickers a side chat took over from its source, and those it could not, by name.
#[derive(Clone, Debug, Default, PartialEq, Serialize, specta::Type)]
pub struct Inherited {
    pub set: Vec<String>,
    pub left: Vec<String>,
}

/// A session id becomes a branch name, a folder and a log file, so only these characters: `worktrees::valid_id`.
fn valid_id(id: &str) -> Result<(), String> {
    if id.is_empty() || id.len() > 64 || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return Err(format!("{id:?} is not a valid session id: use letters, digits, - and _ (at most 64)."));
    }
    Ok(())
}

fn is_prompt(record: &Record) -> bool {
    matches!(record.event, Event::User { .. })
}

fn setup_status(meta: &SessionMeta) -> &str {
    meta.extra.get("setup_status").and_then(Value::as_str).unwrap_or_default()
}

fn is_served(store: &Store, meta: &SessionMeta) -> bool {
    agents::attaches(&crate::ipc::launch_of(store, meta).0)
}

/// A `--no-session` server's session: its conversation is in this window's memory only. An older Agent saved some to
/// the index, where the flag is not kept and only the command says it; nothing more is written about those either.
fn is_private(meta: &SessionMeta) -> bool {
    meta.private || agents::attach::private_command(&meta.command)
}

fn kind_of(meta: &SessionMeta) -> Option<BranchKind> {
    (!meta.forked_from.is_empty()).then_some(if meta.side { BranchKind::Side } else { BranchKind::Fork })
}

fn fork_refusal(meta: &SessionMeta, started: bool, running: bool) -> Option<&'static str> {
    if is_private(meta) {
        Some(PRIVATE)
    } else if meta.archived {
        Some("Unarchive the session before forking it.")
    } else if setup_status(meta) == "preparing" {
        Some("Wait for the worktree setup to finish before forking.")
    } else if !started {
        Some(NOT_STARTED_FORK)
    } else if running {
        Some(RUNNING)
    } else {
        None
    }
}

fn side_refusal(meta: &SessionMeta, started: bool) -> Option<&'static str> {
    if meta.side {
        Some(FROM_SIDE)
    } else if !meta.parent.is_empty() {
        Some(FROM_CHILD)
    } else if is_private(meta) {
        Some(PRIVATE)
    } else if meta.archived {
        Some("Unarchive the session before starting a side chat.")
    } else if matches!(setup_status(meta), "preparing" | "failed" | "interrupted" | "missing") {
        // T3 Code offers it once the worktree is set up.
        Some(NOT_READY)
    } else if !started {
        Some(NOT_STARTED_SIDE)
    } else {
        None
    }
}

fn options(store: &Store, meta: &SessionMeta, started: bool) -> BranchOptions {
    let served = is_served(store, meta);
    let running = store.running().contains(&meta.id);
    let fork = fork_refusal(meta, started, running).unwrap_or_default();
    let side_chat = side_refusal(meta, started).or((served && running).then_some(SERVED_RUNNING)).unwrap_or_default();
    let summary = if !fork.is_empty() {
        fork
    } else if agents::abilities(&crate::ipc::launch_of(store, meta).0).side_turns {
        ""
    } else {
        NO_SUMMARY
    };
    BranchOptions { kind: kind_of(meta), source: meta.forked_from.clone(), fork: fork.into(), side_chat: side_chat.into(), summary: summary.into(), served }
}

/// What session `id` can branch into. `started` is whether the page shows a prompt in it: a hint for the reasons
/// here, while each command reads the log again.
#[tauri::command]
pub fn branch_options(store: State<Mutex<Store>>, id: String, started: bool) -> Result<BranchOptions, String> {
    let store = store.lock().unwrap();
    let meta = store.session(&id).ok_or(CLOSED)?;
    Ok(options(&store, &meta, started))
}

/// The repository `cwd` is a checkout of and the commit it is on. None outside Git, in a repository without a
/// commit, and in a project folder that holds several repositories: there a fork shares its source's folder.
fn base_of(cwd: &Path, project: &Path) -> Option<(PathBuf, String)> {
    let repo = workspace::repo_of(cwd).ok()?;
    if workspace::repo_of(project).ok()? != repo {
        return None;
    }
    let head = workspace::git(cwd, &["rev-parse", "--verify", "--quiet", "HEAD^{commit}"]).ok()?;
    let head = head.trim();
    (!head.is_empty()).then(|| (repo, head.to_string()))
}

fn plan(root: &Path, cwd: &Path, project: &Path, layers: &Layers, limited: bool) -> Result<ForkPlan, String> {
    let Some((repo, base)) = base_of(cwd, project) else {
        return Ok(ForkPlan { note: SAME_FOLDER.into(), ..ForkPlan::default() });
    };
    if limited {
        return Ok(ForkPlan { note: LIMITED.into(), ..ForkPlan::default() });
    }
    // A pull request's fork is as isolated as the pull request's own worktree.
    let ask = if pull_request::of(cwd).is_some() { None } else { workspace::to_ask(root, &repo, layers, Script::Setup)? };
    let setup = ask.map(|ask| BranchSetup { script: ask.script, file: ask.file.into() });
    let dirty = workspace::uncommitted(cwd).is_ok_and(|files| !files.is_empty());
    Ok(ForkPlan { worktree: true, base, setup, note: if dirty { UNCOMMITTED.into() } else { String::new() } })
}

async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work).await.map_err(|error| error.to_string())
}

/// Where a fork of session `id` would work, and the setup script to show before it is made. Writes nothing.
#[tauri::command]
pub async fn branch_fork_plan(app: AppHandle, id: String) -> Result<ForkPlan, String> {
    let (root, cwd, project, layers, limited) = {
        let store = app.state::<Mutex<Store>>().inner().lock().unwrap();
        let meta = store.session(&id).ok_or(CLOSED)?;
        if is_served(&store, &meta) {
            return Ok(ForkPlan { worktree: true, note: served::PLAN.into(), ..ForkPlan::default() });
        }
        (store.root.clone(), PathBuf::from(&meta.cwd), PathBuf::from(meta.project()), store.layers(meta.project()), !meta.max_mode.is_empty())
    };
    blocking(move || plan(&root, &cwd, &project, &layers, limited)).await?
}

/// What a fork starts from, checked and not yet written.
struct Seed {
    source: SessionMeta,
    served: bool,
    /// The source's records as the store or the session server holds them.
    all: Vec<Record>,
    records: Vec<Record>,
    turns: u32,
    title: String,
    draft: String,
}

/// Checks a fork of `source` at `turns` as session `id`.
fn seed_fork(store: &Store, sessions: &Sessions, source: &str, id: &str, turns: u32, expected: Option<&str>, quote: Option<String>) -> Result<Seed, String> {
    valid_id(id)?;
    let meta = store.session(source).ok_or(CLOSED)?;
    if store.session(id).is_some() || store.session_log(id).exists() {
        return Err(EXISTS.into());
    }
    let served = is_served(store, &meta);
    let all = sessions.records(store, &meta)?;
    // A session server's conversation may not have reached this window yet; the server decides there.
    let started = served || all.iter().any(is_prompt);
    // Refused before anything is copied: a private session first, whose records are in memory only.
    if let Some(reason) = fork_refusal(&meta, started, store.running().contains(source)) {
        return Err(reason.into());
    }
    let draft = copy::draft_of(quote)?;
    let copied = copy::copy(all.clone(), turns);
    if !served {
        copy::check_position(&copied, turns, expected)?;
        if copied.turns == 0 {
            return Err(NOT_STARTED_FORK.into());
        }
    }
    Ok(Seed { title: copy::fork_title(&meta.title), source: meta, served, all, records: copied.records, turns: copied.turns, draft })
}

fn origin_value(records: usize, turns: u32, draft: &str) -> Value {
    json!(Origin { records: records as u64, turns, draft: draft.into() })
}

/// Writes a new session's index record and its first records: both or neither.
fn write(store: &mut Store, meta: SessionMeta, records: &[Record]) -> Result<(), String> {
    let path = store.session_log(&meta.id);
    if store.session(&meta.id).is_some() || path.exists() {
        return Err(EXISTS.into());
    }
    seed_log(store, &meta.id, records)?;
    store.save_session(meta).inspect_err(|_| {
        let _ = std::fs::remove_file(&path);
    })
}

/// A session's records before its index record: its agent's first record must follow them.
fn seed_log(store: &Store, id: &str, records: &[Record]) -> Result<(), String> {
    if records.is_empty() {
        return Ok(());
    }
    let path = store.session_log(id);
    let written = store.open_session(id).and_then(|(mut log, _)| log.append(records));
    written.inspect_err(|_| {
        let _ = std::fs::remove_file(&path);
    })
}

/// Removes a log no session owns: its worktree was never made.
fn drop_seed(store: &Store, id: &str) {
    if store.session(id).is_none() {
        let _ = std::fs::remove_file(store.session_log(id));
    }
}

fn branch_of(meta: &SessionMeta, kind: BranchKind, worktree: bool, turns: u32, served: bool, note: &str) -> Branch {
    Branch { id: meta.id.clone(), kind, source: meta.forked_from.clone(), title: meta.title.clone(), cwd: meta.cwd.clone(), worktree, turns, served, note: note.into() }
}

/// The session a copy of `source` starts as, in its source's folder.
fn beside(source: &SessionMeta, id: &str, side: bool, title: String, draft: String, records: usize, turns: u32) -> SessionMeta {
    let mut meta = SessionMeta {
        id: id.into(),
        cwd: source.cwd.clone(),
        project: source.project().to_owned(),
        command: source.command.clone(),
        account: source.account.clone(),
        max_mode: source.max_mode.clone(),
        title,
        updated: store::now_ms(),
        forked_from: source.id.clone(),
        side,
        handoff: true,
        draft,
        ..SessionMeta::default()
    };
    meta.extra.insert(ORIGIN.into(), origin_value(records, turns, &meta.draft));
    crate::ipc::allow_as(source, &mut meta);
    meta
}

// Preserve the original sequence number before the copied transcript is renumbered.
// A summary, handoff, partial turn or missing checkpoint uses the portable transcript.
fn native_fork(meta: &mut SessionMeta, seed: &Seed) {
    let kiro = seed.source.command == agents::KIRO;
    if (!kiro && seed.source.command != ["pi", "--mode", "rpc"]) || meta.command != seed.source.command || meta.account != seed.source.account || !seed.records.iter().any(is_prompt) {
        return;
    }
    let visible = event::retire(seed.all.clone());
    let end = visible.iter().enumerate().filter(|(_, r)| is_prompt(r)).nth(seed.turns as usize).map_or(visible.len(), |(i, _)| i);
    let Some(last) = visible[..end].iter().rev().find(|r| matches!(r.event, Event::User { .. } | Event::TurnEnd { .. } | Event::Handoff { .. })) else {
        return;
    };
    if !matches!(&last.event,Event::TurnEnd{stop_reason,..} if stop_reason=="end_turn") {
        return;
    }
    if let Some(boundary) = seed
        .source
        .extra
        .get(if kiro { "kiro_runs" } else { "pi_runs" })
        .and_then(Value::as_array)
        .and_then(|runs| runs.iter().find(|r| r["session"] == seed.source.agent_session && r["seq"] == last.seq))
    {
        meta.extra.insert(if kiro { "kiro_fork" } else { "pi_fork" }.into(), boundary.clone());
        meta.agent_session.clear();
        meta.handoff = false;
    }
}

/// A fork that shares its source's folder: outside Git there is no worktree to make.
fn fork_here(store: &mut Store, seed: &Seed, records: &[Record], id: &str, note: &str) -> Result<Branch, String> {
    let mut meta = beside(&seed.source, id, false, seed.title.clone(), seed.draft.clone(), records.len(), seed.turns);
    native_fork(&mut meta, seed);
    let branch = branch_of(&meta, BranchKind::Fork, false, seed.turns, false, note);
    write(store, meta, records)?;
    Ok(branch)
}

/// Makes the session `workspace_session` created the fork of `seed`. That command copies the source's draft for a
/// new session beside it; a fork opens with the quote instead.
fn finish_fork(store: &mut Store, seed: &Seed, records: usize, id: &str, note: &str) -> Result<Branch, String> {
    let mut meta = store.session(id).ok_or("The fork was closed while its worktree was being made.")?;
    meta.forked_from = seed.source.id.clone();
    meta.side = false;
    meta.handoff = true;
    meta.title = seed.title.clone();
    meta.draft = seed.draft.clone();
    meta.draft_attachments = Vec::new();
    meta.extra.insert(ORIGIN.into(), origin_value(records, seed.turns, &seed.draft));
    native_fork(&mut meta, seed);
    let branch = branch_of(&meta, BranchKind::Fork, true, seed.turns, false, note);
    store.save_session(meta)?;
    Ok(branch)
}

/// Makes the side chat of `source` as session `id`: all of its conversation, in its folder, with its agent, account
/// and permission limit. A Turn the source is in goes on untouched.
fn create_side(store: &mut Store, sessions: &Sessions, source: &str, id: &str, quote: Option<String>) -> Result<Branch, String> {
    valid_id(id)?;
    let meta = store.session(source).ok_or(CLOSED)?;
    let all = sessions.records(store, &meta)?;
    // Refused before anything is copied: a private session among them, whose records are in memory only.
    if let Some(reason) = side_refusal(&meta, all.iter().any(is_prompt)) {
        return Err(reason.into());
    }
    let draft = copy::draft_of(quote)?;
    let copied = copy::copy(all, u32::MAX);
    let side = beside(&meta, id, true, copy::SIDE_TITLE.into(), draft, copied.records.len(), copied.turns);
    let branch = branch_of(&side, BranchKind::Side, false, copied.turns, false, "");
    write(store, side, &copied.records)?;
    Ok(branch)
}

/// One side turn of `agent`, given up after `SIDE_TURN_LIMIT`.
async fn side_turn(agent: &(Vec<String>, agents::Launch), cwd: &str, ask: String) -> Result<String, String> {
    let (ended, deadline) = async_channel::bounded::<()>(1);
    std::thread::spawn(move || {
        std::thread::sleep(agents::SIDE_TURN_LIMIT);
        drop(ended);
    });
    agents::side_turn(agent, cwd, ask, async move { _ = deadline.recv().await }).await
}

/// Forks a session as `request` says: its first prompts with their replies, or its agent's summary of them, in a
/// worktree of its own from the commit the source is on.
#[tauri::command]
pub async fn branch_fork(app: AppHandle, request: ForkArguments) -> Result<Branch, String> {
    let ForkArguments { source, id, turns, expected, summary, quote, consent } = request;
    let store = app.state::<Mutex<Store>>();
    let (mut seed, agent) = {
        let store = store.inner().lock().unwrap();
        let seed = seed_fork(&store, &app.state::<Sessions>(), &source, &id, turns, expected.as_deref(), quote)?;
        let agent = crate::ipc::launch_of(&store, &seed.source);
        (seed, agent)
    };
    if seed.served {
        if summary {
            return Err(NO_SUMMARY.into());
        }
        let cut = served::cut(&seed.all, turns, expected.as_deref())?;
        return served::branch(&app, &seed.source, BranchKind::Fork, cut, seed.draft.clone(), seed.all.iter().filter(|record| is_prompt(record)).count() as u32).await;
    }
    if summary {
        if !agents::abilities(&agent.0).side_turns {
            return Err(NO_SUMMARY.into());
        }
        let ask = copy::summary_ask(&seed.records);
        if ask.is_empty() {
            return Err("No summary for the fork: the conversation has no text to summarize.".into());
        }
        // Before anything is written: a summary that fails leaves no fork behind and the source as it was.
        let text = side_turn(&agent, &seed.source.cwd, ask).await.map_err(|error| format!("No summary for the fork: {error}"))?;
        if text.trim().is_empty() {
            return Err("No summary for the fork: the agent replied with nothing.".into());
        }
        let title = if seed.source.title.trim().is_empty() { "the conversation" } else { seed.source.title.trim() };
        seed.records = copy::summary_records(&seed.source.id, title, text, store::now_ms());
    }
    let (cwd, project, limited) = (PathBuf::from(&seed.source.cwd), PathBuf::from(seed.source.project()), !seed.source.max_mode.is_empty());
    let base = blocking(move || base_of(&cwd, &project)).await?;
    let head = match base {
        Some((_, head)) if !limited => head,
        found => {
            let note = if found.is_some() { LIMITED } else { SAME_FOLDER };
            return fork_here(&mut store.inner().lock().unwrap(), &seed, &seed.records, &id, note);
        }
    };
    {
        // Again, now that the summary and Git took their time.
        let store = store.inner().lock().unwrap();
        if store.session(&id).is_some() || store.session_log(&id).exists() {
            return Err(EXISTS.into());
        }
        if store.running().contains(&source) {
            return Err(RUNNING.into());
        }
        seed_log(&store, &id, &seed.records)?;
    }
    let dirty = {
        let cwd = PathBuf::from(&seed.source.cwd);
        blocking(move || workspace::uncommitted(&cwd).is_ok_and(|files| !files.is_empty())).await.unwrap_or_default()
    };
    let pick = Pick::New { start_from: head, prefix: None, repositories: Vec::new() };
    if let Err(error) = crate::ipc::workspace_session(app.clone(), source.clone(), id.clone(), pick, consent).await {
        drop_seed(&store.inner().lock().unwrap(), &id);
        return Err(error);
    }
    finish_fork(&mut store.inner().lock().unwrap(), &seed, seed.records.len(), &id, if dirty { UNCOMMITTED } else { "" })
}

/// Opens a side chat of session `source` as session `id`, with `quote` as its draft, unsent.
#[tauri::command]
pub async fn branch_side_chat(app: AppHandle, source: String, id: String, quote: Option<String>) -> Result<Branch, String> {
    let (meta, all) = {
        let mut store = app.state::<Mutex<Store>>().inner().lock().unwrap();
        let sessions = app.state::<Sessions>();
        let meta = store.session(&source).ok_or(CLOSED)?;
        if is_private(&meta) || !is_served(&store, &meta) {
            return create_side(&mut store, &sessions, &source, &id, quote);
        }
        if let Some(reason) = side_refusal(&meta, true) {
            return Err(reason.into());
        }
        if store.running().contains(&source) {
            return Err(SERVED_RUNNING.into());
        }
        let all = sessions.records(&store, &meta)?;
        (meta, all)
    };
    let draft = copy::draft_of(quote)?;
    served::branch(&app, &meta, BranchKind::Side, None, draft, all.iter().filter(|record| is_prompt(record)).count() as u32).await
}

async fn pause(time: Duration) {
    let _ = blocking(move || std::thread::sleep(time)).await;
}

/// Starts side chat `id`'s agent and sets its model, effort and mode to its source's, where the agent offers them
/// and the session's limit allows. The mode is the one the user chose for the source, read from its log here.
#[tauri::command]
pub async fn branch_inherit(app: AppHandle, id: String) -> Result<Inherited, String> {
    match inherit(&app, &id).await {
        // Closed meanwhile, as an unused side chat is with its tab: nothing is left to set and nobody to tell.
        Err(_) if app.state::<Mutex<Store>>().inner().lock().unwrap().session(&id).is_none() => Ok(Inherited::default()),
        result => result,
    }
}

async fn inherit(app: &AppHandle, id: &str) -> Result<Inherited, String> {
    let id = id.to_string();
    let store = app.state::<Mutex<Store>>();
    let (from, own, limit) = {
        let store = store.inner().lock().unwrap();
        let sessions = app.state::<Sessions>();
        let meta = store.session(&id).ok_or("This side chat is closed.")?;
        let (Some(origin), false) = (copy::origin(&meta.extra), is_served(&store, &meta)) else {
            // A session server's copy carries its own mode and model.
            return Ok(Inherited::default());
        };
        let Some(source) = store.session(&meta.forked_from) else { return Ok(Inherited::default()) };
        let from = copy::options_of(&sessions.records(&store, &source)?);
        (from, origin.records, ade_core::policy::tighter(&meta.max_mode, &store.policy.max_mode))
    };
    if from.is_empty() {
        return Ok(Inherited::default());
    }
    crate::ipc::warm_session(app.clone(), id.clone()).await?;
    // The new agent's pickers arrive as a record after the copied ones; an agent without pickers sends none.
    let mut mine = Vec::new();
    for _ in 0..50 {
        let shown = {
            let store = store.inner().lock().unwrap();
            let Some(meta) = store.session(&id) else { return Err("This side chat is closed.".into()) };
            let records: Vec<Record> = app.state::<Sessions>().records(&store, &meta)?.into_iter().filter(|record| record.seq >= own).collect();
            mine = copy::options_of(&records);
            records.iter().any(|record| matches!(record.event, Event::Config { .. }))
        };
        if shown {
            break;
        }
        pause(Duration::from_millis(100)).await;
    }
    let (set, left) = copy::inherited(&from, &mine, &limit);
    let mut result = Inherited { set: Vec::new(), left };
    for (option, value) in set {
        let name = if option.name.is_empty() { option.category.clone() } else { option.name.clone() };
        match crate::ipc::set_option(app.clone(), id.clone(), option, value, Some(true)).await {
            Ok(()) => result.set.push(name),
            Err(_) => result.left.push(name),
        }
    }
    Ok(result)
}

/// Whether the session has a prompt of its own, and whether anyone wrote in it at all.
fn activity(store: &Store, sessions: &Sessions, meta: &SessionMeta) -> (bool, bool) {
    let Some(origin) = copy::origin(&meta.extra) else { return (true, true) };
    let served = is_served(store, meta);
    let records = if served {
        // Only a conversation the server already sent can show that nobody wrote in it.
        match sessions.records(store, meta) {
            Ok(records) if !records.is_empty() => records,
            _ => return (true, true),
        }
    } else {
        // The whole log: a prompt a rewind retired was still written here.
        match store::try_read_records(&store.session_log(&meta.id)) {
            Ok(records) => records,
            Err(_) => return (true, true),
        }
    };
    let prompted = copy::prompted(&records, &origin, served);
    // A side chat opens with no file attached: one in its draft was put there by somebody, as a word is.
    (prompted, prompted || meta.draft != origin.draft || !meta.draft_attachments.is_empty())
}

fn related(store: &Store, sessions: &Sessions, meta: &SessionMeta, kind: BranchKind) -> Related {
    let (prompted, used) = activity(store, sessions, meta);
    Related { id: meta.id.clone(), title: meta.title.clone(), kind, archived: meta.archived, used, prompted, missing: false }
}

fn relations(store: &Store, sessions: &Sessions, id: &str) -> Result<Relations, String> {
    let meta = store.session(id).ok_or(CLOSED)?;
    let context = kind_of(&meta).map(|kind| match store.session(&meta.forked_from) {
        Some(source) => Related { id: source.id.clone(), title: source.title.clone(), kind, archived: source.archived, used: true, prompted: true, missing: false },
        None => Related { id: meta.forked_from.clone(), title: String::new(), kind, archived: false, used: false, prompted: false, missing: true },
    });
    let mut found = Relations { context, ..Relations::default() };
    for other in store.sessions().iter().filter(|other| other.forked_from == id && other.id != id) {
        match kind_of(other) {
            Some(BranchKind::Side) => found.side_chats.push(related(store, sessions, other, BranchKind::Side)),
            Some(BranchKind::Fork) => found.forks.push(related(store, sessions, other, BranchKind::Fork)),
            None => {}
        }
    }
    Ok(found)
}

/// The session `id` was made from, and the side chats and forks made from it, newest first.
#[tauri::command]
pub fn branch_relations(store: State<Mutex<Store>>, sessions: State<Sessions>, id: String) -> Result<Relations, String> {
    relations(&store.lock().unwrap(), &sessions, &id)
}

fn close(store: &mut Store, sessions: &Sessions, id: &str) -> Result<bool, String> {
    let Some(meta) = store.session(id) else { return Ok(false) };
    if kind_of(&meta) != Some(BranchKind::Side) || store.running().contains(id) || setup_status(&meta) == "preparing" || activity(store, sessions, &meta).1 {
        return Ok(false);
    }
    sessions.forget(id);
    store.delete_session(id)?;
    Ok(true)
}

/// The tab of side chat `id` closed: a side chat nobody wrote in is deleted, and the answer says so. Any other
/// session is left as it is.
#[tauri::command]
pub fn branch_close(store: State<Mutex<Store>>, sessions: State<Sessions>, id: String) -> Result<bool, String> {
    close(&mut store.lock().unwrap(), &sessions, &id)
}

fn delete(store: &mut Store, sessions: &Sessions, id: &str) -> Result<(), String> {
    let meta = store.session(id).ok_or("This side chat was already deleted.")?;
    if kind_of(&meta) != Some(BranchKind::Side) {
        return Err(NOT_A_SIDE_CHAT.into());
    }
    if store.running().contains(id) {
        return Err("Stop the side chat's turn before deleting it.".into());
    }
    sessions.forget(id);
    crate::sidebar::views::delete(store, &[id.to_string()]).map(drop)
}

/// Deletes side chat `id` for good, as the sidebar deletes a session: its index record, its log and the files its
/// draft attached. Its folder is its source's and stays.
#[tauri::command]
pub fn branch_delete(store: State<Mutex<Store>>, sessions: State<Sessions>, id: String) -> Result<(), String> {
    delete(&mut store.lock().unwrap(), &sessions, &id)
}

fn mention(store: &Store, sessions: &Sessions, id: &str) -> Result<Mention, String> {
    let meta = store.session(id).ok_or("This side chat was deleted.")?;
    if kind_of(&meta) != Some(BranchKind::Side) {
        return Err(NOT_A_SIDE_CHAT.into());
    }
    if store.session(&meta.forked_from).is_none() {
        return Err("The session this side chat came from was deleted.".into());
    }
    if !activity(store, sessions, &meta).0 {
        return Err(BEFORE_FIRST.into());
    }
    Ok(Mention { parent: meta.forked_from.clone(), link: format!("{MENTION}{id}"), title: meta.title.clone() })
}

/// "Add to chat": how the next message of side chat `id`'s source names it. Available after its first message.
#[tauri::command]
pub fn branch_mention(store: State<Mutex<Store>>, sessions: State<Sessions>, id: String) -> Result<Mention, String> {
    mention(&store.lock().unwrap(), &sessions, &id)
}

/// A typed reference, a dropped thread and Add to chat all identify a session.
/// Ignore examples in code and never expand a prefix of a malformed identifier.
fn referenced_sessions(text: &str) -> impl Iterator<Item = &str> {
    let mut fence = None;
    text.split_whitespace().filter_map(move |word| {
        if let Some(marker) = fence {
            if word.ends_with(marker) {
                fence = None;
            }
            return None;
        }
        for marker in ["```", "~~~", "`"] {
            if let Some(rest) = word.strip_prefix(marker) {
                if !rest.ends_with(marker) {
                    fence = Some(marker);
                }
                return None;
            }
        }
        let word = word.trim_start_matches(['(', '[', '{']);
        let id = word.strip_prefix(MENTION).or_else(|| word.strip_prefix("@thread:"))?;
        let id = id.trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '}']);
        (!id.is_empty() && id.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.'))).then_some(id)
    })
}

/// The conversation is sent once. A different host gets a self-contained snapshot,
/// never a path that refers to the source computer.
/// `may` says which of them whoever wrote the text may read.
pub(crate) fn mention_blocks(store: &Store, sessions: &Sessions, id: &str, text: &str, may: impl Fn(&SessionMeta) -> bool) -> Vec<Value> {
    mentioned(store, id, text, |meta| if may(meta) { sessions.records(store, meta).unwrap_or_default() } else { Vec::new() })
}

/// `records` reads a session's conversation. A private session's is in this window's memory, so it is never asked.
fn mentioned(store: &Store, id: &str, text: &str, records: impl Fn(&SessionMeta) -> Vec<Record>) -> Vec<Value> {
    let Some(destination) = store.session(id).filter(|meta| !is_private(meta)) else { return Vec::new() };
    let budget = store.settings(Some(destination.project())).handoff_budget();
    let mut seen = std::collections::HashSet::new();
    let mut blocks = Vec::new();
    for other in referenced_sessions(text) {
        if other == id || !seen.insert(other) {
            continue;
        }
        let Some(meta) = store.session(other).filter(|meta| !is_private(meta)) else { continue };
        let records = records(&meta);
        let title = if meta.title.trim().is_empty() { "Untitled" } else { meta.title.trim() };
        let transcript = event::transcript(title, other, records.iter().map(|record| &record.event), budget);
        if !transcript.is_empty() {
            if destination.remote_host() == meta.remote_host() {
                blocks.push(json!({"type": "text", "text": transcript, "_meta": {"adeContext": true}}));
            } else {
                let name = format!("thread-{other}.txt");
                blocks.push(json!({"type": "resource", "resource": {
                    "uri": format!("agent://threads/{other}/snapshot.txt"),
                    "name": name, "mimeType": "text/plain", "text": transcript
                }}));
            }
        }
    }
    blocks
}

#[cfg(test)]
mod tests {
    use super::copy::tests::{agent, end, records, two_turns, user};
    use super::*;

    fn home() -> (tempfile::TempDir, Store, Sessions) {
        let home = tempfile::tempdir().unwrap();
        let store = Store::open(home.path()).unwrap();
        (home, store, Sessions::default())
    }

    fn session(id: &str, cwd: &Path) -> SessionMeta {
        SessionMeta { id: id.into(), cwd: cwd.to_string_lossy().into_owned(), command: vec!["agent".into(), "acp".into()], title: "Source".into(), updated: 1, ..SessionMeta::default() }
    }

    /// Session `id` in `cwd` with two whole Turns in its log.
    fn seeded(store: &mut Store, id: &str, cwd: &Path) -> SessionMeta {
        let meta = session(id, cwd);
        store.save_session(meta.clone()).unwrap();
        store.open_session(id).unwrap().0.append(&two_turns()).unwrap();
        meta
    }

    fn log(store: &Store, id: &str) -> Vec<Record> {
        store::try_read_records(&store.session_log(id)).unwrap()
    }

    fn prompts(records: &[Record]) -> Vec<String> {
        records
            .iter()
            .filter_map(|record| match &record.event {
                Event::User { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect()
    }

    fn logs(store: &Store) -> Vec<String> {
        let mut names: Vec<String> =
            std::fs::read_dir(store.root.join("sessions")).map(|dir| dir.flatten().map(|entry| entry.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
        names.sort();
        names
    }

    fn git(dir: &Path, args: &[&str]) -> String {
        workspace::git(dir, args).unwrap()
    }

    /// A repository with one commit, under `home`.
    fn repo(home: &Path) -> PathBuf {
        let repo = home.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "--quiet", "--initial-branch=main"]);
        std::fs::write(repo.join("README.md"), "one\n").unwrap();
        git(&repo, &["add", "--all"]);
        git(&repo, &["-c", "user.name=ade", "-c", "user.email=ade@localhost", "commit", "--quiet", "--message", "first"]);
        ade_core::workspace::canonicalize(&repo).unwrap()
    }

    #[test]
    fn a_side_chat_copies_the_whole_conversation_beside_its_source_and_leaves_the_source_alone() {
        let (home, mut store, sessions) = home();
        let mut source = seeded(&mut store, "s", home.path());
        (source.account, source.max_mode, source.draft) = ("work".into(), "acceptEdits".into(), "the parent's draft".into());
        store.save_session(source.clone()).unwrap();
        let before = (log(&store, "s"), store.session("s"));

        let branch = create_side(&mut store, &sessions, "s", "side", Some("> one\n\n".into())).unwrap();
        assert_eq!((branch.id.as_str(), branch.kind, branch.source.as_str(), branch.turns, branch.worktree), ("side", BranchKind::Side, "s", 2, false));
        let side = store.session("side").unwrap();
        // The same folder, agent, account and permission limit; it reports to none and its first prompt hands the history on.
        assert_eq!((side.cwd.as_str(), &side.command, side.account.as_str(), side.max_mode.as_str()), (source.cwd.as_str(), &source.command, "work", "acceptEdits"));
        assert_eq!((side.forked_from.as_str(), side.side, side.handoff, side.parent.as_str(), side.agent_session.as_str()), ("s", true, true, "", ""));
        assert_eq!((side.title.as_str(), side.draft.as_str()), ("Side chat", "> one\n\n"));
        assert_eq!(prompts(&log(&store, "side")), ["first", "second"]);
        assert_eq!(copy::origin(&side.extra), Some(Origin { records: 8, turns: 2, draft: "> one\n\n".into() }));
        // Nothing was written to the source: not a record, not its draft.
        assert_eq!((log(&store, "s"), store.session("s")), before);
    }

    #[test]
    fn a_side_chat_opens_while_its_source_works_and_does_not_end_that_turn() {
        let (home, mut store, sessions) = home();
        seeded(&mut store, "s", home.path());
        store
            .open_session("s")
            .unwrap()
            .0
            .append(&[Record { seq: 10, at: 9, event: user("third") }, Record { seq: 11, at: 9, event: Event::TurnStart }, Record { seq: 12, at: 9, event: agent("working") }])
            .unwrap();
        store.set_running("s", true);
        let source = log(&store, "s");

        create_side(&mut store, &sessions, "s", "side", None).unwrap();
        assert!(store.running().contains("s") && !store.running().contains("side"));
        assert_eq!(log(&store, "s"), source);
        // The copy of the Turn that was cut ends, so the side chat neither works nor waits.
        let side = log(&store, "side");
        assert_eq!(side.last().unwrap().event, end());
        assert!(!ade_core::turn::Turn::of(&side).open);
    }

    #[test]
    fn a_side_chat_is_refused_where_t3_code_refuses_it() {
        let (home, mut store, sessions) = home();
        seeded(&mut store, "s", home.path());
        store.save_session(session("empty", home.path())).unwrap();
        assert_eq!(create_side(&mut store, &sessions, "empty", "a", None), Err(NOT_STARTED_SIDE.into()));
        create_side(&mut store, &sessions, "s", "side", None).unwrap();
        assert_eq!(create_side(&mut store, &sessions, "side", "b", None), Err(FROM_SIDE.into()));
        // The same id again is the retry of a call whose answer was lost: it never makes a second one.
        assert_eq!(create_side(&mut store, &sessions, "s", "side", None), Err(EXISTS.into()));
        let mut child = seeded(&mut store, "child", home.path());
        child.parent = "s".into();
        store.save_session(child).unwrap();
        assert_eq!(create_side(&mut store, &sessions, "child", "c", None), Err(FROM_CHILD.into()));
        let mut archived = seeded(&mut store, "old", home.path());
        archived.archived = true;
        store.save_session(archived).unwrap();
        assert!(create_side(&mut store, &sessions, "old", "d", None).unwrap_err().starts_with("Unarchive"));
        assert_eq!(create_side(&mut store, &sessions, "gone", "e", None), Err(CLOSED.into()));
        assert!(create_side(&mut store, &sessions, "s", "../escape", None).unwrap_err().contains("not a valid session id"));
        assert_eq!(logs(&store), ["child.log", "old.log", "s.log", "side.log"]);
    }

    #[test]
    fn a_side_chat_waits_for_the_worktree_of_its_source() {
        let (home, mut store, sessions) = home();
        let mut source = seeded(&mut store, "s", home.path());
        for status in ["preparing", "failed", "interrupted", "missing"] {
            source.extra.insert("setup_status".into(), json!(status));
            store.save_session(source.clone()).unwrap();
            assert_eq!(create_side(&mut store, &sessions, "s", "side", None), Err(NOT_READY.into()), "{status}");
            assert!(!options(&store, &source, true).side_chat.is_empty());
        }
        for status in ["ready", "continued"] {
            source.extra.insert("setup_status".into(), json!(status));
            store.save_session(source.clone()).unwrap();
            assert_eq!(options(&store, &source, true).side_chat, "");
        }
        create_side(&mut store, &sessions, "s", "side", None).unwrap();
    }

    #[test]
    fn a_private_session_is_never_copied_to_a_file() {
        let (home, mut store, sessions) = home();
        let private = SessionMeta { private: true, command: vec!["agent".into(), "serve".into(), "--no-session".into()], ..session("p", home.path()) };
        store.save_session(private.clone()).unwrap();
        assert_eq!(create_side(&mut store, &sessions, "p", "side", Some("quote".into())), Err(PRIVATE.into()));
        assert_eq!(seed_fork(&store, &sessions, "p", "fork", 1, None, None).err(), Some(PRIVATE.into()));
        let offered = options(&store, &store.session("p").unwrap(), true);
        assert_eq!((offered.fork.as_str(), offered.side_chat.as_str(), offered.summary.as_str()), (PRIVATE, PRIVATE, PRIVATE));
        assert!(store.session("side").is_none() && store.session("fork").is_none());
        assert_eq!(logs(&store), Vec::<String>::new());
        // An older Agent saved such sessions to the index, where only the command says what they are.
        let legacy = SessionMeta { command: private.command.clone(), ..session("old", home.path()) };
        let offered = options(&store, &legacy, true);
        assert_eq!((legacy.private, offered.fork.as_str(), offered.side_chat.as_str(), offered.summary.as_str()), (false, PRIVATE, PRIVATE, PRIVATE));
        // Nor does a prompt elsewhere get its conversation, which only this window's memory holds.
        seeded(&mut store, "s", home.path());
        seeded(&mut store, "open", home.path());
        let in_memory = |_: &SessionMeta| two_turns();
        assert!(mentioned(&store, "s", "see ade://session/p", in_memory).is_empty());
        assert_eq!(mentioned(&store, "s", "see ade://session/open", in_memory).len(), 1);
        assert!(mention_blocks(&store, &sessions, "s", "see ade://session/p", |_| true).is_empty());
    }

    #[test]
    fn typed_thread_references_skip_code_private_chats_and_duplicates() {
        let (home, mut store, sessions) = home();
        seeded(&mut store, "s", home.path());
        seeded(&mut store, "source", home.path());
        let refs = "@thread:s @thread:source, ade://session/source @thread:source";
        let blocks = mention_blocks(&store, &sessions, "s", refs, |_| true);
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0]["_meta"]["adeContext"], true);
        for example in ["`see @thread:source here`", "```md\n@thread:source\n```", "@thread:source/bad"] {
            assert!(mention_blocks(&store, &sessions, "s", example, |_| true).is_empty());
        }
        let remote = SessionMeta { command: vec!["agent".into(), "serve".into(), "--on".into(), "studio".into()], ..session("other", home.path()) };
        assert_eq!(remote.remote_host(), Some("studio"));
        store.save_session(remote).unwrap();
        let snapshot = mention_blocks(&store, &sessions, "other", "@thread:source", |_| true);
        assert_eq!(snapshot[0]["type"], "resource");
        assert_eq!(snapshot[0]["resource"]["name"], "thread-source.txt");
        assert!(snapshot[0]["resource"]["text"].as_str().unwrap().contains("User:"));
    }

    #[test]
    fn a_fork_seed_holds_the_events_up_to_the_reply_and_checks_what_the_page_saw() {
        let (home, mut store, sessions) = home();
        seeded(&mut store, "s", home.path());
        let seed = seed_fork(&store, &sessions, "s", "fork", 1, Some("first"), Some("> one\n\n".into())).unwrap();
        assert_eq!((prompts(&seed.records), seed.turns, seed.title.as_str(), seed.draft.as_str(), seed.served), (vec!["first".to_string()], 1, "Source fork", "> one\n\n", false));
        assert!(!seed.records.iter().any(|record| record.event == agent("two")));
        // The whole conversation from the sidebar: no position to check.
        assert_eq!(seed_fork(&store, &sessions, "s", "fork", u32::MAX, None, None).unwrap().turns, 2);
        assert_eq!(seed_fork(&store, &sessions, "s", "fork", 1, Some("second"), None).err(), Some(copy::CHANGED.into()));
        assert_eq!(seed_fork(&store, &sessions, "s", "fork", 0, None, None).err(), Some(NOT_STARTED_FORK.into()));
        assert_eq!(seed_fork(&store, &sessions, "s", "s", 1, None, None).err(), Some(EXISTS.into()));
        store.set_running("s", true);
        assert_eq!(seed_fork(&store, &sessions, "s", "fork", 1, Some("first"), None).err(), Some(RUNNING.into()));
        // A check writes nothing.
        assert_eq!(logs(&store), ["s.log"]);
    }

    #[test]
    fn a_fork_outside_git_works_in_the_same_folder_and_says_so() {
        let (home, mut store, sessions) = home();
        let folder = home.path().join("plain");
        std::fs::create_dir_all(&folder).unwrap();
        seeded(&mut store, "s", &folder);
        assert_eq!(base_of(&folder, &folder), None);
        assert_eq!(plan(&store.root, &folder, &folder, &store.layers(&folder.to_string_lossy()), false).unwrap(), ForkPlan { note: SAME_FOLDER.into(), ..ForkPlan::default() });
        let before = log(&store, "s");
        let seed = seed_fork(&store, &sessions, "s", "fork", 1, Some("first"), None).unwrap();
        let branch = fork_here(&mut store, &seed, &seed.records, "fork", SAME_FOLDER).unwrap();
        assert_eq!((branch.worktree, branch.note.as_str(), branch.cwd.as_str()), (false, SAME_FOLDER, folder.to_string_lossy().as_ref()));
        let fork = store.session("fork").unwrap();
        assert_eq!((fork.forked_from.as_str(), fork.side, fork.handoff, fork.title.as_str()), ("s", false, true, "Source fork"));
        assert_eq!((prompts(&log(&store, "fork")), log(&store, "s")), (vec!["first".to_string()], before));
    }

    #[test]
    fn a_fork_in_a_repository_plans_a_worktree_from_the_commit_its_source_is_on() {
        let (home, store, _) = home();
        let repo = repo(home.path());
        let head = git(&repo, &["rev-parse", "HEAD"]);
        let (checkout, commit) = base_of(&repo, &repo).unwrap();
        assert_eq!(ade_core::workspace::canonicalize(&checkout).unwrap(), repo);
        assert_eq!(commit, head.trim());
        let layers = store.layers(&repo.to_string_lossy());
        assert_eq!(plan(&store.root, &repo, &repo, &layers, false).unwrap(), ForkPlan { worktree: true, base: head.trim().into(), setup: None, note: String::new() });
        // A limit the worktree's session would lose keeps the fork in the folder.
        assert_eq!(plan(&store.root, &repo, &repo, &layers, true).unwrap(), ForkPlan { note: LIMITED.into(), ..ForkPlan::default() });
        // The setup script is shown in its exact text until the user approves that text.
        std::fs::write(repo.join("agent.json"), r#"{"scripts":{"setup":"echo ready"}}"#).unwrap();
        std::fs::write(repo.join("notes.txt"), "draft\n").unwrap();
        let planned = plan(&store.root, &repo, &repo, &layers, false).unwrap();
        assert_eq!(planned.setup.as_ref().map(|setup| setup.script.as_str()), Some("echo ready"));
        assert_eq!(planned.note, UNCOMMITTED);
        workspace::approve(&store.root, &checkout, "echo ready").unwrap();
        assert_eq!(plan(&store.root, &repo, &repo, &layers, false).unwrap().setup, None);
    }

    #[test]
    fn a_fork_of_a_pull_requests_session_is_as_isolated_as_its_source() {
        use crate::worktrees::Checkout;
        let (_home, store, _) = home();
        let pull = workspace::test_support::HostilePull::new("pr-fork");
        std::fs::write(pull.repo.join("agent.json"), r#"{"scripts":{"setup":"echo ready"}}"#).unwrap();
        let asks = |cwd: &Path| plan(&store.root, cwd, &pull.repo, &Layers::default(), false).unwrap().setup.is_some();
        assert_eq!([asks(&pull.open.path), asks(&pull.worktree.path)], [true, false]);
        assert_eq!([&pull.open.path, &pull.worktree.path].map(|cwd| Checkout::after(cwd)), [Checkout::Project, Checkout::AfterPullRequest]);
    }

    #[test]
    fn what_the_user_allowed_on_a_pull_request_goes_for_that_agent_and_the_forks_of_its_session() {
        let (_home, store, _) = home();
        let pull = workspace::test_support::HostilePull::new("pr-allowed");
        let waits = |meta: &SessionMeta| {
            let (command, launch) = crate::ipc::launch_of(&store, meta);
            agents::needs_consent(&command, &launch, Path::new(&meta.cwd))
        };
        let qwen = SessionMeta { command: vec!["qwen".into(), "--acp".into()], ..session("s", &pull.worktree.path) };
        assert!(waits(&qwen) && !waits(&session("own", &pull.worktree.path)) && !waits(&SessionMeta { cwd: pull.open.path.to_string_lossy().into(), ..qwen.clone() }));
        // Pi never starts there, so nothing is asked.
        assert!(!waits(&SessionMeta { command: ["pi", "--mode", "rpc"].map(String::from).into(), ..qwen.clone() }));
        let mut allowed = qwen.clone();
        allowed.extra.insert("pull_request_agent".into(), json!(["qwen", "--acp"]));
        let fork = beside(&allowed, "fork", false, String::new(), String::new(), 0, 0);
        assert!(!waits(&allowed) && !waits(&fork));
        assert!(waits(&SessionMeta { command: vec!["goose".into(), "acp".into()], ..allowed }));
    }

    #[test]
    fn a_fork_takes_over_the_session_its_worktree_was_made_for() {
        let (home, mut store, sessions) = home();
        let mut source = seeded(&mut store, "s", home.path());
        source.draft = "the parent's draft".into();
        store.save_session(source.clone()).unwrap();
        let seed = seed_fork(&store, &sessions, "s", "fork", 1, Some("first"), Some("> one\n\n".into())).unwrap();
        seed_log(&store, "fork", &seed.records).unwrap();
        // What `workspace_session` saves: the source's draft, in the new worktree, while its setup runs.
        let mut made =
            SessionMeta { id: "fork".into(), cwd: "/worktrees/repo/fork".into(), project: source.cwd.clone(), command: source.command.clone(), draft: source.draft.clone(), ..SessionMeta::default() };
        made.extra.insert("setup_status".into(), json!("preparing"));
        store.save_session(made).unwrap();
        let (_, opened) = store.open_session("fork").unwrap();
        assert_eq!(opened.last().unwrap().seq + 1, seed.records.len() as u64);

        let branch = finish_fork(&mut store, &seed, seed.records.len(), "fork", UNCOMMITTED).unwrap();
        assert_eq!((branch.cwd.as_str(), branch.worktree, branch.turns, branch.note.as_str()), ("/worktrees/repo/fork", true, 1, UNCOMMITTED));
        let fork = store.session("fork").unwrap();
        assert_eq!((fork.forked_from.as_str(), fork.handoff, fork.title.as_str(), fork.draft.as_str(), setup_status(&fork)), ("s", true, "Source fork", "> one\n\n", "preparing"));
        assert_eq!(store.session("s").unwrap().draft, "the parent's draft");
        // A worktree that was never made leaves no log behind, and one that was keeps it.
        seed_log(&store, "lost", &seed.records).unwrap();
        drop_seed(&store, "lost");
        drop_seed(&store, "fork");
        assert_eq!(logs(&store), ["fork.log", "s.log"]);
    }

    #[test]
    fn closing_an_unused_side_chat_deletes_it_and_a_used_one_stays() {
        let (home, mut store, sessions) = home();
        seeded(&mut store, "s", home.path());
        create_side(&mut store, &sessions, "s", "quoted", Some("> one\n\n".into())).unwrap();
        create_side(&mut store, &sessions, "s", "drafted", None).unwrap();
        create_side(&mut store, &sessions, "s", "asked", None).unwrap();
        create_side(&mut store, &sessions, "s", "working", None).unwrap();
        let mut drafted = store.session("drafted").unwrap();
        drafted.draft = "half a question".into();
        store.save_session(drafted).unwrap();
        store.open_session("asked").unwrap().0.append(&[Record { seq: 8, at: 9, event: user("why?") }]).unwrap();
        store.set_running("working", true);

        assert_eq!(close(&mut store, &sessions, "quoted"), Ok(true));
        assert!(store.session("quoted").is_none() && !store.session_log("quoted").exists());
        for kept in ["drafted", "asked", "working", "s", "gone"] {
            assert_eq!(close(&mut store, &sessions, kept), Ok(false), "{kept}");
        }
        assert!(["drafted", "asked", "working", "s"].iter().all(|id| store.session(id).is_some()));
        // A fork is a session of its own: closing its tab never deletes it.
        let seed = seed_fork(&store, &sessions, "s", "fork", 1, None, None).unwrap();
        fork_here(&mut store, &seed, &seed.records, "fork", "").unwrap();
        assert_eq!(close(&mut store, &sessions, "fork"), Ok(false));
    }

    #[test]
    fn relations_name_the_source_and_what_was_made_from_a_session() {
        let (home, mut store, sessions) = home();
        seeded(&mut store, "s", home.path());
        create_side(&mut store, &sessions, "s", "side", None).unwrap();
        let seed = seed_fork(&store, &sessions, "s", "fork", 1, None, None).unwrap();
        fork_here(&mut store, &seed, &seed.records, "fork", "").unwrap();
        store.open_session("side").unwrap().0.append(&[Record { seq: 8, at: 9, event: user("why?") }]).unwrap();

        let of_source = relations(&store, &sessions, "s").unwrap();
        assert_eq!(of_source.context, None);
        assert_eq!(of_source.side_chats.iter().map(|side| (side.id.as_str(), side.used, side.prompted)).collect::<Vec<_>>(), [("side", true, true)]);
        assert_eq!(of_source.forks.iter().map(|fork| (fork.id.as_str(), fork.kind, fork.used)).collect::<Vec<_>>(), [("fork", BranchKind::Fork, false)]);
        let of_side = relations(&store, &sessions, "side").unwrap();
        assert_eq!(of_side.context.as_ref().map(|source| (source.id.as_str(), source.title.as_str(), source.kind, source.missing)), Some(("s", "Source", BranchKind::Side, false)));
        assert!(of_side.side_chats.is_empty() && of_side.forks.is_empty());
        // The source is gone: the link has nowhere to go.
        store.delete_session("s").unwrap();
        assert_eq!(relations(&store, &sessions, "fork").unwrap().context.map(|source| (source.id, source.missing)), Some(("s".into(), true)));
    }

    #[test]
    fn a_side_chat_is_added_to_its_source_after_its_first_message() {
        let (home, mut store, sessions) = home();
        seeded(&mut store, "s", home.path());
        create_side(&mut store, &sessions, "s", "side", None).unwrap();
        assert_eq!(mention(&store, &sessions, "side"), Err(BEFORE_FIRST.into()));
        assert_eq!(mention(&store, &sessions, "s"), Err(NOT_A_SIDE_CHAT.into()));
        store
            .open_session("side")
            .unwrap()
            .0
            .append(&records(vec![user("why two slices?"), Event::TurnStart, agent("one per axis"), end()]).into_iter().map(|record| Record { seq: record.seq + 8, ..record }).collect::<Vec<_>>())
            .unwrap();
        assert_eq!(mention(&store, &sessions, "side"), Ok(Mention { parent: "s".into(), link: "ade://session/side".into(), title: "Side chat".into() }));

        // The source's next message carries the side chat's conversation once, however often it is named.
        let blocks = mention_blocks(&store, &sessions, "s", "Use ade://session/side. Again: ade://session/side, and ade://session/s ade://session/nobody ade://session/", |_| true);
        assert_eq!(blocks.len(), 1);
        let text = blocks[0]["text"].as_str().unwrap();
        assert!(text.contains("The thread \"Side chat\" (session side)") && text.contains("User: why two slices?") && text.contains("Agent: one per axis"));
        assert_eq!(blocks[0]["_meta"]["adeContext"], true);
        assert!(mention_blocks(&store, &sessions, "s", "no mention here", |_| true).is_empty());
    }

    #[test]
    fn only_a_side_chat_is_deleted_here_and_not_while_it_works() {
        let (home, mut store, sessions) = home();
        seeded(&mut store, "s", home.path());
        create_side(&mut store, &sessions, "s", "side", None).unwrap();
        assert_eq!(delete(&mut store, &sessions, "s"), Err(NOT_A_SIDE_CHAT.into()));
        store.set_running("side", true);
        assert!(delete(&mut store, &sessions, "side").unwrap_err().starts_with("Stop the side chat"));
        store.set_running("side", false);
        assert_eq!(delete(&mut store, &sessions, "side"), Ok(()));
        assert!(store.session("side").is_none() && !store.session_log("side").exists() && store.session("s").is_some());
        assert!(delete(&mut store, &sessions, "side").is_err());
    }

    #[test]
    fn a_side_chat_with_only_a_file_attached_was_written_in_and_stays() {
        let (home, mut store, sessions) = home();
        seeded(&mut store, "s", home.path());
        create_side(&mut store, &sessions, "s", "side", None).unwrap();
        let unused = relations(&store, &sessions, "s").unwrap().side_chats;
        assert_eq!(unused.iter().map(|side| (side.used, side.prompted)).collect::<Vec<_>>(), [(false, false)]);

        // A file dropped on its composer, and not a word typed.
        let mut side = store.session("side").unwrap();
        side.draft_attachments = vec![store.blobs().join("b1").join("plan.png").to_string_lossy().into_owned()];
        store.save_session(side).unwrap();
        let listed = relations(&store, &sessions, "s").unwrap().side_chats;
        assert_eq!(listed.iter().map(|side| (side.id.as_str(), side.used, side.prompted)).collect::<Vec<_>>(), [("side", true, false)]);
        assert_eq!(close(&mut store, &sessions, "side"), Ok(false));
        assert_eq!(store.session("side").map(|meta| meta.draft_attachments.len()), Some(1));
        assert!(store.session_log("side").exists());
    }

    #[test]
    fn deleting_a_side_chat_removes_the_files_its_draft_attached_and_none_of_the_users() {
        let (home, mut store, sessions) = home();
        seeded(&mut store, "s", home.path());
        create_side(&mut store, &sessions, "s", "side", None).unwrap();
        let blob = store.blobs().join("b1").join("plan.png");
        std::fs::create_dir_all(blob.parent().unwrap()).unwrap();
        std::fs::write(&blob, "pixels").unwrap();
        let outside = home.path().join("notes.txt");
        std::fs::write(&outside, "the user's own file").unwrap();
        let mut side = store.session("side").unwrap();
        side.draft_attachments = vec![blob.to_string_lossy().into_owned(), outside.to_string_lossy().into_owned()];
        store.save_session(side).unwrap();

        assert_eq!(delete(&mut store, &sessions, "side"), Ok(()));
        assert!(store.session("side").is_none() && !store.session_log("side").exists());
        // The copy the store made goes, with its folder. A file the draft only named is the user's and stays.
        assert!(!blob.exists() && !blob.parent().unwrap().exists());
        assert!(outside.exists() && store.session("s").is_some() && store.session_log("s").exists());
    }

    #[test]
    fn the_sidebar_files_and_deletes_the_side_chats_made_here_with_their_source_and_not_its_forks() {
        let (home, mut store, sessions) = home();
        seeded(&mut store, "s", home.path());
        seeded(&mut store, "other", home.path());
        create_side(&mut store, &sessions, "s", "a", None).unwrap();
        create_side(&mut store, &sessions, "s", "b", None).unwrap();
        create_side(&mut store, &sessions, "other", "c", None).unwrap();
        let seed = seed_fork(&store, &sessions, "s", "fork", 1, None, None).unwrap();
        fork_here(&mut store, &seed, &seed.records, "fork", "").unwrap();
        let archived = |store: &Store| ["s", "a", "b", "c", "fork"].map(|id| store.session(id).is_some_and(|meta| meta.archived));
        let source = ["s".to_string()];

        // The sidebar's Archive, its Undo and its Unarchive (`file_sessions`, `restore_sessions`).
        let before = ade_core::sidebar::file(&mut store, &source, None, true).unwrap();
        assert_eq!(archived(&store), [true, true, true, false, false]);
        ade_core::sidebar::restore(&mut store, &before).unwrap();
        assert_eq!(archived(&store), [false; 5]);
        ade_core::sidebar::file(&mut store, &source, None, true).unwrap();
        ade_core::sidebar::file(&mut store, &source, None, false).unwrap();
        assert_eq!(archived(&store), [false; 5]);

        // The sidebar's Delete (`sidebar_views_delete`): the fork outlives its source and says that it is gone.
        let mut deleted = crate::sidebar::views::delete(&mut store, &source).unwrap();
        deleted.sort();
        assert_eq!(deleted, ["a", "b", "s"]);
        assert_eq!(logs(&store), ["c.log", "fork.log", "other.log"]);
        assert_eq!(relations(&store, &sessions, "fork").unwrap().context.map(|source| (source.id, source.missing)), Some(("s".into(), true)));
        assert_eq!(relations(&store, &sessions, "other").unwrap().side_chats.iter().map(|side| side.id.as_str()).collect::<Vec<_>>(), ["c"]);
    }

    #[test]
    fn options_say_why_a_session_cannot_branch() {
        let (home, mut store, sessions) = home();
        let source = seeded(&mut store, "s", home.path());
        assert_eq!(options(&store, &source, true), BranchOptions::default());
        assert_eq!(options(&store, &source, false), BranchOptions { fork: NOT_STARTED_FORK.into(), side_chat: NOT_STARTED_SIDE.into(), summary: NOT_STARTED_FORK.into(), ..BranchOptions::default() });
        store.set_running("s", true);
        // A fork waits for the Turn; a side chat does not.
        assert_eq!(options(&store, &source, true), BranchOptions { fork: RUNNING.into(), summary: RUNNING.into(), ..BranchOptions::default() });
        store.set_running("s", false);
        create_side(&mut store, &sessions, "s", "side", None).unwrap();
        let side = options(&store, &store.session("side").unwrap(), true);
        assert_eq!((side.kind, side.source.as_str(), side.side_chat.as_str(), side.fork.as_str()), (Some(BranchKind::Side), "s", FROM_SIDE, ""));
        // A session server makes its own copy, and neither it nor a terminal agent answers a side turn for a summary.
        let served = SessionMeta { command: vec!["agent".into(), "serve".into()], ..session("served", home.path()) };
        let offered = options(&store, &served, true);
        assert_eq!((offered.served, offered.summary.as_str(), offered.fork.as_str()), (true, NO_SUMMARY, ""));
        store.save_session(served.clone()).unwrap();
        store.set_running("served", true);
        assert_eq!(options(&store, &served, true).side_chat, SERVED_RUNNING);
    }
}
