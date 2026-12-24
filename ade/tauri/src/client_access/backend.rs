//! What client access asks of the app. Every method a paired client may call ends in the command the app's own page
//! calls for the same thing, with the same checks, on the same store: there is no second way to the sessions. A method
//! takes the arguments its command takes from the page, under the names the page sends, and answers what the command
//! answers. The trait is the seam the tests replace; `App` is the app.
//!
//! Three things a page may pass a command are never taken from a client as they come. A session's command line must
//! be the one of a known agent on `PATH`, and a new session's folder one of the projects a client may see, so no
//! client starts a program or opens a folder of its choosing. An attachment must be a file of the store's blobs,
//! which the commands check themselves. And a private session (`agent --no-session`) is not there at all: `private`
//! says so before a call is made, and the lists leave it out.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::path::PathBuf;
use std::sync::Mutex;
use std::task::Poll;
use std::time::Duration;

use ade_core::agents;
use ade_core::sidebar::{Kind, Status, View};
use ade_core::store::{Section, Store, read_json, write_json};
use ade_core::workspace::plan::Pick;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tauri::{AppHandle, Manager};

use crate::sidebar::Listing;

/// Called once with how a turn ended: the stop reason, or why it failed.
pub type Done = Box<dyn FnOnce(Result<String, String>) + Send + 'static>;

/// Why a call did not return a result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The parameters do not read; the client's mistake.
    Params(String),
    /// The app refused, in the words its own page would show.
    Refused(String),
    /// A turn runs in the session: the same call works once it ends.
    Busy(String),
    Forbidden(String),
    Missing(String),
    Limit(String),
    Unavailable(String),
}

/// What a call answers: a value, or a file's bytes.
#[derive(Clone, Debug, PartialEq)]
pub enum Reply {
    Json(Value),
    Bytes(Vec<u8>),
}

pub trait Backend: Send + Sync + 'static {
    /// Runs `method` with `params`. Only a method of `api::METHODS` gets here, for a client whose scopes allow it and
    /// about sessions `private` did not refuse.
    fn call(&self, method: &str, params: Value) -> Result<Reply, Failure>;
    /// Sends a prompt. Returns once the app took it or refused it; `done` hears how the turn ended.
    fn send_prompt(&self, id: String, text: String, attachments: Vec<String>, done: Done) -> Result<(), Failure>;
    /// Whether `session` is one no client may see: a private one, or none at all.
    fn private(&self, session: &str) -> bool;
    /// Whether a turn runs in `session`.
    fn working(&self, session: &str) -> bool;
    /// The session a client's `request` started, by the name `start_session` gave the app.
    fn started(&self, _request: &str) -> Option<String> {
        None
    }
    /// The messages that wait in `session` changed: the window that shows it reads them again.
    fn queued(&self, _session: &str) {}
    /// The loosest mode the owner and the policy let `session` run in, empty for no limit, and its agent's mode picker
    /// as last reported. Of a session that is not there: the policy's limit alone.
    fn modes(&self, session: &str) -> (String, Option<ade_core::event::ConfigOption>);
    /// Whether `path` is a project a client may name.
    fn project(&self, path: &str) -> bool;
    /// The store's blobs, where a whole upload goes.
    fn blobs(&self) -> PathBuf;
    /// This computer's name, for a client's list of computers.
    fn name(&self) -> String;
}

/// How long a call may take before the client is told to try again. The work goes on: only the answer is given up.
pub(super) const LIMIT: Duration = Duration::from_secs(60);
/// Starting an agent, or asking it to do something, takes longer.
pub(super) const AGENT_LIMIT: Duration = Duration::from_secs(180);
/// A guide is a side turn of the session's agent, and a summary waits for its model.
const MODEL_LIMIT: Duration = Duration::from_secs(600);

pub struct App {
    pub(super) app: AppHandle,
    name: std::sync::OnceLock<String>,
    filed: Mutex<Answered>,
}

/// The answers of the last changes sent under a key. A device that lost an answer sends the change again: it is not
/// made twice, and the device learns how to undo it. They are kept in a file, as the app may start again in between.
struct Answered {
    path: PathBuf,
    kept: std::collections::VecDeque<(String, Value)>,
}

impl Answered {
    const KEPT: usize = 256;

    fn open(path: PathBuf) -> Answered {
        // A file that does not read only costs the undo of a change whose answer was lost.
        let kept = read_json(&path).unwrap_or_else(|error| {
            eprintln!("ade: {error}");
            None
        });
        Answered { path, kept: kept.unwrap_or_default() }
    }

    fn once(&mut self, key: Option<String>, change: impl FnOnce() -> Result<Value, Failure>) -> Result<Value, Failure> {
        let Some(key) = key else { return change() };
        if let Some((_, answer)) = self.kept.iter().find(|(known, _)| *known == key) {
            return Ok(answer.clone());
        }
        let answer = change()?;
        self.kept.truncate(Self::KEPT - 1);
        self.kept.push_front((key, answer.clone()));
        // The change is made either way.
        if let Err(error) = write_json(&self.path, &json!(self.kept)) {
            eprintln!("ade: {error}");
        }
        Ok(answer)
    }
}

