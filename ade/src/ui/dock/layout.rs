//! The window's panes as they are edited: the saved layout's tree with an id on each group and split, so a drag or a
//! resize names its target across edits. Each edit returns a new tree and leaves the one before as it was.

use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};

use ade_core::layout as saved;
use ade_core::layout::{Axis, Tab};

/// The id of a group or a split, for as long as the window lives.
pub type Id = u64;

#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub id: Id,
    pub tabs: Vec<Tab>,
    pub active: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Group(Group),
    Split { id: Id, axis: Axis, sizes: Vec<u32>, children: Vec<Node> },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Dock {
    pub node: Node,
    pub size: u32,
    pub open: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Region {
    Center,
    Left,
    Right,
    Bottom,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Panes {
    pub center: Node,
    pub left: Option<Dock>,
    pub right: Option<Dock>,
    pub bottom: Option<Dock>,
}

/// Where a dragged tab lands in a group: among its tabs, or in a new group on one side of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zone {
    Center,
    Left,
    Right,
    Top,
    Bottom,
}

/// While a tab is away, what it came from. A closed app keeps only the panes as they are.
#[derive(Clone, Debug)]
pub struct Origin {
    pub before: Panes,
    pub after: Panes,
}

const DOCKS: [Region; 3] = [Region::Left, Region::Right, Region::Bottom];
/// A new split's share for each side, which halves a few times evenly.
const SHARE: u32 = 1024;
/// What starts the instance of a tab an agent opened: the rest is the id of its native view.
const AGENT: &str = "agent-";

fn next_id() -> Id {
    static LAST: AtomicU64 = AtomicU64::new(1);
    LAST.fetch_add(1, Ordering::Relaxed)
}

/// A tab's identity in the window: one chat, diff, files and overview; a terminal or a lane per id.
pub fn tab_key(tab: &Tab) -> String {
    match tab {
        Tab::Chat => "chat".into(),
        Tab::Diff => "diff".into(),
        Tab::Files => "files".into(),
        Tab::Overview => "overview".into(),
        Tab::ReviewDiff { session } => format!("review_diff:{session}"),
        Tab::PullRequest { session } => format!("pull_request:{session}"),
        Tab::LinkedItems { session } => format!("linked_items:{session}"),
        Tab::Subagents { session } => format!("subagents:{session}"),
        Tab::Lane { session } => format!("lane:{session}"),
        Tab::Browser { instance: Some(instance), .. } => format!("browser:{instance}"),
        Tab::Browser { .. } => "browser".into(),
        Tab::Device { .. } => "device".into(),
        Tab::File { id, .. } => format!("file:{id}"),
        Tab::Terminal { terminal } => format!("terminal:{terminal}"),
    }
}

/// The session a tab names itself; the rest follow the chat, a terminal its owner.
pub fn tab_session(tab: &Tab) -> Option<&str> {
    match tab {
        Tab::ReviewDiff { session } | Tab::PullRequest { session } | Tab::LinkedItems { session } | Tab::Subagents { session } | Tab::Lane { session } | Tab::File { session, .. } => Some(session),
        _ => None,
    }
}

pub fn lane(session: &str) -> Tab {
    Tab::Lane { session: session.into() }
}

pub fn terminal(id: &str) -> Tab {
    Tab::Terminal { terminal: id.into() }
}

pub fn agent_tab(id: &str, profile: &str) -> Tab {
    Tab::Browser { instance: Some(format!("{AGENT}{id}")), profile: Some(profile.into()) }
}

/// The native view of a tab an agent opened.
pub fn agent_tab_id(tab: &Tab) -> Option<&str> {
    match tab {
        Tab::Browser { instance: Some(instance), .. } => instance.strip_prefix(AGENT),
        _ => None,
    }
}

/// Session ids may hold hyphens; only the last part of a terminal's is its own.
pub fn terminal_owner(terminal: &str) -> Option<&str> {
    let (owner, own) = terminal.rsplit_once('-')?;
    (!owner.is_empty() && !own.is_empty() && own.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())).then_some(owner)
}

impl Node {
    fn empty() -> Node {
        Node::Group(Group { id: next_id(), tabs: Vec::new(), active: 0 })
    }

    pub fn id(&self) -> Id {
        match self {
            Node::Group(group) => group.id,
            Node::Split { id, .. } => *id,
        }
    }

    /// Its groups, left to right and top to bottom.
    pub fn groups(&self) -> Vec<&Group> {
        match self {
            Node::Group(group) => vec![group],
            Node::Split { children, .. } => children.iter().flat_map(Node::groups).collect(),
        }
    }

