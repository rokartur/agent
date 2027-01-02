//! The sidebar's list as data: which sessions show, in which groups and order, each with its status and state line.
//! The window draws it.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::store::{Filter, Section, SessionMeta, Settings, Store, now_ms};

/// One glyph each in the sidebar. The order is the attention order: what needs the user sorts first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Status {
    NeedsYou,
    Failed,
    Done,
    Working,
    /// No turn runs, but one will: a watch wakes it for its pull request, or its background work still runs.
    Waiting,
    Starting,
    Idle,
    Asleep,
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Status::NeedsYou => "Needs you",
            Status::Failed => "Failed",
            Status::Done => "Done",
            Status::Working => "Working",
            Status::Waiting => "Waiting",
            Status::Starting => "Starting",
            Status::Idle => "Idle",
            Status::Asleep => "Asleep",
        }
    }

    /// The status of a session that is not open: what its index record says.
    pub fn of(meta: &SessionMeta) -> Status {
        if meta.failed {
            Status::Failed
        } else if meta.unread {
            Status::Done
        } else if meta.wake.is_some() {
            Status::Waiting
        } else if meta.asleep {
            Status::Asleep
        } else {
            Status::Idle
        }
    }
}

/// The status chip's choices and the statuses each lets through.
pub const STATUSES: &[(&str, &[Status])] = &[
    ("Needs you", &[Status::NeedsYou]),
    ("Working", &[Status::Working, Status::Starting]),
    ("Waiting", &[Status::Waiting]),
    ("Done", &[Status::Done]),
    ("Failed", &[Status::Failed]),
    ("Idle", &[Status::Idle, Status::Asleep]),
];

/// How the page asks for the list: its toggles, chips, search and folds.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(default)]
pub struct View {
    /// Grouped by project, else sorted by attention into sections.
    pub by_project: bool,
    pub show_archived: bool,
    pub show_hidden: bool,
    /// A status chip's label, such as "Needs you".
    pub status: Option<String>,
    /// The agent's program name, such as `codex`.
    pub agent: Option<String>,
    pub project: Option<String>,
    pub query: String,
    /// Group titles and parent session ids whose rows are folded away.
    pub folded: Vec<String>,
    /// Coordinators whose whole crew is listed; the others list only the crew rows that need the user.
    pub crew_shown: Vec<String>,
    /// The bots whose name the search matches: their sessions are found too, whatever their title.
    pub bots: Vec<String>,
}

impl View {
    pub fn filter(&self) -> Filter {
        Filter { status: self.status.clone(), agent: self.agent.clone(), project: self.project.clone() }
    }
}

/// A titled run of rows and what its heading does.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Group {
    pub title: String,
    pub kind: Kind,
    pub rows: Vec<Row>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Kind {
    /// A project directory: `title` is its path.
    Project {
        label: String,
        monogram: Option<String>,
        pinned: bool,
        hidden: bool,
    },
    /// A section of the attention list; `None` is Working, which follows the status and takes no drop.
    Section {
        section: Option<Section>,
    },
    /// Sessions with a draft and no prompt yet.
    Drafts,
    Archived,
}

/// A row: its project and age, its title, then what the agent does or its status.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Row {
    pub id: String,
    pub title: String,
    pub cwd: String,
    pub project: String,
    pub project_label: String,
    pub monogram: Option<String>,
    /// `now`, `5m`, `3h`, `2d`.
    pub ago: String,
    pub status: Status,
    pub state: String,
    pub agent: String,
    pub section: Section,
    pub archived: bool,
    pub coordinator: bool,
    /// Drawn on its parent's rail.
    pub nested: bool,
    /// The child rows listed under it, folded or not.
    pub children: u32,
    /// What `version` said of the session: a device sends it back with a change it queued while offline.
    pub version: String,
}

/// The rows of a group before they are folded, each with its status.
type Rows = Vec<(SessionMeta, Status)>;

