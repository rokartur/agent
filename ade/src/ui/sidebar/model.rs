//! What the sidebar lists, apart from how it draws it: ade-core's rows with the state kept beside them, the sections
//! and shelves they fall in, and the flat list the view draws. From T3 Code's `threadList.ts`, over ADE's own rows.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

use ade_core::sidebar::{Group, Kind, Row, Status};
use ade_core::store::Section;
use ade_host::sidebar::views::SessionView;
use ade_host::window::SessionInfo;
use jiff::Timestamp;
use serde_json::Value;

use super::prefs::{Grouping, Prefs, ProjectSort, ThreadGroup, ThreadSort};
use super::snooze::INDEFINITE;

pub const SETTLED_FIRST: usize = 10;
pub const SETTLED_MORE: usize = 25;
const FOLDER_FIRST: usize = 6;
/// This computer, among the names of the others.
pub const LOCAL: &str = "local";
const DAY: i64 = 86_400_000;
/// Later than any time a snooze ends at.
const NEVER: i64 = i64::MAX;

/// What T3 keeps for a thread and ADE's own record has no field for: a session's `sidebar` extension. Times are
/// milliseconds since 1970.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Kept {
    /// When its snooze ends, as it is stored; None for a snooze older than this field.
    pub snoozed_until: Option<String>,
    snoozed_at: Option<i64>,
    pub settled_at: Option<i64>,
    /// It was running when it was settled, so its turn does not reopen it.
    settled_running: bool,
    pub group: Option<String>,
    pub never_settles: bool,
    tags: Vec<String>,
    /// A discarded draft waits out its undo before its session is deleted.
    discarded_at: Option<i64>,
    /// Its snooze ended: the row says Woke until the thread is opened.
    pub woke: bool,
    pub accent: Option<String>,
    pub pull_request: Option<PullRequest>,
    pub terminals: u64,
}

/// The pull request a thread waits for, while rows show it.
#[derive(Clone, Debug, PartialEq)]
pub struct PullRequest {
    pub label: String,
    pub branch: String,
    pub waiting: String,
}

fn millis(value: &Value) -> Option<i64> {
    let text = value.as_str()?;
    if text == INDEFINITE { Some(NEVER) } else { text.parse::<Timestamp>().ok().map(Timestamp::as_millisecond) }
}

impl Kept {
    pub fn read(value: &Value) -> Kept {
        let text = |value: &Value| value.as_str().unwrap_or_default().to_string();
        let review = &value["pullRequestCard"];
        Kept {
            snoozed_until: value.get("snoozedUntil").map(text),
            snoozed_at: millis(&value["snoozedAt"]),
            settled_at: millis(&value["settledAt"]),
            settled_running: value["settledRunning"] == true,
            group: value["group"].as_str().map(Into::into),
            never_settles: value["autoSettle"] == "never",
            tags: value["tags"].as_array().into_iter().flatten().filter_map(|tag| tag.as_str().map(Into::into)).collect(),
            discarded_at: millis(&value["discardedAt"]),
            woke: value["wokeAt"].as_str().is_some_and(|at| !at.is_empty()),
            accent: value["agentAccent"].as_str().map(Into::into),
            pull_request: review["number"].as_u64().filter(|number| *number > 0).map(|number| PullRequest {
                label: Some(text(&review["label"])).filter(|label| !label.is_empty()).unwrap_or_else(|| format!("#{number}")),
                branch: text(&review["branch"]),
                waiting: text(&review["waiting"]),
            }),
            terminals: value["terminalCount"].as_u64().unwrap_or(0),
        }
    }
}

/// A session as `sidebar_views_state` reports it, with the branch its folder is on.
#[derive(Clone, Debug, PartialEq)]
pub struct Info {
    pub view: SessionView,
    pub kept: Kept,
}

pub type Infos = HashMap<String, Rc<Info>>;

pub fn infos(views: &[SessionView], sessions: &[SessionInfo]) -> Infos {
    let mut branches: HashMap<&str, &Option<String>> = sessions.iter().map(|session| (session.id.as_str(), &session.branch)).collect();
    let info = |view: &SessionView| {
        let branch = branches.remove(view.id.as_str()).cloned().flatten();
        (view.id.clone(), Rc::new(Info { kept: Kept::read(&view.sidebar), view: SessionView { branch, ..view.clone() } }))
    };
    views.iter().map(info).collect()
}

/// A row of ade-core with the state kept beside it and the rows it lists under it: a crew, or a session's children.
#[derive(Clone, Debug, PartialEq)]
pub struct Thread {
    pub row: Row,
    /// Unsent and without a prompt yet.
    pub draft: bool,
    /// Of a hidden project, listed only while those show.
    pub hidden: bool,
    pub info: Option<Rc<Info>>,
    pub children: Vec<Rc<Thread>>,
}

impl Thread {
    pub fn id(&self) -> &str {
        &self.row.id
    }

    pub fn kept(&self) -> Option<&Kept> {
        self.info.as_deref().map(|info| &info.kept)
    }

    pub fn group(&self) -> Option<&str> {
        self.kept()?.group.as_deref()
    }

    fn updated(&self) -> i64 {
        self.info.as_ref().map_or(0, |info| info.view.updated as i64)
    }

    fn created(&self) -> i64 {
        self.info.as_ref().map(|info| info.view.created as i64).filter(|at| *at != 0).unwrap_or_else(|| self.updated())
    }

    fn place(&self) -> i64 {
        self.info.as_ref().and_then(|info| info.view.order).unwrap_or(-self.updated())
    }

    pub fn unread(&self) -> bool {
        self.info.as_ref().is_some_and(|info| info.view.unread)
    }

    /// When its snooze ends; one from before that was stored waits for a hand.
    fn wakes_at(&self) -> i64 {
        self.kept().and_then(|kept| kept.snoozed_until.as_deref()).map_or(NEVER, |until| millis(&until.into()).unwrap_or(NEVER))
    }

    /// It and every row under it.
    pub fn each<'a>(self: &'a Rc<Thread>, visit: &mut impl FnMut(&'a Rc<Thread>)) {
        visit(self);
        for child in &self.children {
            child.each(visit);
        }
    }
}

/// A turn runs: the agent works, starts, or waits for the user in the middle of one.
pub fn runs(status: Status) -> bool {
    matches!(status, Status::Working | Status::Starting | Status::NeedsYou)
}

/// What the Working shelf takes: a turn that runs, or a wait for a pull request. One that waits for the user does not
/// work.
fn works(status: Status) -> bool {
    matches!(status, Status::Working | Status::Starting | Status::Waiting)
}

/// It asks for the user or has something new. Done means unread.
fn attention(status: Status) -> bool {
    matches!(status, Status::NeedsYou | Status::Failed | Status::Done)
}