    fn groups_mut(&mut self) -> Vec<&mut Group> {
        match self {
            Node::Group(group) => vec![group],
            Node::Split { children, .. } => children.iter_mut().flat_map(Node::groups_mut).collect(),
        }
    }

    fn sizes(&self, split: Id) -> Option<&[u32]> {
        match self {
            Node::Split { id, sizes, .. } if *id == split => Some(sizes),
            Node::Split { children, .. } => children.iter().find_map(|child| child.sizes(split)),
            Node::Group(_) => None,
        }
    }

    /// Without its empty groups; a split left with one child is that child.
    fn pruned(self) -> Option<Node> {
        match self {
            Node::Group(group) => (!group.tabs.is_empty()).then_some(Node::Group(group)),
            Node::Split { id, axis, sizes, children } => {
                let (mut kept, sizes): (Vec<Node>, Vec<u32>) = children.into_iter().enumerate().filter_map(|(at, child)| Some((child.pruned()?, sizes.get(at).copied().unwrap_or(SHARE)))).unzip();
                match kept.len() {
                    0 => None,
                    1 => kept.pop(),
                    _ => Some(Node::Split { id, axis, sizes, children: kept }),
                }
            }
        }
    }

    /// Group `id` becomes a split of it and `fresh` on `zone`'s side; in its parent split when the axes match.
    fn split_beside(&mut self, id: Id, zone: Zone, fresh: &mut Option<Group>) {
        let axis = if matches!(zone, Zone::Left | Zone::Right) { Axis::Row } else { Axis::Column };
        let before = matches!(zone, Zone::Left | Zone::Top);
        match self {
            Node::Group(group) if group.id == id => {
                let Some(fresh) = fresh.take() else { return };
                let own = std::mem::replace(self, Node::empty());
                let children = if before { vec![Node::Group(fresh), own] } else { vec![own, Node::Group(fresh)] };
                *self = Node::Split { id: next_id(), axis, sizes: vec![SHARE, SHARE], children };
            }
            Node::Group(_) => {}
            Node::Split { axis: along, sizes, children, .. } => {
                let at = children.iter().position(|child| matches!(child, Node::Group(group) if group.id == id));
                if let Some(at) = at.filter(|_| *along == axis)
                    && let Some(fresh) = fresh.take()
                {
                    // As `Math.round(size / 2)`.
                    let half = sizes[at].div_ceil(2);
                    sizes.splice(at..=at, [half, half]);
                    children.insert(if before { at } else { at + 1 }, Node::Group(fresh));
                    return;
                }
                for child in children {
                    child.split_beside(id, zone, fresh);
                }
            }
        }
    }

    fn resize(&mut self, split: Id, to: &[u32]) {
        if let Node::Split { id, sizes, children, .. } = self {
            if *id == split {
                *sizes = to.to_vec();
            }
            for child in children {
                child.resize(split, to);
            }
        }
    }
}

impl Group {
    pub fn shown(&self) -> Option<&Tab> {
        self.tabs.get(self.active)
    }

    pub fn position(&self, key: &str) -> Option<usize> {
        self.tabs.iter().position(|tab| tab_key(tab) == key)
    }
}

impl Dock {
    fn empty(region: Region) -> Dock {
        Dock { node: Node::empty(), size: if region == Region::Right { 540 } else { 280 }, open: false }
    }
}

impl From<saved::Node> for Node {
    fn from(node: saved::Node) -> Node {
        match node {
            saved::Node::Tabs { tabs, active } => Node::Group(Group { id: next_id(), tabs, active }),
            saved::Node::Split { axis, sizes, children } => Node::Split { id: next_id(), axis, sizes, children: children.into_iter().map(Node::from).collect() },
        }
    }
}

impl From<Node> for saved::Node {
    fn from(node: Node) -> saved::Node {
        match node {
            Node::Group(Group { tabs, active, .. }) => saved::Node::Tabs { tabs, active },
            Node::Split { axis, sizes, children, .. } => saved::Node::Split { axis, sizes, children: children.into_iter().map(saved::Node::from).collect() },
        }
    }
}

impl From<saved::Dock> for Dock {
    fn from(dock: saved::Dock) -> Dock {
        Dock { node: dock.node.into(), size: dock.size, open: dock.open }
    }
}

