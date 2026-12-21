//! The actions of `t3.json` and `agent.json` as the page edits them: reading both files without trusting them, finding
//! an action by its id, and turning a change into the new text of one file, with its effects.
//!
//! The ids and the actions come from `ade_core::workspace::plan::actions_of`, the function the actions menu, the palette
//! and `script.<id>.run` use, so an id here is the id there. A change touches only the keys the form changed: whatever
//! else an entry or the file holds (keys of a newer T3 Code, a hand-written icon, the order of the keys) stays as it
//! was. Nothing here runs a script or approves one.

use std::path::{Path, PathBuf};

use ade_core::store::Layers;
use ade_core::workspace::plan::{self, Action};
use ade_core::workspace::{self, QuickCommand};

use super::diff;
use super::json::{self, Node};
use super::model::*;
use super::write;

/// T3 Code's limit of actions in a project; the actions menu reads no more.
pub const MAX_SCRIPTS: usize = 50;
/// A project file is a few lines; this is far past any real one and keeps a wrong file from being read whole.
const MAX_BYTES: u64 = 1 << 20;
const NAME_MAX: usize = 128;
const COMMAND_MAX: usize = 8192;
const URL_MAX: usize = 2048;
const ICONS: [&str; 6] = ["play", "test", "lint", "configure", "build", "debug"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum File {
    T3,
    Agent,
}

impl File {
    pub fn name(self) -> &'static str {
        match self {
            File::T3 => "t3.json",
            File::Agent => "agent.json",
        }
    }
}

pub struct Slot {
    pub file: File,
    pub path: PathBuf,
    pub bytes: Option<Vec<u8>>,
    pub doc: Option<Node>,
    pub state: SourceState,
    pub detail: Option<String>,
    pub reformats: bool,
}

impl Slot {
    /// The text without a byte order mark.
    fn text(&self) -> String {
        let text = String::from_utf8_lossy(self.bytes.as_deref().unwrap_or_default());
        text.strip_prefix('\u{feff}').unwrap_or(&text).to_string()
    }

    /// What the file's content is called now: a file that is there, one that is not, or one Agent does not read.
    fn token(&self) -> String {
        match self.state {
            SourceState::Absent => write::hash(None),
            SourceState::Ok | SourceState::Broken if self.bytes.is_some() => write::hash(self.bytes.as_deref()),
            _ => format!("{:?}:{}", self.state, self.detail.as_deref().unwrap_or_default()),
        }
    }

    fn writable(&self) -> Result<(), String> {
        match self.state {
            SourceState::Ok | SourceState::Absent => Ok(()),
            _ => Err(self.detail.clone().unwrap_or_else(|| format!("{} cannot be changed. Nothing was changed.", self.file.name()))),
        }
    }
}

pub struct Loaded {
    pub dir: PathBuf,
    pub t3: Slot,
    pub agent: Slot,
}

#[derive(Clone)]
pub struct Entry {
    pub action: Action,
    pub file: File,
    /// Position in the file's list.
    pub index: usize,
}

pub struct Context<'a> {
    pub root: &'a Path,
    pub repo: &'a Path,
    pub layers: &'a Layers,
}

#[derive(Debug)]
pub struct Planned {
    pub file: File,
    pub path: PathBuf,
    pub new: String,
    /// The name of the file as the review saw it.
    pub base_file: String,
    pub creates: bool,
    pub unchanged: bool,
    pub needs_ack: bool,
    pub effects: Vec<Effect>,
    pub diff: Vec<DiffLine>,
}

// ---- reading -------------------------------------------------------------------------------------------------------

pub fn load(dir: &Path) -> Loaded {
    Loaded { dir: dir.to_path_buf(), t3: read_slot(dir, File::T3), agent: read_slot(dir, File::Agent) }
}

