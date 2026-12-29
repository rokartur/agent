//! The sidebar's preferences on this device, kept under `sidebar` in `settings.json` by T3 Code's own names. They are
//! read tolerantly, a value of the wrong type or out of range takes its default, and each is written alone under its
//! key, so what another build keeps there stays.

use std::collections::BTreeMap;

use gpui_kit::App;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::snooze::{self, Preset};
use crate::ui::data;
use crate::{host, query};

pub mod key {
    pub const PULL_REQUEST_CARDS: &str = "pullRequestCards";
    pub const WORKING_SHELF: &str = "sidebarWorkingShelfEnabled";
    pub const BORING: &str = "boringSidebarEnabled";
    pub const MULTILINE: &str = "boringSidebarMultilineRows";
    pub const GROUPS_ENABLED: &str = "threadGroupsEnabled";
    pub const GROUP_TINT: &str = "sidebarThreadGroupTint";
    pub const CONFIRM_UNPIN: &str = "confirmThreadUnpin";
    pub const CONFIRM_ARCHIVE: &str = "confirmThreadArchive";
    pub const CONFIRM_DELETE: &str = "confirmThreadDelete";
    pub const SNOOZE_PRESETS: &str = "snoozePresets";
    pub const AUTO_SETTLE_DAYS: &str = "sidebarAutoSettleAfterDays";
    pub const AUTO_SETTLE_ON_MERGE: &str = "sidebarAutoSettleOnMerge";
    pub const AUTO_SETTLE_KEEP_PULL_REQUESTS: &str = "sidebarAutoSettleKeepPullRequests";
    pub const PROJECT_SORT: &str = "sidebarProjectSortOrder";
    pub const THREAD_SORT: &str = "sidebarThreadSortOrder";
    pub const GROUPING: &str = "sidebarProjectGroupingMode";
    pub const GROUPING_OVERRIDES: &str = "sidebarProjectGroupingOverrides";
    pub const ROW_LAYOUT: &str = "sidebarRowLayout";
    pub const HIDDEN_TAGS: &str = "hiddenThreadTags";
    pub const HIDE_TAGGED: &str = "hideTaggedThreads";
    pub const HIDDEN_NAVIGATION: &str = "hiddenNavigationEntries";
    pub const PROJECT_SCOPE: &str = "projectScope";
    pub const REMEMBERED_SCOPE: &str = "rememberedProjectScope";
    pub const SPACES: &str = "projectSpaces";
    pub const HIDDEN_ENVIRONMENTS: &str = "hiddenEnvironments";
    pub const SHELVES: &str = "shelvesExpanded";
    pub const COLLAPSED_FOLDERS: &str = "collapsedProjectFolders";
    pub const PROJECT_ORDER: &str = "projectOrder";
    pub const GROUPS: &str = "threadGroups";
    pub const PROJECT_ICONS: &str = "projectIcons";
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectSort {
    #[default]
    UpdatedAt,
    CreatedAt,
    Manual,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThreadSort {
    #[default]
    UpdatedAt,
    CreatedAt,
}

/// Which checkouts share a folder in Group by project.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Grouping {
    #[default]
    Repository,
    RepositoryPath,
    Separate,
}

/// An entry of the footer that can be turned off; Settings cannot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Entry {
    PullRequests,
    Issues,
    Usage,
}

pub const ENTRIES: [Entry; 3] = [Entry::PullRequests, Entry::Issues, Entry::Usage];