impl App {
    pub fn new(app: &AppHandle) -> App {
        let root = app.state::<Mutex<Store>>().lock().unwrap().root.clone();
        App { app: app.clone(), name: std::sync::OnceLock::new(), filed: Mutex::new(Answered::open(root.join("client-access-answers.json"))) }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Nothing {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Listed {
    #[serde(default)]
    view: View,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OfSession {
    id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cancel {
    id: String,
    /// The turn makes room for the user's next message: `ipc::cancel_turn`.
    #[serde(default)]
    replace: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Records {
    id: String,
    /// Only the records after this `seq`.
    after: Option<u64>,
    /// For who only reads and attaches to nothing: the messages of a session `agent serve` runs, from the CLI's own
    /// journal, while the app is not attached to it.
    #[serde(default)]
    saved: bool,
    /// For who acts on what it reads: the app attaches to the session server that runs the session, so a turn or a
    /// question that was open before the app started is there.
    #[serde(default)]
    current: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Seen {
    id: String,
    seq: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OfPath {
    path: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DraftFile {
    id: String,
    offset: Option<u64>,
    path: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UsageSummary {
    input: crate::usage::UsageSummaryInput,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ForgeList {
    id: String,
    kind: crate::forge::ForgeKind,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ForgeOne {
    id: String,
    kind: crate::forge::ForgeKind,
    number: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ForgeQuery {
    scope: crate::forge::ForgeScope,
    kind: crate::forge::ForgeKind,
    #[serde(default)]
    query: crate::forge::ForgeQuery,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ForgeOf {
    scope: crate::forge::ForgeScope,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ForgeAct {
    id: String,
    kind: crate::forge::ForgeKind,
    number: u64,
    action: crate::forge::ForgeAction,
    confirm: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ForgeIssueCreate {
    scope: crate::forge::ForgeScope,
    input: crate::forge::ForgeIssueInput,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ForgeCi {
    scope: crate::forge::ForgeScope,
    number: u64,
    action: crate::forge::ForgeCiAction,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ForgeGuide {
    id: String,
    number: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Query {
    query: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewSession {
    #[serde(skip)]
    worktree: bool,
    #[serde(default)]
    command: Vec<String>,
    #[serde(default)]
    cwd: String,
    /// The loosest mode the new session may run in; empty for no limit of its own. It only tightens.
    #[serde(default)]
    max_mode: String,
    /// The client's request for it, which `api::start_session` writes: one request starts one session, also when it
    /// comes again after Agent restarted.
    #[serde(default)]
    request: String,
    /// Its title. Without one its first message names it.
    #[serde(default)]
    title: String,
    /// Where it works. Without one, as the project's own default says.
    workspace: Option<Workspace>,
}

/// Where a new session of a project works.
#[derive(Debug, Deserialize, PartialEq)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
pub enum Workspace {
    /// In the project's own folder.
    Root,
    /// In a worktree of the project that is there.
    Existing { path: String },
    /// In a new worktree, from `start_from` or the project's own choice.
    New { start_from: Option<String> },
}

/// The key of a session's record that holds the request a client started it with.
const REQUEST: &str = "client_request";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Switch {
    id: String,
    command: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Answer {
    id: String,
    request: Value,
    answer: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Action {
    id: String,
    action: crate::ipc::SessionAction,
    text: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SetOption {
    id: String,
    option: ade_core::event::ConfigOption,
    value: String,
    confirmed: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Draft {
    id: String,
    draft: String,
    attachments: Option<Vec<String>>,
    /// The draft the client last read: a draft changed elsewhere since is not written over.
    previous: Option<String>,
    previous_attachments: Option<Vec<String>>,
    fresh: Option<crate::thread::DraftFresh>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rewind {
    id: String,
    nth: usize,
    scope: Option<crate::thread::RewindScope>,
    /// What clients sent before `scope`, and still send for these two: whether the files go back with the conversation.
    files: Option<bool>,
    expected: String,
}

/// The scope a client asked for. A request with both fields or neither is refused, so files never go back by a guess.
fn asked_rewind(params: Value) -> Result<(String, usize, crate::thread::RewindScope, String), Failure> {
    use crate::thread::RewindScope;
    let Rewind { id, nth, scope, files, expected } = read(params)?;
    let scope = match (scope, files) {
        (Some(scope), None) => scope,
        (None, Some(true)) => RewindScope::Both,
        (None, Some(false)) => RewindScope::Conversation,
        _ => return Err(Failure::Params("Say what the rewind restores, as `scope` or as `files`.".into())),
    };
    Ok((id, nth, scope, expected))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rename {
    id: String,
    title: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    ids: Vec<String>,
    section: Option<Section>,
    archived: bool,
    /// Each row's `version` as the device last saw it, for a change it made offline.
    seen: Option<HashMap<String, String>>,
    /// The device's own name for this change, the same each time it is sent.
    key: Option<String>,
}

/// A place in Pinned or Active. A list grouped by project, and a drop into another section, stay the window's.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Move {
    dragged: String,
    target: String,
    #[serde(default)]
    after: bool,
    /// The section the device shows the session in.
    from: Section,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Restore {
    filed: Vec<ade_core::sidebar::Filed>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Unread {
    ids: Vec<String>,
    unread: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Failover {
    id: String,
    seq: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Account {
    id: String,
    account: String,
}

pub(super) fn read<T: DeserializeOwned>(params: Value) -> Result<T, Failure> {
    serde_json::from_value(params).map_err(|error| Failure::Params(format!("The parameters do not read: {error}.")))
}

fn written<T: serde::Serialize>(result: Result<T, String>) -> Result<Reply, Failure> {
    let value = result.map_err(Failure::Refused)?;
    serde_json::to_value(value).map(Reply::Json).map_err(|error| Failure::Refused(error.to_string()))
}

/// Runs a command's future on the app's runtime and waits for it at most `limit`.
pub(super) fn wait<T: Send + 'static>(limit: Duration, future: impl Future<Output = Result<T, String>> + Send + 'static) -> Result<T, String> {
    let (done, waiting) = std::sync::mpsc::sync_channel(1);
    tauri::async_runtime::spawn(async move {
        let _ = done.send(future.await);
    });
    waiting.recv_timeout(limit).unwrap_or_else(|_| Err("This computer is taking long to answer. Try again in a moment.".into()))
}

/// Whether session `id` is one no client may see: a private one, or none at all.
pub fn is_private(store: &Store, id: &str) -> bool {
    store.session(id).is_none_or(|meta| meta.private || agents::attach::private_command(&meta.command))
}

/// The ids of the private sessions.
pub fn private_ids(store: &Store) -> HashSet<String> {
    store.sessions().into_iter().filter(|meta| meta.private || agents::attach::private_command(&meta.command)).map(|meta| meta.id).collect()
}

/// The projects a client may see, as (name, path): the ones the owner added and the folders of the sessions a client
/// may see. A folder only a private session works in is not among them.
pub fn shared_projects(store: &Store) -> Vec<(String, String)> {
    let mut open: HashSet<String> = store.projects().into_iter().map(|project| project.path).collect();
    open.extend(store.sessions().into_iter().filter(|meta| !meta.private && !agents::attach::private_command(&meta.command)).map(|meta| meta.project().to_string()));
    ade_core::projects::named(store).into_iter().filter(|(_, path)| open.contains(path)).collect()
}

/// `value` without what it says of a private session: in every list, an entry that names one by `id`, `session` or
/// `thread_id` is left out.
pub fn scrub(value: &mut Value, private: &HashSet<String>) {
    match value {
        Value::Array(items) => {
            items.retain(|item| !["id", "session", "thread_id"].iter().any(|key| item.get(key).and_then(Value::as_str).is_some_and(|id| private.contains(id))));
            items.iter_mut().for_each(|item| scrub(item, private));
        }
        Value::Object(fields) => fields.values_mut().for_each(|field| scrub(field, private)),
        _ => {}
    }
}

/// The view the list is asked with: nothing folded, so every row comes back and the private ones can be taken out
/// before the client's own folds are applied.
pub fn unfolded(store: &Store, view: &View) -> View {
    View { folded: Vec::new(), crew_shown: store.sessions().into_iter().filter(|meta| meta.coordinator).map(|meta| meta.id).collect(), ..view.clone() }
}

/// The list a client sees, from the app's own for `unfolded(view)`: without the private sessions, their notices and a
/// project that only they made a group of, then folded as `view` asks. A row's count of children counts what is left.
pub fn shared_listing(mut listing: Listing, private: &HashSet<String>, added: &HashSet<String>, view: &View) -> Listing {
    let filtered = view.filter() != ade_core::store::Filter::default() || !view.query.is_empty();
    listing.notices.retain(|notice| !private.contains(&notice.id));
    listing.groups.retain_mut(|group| {
        let had_rows = !group.rows.is_empty();
        let mut rows: Vec<ade_core::sidebar::Row> = Vec::with_capacity(group.rows.len());
        // The place in `rows` of the row the nested ones that follow hang on, while it is still there.
        let mut parent: Option<usize> = None;
        for mut row in std::mem::take(&mut group.rows) {
            if private.contains(&row.id) {
                if !row.nested {
                    parent = None;
                }
                continue;
            }
            match (row.nested, parent) {
                (true, Some(at)) => rows[at].children += 1,
                // Its parent is not listed for a client: the row stands on its own, and so do its siblings.
                (true, None) => (row.nested, row.children) = (false, 0),
                (false, _) => {
                    row.children = 0;
                    parent = Some(rows.len());
                }
            }
            rows.push(row);
        }
        // The folds the client asked for, as `ade_core::sidebar` applies them.
        let mut shown = Vec::with_capacity(rows.len());
        let mut over: Option<(String, bool)> = None;
        for row in rows {
            if !row.nested {
                over = Some((row.id.clone(), row.coordinator));
                shown.push(row);
                continue;
            }
            let hidden = over.as_ref().is_some_and(|(parent, coordinator)| {
                let quiet_crew = *coordinator && !view.crew_shown.contains(parent) && !matches!(row.status, Status::NeedsYou | Status::Failed);
                view.folded.contains(parent) || quiet_crew
            });
            if !hidden {
                shown.push(row);
            }
        }
        group.rows = shown;
        // A group the private rows emptied goes, unless it is a project the owner added, which is listed empty too.
        let kept_empty = matches!(group.kind, Kind::Project { .. }) && added.contains(&group.title) && !filtered;
        !had_rows || !group.rows.is_empty() || kept_empty
    });
    listing
}

/// The known agents on `PATH` by name, as `ipc::agents_on_path` lists them.
fn known_agents() -> Vec<(String, Vec<String>)> {
    agents::on_path().into_iter().map(|known| (known.name.to_string(), known.command_line())).collect()
}

/// Checks what a client asks a session to run: nothing, which is the app's default agent, or exactly the command line
/// of an agent `known` lists.
pub fn known_command(known: &[(String, Vec<String>)], command: &[String]) -> Result<(), String> {
    if command.is_empty() || known.iter().any(|(_, line)| line == command) {
        return Ok(());
    }
    Err("That is not an agent installed on this computer. Nothing was changed.".into())
}

/// `shared_projects` without the ones taken off the list, for the picker a new session starts from.
fn open_projects(store: &Store) -> Vec<(String, String)> {
    let archived: HashSet<String> = store.projects().into_iter().filter(ade_core::projects::is_archived).map(|project| project.path).collect();
    shared_projects(store).into_iter().filter(|(_, path)| !archived.contains(path)).collect()
}

/// Checks the folder a client starts a session in: none, which is a scratch folder, or a project a client may see.
pub fn known_folder(store: &Store, cwd: &str) -> Result<(), String> {
    if cwd.is_empty() || open_projects(store).iter().any(|(_, path)| path == cwd) {
        return Ok(());
    }
    Err("That folder is not a project in Agent on this computer. No session was started.".into())
}

/// Whether `path` is a file of session `id`'s draft that a client may read back, by the checks
/// `thread::draft_attachment` makes for the app's window.
pub fn draft_allowed(store: &Store, id: &str, path: &str) -> Result<(), String> {
    let meta = store.session(id).ok_or("This session is closed.")?;
    if meta.private || !meta.draft_attachments.iter().any(|kept| kept == path) {
        return Err("This file is no longer in the draft.".into());
    }
    crate::ipc::validate_attachments(store, &[path.to_string()])
}

/// What a client is told when it asks for what only the owner does, at the computer.
const AT_THE_COMPUTER: &str = "This works only on the computer. Open Agent there to do it.";

/// A new session as a client may ask for one: the app's default agent or a known one, in a scratch folder or in a
/// project a client may see. Nothing else of what it sent reaches the command.
fn asked_session(params: Value, known: &[(String, Vec<String>)], store: &Store) -> Result<NewSession, Failure> {
    let mut asked: NewSession = read(params)?;
    known_command(known, &asked.command).and_then(|()| known_folder(store, &asked.cwd)).map_err(Failure::Refused)?;
    if !asked.max_mode.is_empty() && !ade_core::event::mode_within(&asked.max_mode, "full-access") {
        return Err(Failure::Params("max_mode is not a permission mode.".into()));
    }
    if asked.workspace.is_some() && asked.cwd.is_empty() {
        return Err(Failure::Params("A workspace is a choice of a project.".into()));
    }
    asked.worktree = match asked.workspace {
        None => crate::ipc::unattended_mode(store, &asked.cwd).map_err(Failure::Refused)?,
        Some(_) => false,
    };
    Ok(asked)
}

/// The session a client's `request` started, if it did.
fn started_by(store: &Store, request: &str) -> Option<String> {
    (!request.is_empty()).then(|| store.sessions().into_iter().find(|meta| meta.extra.get(REQUEST).and_then(Value::as_str) == Some(request)).map(|meta| meta.id))?
}

/// The mode picker a session's agent last reported, with the modes the agent switched to since.
fn mode_option(records: &[ade_core::event::Record]) -> Option<ade_core::event::ConfigOption> {
    use ade_core::event::Event;
    let mut option = None;
    for record in records {
        match &record.event {
            Event::Replay | Event::Handoff { .. } => option = None,
            Event::Config { options } => option = options.iter().find(|option| option.category == "mode").cloned(),
            Event::Mode { id } => {
                if let Some(option) = &mut option {
                    option.current.clone_from(id);
                }
            }
            _ => {}
        }
    }
    option
}

/// Another agent for a session, as a client may ask for one: a known one.
fn asked_switch(params: Value, known: &[(String, Vec<String>)]) -> Result<Switch, Failure> {
    let asked: Switch = read(params)?;
    known_command(known, &asked.command).map_err(Failure::Refused)?;
    Ok(asked)
}

/// A message for the running turn. A session command, or a folder added to the session's workspace, reaches further
/// than a client's prompt does: those stay at the computer.
fn asked_action(params: Value) -> Result<Action, Failure> {
    let asked: Action = read(params)?;
    if !matches!(asked.action, crate::ipc::SessionAction::Queue | crate::ipc::SessionAction::Steer) {
        return Err(Failure::Refused(AT_THE_COMPUTER.into()));
    }
    Ok(asked)
}

/// A new place for a session, in the two sections that keep one.
fn asked_move(params: Value) -> Result<Move, Failure> {
    let asked: Move = read(params)?;
    if !matches!(asked.from, Section::Pinned | Section::Active) {
        return Err(Failure::Params("Only Pinned and Active keep an order.".into()));
    }
    Ok(asked)
}

/// The log of a check. Reading it is a read; running a check again, and anything a later version adds, is the owner's
/// to do at the computer.
fn asked_ci(params: Value) -> Result<ForgeCi, Failure> {
    let asked: ForgeCi = read(params)?;
    if !matches!(asked.action, crate::forge::ForgeCiAction::Logs { .. }) {
        return Err(Failure::Refused(AT_THE_COMPUTER.into()));
    }
    Ok(asked)
}

/// A file of a draft that a client may read back.
fn asked_draft_file(params: Value, store: &Store) -> Result<DraftFile, Failure> {
    let asked: DraftFile = read(params)?;
    draft_allowed(store, &asked.id, &asked.path).map_err(Failure::Refused)?;
    Ok(asked)
}

impl App {
    fn store(&self) -> tauri::State<'_, Mutex<Store>> {
        self.app.state::<Mutex<Store>>()
    }

    fn sessions(&self) -> tauri::State<'_, crate::ipc::Sessions> {
        self.app.state::<crate::ipc::Sessions>()
    }

    /// `value` as JSON without what it says of a private session.
    fn shared<T: serde::Serialize>(&self, result: Result<T, String>) -> Result<Reply, Failure> {
        let mut value = serde_json::to_value(result.map_err(Failure::Refused)?).map_err(|error| Failure::Refused(error.to_string()))?;
        scrub(&mut value, &private_ids(&self.store().lock().unwrap()));
        Ok(Reply::Json(value))
    }
}

impl Backend for App {
    fn call(&self, method: &str, params: Value) -> Result<Reply, Failure> {
        let app = self.app.clone();
        match method {
            "sessions" => {
                let Nothing {} = read(params)?;
                self.shared(wait(LIMIT, async move { Ok(crate::window::sessions(app).await) }))
            }
            "theme_read" => {
                #[derive(serde::Deserialize)]
                #[serde(deny_unknown_fields, rename_all = "camelCase")]
                struct Asked {
                    #[serde(default)]
                    theme_id: Option<String>,
                }
                let Asked { theme_id } = read(params)?;
                let (mut answer, root) = {
                    let store = self.store();
                    let store = store.lock().unwrap();
                    (crate::sidebar::layout::read(&store), store.root.clone())
                };
                let themes = crate::themes::for_agent(&root, theme_id.as_deref()).map_err(Failure::Refused)?;
                if let Some(answer) = answer.as_object_mut() {
                    answer.extend(themes);
                }
                Ok(Reply::Json(answer))
            }
            "theme_set" => {
                use tauri::Emitter;
                #[derive(serde::Deserialize)]
                #[serde(deny_unknown_fields, rename_all = "camelCase")]
                struct Change {
                    #[serde(default)]
                    theme_id: Option<String>,
                    #[serde(default)]
                    theme: Option<Value>,
                    #[serde(default)]
                    appearance: Option<String>,
                    #[serde(default)]
                    sidebar_row_layout: Option<Value>,
                }
                let change: Change = read(params)?;
                let file = change.theme.as_ref().map(serde_json::to_string_pretty).transpose().map_err(|error| Failure::Params(error.to_string()))?;
                let set = crate::themes::Set { theme: change.theme_id.as_deref(), file: file.as_deref(), appearance: change.appearance.as_deref() };
                let restyles = set.theme.is_some() || set.file.is_some() || set.appearance.is_some();
                if !restyles && change.sidebar_row_layout.is_none() {
                    return Err(Failure::Params("Give themeId, appearance, sidebarRowLayout, or several.".into()));
                }
                let state = self.store();
                let root = {
                    let store = state.lock().unwrap();
                    if let Some(layout) = &change.sidebar_row_layout {
                        crate::sidebar::layout::check(&store, layout, true).map_err(Failure::Refused)?;
                    }
                    store.root.clone()
                };
                if restyles {
                    crate::themes::apply(&root, set, ade_core::store::now_ms()).map_err(Failure::Refused)?;
                }
                let mut store = state.lock().unwrap();
                let layout = change.sidebar_row_layout.is_some();
                if let Some(layout) = change.sidebar_row_layout {
                    crate::sidebar::layout::write(&mut store, layout, true).map_err(Failure::Refused)?;
                }
                let mut saved = crate::sidebar::layout::read(&store);
                drop(store);
                if layout {
                    let _ = app.emit("sidebar-layout-changed", ());
                }
                if let Some(id) = change.theme_id {
                    saved["themeId"] = json!(id);
                }
                if let Some(appearance) = change.appearance {
                    saved["appearance"] = json!(appearance);
                }
                saved["published"] = json!(file.is_some());
                Ok(Reply::Json(saved))
            }
            "sidebar" => {
                let Listed { view } = read(params)?;
                let open = unfolded(&self.store().lock().unwrap(), &view);
                let listing = crate::sidebar::sidebar(self.store(), self.sessions(), self.app.state::<crate::sidebar::Missing>(), open);
                // Asked after the list was made: a session that turned private meanwhile is left out too.
                let (private, added) = {
                    let store = self.store();
                    let store = store.lock().unwrap();
                    (private_ids(&store), store.projects().into_iter().map(|project| project.path).collect())
                };
                written(Ok(shared_listing(listing, &private, &added, &view)))
            }
            "projects" => {
                let Nothing {} = read(params)?;
                let projects = open_projects(&self.store().lock().unwrap());
                Ok(Reply::Json(json!(projects.into_iter().map(|(name, path)| json!({"name": name, "path": path})).collect::<Vec<_>>())))
            }
            "agents_on_path" => {
                let Nothing {} = read(params)?;
                Ok(Reply::Json(json!(known_agents().into_iter().map(|(name, command)| json!({"name": name, "command": command})).collect::<Vec<_>>())))
            }
            "activity" => {
                let Nothing {} = read(params)?;
                self.shared(wait(LIMIT, async move { crate::sidebar::activity(app.state(), app.state()).await }))
            }
            "search_sessions" => {
                let Query { query } = read(params)?;
                let hits = wait(LIMIT, async move { crate::files::search_sessions(app.state(), query).await }).map_err(Failure::Refused)?;
                // A log on the disk without a session a client may see is not a hit.
                let store = self.store();
                let store = store.lock().unwrap();
                written(Ok(hits.into_iter().filter(|hit| !is_private(&store, &hit.id)).collect::<Vec<_>>()))
            }
            "session_records" => {
                let Records { id, after, saved, current } = read(params)?;
                let (joining, thread) = (app.clone(), id.clone());
                if current {
                    wait(LIMIT, crate::ipc::join(joining, thread, false)).map_err(Failure::Refused)?;
                } else if saved {
                    // A server out of reach leaves what the app last had of it.
                    let _ = wait(LIMIT, crate::ipc::caught_up(joining, thread));
                }
                let mut transcript = crate::thread::session_records(self.store(), self.sessions(), id.clone()).map_err(Failure::Refused)?;
                if saved && transcript.served && transcript.records.iter().all(|record| matches!(record.event, ade_core::event::Event::Report { .. })) {
                    let journal = ade_core::cli_journal::dir().zip(self.store().lock().unwrap().session(&id)).and_then(|(dir, meta)| ade_core::cli_journal::path_of(&dir, &meta));
                    match journal.map(|path| ade_core::cli_journal::said(&path)) {
                        Some(Ok(said)) => transcript.records = said,
                        // Nothing was said yet.
                        Some(Err(error)) if error.kind() == std::io::ErrorKind::NotFound => {}
                        Some(Err(error)) => return Err(Failure::Refused(format!("Agent cannot read this thread's saved conversation ({error})."))),
                        None => {}
                    }
                }
                if let Some(after) = after {
                    transcript.records.retain(|record| record.seq > after);
                }
                written(Ok(transcript))
            }
            "mark_seen" => {
                let Seen { id, seq } = read(params)?;
                written(crate::thread::mark_seen(self.store(), id, seq))
            }
            "attachment_preview" => {
                let OfPath { path } = read(params)?;
                written(wait(LIMIT, async move { crate::thread::attachment_preview(app.state(), path).await }))
            }
            "draft_attachment" => {
                // Checked with the store locked, read without: a large file does not hold up the app.
                let DraftFile { path, offset, .. } = asked_draft_file(params, &self.store().lock().unwrap())?;
                crate::thread::draft_bytes(&path, offset).map(Reply::Bytes).map_err(Failure::Refused)
            }
            "session_limits" => {
                let OfSession { id } = read(params)?;
                written(crate::providers::session_limits(app, id))
            }
            "usage_summary" => {
                let UsageSummary { input } = read(params)?;
                self.shared(wait(LIMIT, async move { crate::usage::usage_summary(app.state(), input).await }))
            }
            "usage_limits" => {
                let Nothing {} = read(params)?;
                self.shared(wait(LIMIT, async move { crate::usage::usage_limits(app.state()).await }))
            }
            "forge_list" => {
                let ForgeList { id, kind } = read(params)?;
                written(wait(LIMIT, async move { crate::forge::forge_list(app.state(), id, kind).await }))
            }
            "forge_query" => {
                let ForgeQuery { scope, kind, query } = read(params)?;
                written(wait(LIMIT, async move { crate::forge::forge_query(app.state(), scope, kind, query).await }))
            }
            "forge_item" => {
                let ForgeOne { id, kind, number } = read(params)?;
                written(wait(LIMIT, async move { crate::forge::forge_item(app.state(), id, kind, number).await }))
            }
            "forge_repo" => {
                let ForgeOf { scope } = read(params)?;
                written(wait(LIMIT, async move { crate::forge::forge_repo(app.state(), scope).await }))
            }
            "forge_links" => {
                let OfSession { id } = read(params)?;
                written(wait(LIMIT, async move { crate::forge::forge_links(app.state(), id).await }))
            }
            "forge_ci" => {
                let ForgeCi { scope, number, action } = asked_ci(params)?;
                written(wait(LIMIT, async move { crate::forge::forge_ci(app.state(), scope, number, action).await }))
            }
            "forge_issue_templates" => {
                let ForgeOf { scope } = read(params)?;
                written(wait(LIMIT, async move { crate::forge::forge_issue_templates(app.state(), scope).await }))
            }
            "forge_act" => {
                let ForgeAct { id, kind, number, action, confirm } = read(params)?;
                written(wait(AGENT_LIMIT, async move { crate::forge::forge_act(app.state(), id, kind, number, action, confirm).await }))
            }
            "forge_issue_create" => {
                let ForgeIssueCreate { scope, input } = read(params)?;
                written(wait(AGENT_LIMIT, async move { crate::forge::forge_issue_create(app.state(), scope, input).await }))
            }
            "forge_guide" => {
                let ForgeGuide { id, number } = read(params)?;
                written(wait(MODEL_LIMIT, async move { crate::forge::forge_guide(app.state(), id, number, None).await }))
            }
            "link_session" | "unlink_session" => {
                let ForgeOne { id, kind, number } = read(params)?;
                written(if method == "link_session" { crate::forge::link_session(self.store(), id, kind, number) } else { crate::forge::unlink_session(self.store(), id, kind, number) })
            }
            "session_files" => {
                let OfSession { id } = read(params)?;
                written(wait(LIMIT, async move { crate::thread::session_files(app.state(), id).await }))
            }
            "start_session" => {
                let NewSession { command, cwd, max_mode, worktree, request, title, workspace } = asked_session(params, &known_agents(), &self.store().lock().unwrap())?;
                if let Some(started) = started_by(&self.store().lock().unwrap(), &request) {
                    return Ok(Reply::Json(json!(started)));
                }
                let workspace = workspace.map(|workspace| match workspace {
                    Workspace::Root => Pick::Local,
                    Workspace::Existing { path } => Pick::Existing { path },
                    Workspace::New { start_from } => Pick::New { start_from: start_from.unwrap_or_default(), prefix: None, repositories: Vec::new() },
                });
                let id = wait(LIMIT, crate::ipc::start_unattended(app, command, cwd, worktree, workspace, max_mode)).map_err(Failure::Refused)?;
                if !request.is_empty() || !title.is_empty() {
                    let store = self.store();
                    let mut store = store.lock().unwrap();
                    if let Some(mut meta) = store.session(&id) {
                        // Written together: a request sent again never takes back a title the owner gave it since.
                        if !request.is_empty() {
                            meta.extra.insert(REQUEST.into(), json!(request));
                        }
                        if !title.is_empty() {
                            meta.title = super::model::plain(&title, 200);
                        }
                        store.save_session(meta).map_err(Failure::Refused)?;
                    }
                }
                Ok(Reply::Json(json!(id)))
            }
            "switch_agent" => {
                let Switch { id, command } = asked_switch(params, &known_agents())?;
                // The next agent gets a copy of the conversation, which only the session server has.
                let (joining, thread) = (app.clone(), id.clone());
                wait(AGENT_LIMIT, crate::ipc::join(joining, thread, true)).map_err(Failure::Refused)?;
                written(crate::ipc::switch_agent(app, id, command))
            }
            "warm_session" => {
                let OfSession { id } = read(params)?;
                written(wait(AGENT_LIMIT, async move { crate::ipc::warm_session(app, id).await }))
            }
            "cancel_turn" => {
                let Cancel { id, replace } = read(params)?;
                written(crate::ipc::cancel_turn(app, id, replace))
            }
            "answer" => {
                let Answer { id, request, answer } = read(params)?;
                written(wait(LIMIT, async move { crate::ipc::answer(app.state(), id, request, answer).await }))
            }
            "session_action" => {
                let Action { id, action, text } = asked_action(params)?;
                written(wait(AGENT_LIMIT, async move { crate::ipc::session_action(app, id, action, text).await }))
            }
            "set_option" => {
                let SetOption { id, option, value, confirmed } = read(params)?;
                written(wait(AGENT_LIMIT, async move { crate::ipc::set_option(app, id, option, value, confirmed).await }))
            }
            "save_draft" => {
                let Draft { id, draft, attachments, previous, previous_attachments, fresh } = read(params)?;
                written(crate::thread::save_draft(app, id, draft, attachments, previous, previous_attachments, fresh))
            }
            "rewind_session" => {
                let (id, nth, scope, expected) = asked_rewind(params)?;
                let limit = if scope == crate::thread::RewindScope::Summary { MODEL_LIMIT } else { AGENT_LIMIT };
                written(wait(limit, async move { crate::thread::rewind_session(app, id, nth, scope, expected).await }))
            }
            "cancel_rewind" => {
                let OfSession { id } = read(params)?;
                written(crate::thread::cancel_rewind(app, id))
            }
            "continue_after_setup" => {
                let OfSession { id } = read(params)?;
                written(crate::ipc::continue_after_setup(self.store(), self.sessions(), id))
            }
            "allow_pull_request_agent" => {
                let OfSession { id } = read(params)?;
                written(crate::ipc::allow_pull_request_agent(self.store(), id))
            }
            "rename_session" => {
                let Rename { id, title } = read(params)?;
                written(crate::thread::rename_session(self.store(), id, super::model::plain(&title, 200)))
            }
            "file_sessions" => {
                let File { ids, section, archived, seen, key } = read(params)?;
                // Held through the change, so the same one sent again meanwhile waits for its answer.
                let answer = self.filed.lock().unwrap().once(key, || {
                    let filed = crate::sidebar::file_sessions(app, self.store(), self.sessions(), ids, section, archived, seen);
                    serde_json::to_value(filed.map_err(Failure::Refused)?).map_err(|error| Failure::Refused(error.to_string()))
                })?;
                Ok(Reply::Json(answer))
            }
            "restore_sessions" => {
                let Restore { filed } = read(params)?;
                written(crate::sidebar::restore_sessions(app, self.store(), self.sessions(), filed))
            }
            "drop_session" => {
                let Move { dragged, target, after, from } = asked_move(params)?;
                written(crate::sidebar::drop_session(app, self.store(), self.sessions(), dragged, target, None, false, Some(after), Some(from)))
            }
            "set_unread" => {
                let Unread { ids, unread } = read(params)?;
                written(crate::sidebar::set_unread(self.store(), self.sessions(), ids, unread))
            }
            "session_failover" => {
                let Failover { id, seq } = read(params)?;
                written(tauri::async_runtime::block_on(crate::providers::session_failover(app, id, seq, None)))
            }
            "session_switch_account" => {
                let Account { id, account } = read(params)?;
                written(crate::providers::session_switch_account(app, id, account))
            }
            _ => self.outside(method, params),
        }
    }

    fn send_prompt(&self, id: String, text: String, attachments: Vec<String>, done: Done) -> Result<(), Failure> {
        // Said apart from the other refusals: a client keeps the message and sends it when the turn ends.
        if self.store().lock().unwrap().running().contains(&id) {
            return Err(Failure::Busy("A turn is running. Your draft is unchanged.".into()));
        }
        let session = id.clone();
        let mut turn = Box::pin(crate::ipc::send_prompt(self.app.clone(), id, text, attachments));
        // The command refuses a prompt before it first waits: a running turn, a missing session, a file outside the
        // blobs. One poll tells a refusal from a turn that started, and the turn then runs on the app's runtime.
        let first = tauri::async_runtime::block_on(std::future::poll_fn(|context| Poll::Ready(turn.as_mut().poll(context))));
        match first {
            Poll::Ready(Err(refused)) if refused.starts_with("A turn is running") || refused.starts_with("The previous message is still being sent") => Err(Failure::Busy(refused)),
            Poll::Ready(Err(refused)) => Err(Failure::Refused(refused)),
            Poll::Ready(Ok(reason)) => {
                done(Ok(reason));
                Ok(())
            }
            Poll::Pending => {
                let app = self.app.clone();
                tauri::async_runtime::spawn(async move {
                    let ended = turn.await;
                    // The turn's last records are still on their way to the log. A client told now would read the thread
                    // without its reply, or as working. Another turn that starts at once holds this a second at most.
                    let _ = tauri::async_runtime::spawn_blocking(move || {
                        for _ in 0..100 {
                            if !app.state::<crate::ipc::Sessions>().writes(&session) {
                                break;
                            }
                            std::thread::sleep(Duration::from_millis(10));
                        }
                    })
                    .await;
                    done(ended);
                });
                Ok(())
            }
        }
    }

    fn private(&self, session: &str) -> bool {
        is_private(&self.store().lock().unwrap(), session)
    }

    fn modes(&self, session: &str) -> (String, Option<ade_core::event::ConfigOption>) {
        let store = self.store();
        let store = store.lock().unwrap();
        let Some(meta) = store.session(session) else { return (store.policy.max_mode.clone(), None) };
        let mode = self.sessions().records(&store, &meta).ok().and_then(|records| mode_option(&records));
        (ade_core::policy::tighter(&meta.max_mode, &store.policy.max_mode), mode)
    }

    fn working(&self, session: &str) -> bool {
        self.store().lock().unwrap().running().contains(session)
    }

    fn started(&self, request: &str) -> Option<String> {
        started_by(&self.store().lock().unwrap(), request)
    }

    fn queued(&self, session: &str) {
        use tauri::Emitter;
        let _ = self.app.emit(super::QUEUED, session);
    }

    fn project(&self, path: &str) -> bool {
        shared_projects(&self.store().lock().unwrap()).iter().any(|(_, shared)| shared == path)
    }

    fn blobs(&self) -> PathBuf {
        self.store().lock().unwrap().blobs()
    }

    fn name(&self) -> String {
        self.name.get_or_init(|| tauri::async_runtime::block_on(crate::environments::environment_device_name()).unwrap_or_else(|| "This computer".into())).clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ade_core::sidebar::Row;
    use ade_core::store::SessionMeta;
    use std::collections::HashMap;

    fn known() -> Vec<(String, Vec<String>)> {
        vec![("claude".into(), vec!["claude-code-acp".into()]), ("agent".into(), vec!["agent".into(), "serve".into()])]
    }

    fn words(command: &[&str]) -> Vec<String> {
        command.iter().map(|word| word.to_string()).collect()
    }

    /// A store with two projects and four sessions: `open` and `child` a client may see, `secret` and `hidden-child`
    /// are private. `secret` works alone in its own folder.
    fn store(root: &std::path::Path) -> (Store, String, String) {
        let folder = |name: &str| {
            let path = root.join(name);
            std::fs::create_dir_all(&path).unwrap();
            path.to_string_lossy().into_owned()
        };
        let (project, private_project) = (folder("project"), folder("private-project"));
        let mut store = Store::open(&root.join("store")).unwrap();
        let session =
            |id: &str, cwd: &str, parent: &str, updated: u64| SessionMeta { id: id.into(), title: format!("Title of {id}"), cwd: cwd.into(), parent: parent.into(), updated, ..SessionMeta::default() };
        store.save_session(session("open", &project, "", 40)).unwrap();
        store.save_session(session("child", &project, "open", 30)).unwrap();
        store.save_session(SessionMeta { private: true, ..session("hidden-child", &project, "open", 20) }).unwrap();
        store.save_session(SessionMeta { command: words(&["agent", "serve", "--no-session"]), ..session("secret", &private_project, "", 10) }).unwrap();
        (store, project, private_project)
    }

    #[test]
    fn a_rewind_reads_the_request_of_an_earlier_page_and_never_guesses() {
        use crate::thread::RewindScope;
        let asked = |more: Value| {
            let mut params = json!({"id": "open", "nth": 1, "expected": "two"});
            params.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            asked_rewind(params).ok().map(|(_, _, scope, _)| scope)
        };
        assert_eq!([asked(json!({"files": true})), asked(json!({"files": false}))], [Some(RewindScope::Both), Some(RewindScope::Conversation)]);
        assert_eq!(
            [asked(json!({"scope": "both"})), asked(json!({"scope": "code"})), asked(json!({"scope": "summary"}))],
            [Some(RewindScope::Both), Some(RewindScope::Code), Some(RewindScope::Summary)]
        );
        assert_eq!([asked(json!({})), asked(json!({"scope": "code", "files": true})), asked(json!({"scope": "all"}))], [None, None, None]);
    }

    #[test]
    fn a_change_sent_again_under_its_key_is_answered_and_not_made_again() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("answers.json");
        let mut answered = Answered::open(path.clone());
        let mut made = 0;
        let mut change = |key: Option<&str>| {
            answered.once(key.map(str::to_string), || {
                made += 1;
                Ok(json!(made))
            })
        };
        assert_eq!([change(Some("one")), change(Some("one")), change(Some("two")), change(None), change(None)], [1, 1, 2, 3, 4].map(|n| Ok(json!(n))));
        assert!(answered.once(Some("three".into()), || Err(Failure::Refused("no".into()))).is_err());
        assert_eq!(answered.once(Some("three".into()), || Ok(json!("yes"))), Ok(json!("yes")), "a refused change may be tried again");
        for n in 0..Answered::KEPT {
            answered.once(Some(format!("more {n}")), || Ok(json!(n))).unwrap();
        }
        assert_eq!(answered.kept.len(), Answered::KEPT);
        // The app started again: the change is still known. A file that does not read starts empty.
        let mut again = Answered::open(path.clone());
        assert_eq!(again.once(Some("more 255".into()), || Ok(json!("made twice"))), Ok(json!(255)));
        assert_eq!(again.kept.len(), Answered::KEPT);
        std::fs::write(&path, "{ not json").unwrap();
        let mut unread = Answered::open(path);
        assert_eq!(unread.once(Some("more 255".into()), || Ok(json!("new"))), Ok(json!("new")));
    }

    #[test]
    fn a_private_session_and_an_unknown_one_are_the_same_to_a_client() {
        let root = tempfile::tempdir().unwrap();
        let (store, ..) = store(root.path());
        assert!(!is_private(&store, "open") && !is_private(&store, "child"));
        assert!(is_private(&store, "secret"), "its command line says so before its agent ever started");
        assert!(is_private(&store, "hidden-child"));
        assert!(is_private(&store, "no-such-session") && is_private(&store, ""), "what is not there is not shared either");
        assert_eq!(private_ids(&store), ["hidden-child".to_string(), "secret".to_string()].into_iter().collect());
    }

    #[test]
    fn the_projects_leave_out_a_folder_only_a_private_session_uses() {
        let root = tempfile::tempdir().unwrap();
        let (mut store, project, private_project) = store(root.path());
        assert_eq!(shared_projects(&store), [("project".to_string(), project.clone())]);
        assert!(ade_core::projects::named(&store).iter().any(|(_, path)| *path == private_project), "the app's own list has it");
        assert!(known_folder(&store, &project).is_ok() && known_folder(&store, "").is_ok());
        assert!(known_folder(&store, &private_project).unwrap_err().contains("No session was started"));
        // A folder the owner added as a project is one, whoever works in it.
        ade_core::projects::add(&mut store, &private_project).unwrap();
        assert_eq!(shared_projects(&store).len(), 2);
        let home = std::env::home_dir().unwrap().to_string_lossy().into_owned();
        for folder in ["/", "/etc", home.as_str(), "..", &format!("{project}/.."), &format!("{project}/")] {
            assert!(known_folder(&store, folder).is_err(), "{folder}");
        }
    }

    #[test]
    fn a_session_runs_only_a_known_agent() {
        assert!(known_command(&known(), &[]).is_ok(), "the app's default agent");
        assert!(known_command(&known(), &words(&["agent", "serve"])).is_ok());
        // A client names a known agent's command line whole; it never adds to it or sends its own.
        for command in
            [&["sh"][..], &["/bin/sh", "-c", "id"], &["agent"], &["agent", "serve", "--no-session"], &["agent", "serve", "--dangerous"], &["claude"], &[""], &["claude-code-acp", "; rm -rf ~"]]
        {
            let refused = known_command(&known(), &words(command)).unwrap_err();
            assert!(refused.contains("not an agent installed") && refused.contains("Nothing was changed"), "{command:?}: {refused}");
        }
    }

    /// The app's words for what it did not let through.
    fn refused<T>(result: Result<T, Failure>) -> String {
        match result {
            Err(Failure::Refused(said)) => said,
            Err(other) => panic!("{other:?}"),
            Ok(_) => panic!("it was let through"),
        }
    }

    #[test]
    fn mobile_and_mcp_agent_starts_cannot_approve_or_bypass_a_custom_layout() {
        let root = tempfile::tempdir().unwrap();
        let (store, project, _) = store(root.path());
        let target = std::path::Path::new(&project);
        let text = "echo blocked > proof";
        let config = |script: &str| std::fs::write(target.join("t3.json"), json!({"defaultThreadEnvMode":"worktree","worktreeLayout":{"create":script}}).to_string()).unwrap();
        config(text);
        let mobile = json!({"cwd":project});
        let mcp = json!({"cwd":project,"command":["agent","serve"]});
        for input in [&mobile, &mcp] {
            assert!(refused(asked_session(input.clone(), &known(), &store)).contains("worktreeLayout.create"));
        }
        assert!(matches!(asked_session(json!({"cwd":project,"consent":text}), &known(), &store), Err(Failure::Params(_))));
        ade_core::workspace::custom::allow(&store.root, target, ade_core::workspace::custom::CREATE, text).unwrap();
        assert!(asked_session(mcp.clone(), &known(), &store).unwrap().worktree);
        config(&format!("{text} "));
        assert!(refused(asked_session(mcp, &known(), &store)).contains("worktreeLayout.create"));
        assert!(!target.join("proof").exists());
    }

    /// `App::call` reads these methods' parameters with the functions below, so what they refuse never reaches a command.
    #[test]
    fn what_reaches_further_than_a_prompt_is_refused_as_the_parameters_are_read() {
        let root = tempfile::tempdir().unwrap();
        let (store, project, private_project) = store(root.path());
        // A new session: the app's default agent or a known one, in a scratch folder or a project a client may see.
        assert!(asked_session(json!({}), &known(), &store).is_ok_and(|new| new.command.is_empty() && new.cwd.is_empty()));
        assert!(asked_session(json!({"command": ["agent", "serve"], "cwd": project}), &known(), &store).is_ok_and(|new| new.command == words(&["agent", "serve"]) && new.cwd == project));
        assert!(refused(asked_session(json!({"command": ["/bin/sh", "-c", "id"], "cwd": project}), &known(), &store)).contains("not an agent installed"));
        assert!(refused(asked_session(json!({"command": ["sh"]}), &known(), &store)).contains("not an agent installed"), "in a scratch folder too");
        assert!(refused(asked_session(json!({"command": ["agent", "serve"], "cwd": "/etc"}), &known(), &store)).contains("not a project"));
        assert!(refused(asked_session(json!({"cwd": private_project}), &known(), &store)).contains("not a project"), "the folder of a private session");
        let more = json!({"command": ["agent", "serve"], "cwd": project, "env": {"PATH": "/tmp"}});
        assert!(matches!(asked_session(more, &known(), &store), Err(Failure::Params(_))), "a command and a folder, and nothing beside them");
        // Another agent for a session: a known one, whole.
        assert!(asked_switch(json!({"id": "open", "command": ["claude-code-acp"]}), &known()).is_ok_and(|switch| switch.id == "open" && switch.command == words(&["claude-code-acp"])));
        assert!(asked_switch(json!({"id": "open", "command": []}), &known()).is_ok(), "no command is the app's own choice");
        assert!(refused(asked_switch(json!({"id": "open", "command": ["claude-code-acp", "--dangerously-skip-permissions"]}), &known())).contains("not an agent installed"));
        assert!(refused(asked_switch(json!({"id": "open", "command": ["/bin/sh"]}), &known())).contains("Nothing was changed"));
        // A message for the running turn, and nothing that runs a session command or widens the session's workspace.
        for (action, allowed) in [("queue", true), ("steer", true), ("command", false), ("workspace_paths", false)] {
            let asked = asked_action(json!({"id": "open", "action": action, "text": "/permissions full"}));
            if allowed {
                assert!(asked.is_ok_and(|asked| asked.id == "open" && asked.text == "/permissions full"), "{action}");
            } else {
                assert_eq!(refused(asked), AT_THE_COMPUTER, "{action}");
            }
        }
        // A check's log is read. A check is not run again from a device, and what is no log is not offered.
        let ci = |action: Value| asked_ci(json!({"scope": {"session": "open"}, "number": 3, "action": action}));
        assert!(ci(json!({"type": "logs", "url": "https://example.com/run"})).is_ok_and(|ci| ci.number == 3));
        assert_eq!(refused(ci(json!({"type": "rerun", "url": "https://example.com/run", "failed_only": true}))), AT_THE_COMPUTER);
        assert_eq!(refused(ci(json!({"type": "artifact", "path": "docs/plan.md"}))), AT_THE_COMPUTER);
    }

    fn listing(store: &Store, view: &View) -> Listing {
        let open = unfolded(store, view);
        let notices = vec![
            crate::sidebar::Notice { id: "secret".into(), text: "Private session: Folder /x is missing".into() },
            crate::sidebar::Notice { id: "open".into(), text: "Title of open: Folder /y is missing".into() },
        ];
        let all = Listing { groups: ade_core::sidebar::groups(store, &HashMap::new(), &open), notices };
        let added = store.projects().into_iter().map(|project| project.path).collect();
        shared_listing(all, &private_ids(store), &added, view)
    }

    fn ids(listing: &Listing) -> Vec<Vec<(&str, bool, u32)>> {
        listing.groups.iter().map(|group| group.rows.iter().map(|row: &Row| (row.id.as_str(), row.nested, row.children)).collect()).collect()
    }

    #[test]
    fn the_list_leaves_private_sessions_out_and_counts_what_is_left() {
        let root = tempfile::tempdir().unwrap();
        let (mut store, project, private_project) = store(root.path());
        let by_project = View { by_project: true, ..View::default() };
        let all = ade_core::sidebar::groups(&store, &HashMap::new(), &unfolded(&store, &by_project));
        assert_eq!(all.iter().map(|group| group.rows.len()).sum::<usize>(), 4, "the app's own list has all four");
        assert!(all.iter().flat_map(|group| &group.rows).any(|row| row.id == "open" && row.children == 2));

        let shared = listing(&store, &by_project);
        assert_eq!(shared.groups.iter().map(|group| group.title.as_str()).collect::<Vec<_>>(), [project.as_str()], "the private session's folder is no group");
        assert_eq!(ids(&shared), [vec![("open", false, 1), ("child", true, 0)]], "one child is counted, not two");
        assert_eq!(shared.notices.iter().map(|notice| notice.id.as_str()).collect::<Vec<_>>(), ["open"]);
        let text = serde_json::to_string(&shared).unwrap();
        assert!(!text.contains("secret") && !text.contains("hidden-child") && !text.contains("Private session") && !text.contains(&private_project), "{text}");

        // The client's own fold hides the child and keeps the count.
        let folded = listing(&store, &View { by_project: true, folded: vec!["open".into()], ..View::default() });
        assert_eq!(ids(&folded), [vec![("open", false, 1)]]);
        // By attention, the same rows in sections.
        let sections = listing(&store, &View::default());
        assert_eq!(ids(&sections), [vec![("open", false, 1), ("child", true, 0)]]);

        // A project the owner added is listed empty, as the app's window lists it; a search lists none that is empty.
        ade_core::projects::add(&mut store, &private_project).unwrap();
        let shared = listing(&store, &by_project);
        assert_eq!(shared.groups.iter().map(|group| (group.title.as_str(), group.rows.len())).collect::<Vec<_>>(), [(project.as_str(), 2), (private_project.as_str(), 0)]);
        // "e" is in every title, the private ones too: the group they made is emptied here, and a search keeps no empty one.
        let searched = listing(&store, &View { by_project: true, query: "e".into(), ..View::default() });
        assert_eq!(searched.groups.iter().map(|group| group.title.as_str()).collect::<Vec<_>>(), [project.as_str()]);
    }

    #[test]
    fn a_child_of_a_private_session_stands_on_its_own_and_quiet_crew_stays_folded() {
        let root = tempfile::tempdir().unwrap();
        let mut store = Store::open(&root.path().join("store")).unwrap();
        let cwd = root.path().to_string_lossy().into_owned();
        let session = |id: &str, parent: &str, updated: u64| SessionMeta { id: id.into(), title: id.into(), cwd: cwd.clone(), parent: parent.into(), updated, ..SessionMeta::default() };
        store.save_session(SessionMeta { private: true, ..session("secret-lead", "", 50) }).unwrap();
        store.save_session(session("orphan", "secret-lead", 40)).unwrap();
        store.save_session(SessionMeta { coordinator: true, ..session("lead", "", 30) }).unwrap();
        store.save_session(session("quiet", "lead", 20)).unwrap();
        store.save_session(SessionMeta { failed: true, ..session("failed", "lead", 10) }).unwrap();
        let view = View { by_project: true, ..View::default() };
        let shared = listing(&store, &view);
        let rows = ids(&shared).remove(0);
        assert!(rows.contains(&("orphan", false, 0)), "{rows:?}");
        assert!(rows.contains(&("lead", false, 2)) && rows.contains(&("failed", true, 0)), "{rows:?}");
        assert!(!rows.iter().any(|(id, ..)| *id == "quiet" || *id == "secret-lead"), "a crew row that needs nothing waits folded: {rows:?}");
        let shown = listing(&store, &View { crew_shown: vec!["lead".into()], ..view });
        assert!(ids(&shown).remove(0).contains(&("quiet", true, 0)));
    }

    #[test]
    fn a_result_is_scrubbed_of_private_sessions_wherever_it_names_them() {
        let private: HashSet<String> = ["secret".to_string()].into_iter().collect();
        let mut value = json!({
            "sessions": [{"id": "open", "title": "a"}, {"id": "secret", "title": "Private session"}],
            "groups": [{"session": "secret", "used": 1}, {"session": "open", "used": 2}, {"used": 3}],
            "nested": {"widgets": [{"thread_id": "secret"}, {"thread_id": "open", "items": [{"id": "secret"}]}]},
            "total": 6,
        });
        scrub(&mut value, &private);
        assert_eq!(
            value,
            json!({"sessions": [{"id": "open", "title": "a"}], "groups": [{"session": "open", "used": 2}, {"used": 3}], "nested": {"widgets": [{"thread_id": "open", "items": []}]}, "total": 6})
        );
    }

    #[test]
    fn a_drafts_file_is_read_only_from_the_blobs_of_a_session_a_client_may_see() {
        let root = tempfile::tempdir().unwrap();
        let (mut store, ..) = store(root.path());
        let blob = store.blobs().join("b1");
        std::fs::create_dir_all(&blob).unwrap();
        let (kept, other) = (blob.join("note.txt"), blob.join("other.txt"));
        std::fs::write(&kept, b"mine").unwrap();
        std::fs::write(&other, b"not in the draft").unwrap();
        let outside = root.path().join("outside.txt");
        std::fs::write(&outside, b"not a blob").unwrap();
        let path = |path: &std::path::Path| path.to_string_lossy().into_owned();
        // As `App::call` reads a draft's file: the parameters are let through first, then the bytes are read.
        let draft_file = |store: &Store, id: &str, path: &str| match asked_draft_file(json!({"id": id, "path": path}), store) {
            Ok(asked) => crate::thread::draft_bytes(&asked.path, asked.offset),
            Err(Failure::Refused(said)) => Err(said),
            Err(other) => panic!("{other:?}"),
        };
        let mut meta = store.session("open").unwrap();
        meta.draft_attachments = vec![path(&kept), path(&outside)];
        store.save_session(meta).unwrap();
        assert_eq!(draft_file(&store, "open", &path(&kept)).unwrap(), b"mine");
        assert!(draft_file(&store, "open", &path(&other)).unwrap_err().contains("no longer in the draft"));
        assert!(draft_file(&store, "open", &path(&outside)).unwrap_err().contains("outside Agent storage"), "a draft that names a file outside the blobs reads nothing");
        assert!(draft_file(&store, "open", "/etc/passwd").is_err());
        assert!(draft_file(&store, "missing", &path(&kept)).is_err());
        assert!(draft_file(&store, "secret", &path(&kept)).is_err());
    }

    #[test]
    fn parameters_are_read_strictly_under_the_names_the_page_sends() {
        assert!(read::<OfSession>(json!({"id": "s1"})).is_ok());
        assert!(read::<Records>(json!({"id": "s1", "after": 7})).is_ok_and(|records| records.after == Some(7)));
        assert!(read::<Listed>(json!({})).is_ok_and(|listed| listed.view == View::default()));
        assert!(read::<Listed>(json!({"view": {"by_project": true, "query": "fix"}})).is_ok_and(|listed| listed.view.by_project && listed.view.query == "fix"));
        assert!(read::<NewSession>(json!({})).is_ok_and(|new| new.command.is_empty() && new.cwd.is_empty()));
        assert!(read::<NewSession>(json!({"command": ["agent", "serve"], "cwd": "/p"})).is_ok());
        assert!(read::<ForgeOne>(json!({"id": "s1", "kind": "pull_requests", "number": 12})).is_ok());
        assert!(read::<ForgeOf>(json!({"scope": {"session": "s1"}})).is_ok());
        assert!(
            read::<ForgeAct>(json!({"id": "s1", "kind": "issues", "number": 9, "action": {"type": "comment", "body": "Seen"}, "confirm": null}))
                .is_ok_and(|act| act.confirm.is_none() && matches!(act.action, crate::forge::ForgeAction::Comment { .. }))
        );
        assert!(matches!(read::<ForgeAct>(json!({"id": "s1", "kind": "issues", "number": 9, "action": {"type": "run", "command": "sh"}})), Err(Failure::Params(_))));
        assert!(read::<ForgeIssueCreate>(json!({"scope": {"session": "s1"}, "input": {"title": "Bug", "body": "", "labels": []}})).is_ok_and(|new| new.input.title == "Bug"));
        assert!(
            read::<ForgeCi>(json!({"scope": {"project": "/p"}, "number": 3, "action": {"type": "logs", "url": "https://example.com/run"}}))
                .is_ok_and(|ci| matches!(ci.action, crate::forge::ForgeCiAction::Logs { .. }))
        );
        assert!(read::<Draft>(json!({"id": "s1", "draft": "x", "attachments": ["/b/1"], "previous": "", "previousAttachments": []})).is_ok_and(|draft| draft.previous_attachments == Some(Vec::new())));
        assert!(read::<Draft>(json!({"id":"s1", "draft":"x", "fresh":{"previous":false, "value":true}})).is_ok());
        assert!(read::<Draft>(json!({"id":"s1", "draft":"x", "fresh":{"previous":false, "value":true, "ticket":4}})).is_err());
        assert!(read::<Action>(json!({"id": "s1", "action": "steer", "text": "also this"})).is_ok_and(|action| matches!(action.action, crate::ipc::SessionAction::Steer)));
        assert!(read::<File>(json!({"ids": ["s1"], "section": "pinned", "archived": false})).is_ok_and(|file| file.section == Some(Section::Pinned)));
        for wrong in [json!({"command": "sh"}), json!({"cwd": 1}), json!({"command": [], "cwd": "", "env": {"X": "1"}})] {
            assert!(matches!(read::<NewSession>(wrong.clone()), Err(Failure::Params(_))), "{wrong}");
        }
        assert!(matches!(read::<Draft>(json!({"id": "s1", "draft": "x", "previous_attachments": []})), Err(Failure::Params(_))), "one name per field");
        assert!(matches!(read::<OfSession>(json!({})), Err(Failure::Params(_))));
        assert!(matches!(read::<OfSession>(json!({"id": 1})), Err(Failure::Params(_))));
        assert!(matches!(read::<Nothing>(json!({"extra": true})), Err(Failure::Params(_))));
        assert!(matches!(read::<ForgeList>(json!({"id": "s1", "kind": "wiki"})), Err(Failure::Params(_))));
    }
}