fn read_slot(dir: &Path, file: File) -> Slot {
    let path = dir.join(file.name());
    let name = file.name();
    let slot = |state, detail: Option<String>| Slot { file, path: path.clone(), bytes: None, doc: None, state, detail, reformats: false };
    let meta = match std::fs::symlink_metadata(&path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return slot(SourceState::Absent, None),
        Err(error) => return slot(SourceState::Unreadable, Some(format!("Cannot read {}: {error}. Nothing was changed.", path.display()))),
        Ok(meta) => meta,
    };
    if meta.file_type().is_symlink() {
        return slot(SourceState::Unsafe, Some(format!("{name} is a link. Agent does not write through links. Replace it with a file, or edit its target by hand.")));
    }
    if !meta.is_file() {
        return slot(SourceState::Unsafe, Some(format!("{name} is not a file, so Agent does not read or change it.")));
    }
    if meta.len() > MAX_BYTES {
        return slot(SourceState::Unsafe, Some(format!("{name} is larger than 1 MiB, far past any project file. Agent does not read or change it.")));
    }
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) => return slot(SourceState::Unreadable, Some(format!("Cannot read {}: {error}. Nothing was changed.", path.display()))),
    };
    let with_bytes = |state, detail: Option<String>, doc: Option<Node>, reformats: bool, bytes: Vec<u8>| Slot { file, path: path.clone(), bytes: Some(bytes), doc, state, detail, reformats };
    let Ok(text) = std::str::from_utf8(&bytes) else {
        return with_bytes(SourceState::Broken, Some(format!("{name} is not UTF-8 text. Agent left it unchanged; fix it by hand.")), None, false, bytes);
    };
    let doc = match json::parse(text) {
        Ok(doc) => doc,
        Err(error) => return with_bytes(SourceState::Broken, Some(format!("{name} is not valid JSON ({error}). Agent left it unchanged; fix it by hand, then reload.")), None, false, bytes),
    };
    if let Some(problem) = shape_problem(file, &doc) {
        return with_bytes(SourceState::Broken, Some(format!("{name} {problem}. Agent left it unchanged; fix it by hand, then reload.")), None, false, bytes);
    }
    let reformats = json::print(&doc).as_bytes() != bytes.as_slice();
    with_bytes(SourceState::Ok, None, Some(doc), reformats, bytes)
}

/// What is wrong with the shape of a file, when it parses: the keys the actions come from must hold what Agent reads.
fn shape_problem(file: File, doc: &Node) -> Option<String> {
    if !matches!(doc, Node::Object(_)) {
        return Some("does not hold a JSON object".into());
    }
    match file {
        File::T3 => match doc.get("scripts") {
            None | Some(Node::Array(_)) => None,
            Some(_) => Some("has a \"scripts\" key that is not a list, so Agent ignores it".into()),
        },
        File::Agent => match doc.get("commands") {
            None => None,
            Some(Node::Array(items)) => items
                .iter()
                .any(|item| item.get("name").and_then(Node::as_str).is_none() || item.get("command").and_then(Node::as_str).is_none())
                .then(|| "has a \"commands\" entry without a name and a command".into()),
            Some(_) => Some("has a \"commands\" key that is not a list".into()),
        },
    }
}

impl Loaded {
    pub fn slot(&self, file: File) -> &Slot {
        match file {
            File::T3 => &self.t3,
            File::Agent => &self.agent,
        }
    }

    /// Names the content of both files together.
    pub fn revision(&self) -> String {
        write::hash(Some(format!("t3={};agent={}", self.t3.token(), self.agent.token()).as_bytes()))
    }

    pub fn entries(&self) -> Vec<Entry> {
        entries_of(self.t3.doc.as_ref(), self.agent.doc.as_ref()).0
    }

    pub fn warnings(&self) -> Vec<String> {
        let mut warnings: Vec<String> = [&self.t3, &self.agent].iter().filter(|slot| !matches!(slot.state, SourceState::Ok | SourceState::Absent)).filter_map(|slot| slot.detail.clone()).collect();
        warnings.extend(entries_of(self.t3.doc.as_ref(), self.agent.doc.as_ref()).1);
        warnings
    }

    /// Why no change can be saved: the file new actions go to cannot be written.
    pub fn write_blocked(&self) -> Option<String> {
        self.t3.writable().err()
    }
}