impl From<Dock> for saved::Dock {
    fn from(dock: Dock) -> saved::Dock {
        saved::Dock { node: dock.node.into(), size: dock.size, open: dock.open }
    }
}

impl From<saved::Layout> for Panes {
    fn from(layout: saved::Layout) -> Panes {
        Panes { center: layout.center.into(), left: layout.left.map(Dock::from), right: layout.right.map(Dock::from), bottom: layout.bottom.map(Dock::from) }
    }
}

impl Panes {
    /// What is saved of the window: an agent's tab ends with the app. `panels` are the threads' own.
    pub fn saved(&self, panels: BTreeMap<String, Dock>) -> saved::Layout {
        let panes = self.follow_agents(&[]);
        let panel = |dock| self.with_right(Some(dock)).follow_agents(&[]).right;
        let panels = panels.into_iter().filter_map(|(session, dock)| Some((session, panel(dock)?.into()))).collect();
        saved::Layout { center: panes.center.into(), left: panes.left.map(saved::Dock::from), right: panes.right.map(saved::Dock::from), bottom: panes.bottom.map(saved::Dock::from), panels }
    }

    /// The panes with another right panel. A tab that is elsewhere in the window already stays there.
    pub fn with_right(&self, right: Option<Dock>) -> Panes {
        let rest = Panes { right: None, ..self.clone() };
        let twice: Vec<String> = right.iter().flat_map(|dock| dock.node.groups()).flat_map(|group| &group.tabs).map(tab_key).filter(|key| rest.contains(key)).collect();
        let only = Panes { center: Node::empty(), left: None, right, bottom: None };
        Panes { right: twice.iter().fold(only, |panes, key| panes.remove(key)).right, ..rest }
    }

    pub fn dock(&self, region: Region) -> Option<&Dock> {
        match region {
            Region::Center => None,
            Region::Left => self.left.as_ref(),
            Region::Right => self.right.as_ref(),
            Region::Bottom => self.bottom.as_ref(),
        }
    }

    fn dock_mut(&mut self, region: Region) -> &mut Dock {
        let dock = match region {
            Region::Left => &mut self.left,
            Region::Bottom => &mut self.bottom,
            Region::Right | Region::Center => &mut self.right,
        };
        dock.get_or_insert_with(|| Dock::empty(region))
    }

    pub fn is_open(&self, region: Region) -> bool {
        self.dock(region).is_some_and(|dock| dock.open)
    }

    fn node(&self, region: Region) -> Option<&Node> {
        if region == Region::Center { Some(&self.center) } else { self.dock(region).map(|dock| &dock.node) }
    }

    fn nodes_mut(&mut self) -> impl Iterator<Item = &mut Node> {
        let docks = [&mut self.left, &mut self.right, &mut self.bottom].into_iter().flatten().map(|dock| &mut dock.node);
        std::iter::once(&mut self.center).chain(docks)
    }

    fn roots(&self) -> impl Iterator<Item = (Region, &Node)> {
        std::iter::once(Region::Center).chain(DOCKS).filter_map(|region| Some((region, self.node(region)?)))
    }

    /// The panes with every group changed by `change`.
    fn edit(&self, mut change: impl FnMut(&mut Group)) -> Panes {
        let mut panes = self.clone();
        panes.nodes_mut().flat_map(Node::groups_mut).for_each(&mut change);
        panes
    }

    /// Drops empty groups; a dock and the center keep one, even empty, under the id a tab may be on its way to.
    fn prune(mut self) -> Panes {
        for node in self.nodes_mut() {
            let own = std::mem::replace(node, Node::empty());
            let id = own.groups()[0].id;
            *node = own.pruned().unwrap_or(Node::Group(Group { id, tabs: Vec::new(), active: 0 }));
        }
        self
    }

    pub fn all_tabs(&self) -> Vec<&Tab> {
        self.roots().flat_map(|(_, node)| node.groups()).flat_map(|group| &group.tabs).collect()
    }

    pub fn group(&self, id: Id) -> Option<&Group> {
        self.roots().flat_map(|(_, node)| node.groups()).find(|group| group.id == id)
    }

    /// The group holding the tab `key`, and the region it is in.
    pub fn group_of(&self, key: &str) -> Option<(Region, &Group)> {
        self.roots().find_map(|(region, node)| Some((region, node.groups().into_iter().find(|group| group.position(key).is_some())?)))
    }

    pub fn contains(&self, key: &str) -> bool {
        self.group_of(key).is_some()
    }