/// The groups the sidebar draws: drafts, then projects with their sessions or the sections sorted by attention, then
/// the hidden projects and the archive when they are shown. `live` holds the status of each open session.
pub fn groups(store: &Store, live: &HashMap<String, Status>, view: &View) -> Vec<Group> {
    let settings = store.settings(None);
    let (mut added, mut added_hidden): (Vec<String>, Vec<String>) =
        store.projects().into_iter().filter(|project| !crate::projects::is_archived(project)).map(|project| project.path).partition(|path| !settings.hidden_projects.contains(path));
    let filter = view.filter();
    let query = view.query.to_lowercase();
    if filter != Filter::default() || !query.is_empty() {
        // A project without sessions has nothing a filter lets through.
        (added, added_hidden) = (Vec::new(), Vec::new());
    }
    let (mut rows, mut drafts, mut hidden, mut archived) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let grouped = store.thread_groups_enabled();
    for mut meta in store.sessions() {
        // A managed session shown as a group member must also be removable independently.
        if grouped && !meta.parent.is_empty() && meta.extra.get("sidebar").is_some_and(|view| view["group"].is_string() || view["groupRemoved"] == true) {
            meta.parent.clear();
        }
        // Side chats stay with their source. A legacy standalone conversation
        // without a source must still be reachable after migration.
        if meta.side && !meta.forked_from.is_empty() {
            continue;
        }
        let status = live.get(&meta.id).copied().unwrap_or_else(|| Status::of(&meta));
        if !passes(&filter, &meta, status) || !(title(&meta).to_lowercase().contains(&query) || view.bots.contains(&meta.bot)) {
            continue;
        }
        if meta.archived {
            archived.push((meta, status));
        } else if meta.title.is_empty() && !meta.draft.is_empty() {
            drafts.push((meta, status));
        } else if settings.hidden_projects.iter().any(|project| project == meta.project()) {
            hidden.push((meta, status));
        } else {
            rows.push((meta, status));
        }
    }
    let mut groups: Vec<(String, Kind, Rows)> = Vec::new();
    if !drafts.is_empty() {
        groups.push(("Drafts".into(), Kind::Drafts, drafts));
    }
    if view.by_project {
        groups.extend(projects(rows, &added, &settings, &store.root));
    } else {
        for (title, wanted) in [("Pinned", Some(Section::Pinned)), ("Working", None), ("Active", Some(Section::Active)), ("Settled", Some(Section::Settled)), ("Snoozed", Some(Section::Snoozed))] {
            let mut group: Rows = rows
                .iter()
                .filter(|(meta, status)| {
                    let working = matches!(status, Status::Working | Status::Starting | Status::NeedsYou) && meta.section != Section::Pinned;
                    match wanted {
                        None => working,
                        Some(section) => !working && meta.section == section,
                    }
                })
                .cloned()
                .collect();
            // What needs the user floats up, newest first, as the window lists it; the rest keeps the order a drag gave
            // it, and Pinned always does.
            group.sort_by_key(|(meta, status)| {
                let attention = wanted.is_none() || (wanted != Some(Section::Pinned) && matches!(status, Status::NeedsYou | Status::Failed | Status::Done));
                let within = if attention && wanted == Some(Section::Active) { -(meta.updated as i64) } else { place(meta) };
                (!attention, wanted.is_none().then_some(*status), within)
            });
            if !group.is_empty() {
                groups.push((title.into(), Kind::Section { section: wanted }, group));
            }
        }
    }
    if view.show_hidden {
        groups.extend(projects(hidden, &added_hidden, &settings, &store.root));
    }
    if view.show_archived && !archived.is_empty() {
        groups.push(("Archived".into(), Kind::Archived, archived));
    }
    nest(&mut groups);
    groups.into_iter().map(|(title, kind, rows)| Group { rows: unfolded(rows, view, &store.root), title, kind }).collect()
}

/// The ids of every listed session in the order the sidebar draws them, folded rows too.
pub fn order(store: &Store, live: &HashMap<String, Status>, view: &View) -> Vec<String> {
    let coordinators = store.sessions().into_iter().filter(|meta| meta.coordinator).map(|meta| meta.id).collect();
    let unfolded = View { folded: Vec::new(), crew_shown: coordinators, ..view.clone() };
    groups(store, live, &unfolded).into_iter().flat_map(|group| group.rows).map(|row| row.id).collect()
}