/// The actions of both files as the menu builds them, each with where it stands in its file, and what was left out.
fn entries_of(t3: Option<&Node>, agent: Option<&Node>) -> (Vec<Entry>, Vec<String>) {
    let t3_scripts: &[Node] = match t3.and_then(|doc| doc.get("scripts")) {
        Some(Node::Array(items)) => items,
        _ => &[],
    };
    let agent_commands: &[Node] = match agent.and_then(|doc| doc.get("commands")) {
        Some(Node::Array(items)) => items,
        _ => &[],
    };
    let commands: Vec<QuickCommand> = agent_commands
        .iter()
        .map(|item| QuickCommand { name: item.get("name").and_then(Node::as_str).unwrap_or_default().to_string(), command: item.get("command").and_then(Node::as_str).unwrap_or_default().to_string() })
        .collect();
    let (actions, warnings) = plan::actions_of(&serde_json::json!({ "scripts": t3.and_then(|doc| doc.get("scripts")).map(Node::to_value).unwrap_or_default() }), &commands);
    // The menu leaves out an entry without a command and everything past its limit; the same entries here.
    let mut positions: Vec<(File, usize)> = Vec::new();
    for (index, script) in t3_scripts.iter().enumerate() {
        if positions.len() < MAX_SCRIPTS && !script.get("command").and_then(Node::as_str).unwrap_or_default().trim().is_empty() {
            positions.push((File::T3, index));
        }
    }
    for (index, command) in commands.iter().enumerate() {
        if positions.len() < MAX_SCRIPTS && !command.command.trim().is_empty() {
            positions.push((File::Agent, index));
        }
    }
    let entries = actions.into_iter().zip(positions).map(|(action, (file, index))| Entry { action, file, index }).collect();
    (entries, warnings)
}

// ---- planning ------------------------------------------------------------------------------------------------------

pub fn plan(loaded: &Loaded, change: &Change, ctx: &Context) -> Result<Planned, String> {
    let entries = loaded.entries();
    match change {
        Change::Add { script } => {
            loaded.t3.writable()?;
            if entries.len() >= MAX_SCRIPTS || list_len(&loaded.t3, "scripts") >= MAX_SCRIPTS {
                return Err(format!("A project holds at most {MAX_SCRIPTS} actions, T3 Code's limit; the menu would not show another. Delete one first. Nothing was changed."));
            }
            let clean = clean(script, None, &taken(&entries, None))?;
            let mut doc = loaded.t3.doc.clone().unwrap_or(Node::Object(Vec::new()));
            if doc.get("scripts").is_none() {
                doc.set("scripts", Node::Array(Vec::new()));
            }
            let Some(Node::Array(items)) = doc.get_mut("scripts") else { return Err("t3.json has no list of scripts. Nothing was changed.".into()) };
            items.push(entry_node(&clean));
            finish(loaded, ctx, File::T3, doc, &entries, Edit::Add(&clean))
        }
        Change::Update { id, script } => {
            let entry = find(&entries, id)?;
            let slot = loaded.slot(entry.file);
            slot.writable()?;
            let clean = clean(script, Some(&entry.action), &taken(&entries, Some(&entry.action.id)))?;
            let mut doc = slot.doc.clone().ok_or_else(|| format!("{} cannot be read. Nothing was changed.", entry.file.name()))?;
            match entry.file {
                File::T3 => {
                    let target = item_mut(&mut doc, "scripts", entry.index)?;
                    update_t3_entry(target, &entry.action, &clean);
                }
                File::Agent => {
                    if !is_basic(&clean) {
                        return Err("Actions from agent.json hold a name and a command only. Add it to t3.json to use icons, worktree and settle options, or a preview. Nothing was changed.".into());
                    }
                    let target = item_mut(&mut doc, "commands", entry.index)?;
                    if clean.name != entry.action.name {
                        target.set("name", Node::String(clean.name.clone()));
                    }
                    if clean.command != entry.action.command {
                        target.set("command", Node::String(clean.command.clone()));
                    }
                }
            }
            finish(loaded, ctx, entry.file, doc, &entries, Edit::Update(&entry, &clean))
        }
        Change::Delete { id } => {
            let entry = find(&entries, id)?;
            let slot = loaded.slot(entry.file);
            slot.writable()?;
            let mut doc = slot.doc.clone().ok_or_else(|| format!("{} cannot be read. Nothing was changed.", entry.file.name()))?;
            let key = if entry.file == File::T3 { "scripts" } else { "commands" };
            let Some(Node::Array(items)) = doc.get_mut(key) else { return Err(format!("{} has no list of actions. Nothing was changed.", entry.file.name())) };
            if entry.index >= items.len() {
                return Err(format!("The action {id} is no longer in {}. Nothing was changed.", entry.file.name()));
            }
            items.remove(entry.index);
            finish(loaded, ctx, entry.file, doc, &entries, Edit::Delete(&entry))
        }
    }
}