    /// Whether the tab `key` is the one its group shows, in an open dock or the center.
    pub fn in_front(&self, key: &str) -> bool {
        self.shown_groups().iter().any(|group| group.shown().is_some_and(|tab| tab_key(tab) == key))
    }

    /// The groups on screen in F6's order: the left dock, the center, the bottom dock, the right dock.
    pub fn shown_groups(&self) -> Vec<&Group> {
        [Region::Left, Region::Center, Region::Bottom, Region::Right]
            .into_iter()
            .filter(|region| *region == Region::Center || self.is_open(*region))
            .filter_map(|region| self.node(region))
            .flat_map(Node::groups)
            .collect()
    }

    /// Shows the tab at `index` of group `id`.
    pub fn activate(&self, id: Id, index: usize) -> Panes {
        self.edit(|group| {
            if group.id == id {
                group.active = index;
            }
        })
    }

    /// The panes without the tab `key`; a group it empties goes, except the one group a dock always has. The right panel
    /// closes with its last tab.
    pub fn remove(&self, key: &str) -> Panes {
        let mut left = self
            .edit(|group| {
                let Some(at) = group.position(key) else { return };
                group.tabs.remove(at);
                let active = if at < group.active { group.active - 1 } else { group.active };
                group.active = active.min(group.tabs.len().saturating_sub(1));
            })
            .prune();
        if self.group_of(key).is_some_and(|(region, _)| region == Region::Right)
            && let Some(dock) = &mut left.right
        {
            dock.open &= dock.node.groups().iter().any(|group| !group.tabs.is_empty());
        }
        left
    }

    /// Moves the tab `key` into group `id`: among its tabs at `index` (the end by default), or beside it on `zone`'s side.
    pub fn move_tab(&self, key: &str, id: Id, zone: Zone, index: Option<usize>) -> Panes {
        let Some((_, from)) = self.group_of(key) else { return self.clone() };
        let Some(tab) = from.position(key).map(|at| from.tabs[at].clone()) else { return self.clone() };
        // A tab alone in its group has no side of its own to move to.
        if from.id == id && zone != Zone::Center && from.tabs.len() == 1 {
            return self.clone();
        }
        // Removing first keeps the target's id: a group the removal empties is the source, never the target.
        let reorder = from.id == id && zone == Zone::Center;
        let mut moved = if reorder { self.clone() } else { self.remove(key) };
        if zone == Zone::Center {
            return moved
                .edit(|group| {
                    if group.id == id {
                        group.tabs.retain(|other| tab_key(other) != key);
                        let at = index.unwrap_or(group.tabs.len()).min(group.tabs.len());
                        group.tabs.insert(at, tab.clone());
                        group.active = at;
                    }
                })
                .prune();
        }
        let mut fresh = Some(Group { id: next_id(), tabs: vec![tab], active: 0 });
        for node in moved.nodes_mut() {
            node.split_beside(id, zone, &mut fresh);
        }
        moved.prune()
    }

    /// A new group with the tab `key` on `side` of its own group; a tab alone in its group stays.
    pub fn split(&self, key: &str, side: Zone) -> Panes {
        match self.group_of(key) {
            Some((_, from)) if from.tabs.len() > 1 => self.move_tab(key, from.id, side, None),
            _ => self.clone(),
        }
    }

    /// Shows a session in a lane: a group of its own right of the chat's, or its tab when a lane shows it already.
    pub fn open_lane(&self, session: &str) -> Panes {
        let tab = lane(session);
        let key = tab_key(&tab);
        if let Some((_, shown)) = self.group_of(&key) {
            return self.activate(shown.id, shown.position(&key).unwrap_or_default());
        }
        let fresh = Group { id: next_id(), tabs: vec![tab], active: 0 };
        let mut panes = self.clone();
        match self.group_of("chat") {
            Some((_, chat)) => {
                let mut fresh = Some(fresh);
                for node in panes.nodes_mut() {
                    node.split_beside(chat.id, Zone::Right, &mut fresh);
                }
            }
            None => {
                let center = std::mem::replace(&mut panes.center, Node::empty());
                panes.center = Node::Split { id: next_id(), axis: Axis::Row, sizes: vec![SHARE, SHARE], children: vec![center, Node::Group(fresh)] };
            }
        }
        panes
    }

    /// Goes round the terminals of group `id` alone, even in a mixed right panel.
    pub fn step_terminal(&self, id: Id, by: isize) -> Panes {
        let Some(group) = self.group(id) else { return self.clone() };
        let count = group.tabs.len();
        let next = (1..count).map(|distance| (group.active as isize + distance as isize * by).rem_euclid(count as isize) as usize).find(|at| matches!(group.tabs[*at], Tab::Terminal { .. }));
        next.map_or_else(|| self.clone(), |at| self.activate(id, at))
    }