/// The rows of `groups` with their state, each nested one under the row before it.
pub fn threads(groups: &[Group], infos: &Infos) -> Vec<Rc<Thread>> {
    let mut seen = HashSet::new();
    let mut threads: Vec<Thread> = Vec::new();
    for group in groups {
        let first = threads.len();
        for row in &group.rows {
            if !seen.insert(row.id.as_str()) {
                continue;
            }
            let thread = Thread {
                draft: group.kind == Kind::Drafts,
                hidden: matches!(group.kind, Kind::Project { hidden: true, .. }),
                info: infos.get(&row.id).cloned(),
                children: Vec::new(),
                row: row.clone(),
            };
            match threads[first..].last_mut().filter(|_| row.nested) {
                Some(parent) => parent.children.push(Rc::new(thread)),
                None => threads.push(thread),
            }
        }
    }
    threads.into_iter().map(Rc::new).collect()
}

/// `groups` without the bots' sessions under No project, since the bot's own row leads to them. A pinned one stays, as
/// the user put it there, and so does what such a session started and is no bot's own, as a row of its own.
pub fn without_bot_sessions(groups: &[Group], of_bots: &HashSet<String>) -> Vec<Group> {
    let mut out = Vec::new();
    for group in groups {
        // Core gives No project alone no letter.
        if of_bots.is_empty() || !matches!(group.kind, Kind::Project { monogram: None, .. }) {
            out.push(group.clone());
            continue;
        }
        let mut gone = false;
        let mut rows = Vec::new();
        for row in &group.rows {
            if of_bots.contains(&row.id) && row.section != Section::Pinned {
                gone |= !row.nested;
                continue;
            }
            gone &= row.nested;
            rows.push(Row { nested: row.nested && !gone, ..row.clone() });
        }
        if !rows.is_empty() {
            out.push(Group { rows, ..group.clone() });
        }
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Snooze {
    None,
    Asleep,
    Woke,
}

fn snooze_of(thread: &Thread, now: i64) -> Snooze {
    if thread.row.section != Section::Snoozed {
        return Snooze::None;
    }
    let kept = thread.kept();
    if let Some(until) = kept.and_then(|kept| kept.snoozed_until.as_deref())
        && millis(&until.into()).is_none_or(|until| until <= now)
    {
        return Snooze::Woke;
    }
    // A request or a failure since the snooze wakes it; one from before means "ask me later". Without a time nothing
    // tells new from old: an old snooze, or a row just snoozed whose state, read apart from it, is still from before.
    let fresh = kept.and_then(|kept| kept.snoozed_at).is_some_and(|at| thread.updated() > at);
    if attention(thread.row.status) && fresh { Snooze::Woke } else { Snooze::Asleep }
}

/// A turn sent after the settle reopens it.
fn reopened(thread: &Thread) -> bool {
    thread.row.section == Section::Settled && runs(thread.row.status) && thread.kept().is_some_and(|kept| !kept.settled_running && kept.settled_at.is_some_and(|at| thread.updated() > at))
}

/// Where a row is listed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Shelf {
    Drafts,
    Pinned,
    Active,
    Working,
    Snoozed,
    Settled,
    Archived,
    Hidden,
}

impl Shelf {
    /// Its name in the lines' keys and in the end to end tests.
    pub fn name(self) -> &'static str {
        match self {
            Shelf::Drafts => "drafts",
            Shelf::Pinned => "pinned",
            Shelf::Active => "active",
            Shelf::Working => "working",
            Shelf::Snoozed => "snoozed",
            Shelf::Settled => "settled",
            Shelf::Archived => "archived",
            Shelf::Hidden => "hidden",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Shelf::Drafts => "Drafts",
            Shelf::Pinned => "Pinned",
            Shelf::Active => "Active",
            Shelf::Working => "Working",
            Shelf::Snoozed => "Snoozed",
            Shelf::Settled => "Settled",
            Shelf::Archived => "Archived",
            Shelf::Hidden => "Hidden projects",
        }
    }
}

/// Snoozed, then settled, then pinned, then working, else active. `grouped` keeps a thread out of Working: a group
/// stays in place while its members work.
fn shelf_of(thread: &Thread, now: i64, working_shelf: bool, grouped: bool) -> Shelf {
    if snooze_of(thread, now) == Snooze::Asleep {
        Shelf::Snoozed
    } else if thread.row.section == Section::Settled && !reopened(thread) {
        Shelf::Settled
    } else if thread.row.section == Section::Pinned {
        Shelf::Pinned
    } else if working_shelf && !grouped && works(thread.row.status) {
        Shelf::Working
    } else {
        Shelf::Active
    }
}

/// The shelf of a row whatever the Working shelf holds: a folder lists it where it is.
pub fn section_of(thread: &Thread, now: i64) -> Shelf {
    if thread.row.archived { Shelf::Archived } else { shelf_of(thread, now, false, true) }
}

type Rows = Vec<Rc<Thread>>;

#[derive(Debug, Default)]
pub struct Parts {
    pub drafts: Rows,
    pub pinned: Rows,
    pub active: Rows,
    pub working: Rows,
    pub snoozed: Rows,
    pub settled: Rows,
    pub archived: Rows,
    pub hidden: Rows,
    /// Snoozes past their time or woken early, and settled threads a turn reopened: the window stores each.
    pub woke: Vec<String>,
    /// When the next snooze ends.
    pub next_wake: Option<i64>,
    /// Drafts whose undo lasts or was never finished, with when each was discarded: the window deletes it after that.
    pub discarded: Vec<(String, i64)>,
}

fn known_groups(prefs: &Prefs) -> HashMap<&str, &ThreadGroup> {
    let groups = if prefs.groups_enabled { &prefs.groups[..] } else { &[] };
    groups.iter().map(|group| (group.id.as_str(), group)).collect()
}

fn newest(a: &Rc<Thread>, b: &Rc<Thread>) -> std::cmp::Ordering {
    b.updated().cmp(&a.updated())
}

fn by_place(a: &Rc<Thread>, b: &Rc<Thread>) -> std::cmp::Ordering {
    a.place().cmp(&b.place()).then_with(|| newest(a, b))
}

fn sort_threads(rows: &mut Rows, sort: ThreadSort) {
    match sort {
        ThreadSort::CreatedAt => rows.sort_by_key(|row| -row.created()),
        ThreadSort::UpdatedAt => rows.sort_by(newest),
    }
}

