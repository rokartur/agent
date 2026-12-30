//! What the sidebar lists now, made from the host's answers and the preferences each time one of them changes: what
//! the list keeps of core's groups, its rows by their ids, and the projects and computers the scope's menu offers.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::rc::Rc;

use ade_core::sidebar::{Group, Kind, Row, Status, View};
use ade_core::store::Section;
use ade_host::projects::ProjectEntry;

use super::model::{self, Infos, Item, LOCAL, Parts, Thread, runs, threads};
use super::prefs::Prefs;
use super::snooze::Resolved;

pub type Rows = HashMap<String, Rc<Thread>>;

/// A project the scope can hold.
#[derive(Clone, Debug, PartialEq)]
pub struct Project {
    pub path: String,
    pub label: String,
    pub scratch: bool,
    pub pinned: bool,
    /// The computers its sessions run on.
    pub computers: Vec<String>,
}

#[derive(Default)]
pub struct Facts {
    pub prefs: Rc<Prefs>,
    pub infos: Infos,
    /// Core's groups as they came, and what the list keeps of them.
    pub all: Vec<Group>,
    pub groups: Vec<Group>,
    pub by_id: Rows,
    /// The same of core's groups: the open thread out of the scope is here.
    pub listed: Rows,
    pub parts: Parts,
    pub items: Rc<Vec<Item>>,
    /// The key of each item.
    pub keys: Vec<String>,
    /// The listed threads in their order, the drafts too.
    pub order: Vec<String>,
    pub presets: Vec<Resolved>,
    pub projects: Vec<Project>,
    pub computers: Vec<String>,
    /// Sessions and bots with something new.
    pub news: usize,
    /// Turns that run in any thread, listed or not.
    pub running: usize,
    pub any_rows: bool,
    /// The open thread whose row was not read with the others, from the list without a search or filter.
    pub elsewhere: Rows,
}

impl Facts {
    pub fn thread(&self, id: &str) -> Option<&Rc<Thread>> {
        self.by_id.get(id)
    }

    /// The thread, wherever a list has it: a title's menu needs no row.
    pub fn any(&self, id: &str) -> Option<&Rc<Thread>> {
        self.by_id.get(id).or_else(|| self.listed.get(id)).or_else(|| self.elsewhere.get(id))
    }

    pub fn members(&self, group: &str) -> Vec<Rc<Thread>> {
        self.by_id.values().filter(|thread| thread.kept().and_then(|kept| kept.group.as_deref()) == Some(group)).cloned().collect()
    }
}

/// Every row by its id, the nested ones too.
pub fn index(rows: &[Rc<Thread>]) -> Rows {
    let mut index = Rows::new();
    for row in rows {
        row.each(&mut |row| {
            index.insert(row.id().to_string(), row.clone());
        });
    }
    index
}

pub fn has_filter(view: &View) -> bool {
    view.status.is_some() || view.agent.is_some() || view.project.is_some()
}

/// What core lists: by project for Group by project and the plain sidebar, else by attention.
pub fn core_view(view: &View, boring: bool) -> View {
    View { by_project: view.by_project || boring, ..view.clone() }
}

/// What the list leaves out of core's groups.
#[derive(Clone, Copy)]
pub struct Keep<'a> {
    /// The open thread, while it is blank, without a project, and nothing narrows the list.
    pub blank: Option<&'a str>,
    pub picked: &'a [String],
    pub prefs: &'a Prefs,
    pub infos: &'a Infos,
    /// The sessions a bot's row leads to.
    pub of_bots: &'a HashSet<String>,
}

