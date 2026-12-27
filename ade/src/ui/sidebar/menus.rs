//! What the menus of the sidebar offer, apart from what each entry does: a thread's, from its row and from its title, a
//! draft's, a project's and a thread group's. From T3 Code's `threadActionMenu.logic.ts`, with ADE's own entries.

use super::model::Shelf;
use super::snooze::Resolved;

/// What an entry does, or the submenu it opens.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Find,
    PopOut,
    NewOnBranch,
    Pin,
    Unpin,
    Settle,
    Unsettle,
    Snoozes,
    /// A preset by its id, read again as the entry runs.
    Snooze(String),
    CustomSnooze,
    Wake,
    DismissWoke,
    MarkRead,
    MarkUnread,
    Rename,
    RegenerateTitle,
    ForceStop,
    Organize,
    Groups,
    /// Asks for the group, or for a new one.
    ChooseGroup,
    Join(String),
    Ungroup,
    AutoSettles,
    AutoSettle(bool),
    MoveWorkspace,
    TurnIntoProject,
    HandOffs,
    HandOff,
    GiveToBot,
    OpenInLane,
    CopyLink,
    Copies,
    CopyId,
    CopyBranch,
    CopyPath,
    Archive,
    Unarchive,
    Delete,
    Discard,
    ProjectSettings,
    NewSession,
    NewWorktreeSession,
    NewBot,
    PinProject(bool),
    SleepProject,
    HideProject(bool),
    /// In this project, or in the only one.
    NewInGroup(Option<String>),
    EditGroup,
    DissolveGroup,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub act: Act,
    pub label: String,
    /// The time of a snooze, or the keys that do the same.
    pub detail: Option<String>,
    pub disabled: bool,
    pub danger: bool,
    pub separated: bool,
    pub checked: Option<bool>,
    pub children: Vec<Node>,
}

fn node(act: Act, label: impl Into<String>) -> Node {
    Node { act, label: label.into(), detail: None, disabled: false, danger: false, separated: false, checked: None, children: Vec::new() }
}

impl Node {
    fn disabled(self, disabled: bool) -> Node {
        Node { disabled, ..self }
    }
    fn danger(self) -> Node {
        Node { danger: true, ..self }
    }
    fn separated(self, separated: bool) -> Node {
        Node { separated, ..self }
    }
    fn children(self, children: Vec<Node>) -> Node {
        Node { children, ..self }
    }

    /// The icon it has in the title's menu.
    pub fn glyph(&self) -> Option<&'static str> {
        Some(match self.act {
            Act::Find => "search",
            Act::PopOut | Act::CopyLink => "external-link",
            Act::NewOnBranch => "message-circle",
            Act::Pin | Act::Unpin => "pin",
            Act::Settle | Act::Unsettle => "circle-check",
            Act::Snoozes | Act::AutoSettles => "clock",
            Act::Wake => "bell",
            Act::ChooseGroup | Act::Groups | Act::Ungroup => "layers",
            Act::Rename => "pencil",
            Act::RegenerateTitle => "refresh-cw",
            Act::ForceStop => "square",
            Act::MarkUnread => "inbox",
            Act::MoveWorkspace => "folder",
            Act::HandOff => "network",
            Act::TurnIntoProject => "folder-plus",
            Act::Copies => "copy",
            Act::ProjectSettings => "settings",
            Act::Archive => "archive",
            Act::Unarchive => "archive-restore",
            Act::Delete => "delete",
            _ => return None,
        })
    }

    /// The command whose keys do the same for the open thread.
    fn command(&self) -> Option<&'static str> {
        match self.act {
            Act::PopOut => Some("ade::PopOutTab"),
            Act::Settle | Act::Unsettle => Some("ade::SettleThread"),
            Act::Pin | Act::Unpin => Some("ade::PinThread"),
            Act::RegenerateTitle => Some("ade::RegenerateTitle"),
            _ => None,
        }
    }
}