enum Edit<'a> {
    Add(&'a ScriptInput),
    Update(&'a Entry, &'a ScriptInput),
    Delete(&'a Entry),
}

fn list_len(slot: &Slot, key: &str) -> usize {
    match slot.doc.as_ref().and_then(|doc| doc.get(key)) {
        Some(Node::Array(items)) => items.len(),
        _ => 0,
    }
}

fn find(entries: &[Entry], id: &str) -> Result<Entry, String> {
    entries
        .iter()
        .find(|entry| entry.action.id == id)
        .cloned()
        .ok_or_else(|| format!("There is no action with the id {id}: it was removed or renamed since this page read the project. Nothing was changed."))
}

/// The names of the other actions, lowercase: a name cannot be given twice.
fn taken(entries: &[Entry], except: Option<&str>) -> Vec<String> {
    entries.iter().filter(|entry| Some(entry.action.id.as_str()) != except).map(|entry| entry.action.name.to_lowercase()).collect()
}

fn item_mut<'a>(doc: &'a mut Node, key: &str, index: usize) -> Result<&'a mut Node, String> {
    match doc.get_mut(key) {
        Some(Node::Array(items)) => items.get_mut(index).ok_or_else(|| "The action is no longer in its file. Nothing was changed.".to_string()),
        _ => Err("The file no longer holds a list of actions. Nothing was changed.".into()),
    }
}

/// Whether the form asks for nothing an `agent.json` command can hold.
fn is_basic(input: &ScriptInput) -> bool {
    input.icon == "play" && !input.run_on_worktree_create && !input.wait_for_setup && !input.run_on_settle && !input.stop_on_settle && input.preview_url.is_none() && !input.auto_open_preview
}

/// The form's values, trimmed and checked. A value the action already has is not checked again: a file written by hand
/// keeps working, and only what the user changes has to meet the limits.
fn clean(input: &ScriptInput, current: Option<&Action>, taken: &[String]) -> Result<ScriptInput, String> {
    let name = input.name.trim().to_string();
    let command = input.command.trim().to_string();
    if name.is_empty() {
        return Err("A name is required.".into());
    }
    if command.is_empty() {
        return Err("A command is required.".into());
    }
    if current.is_none_or(|action| action.name != name) {
        if name.chars().any(char::is_control) {
            return Err("The name cannot contain line breaks or other control characters.".into());
        }
        if name.chars().count() > NAME_MAX {
            return Err(format!("The name is longer than {NAME_MAX} characters."));
        }
        if taken.contains(&name.to_lowercase()) {
            return Err(format!("Another action is already called {name}. Pick a different name."));
        }
    }
    if current.is_none_or(|action| action.command != command) && command.chars().count() > COMMAND_MAX {
        return Err(format!("The command is longer than {COMMAND_MAX} characters. Put it in a script file and run that."));
    }
    if !ICONS.contains(&input.icon.as_str()) {
        return Err(format!("Unknown icon {:?}: use play, test, lint, configure, build or debug.", input.icon));
    }
    let preview_url = input.preview_url.as_deref().map(str::trim).filter(|url| !url.is_empty()).map(str::to_string);
    if let Some(url) = &preview_url
        && current.is_none_or(|action| action.preview_url.as_deref() != Some(url))
        && !valid_url(url)
    {
        return Err(format!("The preview URL must be an http:// or https:// address of at most {URL_MAX} characters, without spaces."));
    }
    Ok(ScriptInput {
        name,
        command,
        icon: input.icon.clone(),
        run_on_worktree_create: input.run_on_worktree_create,
        wait_for_setup: input.run_on_worktree_create && input.wait_for_setup,
        run_on_settle: input.run_on_settle,
        stop_on_settle: input.stop_on_settle,
        auto_open_preview: preview_url.is_some() && input.auto_open_preview,
        preview_url,
    })
}

fn valid_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://")) else { return false };
    url.len() <= URL_MAX && !rest.is_empty() && !rest.starts_with('/') && !url.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// A new entry: what the form chose, and no key that only repeats a default.
fn entry_node(input: &ScriptInput) -> Node {
    let mut keys = vec![("name".to_string(), Node::String(input.name.clone())), ("command".to_string(), Node::String(input.command.clone()))];
    if input.icon != "play" {
        keys.push(("icon".into(), Node::String(input.icon.clone())));
    }
    if input.run_on_worktree_create {
        keys.push(("runOnWorktreeCreate".into(), Node::Bool(true)));
        if input.wait_for_setup {
            keys.push(("async".into(), Node::Bool(false)));
        }
    }
    if input.run_on_settle {
        keys.push(("runOnSettle".into(), Node::Bool(true)));
    }
    if input.stop_on_settle {
        keys.push(("stopOnSettle".into(), Node::Bool(true)));
    }
    if let Some(url) = &input.preview_url {
        keys.push(("previewUrl".into(), Node::String(url.clone())));
        if input.auto_open_preview {
            keys.push(("autoOpenPreview".into(), Node::Bool(true)));
        }
    }
    Node::Object(keys)
}