impl Entry {
    pub fn label(self) -> &'static str {
        match self {
            Entry::PullRequests => "Pull requests",
            Entry::Issues => "Issues",
            Entry::Usage => "Usage",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ThreadGroup {
    pub id: String,
    pub name: String,
    pub icon: Option<String>,
    pub color: Option<String>,
    pub collapsed: bool,
    /// What another build keeps with it.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A named set of projects the sidebar can be narrowed to in one click.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Space {
    pub name: String,
    pub projects: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Shelves {
    pub working: bool,
    pub snoozed: bool,
    pub settled: bool,
}

/// An item's line, or a line's items: the first desktop builds stored the first form.
pub type StoredLayout = Map<String, Value>;

#[derive(Clone, Debug, PartialEq)]
pub struct Prefs {
    pub pull_request_cards: bool,
    pub working_shelf: bool,
    pub boring: bool,
    pub multiline: bool,
    pub groups_enabled: bool,
    pub group_tint: bool,
    pub confirm_unpin: bool,
    pub confirm_archive: bool,
    pub confirm_delete: bool,
    pub snooze_presets: Vec<Preset>,
    /// None never settles a thread for its age.
    pub auto_settle_days: Option<u32>,
    pub auto_settle_on_merge: bool,
    pub auto_settle_keep_pull_requests: bool,
    pub project_sort: ProjectSort,
    pub thread_sort: ThreadSort,
    pub grouping: Grouping,
    pub grouping_overrides: BTreeMap<String, Grouping>,
    pub row_layout: StoredLayout,
    pub hidden_tags: Vec<String>,
    pub hide_tagged: bool,
    pub hidden_navigation: Vec<Entry>,
    pub project_scope: Vec<String>,
    pub remembered_scope: Vec<String>,
    pub spaces: Vec<Space>,
    pub hidden_environments: Vec<String>,
    pub shelves: Shelves,
    pub collapsed_folders: Vec<String>,
    pub project_order: Vec<String>,
    pub groups: Vec<ThreadGroup>,
    /// A project's icon by its directory: an emoji, a monogram, a glyph's name or an image's path.
    pub project_icons: BTreeMap<String, String>,
}

impl Default for Prefs {
    fn default() -> Prefs {
        Prefs::read(&Value::Null)
    }
}

fn strings(value: &Value) -> Option<Vec<String>> {
    Some(value.as_array()?.iter().filter_map(|item| item.as_str().map(str::to_string)).collect())
}

fn choice<T: for<'a> Deserialize<'a>>(value: &Value) -> Option<T> {
    T::deserialize(value).ok()
}

fn groups(value: &Value) -> Option<Vec<ThreadGroup>> {
    let group = |item: &Value| {
        let mut extra = item.as_object()?.clone();
        let mut take = |key: &str| extra.remove(key).unwrap_or_default();
        let (Value::String(id), Value::String(name)) = (take("id"), take("name")) else { return None };
        let (icon, color, collapsed) = (take("icon"), take("color"), take("collapsed") == true);
        (!name.trim().is_empty()).then(|| ThreadGroup { id, name, icon: icon.as_str().map(Into::into), color: color.as_str().map(Into::into), collapsed, extra })
    };
    Some(value.as_array()?.iter().filter_map(group).collect())
}

fn spaces(value: &Value) -> Option<Vec<Space>> {
    let space = |item: &Value| {
        let (name, projects) = (item["name"].as_str()?, strings(&item["projects"])?);
        (!name.trim().is_empty() && !projects.is_empty()).then(|| Space { name: name.into(), projects })
    };
    Some(value.as_array()?.iter().filter_map(space).collect())
}

fn shelves(value: &Value) -> Shelves {
    Shelves { working: value["working"] != false, snoozed: value["snoozed"] == true, settled: value["settled"] == true }
}

impl Prefs {
    /// What `raw`, the device's `sidebar` object, says.
    pub fn read(raw: &Value) -> Prefs {
        let flag = |key: &str, default: bool| raw[key].as_bool().unwrap_or(default);
        let list = |key: &str| strings(&raw[key]).unwrap_or_default();
        Prefs {
            pull_request_cards: flag(key::PULL_REQUEST_CARDS, false),
            working_shelf: flag(key::WORKING_SHELF, true),
            boring: flag(key::BORING, false),
            multiline: flag(key::MULTILINE, false),
            groups_enabled: flag(key::GROUPS_ENABLED, false),
            group_tint: flag(key::GROUP_TINT, false),
            confirm_unpin: flag(key::CONFIRM_UNPIN, false),
            confirm_archive: flag(key::CONFIRM_ARCHIVE, false),
            confirm_delete: flag(key::CONFIRM_DELETE, true),
            snooze_presets: choice::<Vec<Preset>>(&raw[key::SNOOZE_PRESETS]).filter(|presets| snooze::validate(presets).is_none()).unwrap_or_else(snooze::defaults),
            auto_settle_days: match raw.get(key::AUTO_SETTLE_DAYS) {
                Some(Value::Null) => None,
                value => value.and_then(Value::as_f64).filter(|days| days.fract() == 0. && (1. ..=90.).contains(days)).map_or(Some(7), |days| Some(days as u32)),
            },
            auto_settle_on_merge: flag(key::AUTO_SETTLE_ON_MERGE, true),
            auto_settle_keep_pull_requests: flag(key::AUTO_SETTLE_KEEP_PULL_REQUESTS, false),
            project_sort: choice(&raw[key::PROJECT_SORT]).unwrap_or_default(),
            thread_sort: choice(&raw[key::THREAD_SORT]).unwrap_or_default(),
            grouping: choice(&raw[key::GROUPING]).unwrap_or_default(),
            grouping_overrides: raw[key::GROUPING_OVERRIDES].as_object().into_iter().flatten().filter_map(|(key, value)| Some((key.clone(), choice(value)?))).collect(),
            row_layout: raw[key::ROW_LAYOUT]
                .as_object()
                .into_iter()
                .flatten()
                .filter_map(|(line, value)| Some((line.clone(), if value.is_string() { value.clone() } else { strings(value)?.into() })))
                .collect(),
            hidden_tags: list(key::HIDDEN_TAGS),
            hide_tagged: flag(key::HIDE_TAGGED, false),
            hidden_navigation: raw[key::HIDDEN_NAVIGATION].as_array().into_iter().flatten().filter_map(choice).collect(),
            project_scope: list(key::PROJECT_SCOPE),
            remembered_scope: list(key::REMEMBERED_SCOPE),
            spaces: spaces(&raw[key::SPACES]).unwrap_or_default(),
            hidden_environments: list(key::HIDDEN_ENVIRONMENTS),
            shelves: shelves(&raw[key::SHELVES]),
            collapsed_folders: list(key::COLLAPSED_FOLDERS),
            project_order: list(key::PROJECT_ORDER),
            groups: groups(&raw[key::GROUPS]).unwrap_or_default(),
            project_icons: raw[key::PROJECT_ICONS].as_object().into_iter().flatten().filter_map(|(project, icon)| Some((project.clone(), icon.as_str()?.to_string()))).collect(),
        }
    }

    /// The footer's entries after Settings.
    pub fn navigation(&self) -> impl Iterator<Item = Entry> + '_ {
        ENTRIES.into_iter().filter(|entry| !self.hidden_navigation.contains(entry))
    }

    pub fn navigation_summary(&self) -> String {
        format!("{} of {} on", self.navigation().count(), ENTRIES.len())
    }

    /// Lists the sessions of every computer but `hidden`. Hiding the last shown computer of every project in the scope
    /// widens the list to all projects and remembers the scope; showing one of its computers again brings the scope
    /// back. Answers what to store.
    pub fn hide_environments(&self, hidden: &[String], computers: &BTreeMap<String, Vec<String>>) -> Vec<(&'static str, Value)> {
        let visible = |project: &String| match computers.get(project) {
            Some(computers) => computers.iter().any(|computer| !hidden.contains(computer)),
            None => !hidden.iter().any(|hidden| hidden == super::model::LOCAL),
        };
        let mut changes = vec![(key::HIDDEN_ENVIRONMENTS, json!(hidden))];
        if !self.project_scope.is_empty() && !self.project_scope.iter().any(visible) {
            changes.extend([(key::PROJECT_SCOPE, json!([])), (key::REMEMBERED_SCOPE, json!(self.project_scope))]);
        } else if self.project_scope.is_empty() && self.remembered_scope.iter().any(visible) {
            changes.extend([(key::PROJECT_SCOPE, json!(self.remembered_scope)), (key::REMEMBERED_SCOPE, json!([]))]);
        }
        changes
    }
}

/// The space whose projects are exactly the scope, in any order.
pub fn active_space<'a>(spaces: &'a [Space], scope: &[String]) -> Option<&'a Space> {
    spaces.iter().find(|space| space.projects.len() == scope.len() && space.projects.iter().all(|project| scope.contains(project)))
}