/// The thread a menu is for. The groups to join and Auto-settle are in the title's menu alone.
#[derive(Clone, Default)]
pub struct About<'a> {
    pub can_operate: bool,
    /// Settle, snooze and their undo stay until the host denies the operate scope.
    pub can_triage: bool,
    pub can_find: bool,
    pub can_pop_out: bool,
    pub popped_out: bool,
    /// The title bar has a field for the title.
    pub can_rename: bool,
    /// The groups to join by their ids and names; None while thread groups are off.
    pub groups: Option<Vec<(String, String)>>,
    pub grouped: bool,
    pub branch: Option<String>,
    pub worktree: bool,
    pub pinned: bool,
    pub settled: bool,
    pub snoozed: bool,
    pub archived: bool,
    pub unread: bool,
    /// It follows the auto-settle setting.
    pub auto_settles: bool,
    pub can_snooze: bool,
    pub runs: bool,
    pub can_force_stop: bool,
    /// It finished no turn yet, so there is nothing to mark unread.
    pub never_ran: bool,
    pub can_generate_title: bool,
    pub generating_title: bool,
    pub can_move: bool,
    pub can_continue_elsewhere: bool,
    pub can_give_to_bot: bool,
    pub can_turn_into_project: bool,
    pub can_open_in_lane: bool,
    pub has_project: bool,
    pub confirms_delete: bool,
    pub presets: &'a [Resolved],
    /// The keys of a command, such as `⌘⇧P` for `ade::PinThread`.
    pub keys: Option<&'a dyn Fn(&str) -> Option<String>>,
}

pub fn dismiss_woke() -> Node {
    node(Act::DismissWoke, "Dismiss Woke notification")
}

pub fn project_settings() -> Node {
    node(Act::ProjectSettings, "Project settings")
}

pub fn snoozes(presets: &[Resolved]) -> Vec<Node> {
    let mut nodes: Vec<Node> = presets.iter().map(|preset| Node { detail: Some(preset.when.clone()).filter(|when| !when.is_empty()), ..node(Act::Snooze(preset.id.clone()), &preset.label) }).collect();
    nodes.push(node(Act::CustomSnooze, "Custom…").separated(!presets.is_empty()));
    nodes
}

/// The groups that have entries, one after the other with a line between them.
fn joined(groups: Vec<Vec<Node>>) -> Vec<Node> {
    let mut nodes: Vec<Node> = Vec::new();
    for mut group in groups {
        if let Some(first) = group.first_mut().filter(|_| !nodes.is_empty()) {
            first.separated = true;
        }
        nodes.extend(group);
    }
    nodes
}

/// A submenu, or its only entry in its place.
fn submenu(node: Node, mut children: Vec<Node>) -> Vec<Node> {
    if children.len() > 1 {
        children = vec![node.children(children)];
    }
    children
}

/// Finding, moving between windows, read marks and copying stay open to a client that may only read.
fn reads(act: &Act) -> bool {
    matches!(
        act,
        Act::Find
            | Act::Organize
            | Act::HandOffs
            | Act::PopOut
            | Act::NewOnBranch
            | Act::ProjectSettings
            | Act::MarkUnread
            | Act::MarkRead
            | Act::OpenInLane
            | Act::Copies
            | Act::CopyPath
            | Act::CopyBranch
            | Act::CopyLink
            | Act::CopyId
    )
}

fn triages(act: &Act) -> bool {
    matches!(act, Act::Settle | Act::Unsettle | Act::Snoozes | Act::Snooze(_) | Act::CustomSnooze | Act::Wake)
}

fn locked(nodes: Vec<Node>, triage: bool) -> Vec<Node> {
    let lock = |mut node: Node| {
        if !reads(&node.act) && !(triage && triages(&node.act)) {
            node.disabled = true;
            node.children.iter_mut().for_each(|child| child.disabled = true);
        } else if !node.children.is_empty() {
            node.children = locked(node.children, triage);
            node.disabled |= node.children.iter().all(|child| child.disabled);
        }
        node
    };
    nodes.into_iter().map(lock).collect()
}

