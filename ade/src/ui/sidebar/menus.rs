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

    fn as_project(&self) -> Option<Node> {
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
        organize.extend(self.move_workspace().into_iter().chain(self.as_project()));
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
        nodes.extend(self.as_project());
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