pub fn partition(rows: &[Rc<Thread>], prefs: &Prefs, now: i64) -> Parts {
    let known = known_groups(prefs);
    let grouped = |row: &Thread| row.group().is_some_and(|group| known.contains_key(group));
    let working_shelf = prefs.working_shelf && !prefs.boring;
    let mut parts = Parts::default();
    for row in rows {
        if let Some(at) = row.kept().and_then(|kept| kept.discarded_at) {
            parts.discarded.push((row.id().into(), at));
            continue;
        }
        let shelf = if row.row.archived {
            Shelf::Archived
        } else if row.draft {
            Shelf::Drafts
        } else if row.hidden {
            Shelf::Hidden
        } else {
            if snooze_of(row, now) == Snooze::Woke || reopened(row) {
                parts.woke.push(row.id().into());
            }
            shelf_of(row, now, working_shelf, grouped(row))
        };
        let list = match shelf {
            Shelf::Drafts => &mut parts.drafts,
            Shelf::Pinned => &mut parts.pinned,
            Shelf::Active => &mut parts.active,
            Shelf::Working => &mut parts.working,
            Shelf::Snoozed => &mut parts.snoozed,
            Shelf::Settled => &mut parts.settled,
            Shelf::Archived => &mut parts.archived,
            Shelf::Hidden => &mut parts.hidden,
        };
        list.push(row.clone());
    }
    // A pinned member takes its whole group to Pinned. The others follow the pinned ones and hold no place of their
    // own: the group stays where its pinned members are.
    parts.pinned.sort_by(by_place);
    let pinned: HashSet<String> = parts.pinned.iter().filter(|row| grouped(row)).filter_map(|row| row.group().map(Into::into)).collect();
    if !pinned.is_empty() {
        let (mut moved, rest): (Rows, Rows) = std::mem::take(&mut parts.active).into_iter().partition(|row| row.group().is_some_and(|group| pinned.contains(group)));
        moved.sort_by(by_place);
        parts.active = rest;
        parts.pinned.extend(moved);
    }
    if prefs.boring {
        sort_threads(&mut parts.active, prefs.thread_sort);
    } else {
        // What came back from Working or asks for the user is first, the newest on top; the rest keeps its order.
        let (mut asks, mut rest): (Rows, Rows) = std::mem::take(&mut parts.active).into_iter().partition(|row| attention(row.row.status));
        asks.sort_by(newest);
        rest.sort_by(by_place);
        parts.active = asks;
        parts.active.extend(rest);
    }
    parts.working.sort_by(newest);
    parts.snoozed.sort_by(|a, b| a.wakes_at().cmp(&b.wakes_at()).then_with(|| newest(a, b)));
    let settled_at = |row: &Thread| row.kept().and_then(|kept| kept.settled_at).unwrap_or_else(|| row.updated());
    parts.settled.sort_by(|a, b| settled_at(b).cmp(&settled_at(a)).then_with(|| a.id().cmp(b.id())));
    parts.archived.sort_by(newest);
    parts.drafts.sort_by(newest);
    parts.next_wake = parts.snoozed.first().map(|row| row.wakes_at()).filter(|at| *at != NEVER);
    parts
}

/// The wake a thread takes as it joins `group` (BAR-60): while every listed, unsettled member sleeps, one that is
/// awake sleeps until the last of them wakes. A join never hides a request or a failure, and leaves alone a thread
/// that is archived, pinned, settled or asleep itself.
pub fn joined_wake(thread: &Thread, members: &[Rc<Thread>], group: &str, now: i64) -> Option<String> {
    let settled = |thread: &Thread| thread.row.section == Section::Settled && !reopened(thread);
    let stays = thread.group() == Some(group)
        || thread.row.archived
        || thread.draft
        || thread.row.section == Section::Pinned
        || settled(thread)
        || snooze_of(thread, now) == Snooze::Asleep
        || matches!(thread.row.status, Status::NeedsYou | Status::Failed);
    if stays {
        return None;
    }
    // A crew member drawn on its parent's rail is not listed on its own.
    let listed = members.iter().filter(|member| member.id() != thread.id() && member.group() == Some(group) && !member.row.archived && !member.draft && !member.row.nested && !settled(member));
    let mut latest: Option<&Thread> = None;
    for member in listed {
        if snooze_of(member, now) != Snooze::Asleep {
            return None;
        }
        if latest.is_none_or(|last| member.wakes_at() > last.wakes_at()) {
            latest = Some(member);
        }
    }
    latest.map(|member| member.kept().and_then(|kept| kept.snoozed_until.clone()).unwrap_or_else(|| INDEFINITE.into()))
}

/// What a boundary, a line of text with the rows under it, says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Boundary {
    Pinned,
    NeedsYou,
    Groups,
    Idle,
}

