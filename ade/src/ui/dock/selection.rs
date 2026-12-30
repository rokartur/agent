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

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::layout::{Region, Zone, agent_tab};
    use super::*;

    fn file(id: &str) -> Tab {
        Tab::File { id: id.into(), session: "alpha".into(), path: format!("{id}.txt"), line: None, column: None, preview: None, document: false }
    }

    fn example() -> Panes {
        let layout: ade_core::layout::Layout = serde_json::from_value(json!({
            "center": { "kind": "tabs", "tabs": [{ "kind": "chat" }], "active": 0 }, "left": null, "bottom": null,
            "right": { "size": 540, "open": true, "node": { "kind": "tabs", "active": 3, "tabs": [
                { "kind": "diff" }, file("a"), file("b"), file("c"), { "kind": "files" }, { "kind": "terminal", "terminal": "alpha-42" }, { "kind": "device" },
            ] } },
        }))
        .unwrap();
        layout.into()
    }

    fn of<'a>(panes: &'a Panes, key: &str) -> &'a Group {
        panes.group_of(key).unwrap().1
    }

    fn keys(tabs: &[Tab]) -> Vec<String> {
        tabs.iter().map(tab_key).collect()
    }

    #[test]
    fn a_range_works_both_ways_and_closing_takes_any_tab_but_the_chat() {
        let panes = example();
        let group = of(&panes, "file:c");
        let chosen = range(group, 1);
        assert_eq!(keys(&selected(group, chosen.as_ref())), ["file:a", "file:b", "file:c"]);
        assert!(range(group, 3).is_none());
        assert_eq!(keys(&selected(group, range(group, 6).as_ref())), ["file:c", "files", "terminal:alpha-42", "device"]);
        let close = |at: usize, close| keys(&targets(group, &group.tabs[at], chosen.as_ref(), close));
        assert_eq!(close(2, Close::One), ["file:a", "file:b", "file:c"]);
        assert_eq!(close(5, Close::One), ["terminal:alpha-42"]);
        assert_eq!(close(2, Close::Others), ["diff", "file:a", "file:c", "files", "terminal:alpha-42", "device"]);
        assert_eq!(close(2, Close::Right), ["file:c", "files", "terminal:alpha-42", "device"]);
        assert_eq!(close(2, Close::All).len(), 7);
        assert_eq!(close(0, Close::One), ["diff"]);
        let center = of(&panes, "chat");
        assert!(targets(center, &Tab::Chat, None, Close::All).is_empty());
        assert!(selected(&Group { active: 0, ..group.clone() }, chosen.as_ref()).is_empty());
    }

    #[test]
    fn the_last_closed_comes_back_first_but_never_a_shell_or_a_gone_session() {
        let before = example();
        let mut history = Vec::new();
        let mut next = close(&before, &of(&before, "file:c").tabs, &mut history, &BrowserViews::new());
        assert!(!next.is_open(Region::Right) && !next.contains("diff"));
        let mut restored = Vec::new();
        while let Some((panes, closed)) = reopen(&next, &mut history, |_| true) {
            restored.push(tab_key(&closed.tab));
            next = panes;
        }
        assert_eq!(restored, ["device", "files", "file:c", "file:b", "file:a", "diff"]);
        assert_eq!(keys(&of(&next, "file:a").tabs), ["diff", "file:a", "file:b", "file:c", "files", "device"]);
        next = close(&next, &[file("a"), file("b")], &mut history, &BrowserViews::new()).show(file("b"));
        assert!(reopen(&next, &mut history, |_| false).is_none() && history.is_empty());
    }

    #[test]
    fn a_stale_range_closes_nothing_and_a_restore_keeps_newer_tabs() {
        let original = example();
        let group = of(&original, "file:c");
        let stale = range(group, 1);
        let next = original.move_tab("file:a", group.id, Zone::Bottom, None);
        assert!(selected(of(&next, "file:c"), stale.as_ref()).is_empty());
        let mut history = Vec::new();
        let changed = close(&next, &[file("a")], &mut history, &BrowserViews::new()).show(Tab::Browser { instance: Some("second".into()), profile: None });
        let (restored, _) = reopen(&changed, &mut history, |_| true).unwrap();
        assert!(restored.contains("browser:second") && restored.contains("file:a"));
    }

    #[test]
    fn a_files_caption_changes_in_place_and_its_path_is_written_as_its_owner_does() {
        let next = example().update("file:c", |tab| {
            if let Tab::File { path, .. } = tab {
                *path = "src/code.rs".into();
            }
        });
        assert!(matches!(of(&next, "file:c").shown(), Some(Tab::File { path, .. }) if path == "src/code.rs"));
        assert_eq!([file_path("C:\\repo\\", "src/code.rs"), file_path("/repo/", "src/code.rs"), file_path("/", "src/code.rs")], ["C:\\repo\\src\\code.rs", "/repo/src/code.rs", "/src/code.rs"]);
    }

    #[test]
    fn a_side_chat_opens_in_the_right_panel_even_when_it_was_hidden() {
        let panel = example().show_in_panel("reply");
        assert_eq!((panel.group_of("lane:reply").unwrap().0, panel.group_of("chat").unwrap().0), (Region::Right, Region::Center));
        let again = panel.show(Tab::Diff).open_dock(Region::Right, false).show_in_panel("reply");
        assert!(again.is_open(Region::Right));
        let group = of(&again, "lane:reply");
        assert_eq!(group.shown().map(tab_key).as_deref(), Some("lane:reply"));
        assert_eq!(keys(&group.tabs).iter().filter(|key| *key == "lane:reply").count(), 1);
    }

    #[test]
    fn a_sessions_panel_comes_back_only_while_its_session_exists() {
        let (review, linked) = (Tab::ReviewDiff { session: "alpha".into() }, Tab::LinkedItems { session: "beta".into() });
        let original = example().show(review.clone()).show(linked.clone());
        let mut history = Vec::new();
        let after = close(&original, &[review.clone(), linked], &mut history, &BrowserViews::new());
        assert!(after.contains("diff"));
        let (restored, closed) = reopen(&after, &mut history, |id| id == "alpha").unwrap();
        assert_eq!(closed.tab, review);
        assert!(restored.contains("review_diff:alpha") && history.is_empty());
    }

    #[test]
    fn a_closed_tab_of_an_agent_does_not_come_back_and_one_starts_without_sound() {
        let tab = agent_tab("5f0c", "default");
        let mut history = Vec::new();
        let closed = close(&example().show(tab.clone()), std::slice::from_ref(&tab), &mut history, &BrowserViews::new());
        assert!(!closed.contains(&tab_key(&tab)) && history.is_empty());
        assert!(browser_view(&BrowserViews::new(), &tab_key(&tab)).muted && !browser_view(&BrowserViews::new(), "browser").muted);
    }
}