/// `rows` without the children of a folded parent, nor a coordinator's crew rows that need nothing from the user
/// until that crew is shown.
fn unfolded(rows: Rows, view: &View, root: &Path) -> Vec<Row> {
    let coordinators: HashSet<String> = rows.iter().filter(|(meta, _)| meta.coordinator).map(|(meta, _)| meta.id.clone()).collect();
    let ids: HashSet<String> = rows.iter().map(|(meta, _)| meta.id.clone()).collect();
    let mut children: HashMap<String, u32> = HashMap::new();
    for (meta, _) in &rows {
        if ids.contains(&meta.parent) {
            *children.entry(meta.parent.clone()).or_default() += 1;
        }
    }
    let mut shown = Vec::new();
    for (meta, status) in rows {
        let nested = ids.contains(&meta.parent);
        let quiet_crew = !meta.archived && coordinators.contains(&meta.parent) && !view.crew_shown.contains(&meta.parent) && !matches!(status, Status::NeedsYou | Status::Failed);
        if nested && (view.folded.contains(&meta.parent) || quiet_crew) {
            continue;
        }
        shown.push(Row {
            children: children.get(&meta.id).copied().unwrap_or(0),
            title: title(&meta),
            project_label: label_of(meta.project(), root),
            monogram: monogram(meta.project(), root),
            ago: ago(meta.updated),
            state: state_line(&meta, status, None),
            agent: agent_of(&meta).to_string(),
            project: meta.project().to_string(),
            status,
            nested,
            section: meta.section,
            archived: meta.archived,
            coordinator: meta.coordinator,
            version: version(&meta, status),
            id: meta.id,
            cwd: meta.cwd,
        });
    }
    shown
}

/// Children follow their parent, in the parent's group, wherever the filters put them.
fn nest(groups: &mut Vec<(String, Kind, Rows)>) {
    let listed: HashSet<String> = groups.iter().flat_map(|(_, _, rows)| rows.iter().map(|(meta, _)| meta.id.clone())).collect();
    let mut children: HashMap<String, Rows> = HashMap::new();
    groups.retain_mut(|(_, _, rows)| {
        let had_rows = !rows.is_empty();
        rows.retain(|(meta, status)| {
            let child = listed.contains(&meta.parent);
            if child {
                children.entry(meta.parent.clone()).or_default().push((meta.clone(), *status));
            }
            !child
        });
        !had_rows || !rows.is_empty()
    });
    for (_, _, rows) in groups.iter_mut() {
        for (meta, status) in std::mem::take(rows) {
            let nested = children.remove(&meta.id);
            rows.push((meta, status));
            rows.extend(nested.into_iter().flatten());
        }
    }
}

/// Rows grouped by project directory, with a group for each added project that has no session: pinned projects
/// first, then the one with the newest session.
fn projects(rows: Rows, added: &[String], settings: &Settings, root: &Path) -> Vec<(String, Kind, Rows)> {
    let kind = |project: &str| Kind::Project {
        label: label_of(project, root),
        monogram: monogram(project, root),
        pinned: settings.pinned_projects.iter().any(|pinned| pinned == project),
        hidden: settings.hidden_projects.iter().any(|hidden| hidden == project),
    };
    let mut groups: Vec<(String, Kind, Rows)> = Vec::new();
    // Newest first already, so each project lands where its latest session is.
    for row in rows {
        match groups.iter_mut().find(|(title, ..)| title == row.0.project()) {
            Some((_, _, rows)) => rows.push(row),
            None => {
                let project = row.0.project().to_string();
                groups.push((project.clone(), kind(&project), vec![row]));
            }
        }
    }
    for path in added {
        if !groups.iter().any(|(title, ..)| title == path) {
            groups.push((path.clone(), kind(path), Vec::new()));
        }
    }
    for (_, _, rows) in &mut groups {
        rows.sort_by_key(|(meta, _)| (meta.section != Section::Pinned, place(meta)));
    }
    groups.sort_by_key(|(_, kind, _)| !matches!(kind, Kind::Project { pinned: true, .. }));
    groups
}

/// How a dragged session lands beside its target.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Landing {
    /// The section of the attention list the drop files it in; none leaves it in its own.
    pub section: Option<Section>,
    /// The list is grouped by project: a drop into another project does nothing.
    pub by_project: bool,
    /// Just below the target, not just above it.
    pub after: bool,
    /// The section the user saw the dragged session in: once it has left it, the drop is refused.
    pub from: Option<Section>,
}