impl Boundary {
    pub fn label(self) -> &'static str {
        match self {
            Boundary::Pinned => "Pinned",
            Boundary::NeedsYou => "Needs you",
            Boundary::Groups => "Groups",
            Boundary::Idle => "Idle",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Boundary::Pinned => "pinned",
            Boundary::NeedsYou => "needs-you",
            Boundary::Groups => "groups",
            Boundary::Idle => "active",
        }
    }

    pub fn shelf(self) -> Shelf {
        if self == Boundary::Pinned { Shelf::Pinned } else { Shelf::Active }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct RowItem {
    pub thread: Rc<Thread>,
    pub shelf: Shelf,
    pub depth: usize,
    /// The thread group whose heading it is under.
    pub group: Option<String>,
    /// The project whose folder it is in.
    pub folder: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GroupItem {
    pub group: ThreadGroup,
    pub shelf: Shelf,
    pub rows: Vec<Rc<Thread>>,
    pub urgency: Option<Status>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Folder {
    pub project: String,
    pub label: String,
    /// None for No project.
    pub monogram: Option<String>,
    pub pinned: bool,
    /// A hidden project, listed while those show.
    pub hidden: bool,
    pub collapsed: bool,
    pub count: usize,
    pub urgency: Option<Status>,
}

/// What `Show 6 more` opens.
#[derive(Clone, Debug, PartialEq)]
pub enum More {
    Settled,
    Folder(String),
}

/// One line of the list.
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Row(RowItem),
    /// Under the drafts.
    Divider,
    Boundary {
        is: Boundary,
        count: usize,
    },
    Group(GroupItem),
    Folder(Folder),
    /// A bot that works in the folder's project; the bots' own view draws it.
    Bot {
        id: String,
        project: String,
    },
    More {
        of: More,
        count: usize,
    },
    /// Takes what the list leaves of the height, so that the shelves stand at the bottom.
    Spacer,
    Shelf {
        is: Shelf,
        count: usize,
        expanded: bool,
    },
}

impl Item {
    /// Its name among the others, the same after the list changed.
    pub fn key(&self) -> String {
        match self {
            Item::Row(row) => format!("row:{}", row.thread.id()),
            Item::Divider => "divider:drafts".into(),
            Item::Boundary { is, .. } => format!("boundary:{}", is.name()),
            Item::Group(GroupItem { group, shelf: Shelf::Pinned | Shelf::Active, .. }) => format!("group:{}", group.id),
            Item::Group(GroupItem { group, shelf, .. }) => format!("group:{}@{}", group.id, shelf.name()),
            Item::Folder(folder) => format!("folder:{}", folder.project),
            Item::Bot { id, .. } => format!("bot:{id}"),
            Item::More { of: More::Settled, .. } => "more:settled".into(),
            Item::More { of: More::Folder(project), .. } => format!("more:{project}"),
            Item::Spacer => "spacer".into(),
            Item::Shelf { is, .. } => format!("shelf:{}", is.name()),
        }
    }

    pub fn thread(&self) -> Option<&Rc<Thread>> {
        self.row().map(|row| &row.thread)
    }

    pub fn row(&self) -> Option<&RowItem> {
        if let Item::Row(row) = self { Some(row) } else { None }
    }

    /// The keyboard stops at it.
    pub fn focusable(&self) -> bool {
        !matches!(self, Item::Spacer | Item::Divider | Item::Boundary { .. })
    }
}

/// The repository of a session's folder, the same for every checkout of it, and the folder's place in it.
#[derive(Clone, Debug, PartialEq)]
pub struct Checkout {
    pub key: String,
    pub relative: String,
}

/// The project whose folder lists a session in place of its own. Only for display: a row keeps its project for the
/// commands, the scope and the hand off.
pub type Aliases = HashMap<String, String>;

pub fn repository_folders(groups: &[Group], infos: &Infos, checkouts: &HashMap<String, Checkout>, prefs: &Prefs) -> Aliases {
    let mut members: BTreeMap<(&str, &str), Vec<&Row>> = BTreeMap::new();
    for row in groups.iter().filter(|group| matches!(group.kind, Kind::Project { hidden: false, .. })).flat_map(|group| &group.rows).filter(|row| !row.nested) {
        let Some(checkout) = checkouts.get(&row.id) else { continue };
        let place = match prefs.grouping_overrides.get(&checkout.key).unwrap_or(&prefs.grouping) {
            Grouping::Separate => continue,
            Grouping::Repository => "",
            Grouping::RepositoryPath => &checkout.relative,
        };
        members.entry((&checkout.key, place)).or_default().push(row);
    }
    let here = |row: &&&Row| infos.get(&row.id).is_none_or(|info| info.view.host.is_none());
    let mut aliases = Aliases::new();
    for rows in members.values() {
        let first = rows.iter().find(here).unwrap_or(&rows[0]);
        aliases.extend(rows.iter().filter(|row| row.project != first.project).map(|row| (row.id.clone(), first.project.clone())));
    }
    aliases
}

/// `groups` with the rows of `aliases` moved to the folder that stands for theirs.
fn regrouped(groups: &[Group], aliases: &Aliases) -> Vec<Group> {
    if aliases.is_empty() {
        return groups.to_vec();
    }
    let mut moved: HashMap<&str, Vec<Row>> = HashMap::new();
    let mut kept = Vec::new();
    for group in groups {
        let mut target = None;
        let mut rows = Vec::new();
        for row in &group.rows {
            if !row.nested {
                target = aliases.get(&row.id).filter(|_| matches!(group.kind, Kind::Project { hidden: false, .. }));
            }
            match target {
                Some(target) => moved.entry(target).or_default().push(row.clone()),
                None => rows.push(row.clone()),
            }
        }
        kept.push(rows);
    }
    let folder = |(group, mut rows): (&Group, Vec<Row>)| {
        if matches!(group.kind, Kind::Project { .. }) {
            rows.extend(moved.remove(group.title.as_str()).into_iter().flatten());
            if rows.is_empty() && !group.rows.is_empty() {
                return None;
            }
        }
        Some(Group { rows, ..group.clone() })
    };
    groups.iter().zip(kept).filter_map(folder).collect()
}

/// How the list is asked for, besides the preferences.
#[derive(Clone, Copy)]
pub struct Asked<'a> {
    pub prefs: &'a Prefs,
    pub current: Option<&'a str>,
    pub dragging: bool,
    pub settled: usize,
    pub show_hidden: bool,
    pub show_archived: bool,
    /// Folders that list all their rows and not only the first six.
    pub whole: &'a [String],
    pub aliases: &'a Aliases,
}

/// The most urgent status among `rows`, which a folded group or folder shows in place of its count.
pub fn urgency<'a>(rows: impl IntoIterator<Item = &'a Rc<Thread>>) -> Option<Status> {
    // The statuses are declared from the most urgent; the last two ask for nothing.
    rows.into_iter().map(|row| row.row.status).filter(|status| !matches!(status, Status::Idle | Status::Asleep)).min_by_key(|status| match status {
        Status::Working => 3,
        Status::Starting => 4,
        Status::Waiting => 5,
        status => *status as usize,
    })
}

struct Building<'a> {
    asked: Asked<'a>,
    groups: HashMap<&'a str, &'a ThreadGroup>,
    items: Vec<Item>,
}