pub fn kept_groups(groups: &[Group], keep: Keep) -> Vec<Group> {
    let mut groups = model::without_bot_sessions(groups, keep.of_bots);
    if let Some(blank) = keep.blank {
        // The blank editor is that thread already. One that is picked, pinned, failed, runs or has children stays.
        let shown = |row: &Row| row.id != blank || row.status != Status::Idle || row.section != Section::Active || row.children > 0 || row.coordinator || keep.picked.contains(&row.id);
        groups.retain_mut(|group| {
            let had = !group.rows.is_empty();
            group.rows.retain(shown);
            !had || !group.rows.is_empty()
        });
    }
    let (scope, hidden) = (&keep.prefs.project_scope, &keep.prefs.hidden_environments);
    if scope.is_empty() && hidden.is_empty() {
        return groups;
    }
    let computer = |row: &Row| keep.infos.get(&row.id).and_then(|info| info.view.host.as_deref()).unwrap_or(LOCAL);
    groups.retain(|group| !matches!(group.kind, Kind::Project { .. }) || scope.is_empty() || scope.contains(&group.title));
    for group in &mut groups {
        group.rows.retain(|row| (scope.is_empty() || scope.contains(&row.project)) && !hidden.iter().any(|hidden| hidden == computer(row)));
    }
    groups
}

fn is_unread(row: &Row, infos: &Infos) -> bool {
    row.status == Status::NeedsYou || infos.get(&row.id).map_or(row.status == Status::Done, |info| info.view.unread)
}

/// The sessions with something new. The open one stays: reading it must not take it from under the pointer.
pub fn unread_groups(groups: &[Group], infos: &Infos, current: Option<&str>) -> Vec<Group> {
    let mut kept = Vec::new();
    for group in groups {
        // A nested row belongs to the last row before it that is not; without that one it stands by itself.
        let mut parent = false;
        let mut rows = Vec::new();
        for row in &group.rows {
            let keeps = current == Some(row.id.as_str()) || is_unread(row, infos);
            if !row.nested {
                parent = keeps;
            }
            if keeps {
                rows.push(Row { nested: row.nested && parent, ..row.clone() });
            }
        }
        if !rows.is_empty() {
            kept.push(Group { rows, ..group.clone() });
        }
    }
    kept
}

pub fn running(groups: &[Group]) -> usize {
    groups.iter().flat_map(|group| &group.rows).filter(|row| runs(row.status)).count()
}

/// Every project, in the scope or not, with the computers its sessions run on; the pinned ones first.
pub fn scope_projects(groups: &[Group], folders: &[ProjectEntry], infos: &Infos) -> Vec<Project> {
    let mut computers: HashMap<&str, BTreeSet<&str>> = HashMap::new();
    let mut projects: BTreeMap<&str, Project> = BTreeMap::new();
    let project = |path: &str, label: &str, scratch, pinned| Project { path: path.into(), label: label.into(), scratch, pinned, computers: Vec::new() };
    for group in groups {
        for row in &group.rows {
            computers.entry(&row.project).or_default().insert(infos.get(&row.id).and_then(|info| info.view.host.as_deref()).unwrap_or(LOCAL));
            projects.entry(&row.project).or_insert_with(|| project(&row.project, &row.project_label, row.monogram.is_none(), false));
        }
        if let Kind::Project { label, monogram, pinned, .. } = &group.kind {
            projects.insert(&group.title, project(&group.title, label, monogram.is_none(), *pinned));
        }
    }
    for folder in folders {
        projects.entry(&folder.path).and_modify(|known| known.pinned = folder.pinned).or_insert_with(|| project(&folder.path, &folder.name, false, folder.pinned));
    }
    let mut projects: Vec<Project> = projects.into_values().collect();
    for project in &mut projects {
        project.computers = computers.get(project.path.as_str()).map_or_else(|| vec![LOCAL.into()], |computers| computers.iter().map(ToString::to_string).collect());
    }
    projects.sort_by_cached_key(|project| (!project.pinned, project.label.to_lowercase()));
    projects
}

/// This computer, then every other one a session runs on or the filter hides.
pub fn computers(infos: &Infos, prefs: &Prefs) -> Vec<String> {
    let others: BTreeSet<&str> = infos.values().filter_map(|info| info.view.host.as_deref()).chain(prefs.hidden_environments.iter().map(String::as_str)).filter(|name| *name != LOCAL).collect();
    std::iter::once(LOCAL).chain(others).map(Into::into).collect()
}

pub fn computer_name(id: &str) -> &str {
    if id == LOCAL { "Local" } else { id }
}

/// The threads of `groups`, for a caller that needs no items.
pub fn index_groups(groups: &[Group], infos: &Infos) -> Rows {
    index(&threads(groups, infos))
}