    /// Follows a worktree in the bottom dock where it shows a terminal already: every other tab and its process stays as it
    /// is. `opening` is for a dock that is about to open, whatever it shows.
    pub fn follow_terminals(&self, owners: &HashSet<String>, recent: &[String], opening: bool) -> Panes {
        let mut next = self.clone();
        let matches = |tab: &&Tab| matches!(tab, Tab::Terminal { terminal } if terminal_owner(terminal).is_some_and(|owner| owners.contains(owner)));
        for group in self.bottom.iter().filter(|dock| opening || dock.open).flat_map(|dock| dock.node.groups()) {
            let current = group.shown();
            if (!opening && !matches!(current, Some(Tab::Terminal { .. }))) || current.as_ref().is_some_and(&matches) {
                continue;
            }
            let candidates: Vec<String> = group.tabs.iter().filter(&matches).map(tab_key).collect();
            let target = recent.iter().find(|key| candidates.contains(key)).or(candidates.last());
            if let Some(at) = target.and_then(|key| group.position(key)) {
                next = next.activate(group.id, at);
            }
        }
        next
    }

    /// Puts `tab` last in the first group of a dock and shows it there.
    fn append(&self, region: Region, tab: Tab) -> Panes {
        let mut panes = self.clone();
        let dock = panes.dock_mut(region);
        dock.open = true;
        if let Some(group) = dock.node.groups_mut().into_iter().next() {
            group.active = group.tabs.len();
            group.tabs.push(tab);
        }
        panes
    }

    /// Shows a new terminal in the drawer or the right panel, opening it.
    pub fn add_terminal(&self, id: &str, region: Region) -> Panes {
        self.append(region, terminal(id))
    }

    /// Puts a tab that was away back in its split, unless the panes changed since; later edits are never undone.
    pub fn restore(&self, tab: Tab, origin: Option<&Origin>) -> Panes {
        let key = tab_key(&tab);
        if self.contains(&key) {
            return self.clone();
        }
        if let Some(origin) = origin.filter(|origin| *self == origin.after) {
            return origin.before.show(tab);
        }
        if let Some((region, from)) = origin.and_then(|origin| origin.before.group_of(&key))
            && let Some(node) = self.node(region)
        {
            let available = node.groups();
            let target = available.iter().find(|group| group.id == from.id).unwrap_or(&available[0]).id;
            let at = from.position(&key).unwrap_or_default();
            let front = if region == Region::Center { self.clone() } else { self.open_dock(region, true) };
            return front.edit(|group| {
                if group.id == target {
                    group.active = at.min(group.tabs.len());
                    group.tabs.insert(group.active, tab.clone());
                }
            });
        }
        match tab {
            Tab::Terminal { .. } => self.append(Region::Bottom, tab),
            Tab::Chat | Tab::Lane { .. } => {
                let first = self.center.groups()[0].id;
                self.edit(|group| {
                    if group.id == first {
                        group.tabs.insert(0, tab.clone());
                        group.active = 0;
                    }
                })
            }
            _ => self.append(Region::Right, tab),
        }
    }

    /// A side conversation shares the panel's tabs. A lane open elsewhere stays where it is.
    pub fn show_in_panel(&self, session: &str) -> Panes {
        let tab = lane(session);
        if self.contains(&tab_key(&tab)) { self.show(tab) } else { self.append(Region::Right, tab) }
    }

    /// Shows the tab `by` places from group `id`'s active one, wrapping around.
    pub fn step(&self, id: Id, by: isize) -> Panes {
        match self.group(id) {
            Some(group) if !group.tabs.is_empty() => self.activate(id, (group.active as isize + by).rem_euclid(group.tabs.len() as isize) as usize),
            _ => self.clone(),
        }
    }

    /// Brings `tab` to the front, opening its dock; one not in the window comes in as `restore` puts it.
    pub fn show(&self, tab: Tab) -> Panes {
        let key = tab_key(&tab);
        let Some((region, shown)) = self.group_of(&key) else { return self.restore(tab, None) };
        let front = self.activate(shown.id, shown.position(&key).unwrap_or_default());
        if region == Region::Center { front } else { front.open_dock(region, true) }
    }