/// Puts the dragged session beside `target`. When the places there touch, the rows above move up to make room, so
/// the drop lands exactly where it was made. A session filed or archived meanwhile, by another window or a paired
/// device, stays where that change put it, as T3 Code refuses a late reorder.
pub fn drop_on(store: &mut Store, dragged: &str, target: &str, landing: Landing) -> Result<(), String> {
    let (Some(mut moved), Some(target)) = (store.session(dragged), store.session(target)) else { return Ok(()) };
    if moved.id == target.id || (landing.by_project && moved.project() != target.project()) {
        return Ok(());
    }
    if moved.archived || target.archived || landing.from.is_some_and(|from| from != moved.section) {
        return Err("This thread was moved meanwhile. The list shows where it is now.".into());
    }
    let mut rows: Vec<SessionMeta> = store.sessions().into_iter().filter(|row| !row.archived && row.id != moved.id).collect();
    rows.sort_by_key(|row| (place(row), Reverse(row.updated)));
    let at = rows.iter().position(|row| row.id == target.id).unwrap_or(0) + usize::from(landing.after);
    let mut free = rows.get(at).map_or_else(|| place(&target).saturating_add(1), |below| place(below).saturating_sub(1));
    moved.order = Some(free);
    moved.placed = now_ms().max(moved.placed + 1);
    if let Some(section) = landing.section.filter(|section| *section != moved.section) {
        refile(&mut moved, section, false);
    }
    let mut pushed = Vec::new();
    for mut row in rows.drain(..at).rev() {
        if place(&row) < free {
            break;
        }
        free = free.saturating_sub(1);
        row.order = Some(free);
        pushed.push(row);
    }
    // The topmost first: a write that fails leaves the others in order.
    for row in pushed.into_iter().rev() {
        store.save_session(row)?;
    }
    store.save_session(moved)
}

/// The keys of a session's `sidebar` state that say when and how it was filed.
const FILING: [&str; 6] = ["settledAt", "settledRunning", "autoSettled", "snoozedUntil", "snoozedAt", "wokeAt"];

fn filing_of(meta: &SessionMeta) -> serde_json::Map<String, serde_json::Value> {
    let state = meta.extra.get("sidebar").and_then(|state| state.as_object());
    FILING.iter().filter_map(|key| Some((key.to_string(), state?.get(*key)?.clone()))).collect()
}

fn set_filing(meta: &mut SessionMeta, filing: &serde_json::Map<String, serde_json::Value>) {
    let mut state = meta.extra.get("sidebar").and_then(|state| state.as_object()).cloned().unwrap_or_default();
    state.retain(|key, _| !FILING.contains(&key.as_str()));
    state.extend(filing.iter().filter(|(key, _)| FILING.contains(&key.as_str())).map(|(key, value)| (key.clone(), value.clone())));
    if !state.is_empty() || meta.extra.contains_key("sidebar") {
        meta.extra.insert("sidebar".into(), state.into());
    }
}

/// Moves `meta` to `section` with the times the window keeps for it: a settled session says since when, and that its
/// turn still ran, so that turn does not reopen it.
fn refile(meta: &mut SessionMeta, section: Section, running: bool) {
    meta.section = section;
    let mut filing = serde_json::Map::new();
    match section {
        Section::Settled => {
            let now = jiff::Timestamp::from_millisecond(now_ms() as i64).unwrap_or(jiff::Timestamp::UNIX_EPOCH);
            filing.insert("settledAt".into(), now.to_string().into());
            if running {
                filing.insert("settledRunning".into(), true.into());
            }
        }
        // Its wake time comes with the snooze, through the window's own command.
        Section::Snoozed => return,
        Section::Pinned | Section::Active => {}
    }
    set_filing(meta, &filing);
}

/// Where and since when the session is filed, as text to compare: two answers differ once someone filed it between.
pub fn filed_as(meta: &SessionMeta) -> String {
    let mut filing = filing_of(meta);
    // Opening a session that woke clears its mark: a visit, not a change.
    filing.remove("wokeAt");
    serde_json::json!([meta.section, meta.archived, filing]).to_string()
}