/// Sets the keys of `entry` whose meaning the form changed, and leaves every other key where and as it is.
fn update_t3_entry(entry: &mut Node, current: &Action, input: &ScriptInput) {
    if input.name != current.name {
        entry.set("name", Node::String(input.name.clone()));
    }
    if input.command != current.command {
        entry.set("command", Node::String(input.command.clone()));
    }
    if input.icon != current.icon {
        if input.icon == "play" {
            entry.remove("icon");
        } else {
            entry.set("icon", Node::String(input.icon.clone()));
        }
    }
    for (key, now, was) in [
        ("runOnWorktreeCreate", input.run_on_worktree_create, current.run_on_worktree_create),
        ("runOnSettle", input.run_on_settle, current.run_on_settle),
        ("stopOnSettle", input.stop_on_settle, current.stop_on_settle),
        ("autoOpenPreview", input.auto_open_preview, current.auto_open_preview),
    ] {
        if now != was {
            if now {
                entry.set(key, Node::Bool(true));
            } else {
                entry.remove(key);
            }
        }
    }
    if input.preview_url != current.preview_url {
        match &input.preview_url {
            Some(url) => entry.set("previewUrl", Node::String(url.clone())),
            None => {
                entry.remove("previewUrl");
            }
        }
    }
    // Turning the create script off takes its `"async": false` with it: the key means nothing without it, and left
    // behind it would make the script wait the day it is turned on again.
    if current.run_on_worktree_create && !input.run_on_worktree_create && entry.get("async").and_then(Node::as_bool) == Some(false) {
        entry.remove("async");
    }
    // Waiting is `"async": false` on a create script. Settle it last, from what the entry now says, so a key left over
    // from before cannot turn a choice not to wait into a wait.
    let waits = entry.get("runOnWorktreeCreate").and_then(Node::as_bool) == Some(true) && entry.get("async").and_then(Node::as_bool) == Some(false);
    let wants = input.run_on_worktree_create && input.wait_for_setup;
    if waits != wants {
        if wants {
            entry.set("async", Node::Bool(false));
        } else {
            entry.remove("async");
        }
    }
}

/// Everything after the new document is known: the text, the diff and what the change does.
fn finish(loaded: &Loaded, ctx: &Context, file: File, doc: Node, before: &[Entry], edit: Edit) -> Result<Planned, String> {
    let slot = loaded.slot(file);
    let old = slot.text();
    let unchanged = slot.doc.as_ref() == Some(&doc);
    let new = if unchanged { old.clone() } else { json::print(&doc) };
    let (t3_doc, agent_doc) = if file == File::T3 { (Some(&doc), loaded.agent.doc.as_ref()) } else { (loaded.t3.doc.as_ref(), Some(&doc)) };
    let after = entries_of(t3_doc, agent_doc).0;
    let mut effects = Vec::new();
    let creates = slot.state == SourceState::Absent;
    if creates {
        effects.push(info(format!("{} does not exist; it will be created in {}.", file.name(), loaded.dir.display())));
    }
    if slot.reformats && !unchanged {
        effects.push(warn(format!(
            "The layout of {} will be rewritten (2-space indent, plain text instead of escapes). Lines you did not change may look different in the diff; their meaning does not.",
            file.name()
        )));
    }
    if !unchanged {
        role_effects(ctx, &after, before, &edit, &mut effects);
        id_effects(before, &after, &edit, &mut effects);
        tab_effects(loaded, &edit, &mut effects);
        if let Edit::Delete(entry) = &edit {
            effects.push(Effect { level: Level::Danger, text: format!("Removes {} from {}.", entry.action.name, file.name()) });
            effects.push(warn(format!("A shortcut script.{}.run stops working.", entry.action.id)));
        }
        if !creates && workspace::git(ctx.repo, &["ls-files", "--error-unmatch", "--", file.name()]).is_ok() {
            effects.push(info(format!("{} is tracked by Git: the change shows up as a modification you can review and commit.", file.name())));
        }
    }
    Ok(Planned {
        file,
        path: slot.path.clone(),
        diff: diff::lines(&old, &new),
        base_file: write::hash(if creates { None } else { slot.bytes.as_deref() }),
        creates,
        unchanged,
        needs_ack: matches!(edit, Edit::Delete(_)),
        effects,
        new,
    })
}

