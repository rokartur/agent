//! The shapes the project settings commands exchange with the page. Arguments arrive camelCase from the interface; the results
//! keep these field names (snake_case), like every other command. `contract.json` next to this file holds one sample of
//! each result and is checked by a test here and by the page's own test, so the two sides cannot drift apart silently.

use serde::{Deserialize, Serialize};

/// What the page names: a session by its id, or a project that is on the projects page. Never a path to a file; the
/// folder is found on the Rust side.
#[derive(Clone, Debug, PartialEq, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    Session(String),
    Project(String),
}

/// One action as the form edits it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct ScriptInput {
    pub name: String,
    pub command: String,
    /// `play`, `test`, `lint`, `configure`, `build` or `debug`.
    pub icon: String,
    pub run_on_worktree_create: bool,
    /// Only with `run_on_worktree_create`: the agent waits for the script (`"async": false`).
    pub wait_for_setup: bool,
    pub run_on_settle: bool,
    pub stop_on_settle: bool,
    pub preview_url: Option<String>,
    pub auto_open_preview: bool,
}

/// A change to the action list. Reviewing it writes nothing; `apply` writes what the review showed.
#[derive(Clone, Debug, PartialEq, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Change {
    Add { script: ScriptInput },
    Update { id: String, script: ScriptInput },
    Delete { id: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum FolderKind {
    /// A project's main checkout.
    Repository,
    /// The isolated folder of a session that has no project.
    Scratch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum SourceState {
    Absent,
    Ok,
    /// Not valid JSON, or not the shape Agent reads. Never written over.
    Broken,
    /// A link, a folder or a file too large: Agent does not write through it.
    Unsafe,
    Unreadable,
}

/// A file the actions come from.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct Source {
    /// `t3.json` or `agent.json`.
    pub file: String,
    pub path: String,
    pub state: SourceState,
    /// Why it is broken or unsafe, in a sentence that says what to do.
    pub detail: Option<String>,
    /// Actions it holds.
    pub scripts: u32,
    /// Saving would rewrite this file's layout (2-space indent, unescaped text), not only the one action.
    pub reformats: bool,
}

/// Whether a script that runs by itself may run: the approval is of the exact text it would run.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct Approval {
    pub approved: bool,
    /// `command` for a settle script, `setup` for the create scripts, which run joined as one.
    pub of: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum Fields {
    /// Every option: the action lives in `t3.json`.
    Full,
    /// Name and command only: the action lives in `agent.json` `commands`.
    Basic,
}

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct ScriptView {
    pub id: String,
    pub name: String,
    pub command: String,
    pub icon: String,
    pub run_on_worktree_create: bool,
    pub wait_for_setup: bool,
    pub run_on_settle: bool,
    pub stop_on_settle: bool,
    pub preview_url: Option<String>,
    pub auto_open_preview: bool,
    /// `t3.json` or `agent.json`.
    pub source: String,
    pub fields: Fields,
    pub approval: Option<Approval>,
}

/// A script Agent runs on its own at a worktree's creation or removal, and where it comes from.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct SetupView {
    pub script: String,
    /// `agent.json`, `t3.json` or `Agent settings`.
    pub file: String,
    pub approved: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct WorktreeView {
    pub shared: Vec<String>,
    pub branch_prefix: String,
    pub start_from: Option<String>,
    pub sparse: Vec<String>,
    /// `none`, `init` or `recursive`.
    pub submodules: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct Snapshot {
    pub kind: FolderKind,
    /// Where `t3.json` and `agent.json` live.
    pub folder: String,
    /// The project the settings layers are read for.
    pub project: String,
    /// Names the content of both files; a review is made against it and refused if it moved.
    pub revision: String,
    pub sources: Vec<Source>,
    pub scripts: Vec<ScriptView>,
    pub warnings: Vec<String>,
    pub max_scripts: u32,
    /// Why nothing can be saved, when that is so.
    pub write_blocked: Option<String>,
    pub setup: Option<SetupView>,
    pub cleanup: Option<SetupView>,
    pub worktree: Option<WorktreeView>,
    /// Why the setup and the worktree settings could not be read.
    pub layout_error: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Info,
    Warning,
    Danger,
}

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct Effect {
    pub level: Level,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum DiffKind {
    Same,
    Add,
    Remove,
    /// Unchanged lines left out; `text` says how many.
    Skip,
}

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct DiffLine {
    pub kind: DiffKind,
    pub text: String,
}

/// What saving would do, shown before it does it.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct Preview {
    /// Hand it to `apply` to write exactly this. Single use, short lived.
    pub token: String,
    /// `t3.json` or `agent.json`.
    pub file: String,
    pub path: String,
    pub creates_file: bool,
    /// Nothing differs from the file now: `apply` writes nothing.
    pub unchanged: bool,
    pub diff: Vec<DiffLine>,
    pub effects: Vec<Effect>,
    /// `apply` refuses unless the page passes `acknowledged`: the change removes something.
    pub needs_acknowledgement: bool,
    /// How long the token lives.
    pub expires_in_ms: u64,
}