impl About<'_> {
    fn finished(&self, mut nodes: Vec<Node>) -> Vec<Node> {
        if let Some(keys) = self.keys {
            for node in &mut nodes {
                if let Some(keys) = node.command().and_then(keys) {
                    node.detail = Some(keys);
                }
            }
        }
        if self.can_operate { nodes } else { locked(nodes, self.can_triage) }
    }

    fn read_mark(&self) -> Option<Node> {
        match (self.runs, self.unread, self.never_ran) {
            (true, ..) | (_, false, true) => None,
            (_, true, _) => Some(node(Act::MarkRead, "Mark read")),
            _ => Some(node(Act::MarkUnread, "Mark unread")),
        }
    }

    fn force_stop(&self) -> Option<Node> {
        (self.can_operate && self.can_force_stop && self.runs && !self.archived).then(|| node(Act::ForceStop, "Force stop agent…").danger())
    }

    fn generate_title(&self) -> Option<Node> {
        let label = if self.generating_title { "Regenerating…" } else { "Regenerate title" };
        self.can_generate_title.then(|| node(Act::RegenerateTitle, label).disabled(self.generating_title || self.runs))
    }

    fn copy(&self) -> Vec<Node> {
        let more = vec![node(Act::CopyId, "Thread ID"), node(Act::CopyBranch, "Branch").separated(true).disabled(self.branch.is_none()), node(Act::CopyPath, "Path")];
        vec![node(Act::CopyLink, "Copy link"), node(Act::Copies, "Copy other").children(more)]
    }

    fn snooze(&self, wake: &str) -> Node {
        if self.snoozed {
            return node(Act::Wake, wake);
        }
        node(Act::Snoozes, "Snooze").disabled(!self.can_snooze).children(snoozes(self.presets))
    }

    fn move_workspace(&self) -> Option<Node> {
        self.can_move.then(|| node(Act::MoveWorkspace, "Move to project…").disabled(self.runs))
    }

    fn into_project(&self) -> Option<Node> {
        self.can_turn_into_project.then(|| node(Act::TurnIntoProject, "Turn into project").disabled(self.runs))
    }

    fn elsewhere(&self) -> Option<Node> {
        self.can_continue_elsewhere.then(|| node(Act::HandOff, "Continue on another machine…"))
    }

    fn give_to_bot(&self) -> Option<Node> {
        self.can_give_to_bot.then(|| node(Act::GiveToBot, "Give to a bot…"))
    }

    fn choose_group(&self) -> Node {
        node(Act::ChooseGroup, if self.grouped { "Move to group…" } else { "Add to group…" })
    }

    fn settings(&self) -> Option<Node> {
        self.has_project.then(project_settings)
    }

    /// The menu of a row: its status, editing and order, moving and copying, removing.
    pub fn row_menu(&self) -> Vec<Node> {
        let delete = || node(Act::Delete, if self.confirms_delete { "Delete…" } else { "Delete" }).danger();
        if self.archived {
            return joined(vec![vec![node(Act::Unarchive, "Unarchive")], self.copy(), vec![delete()]]);
        }
        let mut status = vec![
            if self.pinned { node(Act::Unpin, "Unpin") } else { node(Act::Pin, "Pin") },
            self.snooze("Wake"),
            if self.settled { node(Act::Unsettle, "Un-settle") } else { node(Act::Settle, "Settle") },
        ];
        status.extend(self.read_mark());
        status.extend(self.force_stop());
        let mut organize = Vec::new();
        if self.groups.is_some() {
            organize.push(self.choose_group());
            organize.extend(self.grouped.then(|| node(Act::Ungroup, "Remove from group")));
        }
        organize.extend(self.move_workspace().into_iter().chain(self.into_project()));
        let mut edit = vec![node(Act::Rename, "Rename…").disabled(self.generating_title)];
        edit.extend(self.generate_title());
        edit.extend(submenu(node(Act::Organize, "Organize"), organize));
        edit.extend(self.settings());
        let mut transfer = Vec::new();
        transfer.extend(self.can_pop_out.then(|| node(Act::PopOut, if self.popped_out { "Return to main window" } else { "Pop out into window" })));
        transfer.extend(self.give_to_bot());
        transfer.extend(submenu(node(Act::HandOffs, "Hand off"), self.elsewhere().into_iter().collect()));
        transfer.extend(self.can_open_in_lane.then(|| node(Act::OpenInLane, "Open in new lane")));
        transfer.extend(self.copy());
        self.finished(joined(vec![status, edit, transfer, vec![node(Act::Archive, "Archive").disabled(self.runs), delete()]]))
    }

    /// The menu of the open thread's title, also under the pointer in the title bar.
    pub fn title_menu(&self) -> Vec<Node> {
        let mut nodes = Vec::new();
        // The way back leads the menu of a thread in a window of its own.
        nodes.extend((self.can_pop_out && self.popped_out).then(|| node(Act::PopOut, "Return to main window")));
        nodes.extend(self.can_find.then(|| node(Act::Find, "Find in thread")));
        nodes.extend((self.can_pop_out && !self.popped_out).then(|| node(Act::PopOut, "Pop out into window")));
        match &self.branch {
            Some(branch) => nodes.push(node(Act::NewOnBranch, format!("New thread on {branch}"))),
            None => nodes.extend(self.worktree.then(|| node(Act::NewOnBranch, "New thread in this worktree"))),
        }
        nodes.push(if self.pinned { node(Act::Unpin, "Unpin thread") } else { node(Act::Pin, "Pin thread") });
        nodes.push(if self.settled { node(Act::Unsettle, "Un-settle thread") } else { node(Act::Settle, "Settle thread") });
        nodes.push(self.snooze("Wake thread"));
        if let Some(groups) = &self.groups {
            nodes.push(if groups.is_empty() {
                self.choose_group()
            } else {
                let mut children: Vec<Node> = groups.iter().map(|(id, name)| node(Act::Join(id.clone()), name)).collect();
                children.push(node(Act::ChooseGroup, "New group…").separated(true));
                node(Act::Groups, if self.grouped { "Move to group" } else { "Add to group" }).children(children)
            });
            nodes.extend(self.grouped.then(|| node(Act::Ungroup, "Remove from group")));
        }
        nodes.push(node(Act::Rename, "Rename thread").separated(true).disabled(!self.can_rename || self.generating_title));
        nodes.extend(self.generate_title());
        nodes.extend(self.read_mark());
        nodes.extend(self.force_stop());
        nodes.extend(self.move_workspace());
        nodes.extend(self.elsewhere());
        nodes.extend(self.give_to_bot());
        nodes.extend(self.into_project());
        let choice = |on: bool, label| Node { checked: Some(self.auto_settles == on), ..node(Act::AutoSettle(on), label) };
        nodes.push(node(Act::AutoSettles, "Auto-settle behavior").children(vec![choice(true, "Follow settings"), choice(false, "Never")]));
        let mut copy = self.copy();
        copy[0].separated = true;
        nodes.extend(copy);
        nodes.extend(self.settings());
        nodes.push(if self.archived { node(Act::Unarchive, "Unarchive") } else { node(Act::Archive, "Archive thread").disabled(self.runs) }.separated(true));
        nodes.push(node(Act::Delete, "Delete").danger());
        self.finished(nodes)
    }
}