/// `filed_as`, when the session was last moved, its last turn, and whether that turn runs or asks: what a change queued
/// on an offline device was made against. A visit, a rename, a tag or a move of another session leaves it as it was,
/// as in T3 Code.
pub fn version(meta: &SessionMeta, status: Status) -> String {
    let turn = match status {
        Status::NeedsYou => "asks",
        Status::Working => "runs",
        _ => "",
    };
    serde_json::json!([filed_as(meta), meta.placed, meta.worked, turn]).to_string()
}

/// The `version` of each of `ids` the store has.
pub fn versions<'a>(store: &Store, live: &HashMap<String, Status>, ids: impl IntoIterator<Item = &'a String>) -> HashMap<String, String> {
    let current = |id: &String| {
        let meta = store.session(id)?;
        let status = live.get(id).copied().unwrap_or_else(|| Status::of(&meta));
        Some((id.clone(), version(&meta, status)))
    };
    ids.into_iter().filter_map(current).collect()
}

/// Those of `ids` that are still as the device saw them; the others changed since, and that newer change stays.
pub fn unchanged(store: &Store, live: &HashMap<String, Status>, ids: Vec<String>, seen: &HashMap<String, String>) -> Vec<String> {
    let now = versions(store, live, &ids);
    ids.into_iter().filter(|id| seen.get(id).is_some_and(|seen| now.get(id) == Some(seen))).collect()
}

/// A filed session's section, archive flag and filing times, as they were before a change, so one undo puts it back.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Filed {
    pub id: String,
    pub section: Section,
    pub archived: bool,
    /// The filing times as they were.
    #[serde(default)]
    pub times: serde_json::Value,
    /// `filed_as` right after the change: an undo that comes after a newer change does nothing. Empty undoes always.
    #[serde(default)]
    pub after: String,
    /// `version` right after the change, for a device that files the session again before it reads the list. Only the
    /// app's command knows it; empty elsewhere.
    #[serde(default)]
    pub version: String,
}

impl Filed {
    fn of(meta: &SessionMeta) -> Filed {
        Filed { id: meta.id.clone(), section: meta.section, archived: meta.archived, times: filing_of(meta).into(), after: String::new(), version: String::new() }
    }
}

/// Refuses an undo when one of its sessions was filed again after the change it undoes. `changes` holds each
/// session and `filed_as` right after that change.
pub fn require_undoable<'a>(store: &Store, changes: impl IntoIterator<Item = (&'a str, &'a str)>) -> Result<(), String> {
    let newer = |(id, after): (&str, &str)| !after.is_empty() && store.session(id).is_some_and(|meta| filed_as(&meta) != after);
    if changes.into_iter().any(newer) {
        return Err("The thread changed since. Nothing was undone.".into());
    }
    Ok(())
}

/// Only side conversations follow their parent. A fork remains a thread in its own right.
/// Do not visit a selected thread twice, even if an old index contains a cycle.
pub fn side_chats_of(store: &Store, ids: &[String]) -> Vec<SessionMeta> {
    let mut seen: HashSet<_> = ids.iter().filter(|id| store.session(id).is_some()).cloned().collect();
    if seen.is_empty() {
        return Vec::new();
    }
    let mut children = HashMap::<String, Vec<SessionMeta>>::new();
    for session in store.sessions() {
        if session.side && !session.forked_from.is_empty() {
            children.entry(session.forked_from.clone()).or_default().push(session);
        }
    }
    let mut result = Vec::new();
    let mut parents: Vec<_> = seen.iter().cloned().collect();
    while let Some(parent) = parents.pop() {
        for child in children.remove(&parent).unwrap_or_default() {
            if seen.insert(child.id.clone()) {
                parents.push(child.id.clone());
                result.push(child);
            }
        }
    }
    result
}

/// Refuse the whole operation before changing even one row, including a side chat that would follow its owner.
pub fn require_idle_children(store: &Store, ids: &[String]) -> Result<(), String> {
    let busy = store.busy();
    if ids.is_empty() || busy.is_empty() {
        return Ok(());
    }
    let mut parents: std::collections::HashSet<_> = ids.iter().cloned().collect();
    parents.extend(side_chats_of(store, ids).into_iter().map(|m| m.id));
    if busy.iter().filter_map(|id| store.session(id)).any(|m| !m.parent.is_empty() && parents.contains(&m.parent)) {
        return Err("Stop the running subagents or wait for them to finish first.".into());
    }
    Ok(())
}