fn info(text: String) -> Effect {
    Effect { level: Level::Info, text }
}

fn warn(text: String) -> Effect {
    Effect { level: Level::Warning, text }
}

/// The setup script as Agent joins it: the create scripts of `t3.json`, in order, with `&&`.
pub fn joined_setup(entries: &[Entry]) -> String {
    entries.iter().filter(|entry| entry.file == File::T3 && entry.action.run_on_worktree_create).map(|entry| entry.action.command.as_str()).collect::<Vec<_>>().join(" && ")
}

fn is_approved(ctx: &Context, text: &str) -> bool {
    !text.is_empty() && workspace::approved(ctx.root, ctx.repo, text).unwrap_or(false)
}

fn role_effects(ctx: &Context, after: &[Entry], before: &[Entry], edit: &Edit, effects: &mut Vec<Effect>) {
    let (input, current) = match edit {
        Edit::Add(input) => (*input, None),
        Edit::Update(entry, input) => (*input, Some(&entry.action)),
        Edit::Delete(_) => return,
    };
    let command_changed = current.is_none_or(|action| action.command != input.command);
    if input.run_on_worktree_create && (current.is_none_or(|action| !action.run_on_worktree_create) || command_changed) {
        effects.push(info("Runs when a new worktree is created, joined with the other create scripts into one setup script. It does not run until you approve that exact text.".into()));
        effects.push(info(if input.wait_for_setup { "The agent waits for it to finish." } else { "The agent starts while it runs." }.into()));
        if let Ok(pf) = workspace::ProjectFile::read(ctx.repo, ctx.layers)
            && !pf.scripts.setup.is_empty()
            && pf.setup_file != "t3.json"
        {
            effects.push(warn(format!("A setup script from {} already exists: Agent runs that one and ignores the create scripts of t3.json.", pf.setup_file)));
        }
        if is_approved(ctx, &joined_setup(after)) {
            effects.push(warn("This exact setup text is already approved: it will run at the next worktree creation.".into()));
        }
    }
    if input.run_on_settle && (current.is_none_or(|action| !action.run_on_settle) || command_changed) {
        effects.push(info("Runs in a session's worktree when the session settles, never in the main checkout. It does not run until you approve this exact text.".into()));
        if is_approved(ctx, &input.command) {
            effects.push(warn("This exact text is already approved: it will run when a session settles.".into()));
        }
    }
    if input.stop_on_settle && current.is_none_or(|action| !action.stop_on_settle) {
        effects.push(info("Stops this action's terminal when its session settles.".into()));
    }
    if let Some(action) = current
        && command_changed
    {
        let old_setup = joined_setup(before);
        let carried = (action.run_on_settle && is_approved(ctx, &action.command)) || (action.run_on_worktree_create && is_approved(ctx, &old_setup));
        if carried {
            effects.push(info("The approval of the previous text does not carry over: the new text needs its own.".into()));
        }
    }
}

/// Ids are made from names and positions, so a rename or a deletion can move more than one.
fn id_effects(before: &[Entry], after: &[Entry], edit: &Edit, effects: &mut Vec<Effect>) {
    for old in before {
        let position = match edit {
            Edit::Delete(gone) if gone.file == old.file && gone.index == old.index => continue,
            Edit::Delete(gone) if gone.file == old.file && old.index > gone.index => old.index - 1,
            _ => old.index,
        };
        let Some(new) = after.iter().find(|entry| entry.file == old.file && entry.index == position) else { continue };
        if new.action.id != old.action.id {
            effects.push(warn(format!("{}: the id changes from {} to {}; a shortcut script.{}.run no longer matches it.", old.action.name, old.action.id, new.action.id, old.action.id)));
        }
    }
}

/// `tabs` of `agent.json` names commands: a tab whose command is renamed or removed no longer opens.
fn tab_effects(loaded: &Loaded, edit: &Edit, effects: &mut Vec<Effect>) {
    let name = match edit {
        Edit::Update(entry, input) if input.name != entry.action.name => &entry.action.name,
        Edit::Delete(entry) => &entry.action.name,
        _ => return,
    };
    let Some(Node::Array(tabs)) = loaded.agent.doc.as_ref().and_then(|doc| doc.get("tabs")) else { return };
    if tabs.iter().any(|tab| tab.as_str() == Some(name.as_str())) {
        effects.push(warn(format!("tabs in agent.json names {name}; that tab will not open after this change. Agent does not edit tabs.")));
    }
}