pub fn draft_menu(path: bool, branch: bool, project: bool) -> Vec<Node> {
    let mut copies = Vec::new();
    copies.extend(path.then(|| node(Act::CopyPath, "Path")));
    copies.extend(branch.then(|| node(Act::CopyBranch, "Branch")));
    let mut nodes = vec![node(Act::Copies, "Copy").disabled(copies.is_empty()).children(copies)];
    nodes.extend(project.then(project_settings));
    nodes.push(node(Act::Discard, "Discard draft").danger().separated(true));
    nodes
}

/// The menu of a project's folder. `settings` is whether it has some, `bots` whether bots are on.
pub fn project_menu(pinned: bool, hidden: bool, settings: bool, bots: bool) -> Vec<Node> {
    let mut nodes = vec![node(Act::NewSession, "New session"), node(Act::NewWorktreeSession, "New session in a worktree")];
    nodes.extend(bots.then(|| node(Act::NewBot, "New bot…")));
    nodes.push(node(Act::CopyPath, "Copy path"));
    nodes.push(node(Act::PinProject(!pinned), if pinned { "Unpin project" } else { "Pin project" }));
    nodes.extend(settings.then(project_settings));
    nodes.push(node(Act::SleepProject, "Sleep project"));
    nodes.push(node(Act::HideProject(!hidden), if hidden { "Show project" } else { "Hide project" }));
    nodes
}

