//! The sidebar's list as data: which sessions show, in which groups and order, each with its status and state line.
//! The window draws it; the gpui ADE keeps its own copy in `ade/src/ui/sidebar.rs` until the cutover (#517).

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
    /// Sleeping on its pull request: a watch wakes it.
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
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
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
        return Err("This session was moved meanwhile. The list shows where it is now.".into());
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
        return Err("The session changed since. Nothing was undone.".into());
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
    if ids.is_empty() || store.running().is_empty() {
        return Ok(());
    }
    let mut parents: std::collections::HashSet<_> = ids.iter().cloned().collect();
    parents.extend(side_chats_of(store, ids).into_iter().map(|m| m.id));
    if store.running().iter().filter_map(|id| store.session(id)).any(|m| !m.parent.is_empty() && parents.contains(&m.parent)) {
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
    let mut before = Vec::new();
    for id in ids {
        let Some(mut meta) = store.session(id) else { continue };
        before.push(Filed::of(&meta));
        if let Some(section) = section.filter(|section| *section != meta.section) {
            refile(&mut meta, section, store.running().contains(id));
        }
        meta.archived = archived;
        store.save_session(meta)?;
    }
    for mut child in side_chats_of(store, ids) {
        if child.archived != archived {
            before.push(Filed::of(&child));
            child.archived = archived;
            store.save_session(child)?;
        }
    }
    for filed in &mut before {
        filed.after = store.session(&filed.id).map(|meta| filed_as(&meta)).unwrap_or_default();
    }
    Ok(before)
}