    /// The shares of the children of a split.
    pub fn sizes(&self, split: Id) -> Option<&[u32]> {
        self.roots().find_map(|(_, node)| node.sizes(split))
    }

    pub fn resize(&self, split: Id, sizes: &[u32]) -> Panes {
        let mut panes = self.clone();
        for node in panes.nodes_mut() {
            node.resize(split, sizes);
        }
        panes
    }

    pub fn open_dock(&self, region: Region, open: bool) -> Panes {
        let mut panes = self.clone();
        panes.dock_mut(region).open = open;
        panes
    }

    pub fn size_dock(&self, region: Region, size: u32) -> Panes {
        let mut panes = self.clone();
        panes.dock_mut(region).size = size;
        panes
    }

    /// Puts `fresh` next to the tab `key`, wherever that is, and shows it.
    pub fn insert_beside(&self, key: &str, fresh: Tab) -> Panes {
        if self.contains(&tab_key(&fresh)) {
            return self.clone();
        }
        self.edit(|group| {
            if let Some(at) = group.position(key) {
                group.tabs.insert(at + 1, fresh.clone());
                group.active = at + 1;
            }
        })
    }

    /// A change inside a tab keeps its place, its view and the focus.
    pub fn update(&self, key: &str, change: impl Fn(&mut Tab)) -> Panes {
        self.edit(|group| {
            if let Some(at) = group.position(key) {
                change(&mut group.tabs[at]);
            }
        })
    }

    /// The panes with exactly `tabs` of agents: a new one waits in the right panel, which stays as it is.
    pub fn follow_agents(&self, tabs: &[Tab]) -> Panes {
        let kept: HashSet<String> = tabs.iter().map(tab_key).collect();
        let gone: Vec<String> = self.all_tabs().into_iter().filter(|tab| agent_tab_id(tab).is_some()).map(tab_key).filter(|key| !kept.contains(key)).collect();
        let mut next = gone.iter().fold(self.clone(), |panes, key| panes.remove(key));
        for tab in tabs {
            if !next.contains(&tab_key(tab))
                && let Some(group) = next.dock_mut(Region::Right).node.groups_mut().into_iter().next()
            {
                group.tabs.push(tab.clone());
            }
        }
        next
    }