impl Building<'_> {
    fn shown(&self, row: &Thread) -> bool {
        let prefs = self.asked.prefs;
        if !prefs.hide_tagged {
            return true;
        }
        let tags = row.kept().map_or(&[][..], |kept| &kept.tags);
        tags.is_empty() || !prefs.hidden_tags.is_empty() && !tags.iter().any(|tag| prefs.hidden_tags.contains(tag))
    }

    fn only_shown(&self, rows: &[Rc<Thread>]) -> Rows {
        rows.iter().filter(|row| self.shown(row)).cloned().collect()
    }

    fn row(&mut self, thread: &Rc<Thread>, shelf: Shelf, depth: usize, group: Option<&str>, folder: Option<&str>) {
        self.items.push(Item::Row(RowItem { thread: thread.clone(), shelf, depth, group: group.map(Into::into), folder: folder.map(Into::into) }));
        for child in &thread.children {
            self.row(child, shelf, depth + 1, group, folder);
        }
    }

    fn is_current(&self, row: &Thread) -> bool {
        self.asked.current == Some(row.id())
    }

    fn section(&mut self, rows: &[Rc<Thread>], shelf: Shelf) {
        let mut done = HashSet::new();
        for row in rows {
            let Some(group) = row.group().and_then(|group| self.groups.get(group)).copied() else {
                self.row(row, shelf, 0, None, None);
                continue;
            };
            if !done.insert(group.id.as_str()) {
                continue;
            }
            let members: Rows = rows.iter().filter(|each| each.group() == Some(&group.id)).cloned().collect();
            self.items.push(Item::Group(GroupItem { group: group.clone(), shelf, urgency: urgency(&members), rows: members.clone() }));
            for member in &members {
                // A folded group keeps the row of the open thread, so that the user sees where they are.
                if !group.collapsed || self.is_current(member) {
                    self.row(member, shelf, 1, Some(&group.id), None);
                }
            }
        }
    }

    /// A shelf with `rows`, a page of its `count`, or folded with the open thread's row alone.
    fn shelf(&mut self, rows: &[Rc<Thread>], count: usize, shelf: Shelf, expanded: bool) {
        self.items.push(Item::Shelf { is: shelf, count, expanded });
        if expanded {
            self.section(rows, shelf);
        } else {
            let current: Rows = rows.iter().filter(|row| self.is_current(row)).cloned().collect();
            self.section(&current, shelf);
        }
    }

    fn spacer(&mut self) {
        if !self.items.contains(&Item::Spacer) {
            self.items.push(Item::Spacer);
        }
    }

    fn folder(&mut self, (mut folder, rows): (Folder, Rows)) {
        let collapsed = folder.collapsed;
        (folder.count, folder.urgency) = (rows.len(), urgency(&rows));
        let project = folder.project.clone();
        self.items.push(Item::Folder(folder));
        let first = if collapsed { 0 } else { FOLDER_FIRST.min(rows.len()) };
        let left = rows[first..].iter().filter(|row| !self.is_current(row)).count();
        let whole = left == 0 || !collapsed && self.asked.whole.contains(&project);
        for (at, row) in rows.iter().enumerate() {
            if whole || at < first || self.is_current(row) {
                self.row(row, Shelf::Active, 0, None, Some(&project));
            }
        }
        if !collapsed && left > 0 {
            self.items.push(Item::More { of: More::Folder(project), count: if whole { 0 } else { left } });
        }
    }
}

/// The inbox: drafts, Pinned, Needs you, Working, Groups and Idle, or with the plain sidebar the projects' folders in their
/// place, then Snoozed and Settled at the bottom. `folders` are the projects core lists, the empty ones too.
pub fn items(parts: &Parts, folders: &[Folder], asked: Asked) -> Vec<Item> {
    let prefs = asked.prefs;
    let mut list = Building { asked, groups: known_groups(prefs), items: Vec::new() };
    let drafts = list.only_shown(&parts.drafts);
    for row in &drafts {
        list.row(row, Shelf::Drafts, 0, None, None);
    }
    if !drafts.is_empty() {
        list.items.push(Item::Divider);
    }
    let [pinned, active, working, snoozed, settled] = [&parts.pinned, &parts.active, &parts.working, &parts.snoozed, &parts.settled].map(|rows| list.only_shown(rows));
    let folders = if prefs.boring { folders_of(&active, folders, asked) } else { Vec::new() };
    if [&pinned, &active, &working, &snoozed, &settled].iter().any(|rows| !rows.is_empty()) || !folders.is_empty() {
        if !pinned.is_empty() || asked.dragging {
            list.items.push(Item::Boundary { is: Boundary::Pinned, count: pinned.len() });
        }
        list.section(&pinned, Shelf::Pinned);
        if prefs.boring {
            for folder in folders {
                list.folder(folder);
            }
        } else {
            inbox(&mut list, active, &working);
        }
        list.items.push(Item::Spacer);
        if !snoozed.is_empty() {
            list.shelf(&snoozed, snoozed.len(), Shelf::Snoozed, prefs.shelves.snoozed);
        }
        let mut page = settled[..asked.settled.min(settled.len())].to_vec();
        page.extend(settled[page.len()..].iter().filter(|row| list.is_current(row)).cloned());
        let left = settled.len() - page.len();
        list.shelf(&page, settled.len(), Shelf::Settled, prefs.shelves.settled);
        if prefs.shelves.settled && left > 0 {
            list.items.push(Item::More { of: More::Settled, count: left.min(SETTLED_MORE) });
        }
    }
    for (shelf, rows, on) in [(Shelf::Hidden, &parts.hidden, asked.show_hidden), (Shelf::Archived, &parts.archived, asked.show_archived)] {
        let rows = list.only_shown(rows);
        if on && !rows.is_empty() {
            list.spacer();
            list.items.push(Item::Shelf { is: shelf, count: rows.len(), expanded: true });
            for row in &rows {
                list.row(row, shelf, 0, None, None);
            }
        }
    }
    list.items
}

fn inbox(list: &mut Building, active: Rows, working: &[Rc<Thread>]) {
    let needs = |row: &Thread| attention(row.row.status) || row.unread();
    // A group stays whole: one member that needs the user takes it to Needs you.
    let urgent: HashSet<&str> = active.iter().filter(|row| needs(row)).filter_map(|row| row.group()).filter(|group| list.groups.contains_key(group)).collect();
    let (needing, calm): (Vec<_>, Vec<_>) = active.iter().cloned().partition(|row| needs(row) || row.group().is_some_and(|group| urgent.contains(group)));
    let (grouped, idle): (Vec<_>, Vec<_>) = calm.into_iter().partition(|row| row.group().is_some_and(|group| list.groups.contains_key(group)));
    if !needing.is_empty() {
        list.items.push(Item::Boundary { is: Boundary::NeedsYou, count: needing.len() });
        list.section(&needing, Shelf::Active);
    }
    if !working.is_empty() {
        list.shelf(working, working.len(), Shelf::Working, list.asked.prefs.shelves.working);
    }
    if !grouped.is_empty() {
        let count = grouped.iter().filter_map(|row| row.group()).collect::<HashSet<_>>().len();
        list.items.push(Item::Boundary { is: Boundary::Groups, count });
        list.section(&grouped, Shelf::Active);
    }
    if !idle.is_empty() || list.asked.dragging {
        list.items.push(Item::Boundary { is: Boundary::Idle, count: idle.len() });
    }
    list.section(&idle, Shelf::Active);
}