/// Moves sessions to `section`, or each keeps its own on `None`, and in or out of the archive. Returns how each was,
/// for `restore`.
pub fn file(store: &mut Store, ids: &[String], section: Option<Section>, archived: bool) -> Result<Vec<Filed>, String> {
    if archived {
        require_idle_children(store, ids)?;
    }
    let (mut before, mut changed) = (Vec::new(), Vec::new());
    for id in ids {
        let Some(mut meta) = store.session(id) else { continue };
        before.push(Filed::of(&meta));
        if let Some(section) = section.filter(|section| *section != meta.section) {
            refile(&mut meta, section, store.running().contains(id));
        }
        meta.archived = archived;
        changed.push(meta);
    }
    for mut child in side_chats_of(store, ids) {
        if child.archived != archived {
            before.push(Filed::of(&child));
            child.archived = archived;
            changed.push(child);
        }
    }
    store.save_sessions(changed)?;
    for filed in &mut before {
        filed.after = store.session(&filed.id).map(|meta| filed_as(&meta)).unwrap_or_default();
    }
    Ok(before)
}

pub fn restore(store: &mut Store, filed: &[Filed]) -> Result<(), String> {
    require_undoable(store, filed.iter().map(|was| (was.id.as_str(), was.after.as_str())))?;
    require_idle_children(store, &filed.iter().filter(|m| m.archived).map(|m| m.id.clone()).collect::<Vec<_>>())?;
    let mut changed = Vec::new();
    for was in filed {
        let Some(mut meta) = store.session(&was.id) else { continue };
        if let Some(times) = was.times.as_object() {
            set_filing(&mut meta, times);
        }
        (meta.section, meta.archived) = (was.section, was.archived);
        changed.push(meta);
    }
    store.save_sessions(changed)
}

/// Each callout line's session and text, sorted: open sessions' setup notices, then the sessions whose folder was gone
/// at start and that were not opened since.
pub fn notices(store: &Store, open_notices: &HashMap<String, String>, missing_at_start: &HashSet<String>, open: &HashSet<String>) -> Vec<(String, String)> {
    let mut notices = Vec::new();
    for meta in store.sessions() {
        if let Some(notice) = open_notices.get(&meta.id) {
            notices.push((meta.id.clone(), format!("{}: {notice}", title(&meta))));
        } else if missing_at_start.contains(&meta.id) && !open.contains(&meta.id) && !meta.archived {
            notices.push((meta.id.clone(), format!("{}: Folder {} is missing", title(&meta), meta.cwd)));
        }
    }
    notices.sort();
    notices
}

/// The sessions whose folder is gone, read once at start.
pub fn missing(store: &Store) -> HashSet<String> {
    store.sessions().into_iter().filter(|meta| !meta.archived && meta.remote_cwd().is_none() && !Path::new(&meta.cwd).is_dir()).map(|meta| meta.id).collect()
}

/// A row's third line: the tool the agent runs, else why its last turn failed, else the last `agent status` from its
/// folder, else its status. A bot's `said` can be an older answer, so its row does not take it for a failure.
pub fn state_line(meta: &SessionMeta, status: Status, doing: Option<String>) -> String {
    let failure = (status == Status::Failed && meta.bot.is_empty() && !meta.said.is_empty()).then(|| meta.said.clone());
    doing.or(failure).or_else(|| crate::terminal::status_for(&meta.cwd)).unwrap_or_else(|| status.label().to_string())
}

/// What a row's hover card adds to the index record, read when the card opens.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Card {
    pub branch: Option<String>,
    /// The pull request open from the branch.
    pub pr: Option<u32>,
    /// Its checks, as "3 passed, 1 failed".
    pub checks: Option<String>,
}

/// The branch of `cwd` and the pull request `gh` reports open from it.
pub fn card(cwd: &Path, gh: &str) -> Card {
    let branch = crate::workspace::branch(cwd);
    let pr = branch.as_ref().and_then(|_| crate::workspace::pull_request(cwd, gh));
    Card { branch, pr: pr.as_ref().map(|pr| pr.number as u32), checks: pr.map(|pr| checks(&pr.checks)) }
}