    /// `recent` with the tabs shown in front moved to its head, newest first, and gone tabs dropped.
    pub fn touch_recent(&self, recent: &[String]) -> Vec<String> {
        let shown = self.shown_groups().into_iter().filter_map(|group| group.shown().map(tab_key));
        let fresh: Vec<String> = shown.filter(|key| !recent.contains(key)).collect();
        fresh.into_iter().chain(recent.iter().filter(|key| self.contains(key)).cloned()).collect()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn saved() -> saved::Layout {
        serde_json::from_value(json!({
            "center": { "kind": "tabs", "tabs": [{ "kind": "chat" }], "active": 0 },
            "left": null,
            "right": { "node": { "kind": "tabs", "tabs": [{ "kind": "diff" }, { "kind": "files" }, { "kind": "overview" }], "active": 0 }, "size": 360, "open": true },
            "bottom": { "node": { "kind": "tabs", "tabs": [], "active": 0 }, "size": 240, "open": false },
        }))
        .unwrap()
    }

    fn panes() -> Panes {
        saved().into()
    }

    fn keys(node: &Node) -> Vec<Vec<String>> {
        node.groups().iter().map(|group| group.tabs.iter().map(tab_key).collect()).collect()
    }

    fn right(panes: &Panes) -> Vec<Vec<String>> {
        keys(&panes.right.as_ref().unwrap().node)
    }

    fn list(tabs: &[&[&str]]) -> Vec<Vec<String>> {
        tabs.iter().map(|tabs| tabs.iter().map(|tab| tab.to_string()).collect()).collect()
    }

    #[test]
    fn a_saved_layout_comes_back_unchanged() {
        assert_eq!(panes().saved(BTreeMap::new()), saved());
    }

    #[test]
    fn another_threads_panel_takes_the_place_of_this_one_without_a_tab_that_is_elsewhere() {
        let panes = panes();
        let split = panes.move_tab("files", panes.group_of("chat").unwrap().1.id, Zone::Center, None);
        let other = Dock { node: Node::Group(Group { id: next_id(), tabs: vec![Tab::Files, Tab::Diff], active: 0 }), size: 540, open: true };
        let next = split.with_right(Some(other.clone()));
        assert_eq!((keys(&next.center), right(&next)), (list(&[&["chat", "files"]]), list(&[&["diff"]])));
        let alone = Dock { node: Node::Group(Group { id: next_id(), tabs: vec![Tab::Files], active: 0 }), ..other };
        assert!(!split.with_right(Some(alone)).is_open(Region::Right), "a panel with nothing left is closed");
        assert_eq!(split.with_right(None).right, None);
    }

    #[test]
    fn a_tab_dropped_on_an_empty_panel_stays_there() {
        let empty = panes().with_right(None).add_terminal("one", Region::Bottom).open_dock(Region::Right, true);
        let moved = empty.move_tab("terminal:one", empty.right.as_ref().unwrap().node.id(), Zone::Center, None);
        assert_eq!(right(&moved), list(&[&["terminal:one"]]));
    }

    #[test]
    fn the_right_panel_closes_with_its_last_tab() {
        let two = panes().remove("overview").remove("diff");
        assert!(two.is_open(Region::Right));
        assert!(!two.remove("files").is_open(Region::Right));
        assert!(panes().remove("chat").is_open(Region::Right));
    }

    #[test]
    fn the_panel_of_each_thread_is_saved_without_its_agents_tabs() {
        let with_agent = panes().follow_agents(&[agent_tab("7", "work")]).right.unwrap();
        let layout = panes().with_right(None).saved([("one".into(), with_agent)].into());
        assert_eq!(layout.panels, [("one".into(), saved().right.unwrap())].into());
    }

    #[test]
    fn a_tab_dropped_on_a_groups_edge_splits_it_and_the_emptied_group_goes() {
        let panes = panes();
        let chat = panes.group_of("chat").unwrap().1.id;
        let moved = panes.move_tab("diff", chat, Zone::Right, None);
        assert_eq!(keys(&moved.center), list(&[&["chat"], &["diff"]]));
        assert!(matches!(moved.center, Node::Split { axis: Axis::Row, .. }));
        assert_eq!(right(&moved), list(&[&["files", "overview"]]));
        let back = moved.move_tab("diff", moved.group_of("files").unwrap().1.id, Zone::Center, Some(0));
        assert_eq!((keys(&back.center), right(&back)), (list(&[&["chat"]]), list(&[&["diff", "files", "overview"]])));
        assert_eq!(back.group_of("diff").unwrap().1.active, 0);
    }

    #[test]
    fn a_split_in_the_same_direction_adds_a_sibling_instead_of_nesting() {
        let panes = panes().split("files", Zone::Right).split("overview", Zone::Right);
        assert_eq!(right(&panes), list(&[&["diff"], &["overview"], &["files"]]));
        assert!(matches!(&panes.right.unwrap().node, Node::Split { sizes, .. } if *sizes == [512, 512, 1024]));
    }

    #[test]
    fn a_tab_alone_in_its_group_does_not_split_and_a_docks_last_tab_leaves_an_empty_group() {
        let panes = panes();
        assert_eq!(panes.split("chat", Zone::Right), panes);
        let emptied = panes.remove("diff").remove("files").remove("overview");
        assert_eq!(right(&emptied), list(&[&[]]));
        assert_eq!(right(&emptied.restore(Tab::Files, None)), list(&[&["files"]]));
    }

    #[test]
    fn a_popped_out_chat_comes_home_to_the_center_and_a_lane_opens_beside_the_chat() {
        let away = panes().remove("chat");
        assert!(!away.contains("chat"));
        let panes = away.restore(Tab::Chat, None).open_lane("second");
        assert_eq!(
            serde_json::to_value(panes.saved(BTreeMap::new()).center).unwrap(),
            json!({ "kind": "split", "axis": "row", "sizes": [1024, 1024], "children": [
                { "kind": "tabs", "tabs": [{ "kind": "chat" }], "active": 0 },
                { "kind": "tabs", "tabs": [{ "kind": "lane", "session": "second" }], "active": 0 },
            ] })
        );
        assert_eq!(panes.open_lane("second").center, panes.center);
    }

    #[test]
    fn a_new_terminal_opens_the_bottom_dock_and_shows_there() {
        let panes = panes().add_terminal("t1", Region::Bottom);
        assert!(panes.is_open(Region::Bottom));
        assert_eq!(panes.bottom.as_ref().unwrap().node.groups()[0].shown(), Some(&terminal("t1")));
        assert_eq!(panes.all_tabs().into_iter().map(tab_key).collect::<Vec<_>>(), ["chat", "diff", "files", "overview", "terminal:t1"]);
    }

    #[test]
    fn a_returning_terminal_keeps_the_dock_a_split_and_later_edits() {
        let tab = terminal("one");
        let initial = panes().add_terminal("one", Region::Bottom);
        assert_eq!(initial.remove("terminal:one").restore(tab.clone(), None).saved(BTreeMap::new()), initial.saved(BTreeMap::new()));
        let before = initial.add_terminal("two", Region::Bottom).split("terminal:one", Zone::Right);
        let after = before.remove("terminal:one");
        let origin = Origin { before: before.clone(), after: after.clone() };
        assert_eq!(after.restore(tab.clone(), Some(&origin)).saved(BTreeMap::new()).bottom, before.saved(BTreeMap::new()).bottom);
        let restored = after.add_terminal("three", Region::Bottom).restore(tab.clone(), Some(&origin));
        assert_eq!(restored.group_of("terminal:one").unwrap().0, Region::Bottom);
        assert_eq!(restored.group_of("terminal:three").unwrap().0, Region::Bottom);
        assert_eq!(restored.restore(tab, Some(&origin)), restored);
    }

    #[test]
    fn the_next_tab_wraps_around_and_a_closed_dock_is_skipped() {
        let panes = panes();
        assert_eq!(panes.shown_groups().iter().map(|group| group.tabs.len()).collect::<Vec<_>>(), [1, 3]);
        let id = panes.group_of("diff").unwrap().1.id;
        let back = panes.step(id, -1);
        assert_eq!(back.group(id).unwrap().active, 2);
        assert_eq!(back.step(id, 1).group(id).unwrap().active, 0);
    }

    #[test]
    fn the_recent_tabs_put_a_newly_shown_one_first_and_drop_a_closed_one() {
        let panes = panes();
        let recent = panes.touch_recent(&[]);
        assert_eq!(recent, ["chat", "diff"]);
        let panes = panes.step(panes.group_of("diff").unwrap().1.id, 1);
        let recent = panes.touch_recent(&recent);
        assert_eq!(recent, ["files", "chat", "diff"]);
        assert_eq!(panes.remove("diff").touch_recent(&recent), ["files", "chat"]);
    }

    #[test]
    fn terminals_follow_the_worktree_only_where_one_shows() {
        let owners = HashSet::from(["b-c".to_string()]);
        let panes = panes().add_terminal("b-c-1", Region::Bottom).add_terminal("b-c-2", Region::Bottom).add_terminal("a-1", Region::Bottom);
        let shown = |panes: &Panes| panes.bottom.as_ref().unwrap().node.groups()[0].shown().map(tab_key).unwrap();
        assert_eq!(shown(&panes.follow_terminals(&owners, &[], false)), "terminal:b-c-2");
        assert_eq!(shown(&panes.follow_terminals(&owners, &["terminal:b-c-1".into()], false)), "terminal:b-c-1");
        let closed = panes.open_dock(Region::Bottom, false);
        assert_eq!(shown(&closed.follow_terminals(&owners, &[], false)), "terminal:a-1");
        assert_eq!(shown(&closed.follow_terminals(&owners, &[], true)), "terminal:b-c-2");
        assert_eq!((terminal_owner("a-b-c1"), terminal_owner("plain"), terminal_owner("a-B")), (Some("a-b"), None, None));
    }

    #[test]
    fn stepping_through_terminals_passes_other_tabs() {
        let panes = panes().add_terminal("a-1", Region::Right).add_terminal("a-2", Region::Right);
        let id = panes.group_of("diff").unwrap().1.id;
        assert_eq!(panes.step_terminal(id, 1).group(id).unwrap().active, 3);
        assert_eq!(panes.step_terminal(id, -1).group(id).unwrap().active, 3);
    }

    #[test]
    fn agents_tabs_wait_in_the_right_panel_and_are_not_saved() {
        let tabs = [agent_tab("7", "work"), agent_tab("8", "work")];
        let panes = panes().follow_agents(&tabs);
        assert_eq!(right(&panes), list(&[&["diff", "files", "overview", "browser:agent-7", "browser:agent-8"]]));
        assert_eq!(panes.group_of("diff").unwrap().1.active, 0);
        assert_eq!(panes.saved(BTreeMap::new()), saved());
        assert_eq!(right(&panes.follow_agents(&tabs[1..])), list(&[&["diff", "files", "overview", "browser:agent-8"]]));
        assert_eq!((agent_tab_id(&tabs[0]), agent_tab_id(&Tab::Files)), (Some("7"), None));
    }
}