/// The plain sidebar's folders of `active`, sorted as the preferences say, pinned ones first.
fn folders_of(active: &[Rc<Thread>], known: &[Folder], asked: Asked) -> Vec<(Folder, Rows)> {
    let prefs = asked.prefs;
    let mut folders: Vec<(Folder, Rows)> = Vec::new();
    let mut at: HashMap<String, usize> = HashMap::new();
    // A pinned project or one in the scope keeps its folder, empty or not, so that it can start a thread.
    for folder in known.iter().filter(|folder| folder.pinned || prefs.project_scope.contains(&folder.project)) {
        at.insert(folder.project.clone(), folders.len());
        folders.push((folder.clone(), Vec::new()));
    }
    for row in active {
        let project = asked.aliases.get(row.id()).unwrap_or(&row.row.project);
        let index = *at.entry(project.clone()).or_insert_with(|| {
            let folder = known.iter().find(|folder| folder.project == *project).cloned().unwrap_or_else(|| Folder {
                project: project.clone(),
                label: row.row.project_label.clone(),
                monogram: row.row.monogram.clone(),
                pinned: false,
                hidden: false,
                collapsed: false,
                count: 0,
                urgency: None,
            });
            folders.push((folder, Vec::new()));
            folders.len() - 1
        });
        folders[index].1.push(row.clone());
    }
    for (folder, rows) in &mut folders {
        folder.collapsed = prefs.collapsed_folders.contains(&folder.project);
        // They are not hidden, whatever core said of an empty one.
        folder.hidden = false;
        sort_threads(rows, prefs.thread_sort);
    }
    folders.sort_by_cached_key(|(folder, rows)| {
        let manual = prefs.project_order.iter().position(|project| *project == folder.project).unwrap_or(usize::MAX);
        let latest = match prefs.project_sort {
            ProjectSort::CreatedAt => rows.iter().map(|row| row.created()).max(),
            _ => rows.iter().map(|row| row.updated()).max(),
        };
        (!folder.pinned, if prefs.project_sort == ProjectSort::Manual { manual } else { 0 }, -latest.unwrap_or(0).max(0), folder.label.to_lowercase())
    });
    folders
}

/// The projects core lists, as folders without rows.
pub fn known_folders(groups: &[Group]) -> Vec<Folder> {
    let folder = |group: &Group| {
        let Kind::Project { label, monogram, pinned, hidden } = &group.kind else { return None };
        Some(Folder { project: group.title.clone(), label: label.clone(), monogram: monogram.clone(), pinned: *pinned, hidden: *hidden, collapsed: false, count: 0, urgency: None })
    };
    groups.iter().filter_map(folder).collect()
}

/// The last part of a path, or the path.
pub fn folder_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).find(|part| !part.is_empty()).unwrap_or(path)
}

/// Group by project: core's projects as folders in core's order, each with every row of its project whatever its
/// section; the drafts on top and the archive last. A project's bots come first in its folder, and a project with bots
/// and no session has a folder too.
pub fn project_items(groups: &[Group], infos: &Infos, bots: &[(String, Vec<String>)], now: i64, asked: Asked) -> Vec<Item> {
    let prefs = asked.prefs;
    let mut list = Building { asked, groups: HashMap::new(), items: Vec::new() };
    let bots_in = |project: &str| bots.iter().find(|(of, _)| of == project).map_or(&[][..], |(_, bots)| bots);
    let listed: HashSet<&str> = groups.iter().map(|group| group.title.as_str()).collect();
    let push_bots = |list: &mut Building, project: &str| list.items.extend(bots_in(project).iter().map(|id| Item::Bot { id: id.clone(), project: project.into() }));
    let push_others = |list: &mut Building| {
        for (project, bots) in bots {
            if listed.contains(project.as_str()) || !prefs.project_scope.is_empty() && !prefs.project_scope.contains(project) {
                continue;
            }
            let label = folder_name(project);
            let collapsed = prefs.collapsed_folders.contains(project);
            list.items.push(Item::Folder(Folder {
                project: project.clone(),
                label: label.into(),
                monogram: label.chars().next().map(|letter| letter.to_uppercase().collect()),
                pinned: false,
                hidden: false,
                collapsed,
                count: bots.len(),
                urgency: None,
            }));
            if !collapsed {
                push_bots(list, project);
            }
        }
    };
    let mut others = false;
    for group in regrouped(groups, asked.aliases) {
        // A discarded draft waits out its undo unseen, as in the inbox.
        let mut rows = threads(std::slice::from_ref(&group), infos);
        rows.retain(|row| row.kept().is_none_or(|kept| kept.discarded_at.is_none()));
        match &group.kind {
            Kind::Drafts => {
                for row in &rows {
                    list.row(row, Shelf::Drafts, 0, None, None);
                }
                if !rows.is_empty() {
                    list.items.push(Item::Divider);
                }
            }
            Kind::Project { label, monogram, pinned, hidden } => {
                let project = &group.title;
                let collapsed = prefs.collapsed_folders.contains(project);
                let mut all = Vec::new();
                rows.iter().for_each(|row| row.each(&mut |row| all.push(row)));
                list.items.push(Item::Folder(Folder {
                    project: project.clone(),
                    label: label.clone(),
                    monogram: monogram.clone(),
                    pinned: *pinned,
                    hidden: *hidden,
                    collapsed,
                    count: group.rows.len() + bots_in(project).len(),
                    urgency: urgency(all.iter().copied()),
                }));
                if !collapsed {
                    push_bots(&mut list, project);
                    for row in &rows {
                        list.row(row, section_of(row, now), 0, None, Some(project));
                    }
                    continue;
                }
                // A folded folder keeps the row of the open thread, so that the user sees where they are.
                let current = rows.iter().find_map(|row| {
                    let child = row.children.iter().find(|child| list.is_current(child)).map(|child| (child, 1));
                    if list.is_current(row) { Some((row, 0)) } else { child }
                });
                if let Some((row, depth)) = current {
                    list.items.push(Item::Row(RowItem { thread: row.clone(), shelf: section_of(row, now), depth, group: None, folder: Some(project.clone()) }));
                }
            }
            Kind::Archived => {
                others = true;
                push_others(&mut list);
                list.spacer();
                list.items.push(Item::Shelf { is: Shelf::Archived, count: group.rows.len(), expanded: true });
                for row in &rows {
                    list.row(row, Shelf::Archived, 0, None, None);
                }
            }
            Kind::Section { .. } => {
                for row in &rows {
                    list.row(row, section_of(row, now), 0, None, None);
                }
            }
        }
    }
    if !others {
        push_others(&mut list);
    }
    list.items
}

/// The item Up or Down moves the keyboard to from `at`, which is `at` at an end.
pub fn move_focus(items: &[Item], at: usize, down: bool) -> usize {
    let found = if down { (at + 1..items.len()).find(|next| items[*next].focusable()) } else { (0..at).rev().find(|next| items[*next].focusable()) };
    found.unwrap_or(at)
}

/// Where the keyboard was in the list: the item, the row it is nested under, and its place among those that take it.
#[derive(Clone, Debug, PartialEq)]
pub struct Stood {
    pub key: String,
    parent: Option<String>,
    place: usize,
}

impl Stood {
    pub fn at(items: &[Item], at: usize) -> Option<Stood> {
        let item = items.get(at)?;
        let parent = item.row().filter(|row| row.depth > 0).and_then(|row| items[..at].iter().rfind(|above| above.row().is_some_and(|above| above.depth < row.depth)));
        Some(Stood { key: item.key(), parent: parent.map(Item::key), place: items[..at].iter().filter(|item| item.focusable()).count() })
    }