/// Saves the scope under `name`. A name in use, in any case, keeps its place and takes the new projects.
pub fn save_space(spaces: &[Space], name: &str, projects: &[String]) -> Vec<Space> {
    let mut spaces = spaces.to_vec();
    let space = Space { name: name.trim().into(), projects: projects.to_vec() };
    if space.name.is_empty() || projects.is_empty() {
        return spaces;
    }
    match spaces.iter_mut().find(|each| each.name.to_lowercase() == space.name.to_lowercase()) {
        Some(same) => *same = space,
        None => spaces.push(space),
    }
    spaces
}

/// The preferences as they are now, or the defaults until they are read.
pub fn prefs(cx: &mut App) -> Prefs {
    data::views(cx).data(cx).map_or_else(Prefs::default, |views| Prefs::read(&views.prefs))
}

/// The group a session is in, None while thread groups are off.
pub fn group_of(session: &str, cx: &mut App) -> Option<ThreadGroup> {
    let views = data::views(cx).data(cx)?.clone();
    let view = views.sessions.iter().find(|view| view.id == session)?;
    let id = view.sidebar["group"].as_str()?;
    let prefs = Prefs::read(&views.prefs);
    prefs.groups.into_iter().find(|group| prefs.groups_enabled && group.id == id)
}

/// Writes one preference. Every window shows it before the file has it, and reads the file again after.
pub fn set(key: &'static str, value: impl Serialize, cx: &mut App) {
    set_all([(key, json!(value))], cx).detach();
}

/// Writes several in their order; the task ends with the first error.
pub fn set_all(changes: impl IntoIterator<Item = (&'static str, Value)>, cx: &mut App) -> gpui_kit::Task<Result<(), String>> {
    let changes: Vec<_> = changes.into_iter().collect();
    if let Some(views) = data::views(cx).data(cx) {
        let mut next = views.as_ref().clone();
        for (key, value) in &changes {
            next.prefs[*key] = value.clone();
        }
        query::set(data::VIEWS, next, cx);
    }
    let saved = host::blocking(
        move |app| {
            for (key, value) in changes {
                ade_host::sidebar::views::sidebar_views_set_pref(app.state(), key.into(), value)?;
            }
            Ok(())
        },
        cx,
    );
    cx.spawn(async move |cx| {
        let saved = saved.await;
        cx.update(|cx| query::invalidate(data::VIEWS, cx));
        saved
    })
}