pub fn restore(store: &mut Store, filed: &[Filed]) -> Result<(), String> {
    require_undoable(store, filed.iter().map(|was| (was.id.as_str(), was.after.as_str())))?;
    require_idle_children(store, &filed.iter().filter(|m| m.archived).map(|m| m.id.clone()).collect::<Vec<_>>())?;
    for was in filed {
        let Some(mut meta) = store.session(&was.id) else { continue };
        if let Some(times) = was.times.as_object() {
            set_filing(&mut meta, times);
        }
        (meta.section, meta.archived) = (was.section, was.archived);
        store.save_session(meta)?;
    }
    Ok(())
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

/// A row's third line: the tool the agent runs, else the last `agent status` from its folder, else its status.
pub fn state_line(meta: &SessionMeta, status: Status, doing: Option<String>) -> String {
    doing.or_else(|| crate::terminal::status_for(&meta.cwd)).unwrap_or_else(|| status.label().to_string())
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
    if parts.is_empty() { "All sessions".into() } else { parts.join(", ") }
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
    if meta.title.is_empty() { "New session".into() } else { meta.title.clone() }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn store(name: &str, sessions: impl IntoIterator<Item = SessionMeta>) -> Store {
        let root = std::env::temp_dir().join(format!("ade-sidebar-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mut store = Store::open(&root).unwrap();
        for meta in sessions {
            store.save_session(meta).unwrap();
        }
        store
    }

    fn meta(id: &str, cwd: &str, updated: u64) -> SessionMeta {
        SessionMeta { id: id.into(), cwd: cwd.into(), updated, title: id.into(), ..SessionMeta::default() }
    }

    #[test]
    fn project_archive_persists_without_rewriting_threads_or_overrides() {
        use crate::projects::{add, is_archived, set_archived};
        let sessions = [meta("live", "/repo", 2), SessionMeta { archived: true, ..meta("prior", "/repo", 1) }];
        let mut store = store("archive-project", sessions.clone());
        assert!(set_archived(&mut store, "/unknown", true).is_err());
        assert!(set_archived(&mut store, "/repo", true).unwrap());
        assert!(!set_archived(&mut store, "/repo", true).unwrap());
        crate::projects::save(&mut store, "/repo", None, "Renamed").unwrap();
        let mut reopened = Store::open(&store.root).unwrap();
        assert!(is_archived(&reopened.project("/repo").unwrap()));
        assert!(add(&mut reopened, "/repo").unwrap());
        let project = reopened.project("/repo").unwrap();
        assert!(!is_archived(&project));
        assert_eq!(project.name, "Renamed");
        for session in sessions {
            assert_eq!(reopened.session(&session.id).unwrap().archived, session.archived);
        }
    }

    #[test]
    fn archive_rejects_the_whole_selection_while_a_child_runs() {
        let mut store = store("busy-child", [meta("other", "/p", 1), meta("owner", "/p", 2), SessionMeta { parent: "owner".into(), ..meta("child", "/p", 3) }]);
        let ids = ["other".into(), "owner".into()];
        store.set_running("child", true);
        assert!(file(&mut store, &ids, None, true).is_err());
        assert!(!store.session("other").unwrap().archived);
        assert!(!store.session("owner").unwrap().archived);
        store.set_running("child", false);
        file(&mut store, &ids, None, true).unwrap();
    }

    fn shown(store: &Store, view: &View) -> Vec<(String, bool)> {
        groups(store, &HashMap::new(), view).into_iter().flat_map(|group| group.rows).map(|row| (row.id, row.nested)).collect()
    }

    #[test]
    fn agent_status_from_a_sessions_worktree_shows_on_its_row() {
        let meta = SessionMeta { cwd: "/repo/.worktrees/status-test".into(), ..meta("s", "", 0) };
        assert_eq!(state_line(&meta, Status::Idle, None), "Idle");
        // The line `agent status hi` sends from a folder inside the worktree.
        crate::terminal::read_hooks(std::io::Cursor::new(b"{\"cwd\":\"/repo/.worktrees/status-test/src\",\"status\":\"hi\"}\n".to_vec()));
        assert_eq!(state_line(&meta, Status::Idle, None), "hi");
        assert_eq!(state_line(&meta, Status::Working, Some("Read main.rs".into())), "Read main.rs");
    }

    #[test]
    fn a_child_is_listed_under_its_parent_and_folds_away() {
        let store = store("tree", [meta("parent", "/p", 1), meta("other", "/p", 2), SessionMeta { parent: "parent".into(), ..meta("child", "/p", 3) }]);
        let view = View::default();
        assert_eq!(order(&store, &HashMap::new(), &view), ["other", "parent", "child"]);
        assert_eq!(shown(&store, &view), [("other".to_string(), false), ("parent".to_string(), false), ("child".to_string(), true)]);
        let parent = groups(&store, &HashMap::new(), &view).into_iter().flat_map(|group| group.rows).find(|row| row.id == "parent").unwrap();
        assert_eq!(parent.children, 1);
        let folded = View { folded: vec!["parent".into()], ..View::default() };
        assert_eq!(shown(&store, &folded), [("other".to_string(), false), ("parent".to_string(), false)]);
    }

    #[test]
    fn finishing_work_moves_only_the_loose_active_thread_above_manual_positions() {
        let first = SessionMeta { order: Some(-500), ..meta("first", "/p", 1) };
        let mut store = store("working-return", [first]);
        let finish = |store: &mut Store, mut row: SessionMeta| {
            row.working = true;
            store.save_session(row.clone()).unwrap();
            row.working = false;
            store.save_session(row.clone()).unwrap();
            store.session(&row.id).unwrap().order
        };
        assert_eq!(finish(&mut store, meta("done", "/p", 2)), Some(-501));
        assert_eq!(finish(&mut store, SessionMeta { section: Section::Pinned, ..meta("pin", "/p", 3) }), None);
        store.set_key(None, &["sidebar", "threadGroupsEnabled"], Some(true.into())).unwrap();
        let mut grouped = meta("member", "/p", 4);
        grouped.extra.insert("sidebar".into(), serde_json::json!({"group":"team"}));
        assert_eq!(finish(&mut store, grouped), None);
        let mut watch = SessionMeta { wake: Some(crate::wake::Wake::new(1)), ..meta("review", "/p", 5) };
        store.save_session(watch.clone()).unwrap();
        watch.wake = None;
        store.save_session(watch).unwrap();
        assert_eq!(store.session("review").unwrap().order, Some(-502));
        store.set_key(None, &["sidebar", "sidebarWorkingShelfEnabled"], Some(false.into())).unwrap();
        assert_eq!(finish(&mut store, meta("off", "/p", 6)), None);
        assert_eq!(store.session("first").unwrap().order, Some(-500));
    }

    #[test]
    fn managed_sessions_and_forks_join_once_and_leave_side_chats_alone() {
        let mut store = store("auto-group", [meta("lead", "/p", 1)]);
        let managed = |id| SessionMeta { parent: "lead".into(), ..meta(id, "/second", 2) };
        let group = |store: &Store, id| store.session(id).unwrap().extra.get("sidebar").and_then(|view| view["group"].as_str()).map(str::to_owned);
        store.save_session(managed("before")).unwrap();
        assert_eq!(group(&store, "before"), None);
        store.set_key(None, &["sidebar", "threadGroupsEnabled"], Some(true.into())).unwrap();
        store.save_session(managed("child")).unwrap();
        let initial = group(&store, "lead").unwrap();
        assert_eq!(group(&store, "child").as_deref(), Some(initial.as_str()));
        assert!(shown(&store, &View::default()).contains(&("child".to_owned(), false)));
        assert_eq!(store.session("child").unwrap().parent, "lead");
        let copy = |id, side| SessionMeta { forked_from: "lead".into(), side, ..meta(id, "/p", 3) };
        store.save_session(copy("side", true)).unwrap();
        assert_eq!(group(&store, "side"), None);
        store.save_session(copy("fork", false)).unwrap();
        assert_eq!(group(&store, "fork"), Some(initial.clone()));
        let mut removed = store.session("child").unwrap();
        removed.extra.insert("sidebar".into(), serde_json::json!({"groupRemoved":true}));
        store.save_session(removed).unwrap();
        store.save_session(managed("child")).unwrap();
        assert_eq!(group(&store, "child"), None);
        let mut lead = store.session("lead").unwrap();
        lead.extra.insert("sidebar".into(), serde_json::json!({"groupRemoved":true}));
        store.save_session(lead).unwrap();
        store.save_session(managed("later")).unwrap();
        assert_ne!(group(&store, "later"), Some(initial.clone()));
        assert_eq!(group(&store, "later"), group(&store, "lead"));
        assert_eq!(group(&store, "fork"), Some(initial));
        assert_eq!(store.layers("").user["sidebar"]["threadGroups"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn a_conflicting_group_preference_rolls_back_both_session_records() {
        let mut store = store("group-conflict", [meta("lead", "/p", 1)]);
        store.set_key(None, &["sidebar", "threadGroupsEnabled"], Some(true.into())).unwrap();
        let mut other = Store::open(&store.root).unwrap();
        let changed = serde_json::json!([{"id":"other","name":"Elsewhere"}]);
        other.set_key(None, &["sidebar", "threadGroups"], Some(changed.clone())).unwrap();
        let fork = SessionMeta { forked_from: "lead".into(), ..meta("fork", "/p", 2) };
        assert!(store.save_session(fork.clone()).is_err());
        assert!(store.session("fork").is_none());
        let mut reopened = Store::open(&store.root).unwrap();
        assert!(reopened.session("fork").is_none());
        assert!(!reopened.session("lead").unwrap().extra.contains_key("sidebar"));
        reopened.save_session(fork).unwrap();
        assert_eq!(reopened.layers("").user["sidebar"]["threadGroups"][0], changed[0]);
    }

    #[test]
    fn archived_crew_members_remain_available_to_restore() {
        let store =
            store("archived-crew", [SessionMeta { archived: true, coordinator: true, ..meta("captain", "/p", 1) }, SessionMeta { archived: true, parent: "captain".into(), ..meta("quiet", "/p", 2) }]);
        assert!(shown(&store, &View::default()).is_empty());
        let archive = View { show_archived: true, ..View::default() };
        assert_eq!(shown(&store, &archive), [("captain".to_string(), false), ("quiet".to_string(), true)]);
    }

    #[test]
    fn a_coordinator_lists_only_the_crew_that_needs_you_until_its_crew_is_shown() {
        let store = store(
            "crew",
            [
                SessionMeta { coordinator: true, ..meta("captain", "/p", 1) },
                SessionMeta { parent: "captain".into(), ..meta("quiet", "/p", 2) },
                SessionMeta { parent: "captain".into(), failed: true, ..meta("broken", "/p", 3) },
            ],
        );
        let ids = |view: &View| shown(&store, view).into_iter().map(|(id, _)| id).collect::<Vec<_>>();
        assert_eq!(ids(&View::default()), ["captain", "broken"]);
        assert_eq!(ids(&View { crew_shown: vec!["captain".into()], ..View::default() }), ["captain", "broken", "quiet"]);
    }

    #[test]
    fn side_chats_belong_to_their_parent_while_forks_and_older_standalone_sessions_remain_listed() {
        let store = store(
            "side",
            [
                meta("source", "/p", 1),
                SessionMeta { side: true, forked_from: "source".into(), ..meta("side", "/p", 2) },
                SessionMeta { forked_from: "source".into(), ..meta("fork", "/p", 3) },
                SessionMeta { side: true, ..meta("legacy", "/p", 4) },
            ],
        );
        assert_eq!(order_of(&store, View::default()), ["legacy", "fork", "source"]);
        assert!(store.session("side").is_some());
    }

    #[test]
    fn archiving_a_conversation_keeps_side_chats_with_it_and_restores_the_original_flags() {
        let mut store = store(
            "archive-side",
            [
                meta("source", "/p", 1),
                SessionMeta { side: true, forked_from: "source".into(), ..meta("side", "/p", 2) },
                SessionMeta { side: true, archived: true, forked_from: "source".into(), ..meta("old", "/p", 3) },
                SessionMeta { forked_from: "source".into(), ..meta("fork", "/p", 4) },
            ],
        );
        let original = store.session("side").unwrap().section;
        let before = file(&mut store, &["source".into()], Some(Section::Settled), true).unwrap();
        assert!(store.session("side").unwrap().archived);
        assert_eq!(store.session("side").unwrap().section, original);
        assert!(!store.session("fork").unwrap().archived);
        restore(&mut store, &before).unwrap();
        assert!(!store.session("side").unwrap().archived);
        assert!(store.session("old").unwrap().archived);
    }

    #[test]
    fn a_drop_reorders_drafts_come_first_and_a_hidden_project_leaves_the_list() {
        let mut store =
            store("order", [meta("a", "/p", 1), meta("b", "/p", 2), meta("c", "/p", 3), meta("d", "/q", 4), SessionMeta { title: String::new(), draft: "half".into(), ..meta("e", "/p", 5) }]);
        let view = View { by_project: true, ..View::default() };
        let order = |store: &Store| order(store, &HashMap::new(), &view);
        assert_eq!(order(&store), ["e", "d", "c", "b", "a"]);
        drop_on(&mut store, "a", "c", Landing { by_project: true, ..Landing::default() }).unwrap();
        assert_eq!(order(&store), ["e", "d", "a", "c", "b"]);
        drop_on(&mut store, "d", "c", Landing { by_project: true, ..Landing::default() }).unwrap();
        assert_eq!(order(&store), ["e", "d", "a", "c", "b"], "a drop into another project does nothing");
        store.change_settings(None, |settings| settings.hidden_projects.push("/q".into())).unwrap();
        assert_eq!(order(&store), ["e", "a", "c", "b"]);
        assert_eq!(order_of(&store, View { show_hidden: true, ..view.clone() }), ["e", "a", "c", "b", "d"]);
    }

    #[test]
    fn drops_on_one_target_each_land_just_beside_it_and_a_late_one_is_refused() {
        let pinned = |id, updated| SessionMeta { section: Section::Pinned, ..meta(id, "/p", updated) };
        let mut store = store("drops", [pinned("a", 4), pinned("b", 3), pinned("c", 2), pinned("d", 1), meta("loose", "/p", 9)]);
        let order = |store: &Store| order(store, &HashMap::new(), &View::default());
        let on = |after| Landing { section: Some(Section::Pinned), from: Some(Section::Pinned), after, ..Landing::default() };
        assert_eq!(order(&store), ["a", "b", "c", "d", "loose"]);
        // Two devices drop above the same row: both land above it, the later one nearer.
        drop_on(&mut store, "a", "d", on(false)).unwrap();
        assert_eq!(order(&store), ["b", "c", "a", "d", "loose"]);
        drop_on(&mut store, "b", "d", on(false)).unwrap();
        assert_eq!(order(&store), ["c", "a", "b", "d", "loose"]);
        drop_on(&mut store, "c", "d", on(false)).unwrap();
        assert_eq!(order(&store), ["a", "b", "c", "d", "loose"]);
        drop_on(&mut store, "a", "b", on(true)).unwrap();
        assert_eq!(order(&store), ["b", "a", "c", "d", "loose"]);
        drop_on(&mut store, "b", "d", on(true)).unwrap();
        assert_eq!(order(&store), ["a", "c", "d", "b", "loose"]);
        // Older builds could leave two rows on one place: the drop still lands between them and what is above.
        for id in ["c", "d"] {
            let row = SessionMeta { order: Some(-50), ..store.session(id).unwrap() };
            store.save_session(row).unwrap();
        }
        drop_on(&mut store, "b", "d", on(false)).unwrap();
        let shown = order(&store);
        let at = |id: &str| shown.iter().position(|row| row == id).unwrap();
        assert!(at("c") < at("b") && at("b") + 1 == at("d"), "{shown:?}");
        // From Active into Pinned files it there.
        drop_on(&mut store, "loose", "b", Landing { from: Some(Section::Active), ..on(false) }).unwrap();
        assert_eq!(store.session("loose").unwrap().section, Section::Pinned);
        // Unpinned, or archived, by another device meanwhile: that change stays.
        file(&mut store, &["a".into()], Some(Section::Active), false).unwrap();
        file(&mut store, &["c".into()], None, true).unwrap();
        let before = [store.session("a").unwrap(), store.session("c").unwrap()];
        for id in ["a", "c"] {
            assert!(drop_on(&mut store, id, "d", on(false)).unwrap_err().contains("moved meanwhile"));
        }
        assert!(drop_on(&mut store, "d", "c", on(false)).is_err(), "nothing lands beside an archived row");
        assert_eq!([store.session("a").unwrap(), store.session("c").unwrap()], before);
        assert_eq!(order_of(&Store::open(&store.root).unwrap(), View::default()), order(&store), "after a restart too");
    }

    #[test]
    fn a_finished_turn_does_not_reorder_pinned_and_leads_active_newest_first() {
        let done = |id, updated| SessionMeta { unread: true, ..meta(id, "/p", updated) };
        let pinned = |row| SessionMeta { section: Section::Pinned, ..row };
        let store = store("attention", [pinned(meta("p1", "/p", 9)), pinned(done("p2", 8)), meta("a", "/p", 7), done("old", 1), SessionMeta { failed: true, ..meta("new", "/p", 2) }]);
        assert_eq!(order(&store, &HashMap::new(), &View::default()), ["p1", "p2", "new", "old", "a"]);
    }

    #[test]
    fn a_queued_change_loses_to_a_newer_one_and_a_late_undo_does_nothing() {
        let mut store = store("versions", [meta("s", "/p", 1), meta("other", "/p", 2)]);
        let ids = || vec!["s".to_string()];
        let live = HashMap::new();
        let seen = |store: &Store| HashMap::from([("s".to_string(), version(&store.session("s").unwrap(), Status::Idle))]);
        let before = seen(&store);
        assert_eq!(unchanged(&store, &live, ids(), &before), ["s"]);
        // A rename, a visit and an agent that woke are no newer change.
        store.save_session(SessionMeta { title: "Renamed".into(), seen: Some(4), updated: 50, unread: true, ..store.session("s").unwrap() }).unwrap();
        assert_eq!(unchanged(&store, &live, ids(), &before), ["s"]);
        // A turn, a question, a new place and another filing are.
        for turn in [Status::Working, Status::NeedsYou] {
            assert!(unchanged(&store, &HashMap::from([("s".to_string(), turn)]), ids(), &before).is_empty());
        }
        let same = store.session("s").unwrap();
        store.save_session(SessionMeta { worked: 7, ..same.clone() }).unwrap();
        assert!(unchanged(&store, &live, ids(), &before).is_empty());
        store.save_session(same).unwrap();
        drop_on(&mut store, "s", "other", Landing::default()).unwrap();
        assert!(unchanged(&store, &live, ids(), &before).is_empty());
        let placed = seen(&store);
        // Another session that lands above `other` pushes this one up, which is no change of its own.
        store.save_session(meta("third", "/p", 3)).unwrap();
        let order = store.session("s").unwrap().order;
        drop_on(&mut store, "third", "other", Landing::default()).unwrap();
        assert_ne!(store.session("s").unwrap().order, order);
        assert_eq!(unchanged(&store, &live, ids(), &placed), ["s"]);
        let settled = file(&mut store, &ids(), Some(Section::Settled), false).unwrap();
        assert!(unchanged(&store, &live, ids(), &placed).is_empty());
        assert!(unchanged(&store, &live, vec!["gone".into()], &placed).is_empty());
        let state = |store: &Store| store.session("s").unwrap().extra["sidebar"].clone();
        assert!(state(&store)["settledAt"].as_str().unwrap().ends_with('Z'));

        // Its undo puts it back; after someone pinned it, the same undo does not.
        restore(&mut store, &settled).unwrap();
        assert_eq!((store.session("s").unwrap().section, state(&store)), (Section::Active, serde_json::json!({})));
        let settled = file(&mut store, &ids(), Some(Section::Settled), false).unwrap();
        file(&mut store, &ids(), Some(Section::Pinned), false).unwrap();
        assert!(restore(&mut store, &settled).unwrap_err().contains("Nothing was undone"));
        assert_eq!((store.session("s").unwrap().section, state(&store)), (Section::Pinned, serde_json::json!({})));
    }

    fn order_of(store: &Store, view: View) -> Vec<String> {
        order(store, &HashMap::new(), &view)
    }

    #[cfg(unix)]
    #[test]
    fn a_hover_card_shows_the_pull_request_the_configured_gh_reports() {
        use std::os::unix::fs::PermissionsExt as _;
        let repo = crate::workspace::test_support::repo("sidebar-card-gh");
        let gh = repo.parent().unwrap().join("gh");
        std::fs::write(&gh, "#!/bin/sh\necho '{\"number\": 7, \"url\": \"https://example.com/7\", \"statusCheckRollup\": [{\"conclusion\": \"SUCCESS\"}], \"closingIssuesReferences\": [{\"number\": 3, \"url\": \"https://example.com/i3\"}]}'\n").unwrap();
        std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();
        let card = card(&repo, &gh.to_string_lossy());
        assert_eq!(card, Card { branch: Some("main".into()), pr: Some(7), checks: Some("1 passed".into()) });
        let pr = crate::workspace::pull_request(&repo, &gh.to_string_lossy()).unwrap();
        assert_eq!(pr.issues, [(3, "https://example.com/i3".to_string())]);
    }

    #[test]
    fn an_untitled_session_is_named_in_the_callout_as_in_its_row() {
        let store = store("callout", [SessionMeta { title: String::new(), ..meta("new", "/p", 1) }]);
        let notices = notices(&store, &HashMap::from([("new".to_string(), "Creating worktree".to_string())]), &HashSet::new(), &HashSet::from(["new".to_string()]));
        assert_eq!(notices, [("new".to_string(), "New session: Creating worktree".to_string())]);
        assert_eq!(groups(&store, &HashMap::new(), &View::default())[0].rows[0].title, "New session");
    }

    #[test]
    fn a_session_whose_folder_was_gone_at_start_shows_in_the_callout_unopened() {
        let here = std::env::temp_dir().to_string_lossy().into_owned();
        let store = store(
            "missing",
            [
                SessionMeta { title: "GONE".into(), ..meta("gone", "/ade-sidebar-missing/gone", 1) },
                SessionMeta { title: "HERE".into(), ..meta("here", &here, 2) },
                SessionMeta { title: "OLD".into(), archived: true, ..meta("old", "/ade-sidebar-missing/old", 3) },
            ],
        );
        let missing = missing(&store);
        assert_eq!(notices(&store, &HashMap::new(), &missing, &HashSet::new()), [("gone".to_string(), "GONE: Folder /ade-sidebar-missing/gone is missing".to_string())]);
        assert_eq!(notices(&store, &HashMap::new(), &missing, &HashSet::from(["gone".to_string()])), []);
    }

    #[test]
    fn three_filed_sessions_come_back_with_one_restore() {
        let mut store =
            store("bulk", [SessionMeta { section: Section::Pinned, ..meta("a", "/p", 4) }, SessionMeta { section: Section::Settled, ..meta("b", "/p", 3) }, meta("c", "/p", 2), meta("d", "/p", 1)]);
        let state = |store: &Store| store.sessions().into_iter().map(|meta| (meta.id, meta.section, meta.archived)).collect::<Vec<_>>();
        let before = state(&store);
        let filed = file(&mut store, &["a".into(), "b".into(), "c".into()], None, true).unwrap();
        let archived: Vec<_> = state(&store).into_iter().filter(|(.., archived)| *archived).map(|(id, section, _)| (id, section)).collect();
        assert_eq!(archived, [("a".to_string(), Section::Pinned), ("b".to_string(), Section::Settled), ("c".to_string(), Section::Active)]);
        restore(&mut store, &filed).unwrap();
        assert_eq!(state(&store), before);
    }

    #[test]
    fn the_chips_filter_the_list_by_status_agent_and_project() {
        let codex = vec!["/opt/bin/codex".to_string(), "app-server".into()];
        let store = store("filter", [SessionMeta { command: codex.clone(), unread: true, ..meta("a", "/p", 1) }, meta("b", "/p", 2), SessionMeta { command: codex, ..meta("c", "/q", 3) }]);
        let filtered = |view: View| order(&store, &HashMap::new(), &View { by_project: true, ..view });
        assert_eq!(filtered(View { agent: Some("codex".into()), ..View::default() }), ["c", "a"]);
        assert_eq!(filtered(View { agent: Some("codex".into()), project: Some("/p".into()), ..View::default() }), ["a"]);
        assert_eq!(filtered(View { status: Some("Done".into()), ..View::default() }), ["a"]);
        assert_eq!(filtered(View { status: Some("Idle".into()), ..View::default() }), ["c", "b"]);
        assert_eq!(filtered(View::default()), ["c", "b", "a"]);
        assert_eq!(filtered(View { query: "B".into(), ..View::default() }), ["b"]);
        let view = Filter { status: Some("Done".into()), agent: Some("codex".into()), project: Some("/p".into()) };
        assert_eq!(view_name(&view, &store.root), "Done, codex, p");
    }

    #[test]
    fn a_working_session_sorts_into_working_and_a_live_status_wins_over_the_record() {
        let store = store("live", [meta("a", "/p", 1), meta("b", "/p", 2)]);
        let live = HashMap::from([("a".to_string(), Status::Working)]);
        let titles: Vec<_> = groups(&store, &live, &View::default()).into_iter().map(|group| (group.title, group.rows.into_iter().map(|row| row.id).collect::<Vec<_>>())).collect();
        assert_eq!(titles, [("Working".to_string(), vec!["a".to_string()]), ("Active".to_string(), vec!["b".to_string()])]);
    }

    #[test]
    fn an_added_project_is_listed_without_a_session() {
        let mut store = store("added", [meta("a", "/p", 1)]);
        store.save_project(crate::store::Project { path: "/empty".into(), ..Default::default() }).unwrap();
        let titles: Vec<_> = groups(&store, &HashMap::new(), &View { by_project: true, ..View::default() }).into_iter().map(|group| (group.title, group.rows.len())).collect();
        assert_eq!(titles, [("/p".to_string(), 1), ("/empty".to_string(), 0)]);
    }

    #[test]
    fn checks_count_check_runs_by_conclusion_and_statuses_by_state() {
        let rollup = serde_json::json!([
            {"status": "COMPLETED", "conclusion": "SUCCESS"},
            {"status": "COMPLETED", "conclusion": "FAILURE"},
            {"status": "IN_PROGRESS", "conclusion": ""},
            {"state": "SUCCESS"},
        ]);
        assert_eq!(checks(&rollup), "2 passed, 1 failed, 1 running");
        assert_eq!(checks(&serde_json::Value::Null), "No checks");
    }

    #[test]
    fn the_no_project_group_shows_no_letter() {
        let root = Path::new("/home/me/.agents/app");
        let scratch = crate::workspace::scratch_root(root);
        assert_eq!(monogram(&scratch.to_string_lossy(), root), None);
        assert_eq!(monogram("/code/agent", root).as_deref(), Some("A"));
        assert_eq!(label_of(&scratch.to_string_lossy(), root), NO_PROJECT);
    }
}