    /// Where it goes once the list changed under it (BAR-44): the same item where it is still listed, else the row it
    /// was nested under, else what is in its place now, the last one past the end.
    pub fn after(&self, items: &[Item]) -> Option<usize> {
        let find = |key: &str| items.iter().position(|item| item.key() == key);
        find(&self.key).or_else(|| find(self.parent.as_deref()?)).or_else(|| {
            let order: Vec<usize> = (0..items.len()).filter(|at| items[*at].focusable()).collect();
            order.get(self.place).or(order.last()).copied()
        })
    }
}

/// The threads the next and previous keys walk, in the list's order. A
/// folded group, shelf or folder gives only the open thread, whose row it keeps.
pub fn traversal(items: &[Item]) -> Vec<String> {
    items.iter().filter_map(Item::row).map(|row| row.thread.id().to_string()).collect()
}

/// The row the open thread stands at: its own, else the nearest listed thread it was started from, as a coordinator
/// stands for its folded crew; the thread itself when none is.
pub fn listed_ancestor(order: &[String], current: &str, parent_of: impl Fn(&str) -> Option<String>) -> String {
    let mut seen = HashSet::new();
    let mut id = Some(current.to_string());
    while let Some(at) = id.filter(|id| !id.is_empty() && !seen.contains(id)) {
        if order.contains(&at) {
            return at;
        }
        id = parent_of(&at);
        seen.insert(at);
    }
    current.into()
}

/// The thread after `current` in `order`, or before it, round from one end to the other. From a thread `order` leaves
/// out it is the first, or the last going back; the only listed thread has none.
pub fn adjacent<'a>(order: &'a [String], current: Option<&str>, forward: bool) -> Option<&'a String> {
    let Some(at) = order.iter().position(|id| Some(id.as_str()) == current) else {
        return if forward { order.first() } else { order.last() };
    };
    let count = order.len();
    (count > 1).then(|| &order[(at + if forward { 1 } else { count - 1 }) % count])
}

/// What a drop does.
#[derive(Clone, Debug, PartialEq)]
pub enum Drop {
    /// Above `target`; `ungroup` takes it out of its group, as it lands among the loose rows.
    Reorder {
        target: String,
        section: Section,
        ungroup: bool,
    },
    File(Section),
    Move {
        project: String,
    },
    MoveFolder {
        order: Vec<String>,
    },
    /// Into `group`, above `target` where it lands on an active member.
    Join {
        group: String,
        target: Option<String>,
    },
    Ungroup,
    /// A group's heading: `members`, in their order, above `target`; in Pinned only its pinned members move.
    MoveGroup {
        group: String,
        target: String,
        section: Section,
        members: Vec<String>,
    },
}

/// What is dragged in the list.
#[derive(Clone, Debug, PartialEq)]
pub enum Dragged {
    Thread(String),
    Group(String),
    Folder(String),
}

fn inbox_section(shelf: Shelf) -> Option<Section> {
    match shelf {
        Shelf::Pinned => Some(Section::Pinned),
        Shelf::Active => Some(Section::Active),
        _ => None,
    }
}

/// What dropping `dragged` on the item `on` does; None where it changes nothing.
pub fn drop_on(items: &[Item], dragged: &Dragged, on: usize) -> Option<Drop> {
    let landing = items.get(on)?;
    let id = match dragged {
        Dragged::Folder(project) => return folder_drop(items, project, landing),
        Dragged::Group(group) => return group_drop(items, group, on),
        Dragged::Thread(id) => id,
    };
    let from = items.iter().filter_map(Item::row).find(|row| row.thread.id() == id);
    let from_shelf = from.map(|from| from.shelf);
    match landing {
        Item::Row(row) => {
            if row.thread.id() == id {
                return None;
            }
            let project = &row.thread.row.project;
            if row.folder.is_some() && from.is_none_or(|from| from.thread.row.project != *project) {
                return Some(Drop::Move { project: project.clone() });
            }
            if let Some(group) = row.group.as_ref().filter(|group| from.is_some_and(|from| from.group.as_ref() != Some(group))) {
                let target = (row.shelf == Shelf::Active).then(|| row.thread.id().into());
                return Some(Drop::Join { group: group.clone(), target });
            }
            if let Some(section) = inbox_section(row.shelf) {
                let own = from.and_then(|from| from.group.as_ref());
                // Right under a row of its own group it stays a member; among the loose rows it leaves.
                let above = || items[..on].iter().rev().find(|item| item.thread().is_none_or(|thread| thread.id() != id));
                let stays = own.is_none() || row.group.as_ref() == own || above().and_then(Item::row).is_some_and(|above| above.group.as_ref() == own);
                return Some(Drop::Reorder { target: row.thread.id().into(), section, ungroup: !stays });
            }
            (row.shelf == Shelf::Settled && from_shelf != Some(Shelf::Settled)).then_some(Drop::File(Section::Settled))
        }
        Item::Boundary { is: Boundary::Idle, .. } if from.is_some_and(|from| from.group.is_some() && from.shelf == Shelf::Active) => Some(Drop::Ungroup),
        Item::Boundary { is, .. } => (from_shelf != Some(is.shelf())).then(|| inbox_section(is.shelf()).map(Drop::File)).flatten(),
        Item::Shelf { is: Shelf::Settled, .. } => (from_shelf != Some(Shelf::Settled)).then_some(Drop::File(Section::Settled)),
        Item::Folder(folder) => from.is_none_or(|from| from.thread.row.project != folder.project).then(|| Drop::Move { project: folder.project.clone() }),
        Item::Group(group) => from.is_none_or(|from| from.group.as_ref() != Some(&group.group.id)).then(|| Drop::Join { group: group.group.id.clone(), target: None }),
        _ => None,
    }
}

/// Whether what lands on the item goes above it, where a gap opens, or into it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Landing {
    Above,
    Into,
}

/// How a drag of the threads `ids`, or of a heading, lands on the item `on`; None where it changes nothing.
pub fn landing(items: &[Item], dragged: &Dragged, ids: &[String], on: usize) -> Option<Landing> {
    let onto = items.get(on)?;
    // On one of the dragged rows nothing moves.
    if onto.thread().is_some_and(|thread| ids.iter().any(|id| id == thread.id())) {
        return None;
    }
    match drop_on(items, dragged, on)? {
        // The dialog of a move asks about one thread's folder.
        Drop::Move { .. } if ids.len() > 1 => None,
        // Above the whole of the other group and not above the member the pointer is on.
        Drop::MoveGroup { .. } if onto.row().is_some_and(|row| row.group.is_some()) => Some(Landing::Into),
        Drop::MoveGroup { .. } | Drop::Reorder { .. } | Drop::Join { target: Some(_), .. } => Some(Landing::Above),
        _ => Some(Landing::Into),
    }
}