/// The menu of a thread group, listed in `shelf`. `destinations` are its members' projects with their names.
pub fn group_menu(shelf: Shelf, settled: bool, snoozed: bool, can_edit: bool, destinations: &[(String, String)], presets: &[Resolved]) -> Vec<Node> {
    let new = match destinations {
        [] | [_] => node(Act::NewInGroup(None), "New thread in group").disabled(destinations.is_empty()),
        _ => node(Act::NewInGroup(None), "New thread in group").children(destinations.iter().map(|(project, label)| node(Act::NewInGroup(Some(project.clone())), label)).collect()),
    };
    let mut status = Vec::new();
    match shelf {
        Shelf::Pinned => status.push(node(Act::Unpin, "Unpin group")),
        Shelf::Active => status.push(node(Act::Pin, "Pin group")),
        _ => {}
    }
    status.push(if settled { node(Act::Unsettle, "Reopen group") } else { node(Act::Settle, "Settle group") });
    status.push(if snoozed { node(Act::Wake, "Wake group") } else { node(Act::Snoozes, "Snooze group").children(snoozes(presets)) });
    joined(vec![vec![new], status, vec![node(Act::EditGroup, "Edit group").disabled(!can_edit), node(Act::DissolveGroup, "Ungroup threads").disabled(!can_edit)]])
}

#[cfg(test)]
mod tests {
    use super::super::snooze::{self, tests as clock};
    use super::*;

    fn presets() -> Vec<Resolved> {
        snooze::menu(&snooze::defaults(), &clock::now(), &clock::english)
    }