fn passes(filter: &Filter, meta: &SessionMeta, status: Status) -> bool {
    let status_passes = filter.status.as_ref().is_none_or(|wanted| STATUSES.iter().any(|(label, statuses)| label == wanted && statuses.contains(&status)));
    status_passes && filter.agent.as_ref().is_none_or(|agent| agent == agent_of(meta)) && filter.project.as_ref().is_none_or(|project| project == meta.project())
}

/// A saved view's name: its chips' values.
pub fn view_name(view: &Filter, root: &Path) -> String {
    let project = view.project.as_ref().map(|project| label_of(project, root));
    let parts: Vec<String> = [view.status.clone(), view.agent.clone(), project].into_iter().flatten().collect();
    if parts.is_empty() { "All threads".into() } else { parts.join(", ") }
}

/// `gh`'s `statusCheckRollup` as "3 passed, 1 failed, 2 running".
pub fn checks(rollup: &serde_json::Value) -> String {
    let (running, passed, failed) = crate::forge::tally(rollup);
    let parts: Vec<String> = [(passed, "passed"), (failed, "failed"), (running, "running")].into_iter().filter(|(count, _)| *count > 0).map(|(count, word)| format!("{count} {word}")).collect();
    if parts.is_empty() { "No checks".into() } else { parts.join(", ") }
}

/// The sort key within a group: the place a drag gave, else newest first.
pub(crate) fn place(meta: &SessionMeta) -> i64 {
    meta.order.unwrap_or(-(meta.updated as i64))
}

pub fn title(meta: &SessionMeta) -> String {
    if meta.title.is_empty() { "New thread".into() } else { meta.title.clone() }
}

/// A thread's title until its agent or a text generator names it: the first five words of the prompt's first line.
pub fn prompt_title(prompt: &str) -> String {
    let words: Vec<&str> = prompt.lines().next().unwrap_or_default().split_whitespace().collect();
    if words.len() <= 5 { words.join(" ") } else { format!("{}…", words[..5].join(" ")) }
}

/// The title without the folder the CLI puts before it, `agent｜Fix the queue`: for a scratch session that is an id.
pub(crate) fn without_folder(meta: &SessionMeta) -> String {
    let folder = Path::new(meta.remote_cwd().unwrap_or(&meta.cwd)).file_name().unwrap_or_default().to_string_lossy();
    match meta.title.strip_prefix(&format!("{folder}｜")) {
        Some(topic) if !topic.is_empty() => topic.into(),
        _ => meta.title.clone(),
    }
}

/// The name of the session's agent program.
pub fn agent_of(meta: &SessionMeta) -> &str {
    crate::agents::name(&meta.command)
}

pub const NO_PROJECT: &str = "No project";

/// A session in a worktree, not in its project's own folder; a scratch session's folder is no worktree.
pub fn in_worktree(meta: &SessionMeta, root: &Path) -> bool {
    meta.cwd != meta.project() && meta.project() != crate::workspace::scratch_root(root).to_string_lossy()
}

/// What the title bar and the sidebar call a project: scratch sessions belong to none.
pub fn label_of(path: &str, root: &Path) -> String {
    if Path::new(path) == crate::workspace::scratch_root(root) { NO_PROJECT.to_string() } else { path.rsplit(['/', '\\']).find(|part| !part.is_empty()).unwrap_or("/").to_string() }
}

/// The letter a project without a favicon shows; none for the scratch folder, which is "No project" and no folder name.
pub fn monogram(cwd: &str, root: &Path) -> Option<String> {
    if Path::new(cwd) == crate::workspace::scratch_root(root) {
        return None;
    }
    Some(cwd.rsplit(['/', '\\']).find(|part| !part.is_empty()).and_then(|name| name.chars().next()).unwrap_or('/').to_uppercase().to_string())
}

/// `now`, `5m`, `3h`, `2d`.
pub fn ago(at: u64) -> String {
    let minutes = now_ms().saturating_sub(at) / 60_000;
    match minutes {
        0 => "now".into(),
        m if m < 60 => format!("{m}m"),
        m if m < 60 * 24 => format!("{}h", m / 60),
        m => format!("{}d", m / 60 / 24),
    }
}