fn folder_drop(items: &[Item], project: &str, landing: &Item) -> Option<Drop> {
    let folder = |item: &Item| if let Item::Folder(folder) = item { Some(folder.clone()).filter(|folder| !folder.hidden) } else { None };
    let folders: Vec<Folder> = items.iter().filter_map(folder).collect();
    let landing = folder(landing)?;
    let place = |project: &str| folders.iter().position(|folder| folder.project == project);
    let (start, end) = (place(project)?, place(&landing.project)?);
    if start == end || folders[start].pinned != landing.pinned {
        return None;
    }
    let mut order: Vec<String> = folders.into_iter().map(|folder| folder.project).collect();
    let moved = order.remove(start);
    order.insert(end, moved);
    Some(Drop::MoveFolder { order })
}

/// The heading and its members move as one block above the row it lands on, never out of Pinned or Active. On another
/// group it goes above that group's heading and not into it; onto itself, just under its own block or on Active's loose
/// rows, listed apart, nothing moves.
fn group_drop(items: &[Item], group: &str, on: usize) -> Option<Drop> {
    let heading = items.iter().find_map(|item| match item {
        Item::Group(heading) if heading.group.id == group && inbox_section(heading.shelf).is_some() => Some(heading),
        _ => None,
    })?;
    let section = inbox_section(heading.shelf)?;
    let other = match &items[on] {
        Item::Group(landing) => Some(&landing.group.id),
        Item::Row(landing) => landing.group.as_ref(),
        _ => return None,
    };
    let at = match other {
        Some(other) if other == group => return None,
        Some(_) => items.iter().position(|item| item.row().is_some_and(|row| row.group.as_ref() == other && row.shelf == heading.shelf))?,
        None if section == Section::Active => return None,
        None => on,
    };
    let target = items[at].row().filter(|row| row.shelf == heading.shelf)?;
    if at > 0 && items[at - 1].row().is_some_and(|above| above.group.as_deref() == Some(group)) {
        return None;
    }
    // The members of a pinned group that are not pinned follow the others and hold no place to write.
    let members = heading.rows.iter().filter(|row| section != Section::Pinned || row.row.section == Section::Pinned).map(|row| row.id().into()).collect();
    Some(Drop::MoveGroup { group: group.into(), target: target.thread.id().into(), section, members })
}

/// The drops, each member with the row it goes above, that put a group's members in their order above `target`. Core
/// files a drop just above its target, so the last goes first and each other one above the one after it.
pub fn group_moves(members: &[String], target: &str) -> Vec<(String, String)> {
    let mut below = target.to_string();
    members.iter().rev().map(|member| (member.clone(), std::mem::replace(&mut below, member.clone()))).collect()
}

/// A press on Settle, Un-settle or Wake that moves over more rows picks them all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sweep {
    Settle,
    Unsettle,
    Wake,
}

impl Sweep {
    /// Settle takes the threads still in the inbox, the others their own shelf.
    pub fn takes(self, row: &RowItem) -> bool {
        !row.thread.row.archived
            && match self {
                Sweep::Settle => !matches!(row.shelf, Shelf::Settled | Shelf::Snoozed | Shelf::Drafts),
                Sweep::Unsettle => row.shelf == Shelf::Settled,
                Sweep::Wake => row.shelf == Shelf::Snoozed,
            }
    }
}

/// The rows from where a sweep began to where it is, in the list's order.
pub fn sweep_range<'a>(order: &'a [String], start: &str, end: &str) -> &'a [String] {
    let place = |id: &str| order.iter().position(|each| each == id);
    let Some(from) = place(start) else { return &[] };
    let to = place(end).unwrap_or(from);
    &order[from.min(to)..=from.max(to)]
}

/// Turns one row, or with `range` goes on from the last picked one, in the list's order. The open thread counts as
/// picked before the first.
pub fn pick(picked: &[String], current: Option<&str>, order: &[String], id: &str, range: bool) -> Vec<String> {
    let mut next = match current {
        Some(current) if picked.is_empty() && current != id && order.iter().any(|each| each == current) => vec![current.to_string()],
        _ => picked.to_vec(),
    };
    let place = |id: &String| order.iter().position(|each| each == id);
    if range && let Some((from, to)) = next.last().and_then(place).zip(place(&id.to_string())) {
        let more: Vec<String> = order[from.min(to)..=from.max(to)].iter().filter(|row| !next.contains(row)).cloned().collect();
        next.extend(more);
    } else if next.iter().any(|row| row == id) {
        next.retain(|row| row != id);
    } else {
        next.push(id.into());
    }
    next
}

/// Neither rule settles a thread that runs, waits, or was told never to.
pub fn may_settle(thread: &Thread) -> bool {
    !thread.row.archived
        && !thread.draft
        && thread.row.section == Section::Active
        && !runs(thread.row.status)
        && thread.row.status != Status::Waiting
        && thread.kept().is_some_and(|kept| !kept.never_settles)
}

pub fn pull_requests(thread: &Thread) -> Vec<u64> {
    thread.info.iter().flat_map(|info| &info.view.links).filter(|(kind, _)| kind == "pr").map(|(_, number)| *number).collect()
}

/// The idle threads to settle now. Their age counts from the first run on this device at the earliest, so that an
/// update settles no old thread at once; a thread whose pull requests are all in `closed` is settled whatever its age.
pub fn auto_settle<'a>(rows: impl IntoIterator<Item = &'a Rc<Thread>>, prefs: &Prefs, now: i64, since: i64, closed: &HashSet<String>) -> Vec<String> {
    let settles = |row: &Thread| {
        let linked = !pull_requests(row).is_empty();
        if linked && prefs.auto_settle_on_merge && closed.contains(row.id()) {
            return true;
        }
        let old = prefs.auto_settle_days.is_some_and(|days| row.updated().max(since) < now - i64::from(days) * DAY);
        row.updated() > 0 && old && !(prefs.auto_settle_keep_pull_requests && linked)
    };
    rows.into_iter().filter(|row| may_settle(row) && settles(row)).map(|row| row.id().into()).collect()
}

/// Whether every pull request in `numbers` is closed or merged. `read` holds those whose state could be read: one that
/// is missing says nothing.
pub fn all_closed(numbers: &[u64], read: &[(u64, String)]) -> bool {
    let closed = |number: &u64| read.iter().any(|(read, state)| read == number && ["closed", "merged"].contains(&state.to_lowercase().as_str()));
    !numbers.is_empty() && numbers.iter().all(closed)
}

#[cfg(test)]
#[path = "model_tests.rs"]
pub mod tests;