    fn idle(presets: &[Resolved]) -> About<'_> {
        About { can_operate: true, can_snooze: true, branch: Some("feature/x".into()), can_move: true, can_open_in_lane: true, confirms_delete: true, auto_settles: true, presets, ..About::default() }
    }

    fn open(presets: &[Resolved]) -> About<'_> {
        About { can_find: true, can_pop_out: true, can_rename: true, can_continue_elsewhere: true, can_turn_into_project: true, has_project: true, can_open_in_lane: false, ..idle(presets) }
    }

    fn labels(nodes: &[Node]) -> Vec<&str> {
        nodes.iter().map(|node| node.label.as_str()).collect()
    }

    fn find<'a>(nodes: &'a [Node], act: &Act) -> &'a Node {
        nodes.iter().find(|node| node.act == *act).unwrap_or_else(|| panic!("no {act:?} in {:?}", labels(nodes)))
    }

    fn has(nodes: &[Node], act: &Act) -> bool {
        nodes.iter().any(|node| node.act == *act)
    }

    fn separated(nodes: &[Node]) -> Vec<&str> {
        labels(&nodes.iter().filter(|node| node.separated).cloned().collect::<Vec<_>>()).into_iter().map(|label| labels(nodes).into_iter().find(|each| *each == label).unwrap()).collect()
    }

    fn enabled(nodes: &[Node]) -> Vec<&str> {
        nodes.iter().filter(|node| !node.disabled).map(|node| node.label.as_str()).collect()
    }

    #[test]
    fn only_a_running_writable_agent_can_be_stopped_by_force() {
        let presets = presets();
        let active = About { runs: true, can_force_stop: true, ..idle(&presets) };
        assert!(has(&active.row_menu(), &Act::ForceStop) && has(&active.title_menu(), &Act::ForceStop));
        for about in
            [About { runs: false, ..active.clone() }, About { can_force_stop: false, ..active.clone() }, About { can_operate: false, ..active.clone() }, About { archived: true, ..active.clone() }]
        {
            assert!(!has(&about.row_menu(), &Act::ForceStop));
        }
    }

    #[test]
    fn a_row_has_four_groups_of_entries_and_a_single_organize_entry_in_its_place() {
        let presets = presets();
        let menu = idle(&presets).row_menu();
        assert_eq!(labels(&menu), ["Pin", "Snooze", "Settle", "Mark unread", "Rename…", "Move to project…", "Open in new lane", "Copy link", "Copy other", "Archive", "Delete…"]);
        assert_eq!(separated(&menu), ["Rename…", "Open in new lane", "Archive"]);
        let snooze = &find(&menu, &Act::Snoozes).children;
        assert_eq!(labels(snooze), ["In 1 hour", "In 3 hours", "This evening", "Tomorrow", "Next week", "Indefinitely", "Custom…"]);
        assert_eq!((separated(snooze), snooze[2].detail.as_deref(), snooze[5].detail.as_deref()), (vec!["Custom…"], Some("6:00 PM"), None));
        assert_eq!(labels(&find(&menu, &Act::Copies).children), ["Thread ID", "Branch", "Path"]);
        assert!(find(&menu, &Act::Delete).danger);
        assert_eq!(labels(&About { archived: true, ..idle(&presets) }.row_menu()), ["Unarchive", "Copy link", "Copy other", "Delete…"]);
    }

    #[test]
    fn a_filed_thread_names_the_way_back_and_a_running_one_stays_where_it_is() {
        let presets = presets();
        assert_eq!(labels(&About { pinned: true, settled: true, snoozed: true, ..idle(&presets) }.row_menu())[..3], ["Unpin", "Wake", "Un-settle"]);
        let running = About { runs: true, ..idle(&presets) }.row_menu();
        assert!(!has(&running, &Act::MarkUnread) && find(&running, &Act::Archive).disabled && find(&running, &Act::MoveWorkspace).disabled);
        let bare = About { branch: None, confirms_delete: false, never_ran: true, ..idle(&presets) }.row_menu();
        assert!(find(&find(&bare, &Act::Copies).children, &Act::CopyBranch).disabled && !has(&bare, &Act::MarkUnread));
        assert_eq!(find(&bare, &Act::Delete).label, "Delete");
    }

    #[test]
    fn groups_moves_and_turn_into_project_gather_under_organize() {
        let presets = presets();
        let menu = About { groups: Some(vec![]), grouped: true, can_turn_into_project: true, unread: true, ..idle(&presets) }.row_menu();
        assert_eq!(labels(&find(&menu, &Act::Organize).children), ["Move to group…", "Remove from group", "Move to project…", "Turn into project"]);
        assert!(has(&menu, &Act::MarkRead) && !has(&menu, &Act::MarkUnread));
    }

    #[test]
    fn a_client_that_only_reads_keeps_finding_copying_and_the_triage_it_may_do() {
        let presets = presets();
        let row = About { can_operate: false, groups: Some(vec![]), ..idle(&presets) }.row_menu();
        assert_eq!(enabled(&row), ["Mark unread", "Open in new lane", "Copy link", "Copy other"]);
        let title = About { can_operate: false, groups: Some(vec![]), ..open(&presets) };
        let menu = title.title_menu();
        assert_eq!(enabled(&menu), ["Find in thread", "Pop out into window", "New thread on feature/x", "Mark unread", "Copy link", "Copy other", "Project settings"]);
        assert!(find(&menu, &Act::AutoSettles).children.iter().all(|node| node.disabled));
        let triage = About { can_triage: true, ..title }.title_menu();
        assert!(!find(&triage, &Act::Settle).disabled && !find(&triage, &Act::Snoozes).disabled && find(&triage, &Act::Pin).disabled);
    }

    #[test]
    fn a_title_is_generated_only_where_it_can_be_and_not_twice_at_once() {
        let presets = presets();
        assert!(!has(&open(&presets).title_menu(), &Act::RegenerateTitle) && !has(&idle(&presets).row_menu(), &Act::RegenerateTitle));
        for (runs, generating_title) in [(false, false), (false, true), (true, false), (true, true)] {
            let about = About { can_generate_title: true, runs, generating_title, ..open(&presets) };
            for menu in [about.title_menu(), about.row_menu()] {
                let entry = find(&menu, &Act::RegenerateTitle);
                assert_eq!((entry.disabled, entry.label.as_str()), (runs || generating_title, if generating_title { "Regenerating…" } else { "Regenerate title" }));
                assert_eq!(find(&menu, &Act::Rename).disabled, generating_title);
            }
        }
    }

    #[test]
    fn the_titles_menu_lists_what_t3s_header_does() {
        let presets = presets();
        let menu = open(&presets).title_menu();
        assert_eq!(
            labels(&menu),
            [
                "Find in thread",
                "Pop out into window",
                "New thread on feature/x",
                "Pin thread",
                "Settle thread",
                "Snooze",
                "Rename thread",
                "Mark unread",
                "Move to project…",
                "Continue on another machine…",
                "Turn into project",
                "Auto-settle behavior",
                "Copy link",
                "Copy other",
                "Project settings",
                "Archive thread",
                "Delete"
            ]
        );
        assert_eq!(separated(&menu), ["Rename thread", "Copy link", "Archive thread"]);
        let settles = |menu: &[Node]| find(menu, &Act::AutoSettles).children.iter().map(|node| (node.label.clone(), node.checked)).collect::<Vec<_>>();
        assert_eq!(settles(&menu), [("Follow settings".into(), Some(true)), ("Never".into(), Some(false))]);
        let back = About { popped_out: true, pinned: true, settled: true, snoozed: true, auto_settles: false, ..open(&presets) }.title_menu();
        assert_eq!(labels(&back)[..6], ["Return to main window", "Find in thread", "New thread on feature/x", "Unpin thread", "Un-settle thread", "Wake thread"]);
        assert_eq!(settles(&back)[1].1, Some(true));
        let bare = About {
            can_find: false,
            can_pop_out: false,
            can_rename: false,
            can_snooze: false,
            branch: None,
            never_ran: true,
            can_move: false,
            can_continue_elsewhere: false,
            can_turn_into_project: false,
            has_project: false,
            ..open(&presets)
        };
        let menu = bare.title_menu();
        assert_eq!(labels(&menu), ["Pin thread", "Settle thread", "Snooze", "Rename thread", "Auto-settle behavior", "Copy link", "Copy other", "Archive thread", "Delete"]);
        assert_eq!(enabled(&menu).len(), 7);
        assert_eq!(About { worktree: true, ..bare }.title_menu()[0].label, "New thread in this worktree");
        let archived = About { archived: true, ..open(&presets) }.title_menu();
        assert!(find(&archived, &Act::Unarchive).separated && !has(&archived, &Act::Archive));
    }

    #[test]
    fn the_titles_menu_lists_the_groups_or_asks_when_there_are_none() {
        let presets = presets();
        let none = About { groups: Some(vec![]), ..open(&presets) }.title_menu();
        assert_eq!(labels(&none)[5..7], ["Snooze", "Add to group…"]);
        let some = About { groups: Some(vec![("g2".into(), "Two".into())]), grouped: true, ..open(&presets) }.title_menu();
        assert_eq!(labels(&some)[5..9], ["Snooze", "Move to group", "Remove from group", "Rename thread"]);
        let groups = &find(&some, &Act::Groups).children;
        assert_eq!((labels(groups), &groups[0].act, separated(groups)), (vec!["Two", "New group…"], &Act::Join("g2".into()), vec!["New group…"]));
    }

    #[test]
    fn an_entry_shows_the_keys_that_do_the_same() {
        let presets = presets();
        let keys = |command: &str| [("ade::PinThread", "⌘⇧P"), ("ade::SettleThread", "⌘⇧S"), ("ade::PopOutTab", "⌘⇧O")].iter().find(|(id, _)| *id == command).map(|(_, keys)| keys.to_string());
        let menu = About { keys: Some(&keys), ..open(&presets) }.title_menu();
        let shown: Vec<_> = menu.iter().filter_map(|node| Some((node.label.as_str(), node.detail.as_deref()?))).collect();
        assert_eq!(shown, [("Pop out into window", "⌘⇧O"), ("Pin thread", "⌘⇧P"), ("Settle thread", "⌘⇧S")]);
    }

    #[test]
    fn drafts_projects_and_groups_have_their_own_menus() {
        let empty = draft_menu(false, false, false);
        assert_eq!((labels(&empty), empty[0].disabled, empty[1].danger), (vec!["Copy", "Discard draft"], true, true));
        assert_eq!(labels(&draft_menu(true, true, true)), ["Copy", "Project settings", "Discard draft"]);
        assert_eq!(labels(&project_menu(false, false, true, false)), ["New session", "New session in a worktree", "Copy path", "Pin project", "Project settings", "Sleep project", "Hide project"]);
        assert_eq!(labels(&project_menu(true, true, false, true)), ["New session", "New session in a worktree", "New bot…", "Copy path", "Unpin project", "Sleep project", "Show project"]);
        let presets = presets();
        let one = [("/work/repo".to_string(), "repo".to_string())];
        let menu = group_menu(Shelf::Active, false, false, true, &one, &presets);
        assert_eq!((labels(&menu), separated(&menu)), (vec!["New thread in group", "Pin group", "Settle group", "Snooze group", "Edit group", "Ungroup threads"], vec!["Pin group", "Edit group"]));
        let two = [one[0].clone(), ("/work/other".into(), "other".into())];
        let parked = group_menu(Shelf::Pinned, true, true, false, &two, &presets);
        assert_eq!(labels(&parked), ["New thread in group", "Unpin group", "Reopen group", "Wake group", "Edit group", "Ungroup threads"]);
        assert_eq!((labels(&parked[0].children), parked[4].disabled), (vec!["repo", "other"], true));
        assert!(group_menu(Shelf::Active, false, false, true, &[], &presets)[0].disabled);
    }
}
