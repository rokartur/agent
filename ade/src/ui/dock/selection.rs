//! Several tabs of a group chosen at once, what closing one of them closes, and the closed ones that can come back.

use std::collections::BTreeMap;

use ade_core::layout::Tab;

use super::layout::{Group, Id, Origin, Panes, agent_tab_id, tab_key, tab_session};

/// The tabs between the active one and the one shift-clicked.
#[derive(Clone, Debug, PartialEq)]
pub struct Range {
    group: Id,
    anchor: String,
    start: usize,
    keys: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Close {
    One,
    Others,
    Right,
    All,
}

pub fn range(group: &Group, index: usize) -> Option<Range> {
    let active = group.shown()?;
    if group.active == index || index >= group.tabs.len() {
        return None;
    }
    let start = group.active.min(index);
    Some(Range { group: group.id, anchor: tab_key(active), start, keys: group.tabs[start..=group.active.max(index)].iter().map(tab_key).collect() })
}

/// A drag, a split or another active tab ends the range.
pub fn selected(group: &Group, range: Option<&Range>) -> Vec<Tab> {
    let Some(range) = range else { return Vec::new() };
    if group.id != range.group || group.shown().map(tab_key).as_ref() != Some(&range.anchor) {
        return Vec::new();
    }
    let chosen = group.tabs.iter().skip(range.start).take(range.keys.len());
    if chosen.clone().map(tab_key).eq(range.keys.iter().cloned()) { chosen.cloned().collect() } else { Vec::new() }
}

pub fn closable(tab: &Tab) -> bool {
    *tab != Tab::Chat
}

pub fn targets(group: &Group, target: &Tab, range: Option<&Range>, close: Close) -> Vec<Tab> {
    let Some(at) = group.tabs.iter().position(|tab| tab == target) else { return Vec::new() };
    let tabs = match close {
        Close::All => group.tabs.clone(),
        Close::Right => group.tabs[at + 1..].to_vec(),
        Close::Others => group.tabs.iter().filter(|tab| *tab != target).cloned().collect(),
        Close::One => {
            let selected = selected(group, range);
            if selected.contains(target) { selected } else { vec![target.clone()] }
        }
    };
    tabs.into_iter().filter(closable).collect()
}

/// `file` of the session's folder `root`, in the root's own way of writing paths.
pub fn file_path(root: &str, file: &str) -> String {
    let separator = if root.contains('\\') { "\\" } else { "/" };
    format!("{}{separator}{}", root.trim_end_matches(['\\', '/']), file.replace('/', separator))
}

/// What the window holds of a browser tab: never part of a saved layout.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserView {
    pub location: Option<String>,
    pub muted: bool,
    pub title: String,
    pub audible: bool,
}

pub type BrowserViews = BTreeMap<String, BrowserView>;

/// An agent's tab starts without sound, as its page does.
pub fn browser_view(views: &BrowserViews, key: &str) -> BrowserView {
    views.get(key).cloned().unwrap_or_else(|| BrowserView { muted: key.starts_with("browser:agent-"), ..Default::default() })
}

#[derive(Clone, Debug)]
pub struct Closed {
    pub tab: Tab,
    origin: Origin,
    pub browser: Option<BrowserView>,
}

const KEPT: usize = 20;

/// Closes `tabs`, the latest first in `history`. Neither a shell nor a page an agent had opened comes back.
pub fn close(panes: &Panes, tabs: &[Tab], history: &mut Vec<Closed>, browsers: &BrowserViews) -> Panes {
    let mut panes = panes.clone();
    for key in tabs.iter().map(tab_key) {
        let Some(tab) = panes.group_of(&key).and_then(|(_, group)| Some(group.tabs[group.position(&key)?].clone())).filter(closable) else { continue };
        let after = panes.remove(&key);
        if !matches!(tab, Tab::Terminal { .. }) && agent_tab_id(&tab).is_none() {
            history.retain(|closed| tab_key(&closed.tab) != key);
            let browser = browsers.get(&key).map(|view| BrowserView { location: view.location.clone(), muted: view.muted, ..Default::default() });
            history.insert(0, Closed { tab, origin: Origin { before: panes, after: after.clone() }, browser });
            history.truncate(KEPT);
        }
        panes = after;
    }
    panes
}

/// The panes with the tab closed last back in them, and that tab.
pub fn reopen(panes: &Panes, history: &mut Vec<Closed>, exists: impl Fn(&str) -> bool) -> Option<(Panes, Closed)> {
    while !history.is_empty() {
        let closed = history.remove(0);
        if !panes.contains(&tab_key(&closed.tab)) && tab_session(&closed.tab).is_none_or(&exists) {
            return Some((panes.restore(closed.tab.clone(), Some(&closed.origin)), closed));
        }
    }
    None
}
