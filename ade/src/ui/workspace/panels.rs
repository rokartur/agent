//! The right panel is the thread's, as in T3 Code: its tabs, and whether it is open or maximized, come and go with it.

use std::collections::{BTreeMap, HashMap};

use ade_core::layout::Tab;
use gpui_kit::{Context, Window};

use super::{Open, Workspace};
use crate::ui::dock::layout::{Dock, Node, Origin, Region, agent_tab_id, tab_key};
use crate::ui::dock::selection::Closed;

/// The right panel of a thread that is not in front.
#[derive(Default)]
pub struct Panel {
    dock: Option<Dock>,
    maximized: bool,
    closed: Vec<Closed>,
    /// Its views that hold what a new one would not have: a shell's screen, a page, an editor's place and history.
    views: HashMap<String, Open>,
}

impl Panel {
    pub fn saved(dock: Dock) -> Panel {
        Panel { dock: Some(dock), ..Panel::default() }
    }

    pub(super) fn has(&self, key: &str) -> bool {
        self.tabs().any(|tab| tab_key(tab) == key)
    }

    fn tabs(&self) -> impl Iterator<Item = &Tab> {
        self.dock.iter().flat_map(|dock| dock.node.groups()).flat_map(|group| &group.tabs)
    }
}

/// An agent's page lives in the host, and what follows the thread is made anew from it.
fn outlives_the_front(tab: &Tab) -> bool {
    matches!(tab, Tab::Terminal { .. } | Tab::Browser { .. } | Tab::File { .. } | Tab::Lane { .. }) && agent_tab_id(tab).is_none()
}

fn is_untouched(dock: &Dock) -> bool {
    !dock.open && matches!(&dock.node, Node::Group(group) if group.tabs.is_empty())
}

impl Workspace {
    /// Puts the panel of `was` away and brings that of the thread in front. The panel of a window without a thread is
    /// the first thread's that comes. The panel of an archived thread stays, for the undo to bring its shells back.
    pub(super) fn swap_panel(&mut self, was: Option<String>, now: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(panes) = self.panes.clone() else { return };
        let next = now.and_then(|now| self.panels.remove(now));
        if was.is_none() && next.is_none() {
            return self.save_layout(cx);
        }
        let mut next = next.unwrap_or_default();
        if let Some(was) = was {
            let mut views = HashMap::new();
            for tab in panes.right.iter().flat_map(|dock| dock.node.groups()).flat_map(|group| &group.tabs) {
                let key = tab_key(tab);
                if let Some(mut open) = self.tabs.remove(&key).filter(|_| outlives_the_front(tab)) {
                    if std::mem::replace(&mut open.shown, false) {
                        open.view.clone().show(false, window, cx);
                    }
                    views.insert(key, open);
                }
            }
            let away = Panel { dock: panes.right.clone(), maximized: self.maximized, closed: std::mem::take(&mut self.closed), views };
            self.panels.insert(was, away);
        }
        self.tabs.extend(next.views.drain());
        self.closed = std::mem::take(&mut next.closed);
        self.maximized = next.maximized;
        self.selection = None;
        self.panel_menu = false;
        self.panes = Some(panes.with_right(next.dock));
        self.save_layout(cx);
        cx.notify();
    }

    pub(super) fn save_layout(&mut self, cx: &mut Context<Self>) {
        let Some(panes) = &self.panes else { return };
        let mut panels: BTreeMap<String, Dock> = self.panels.iter().filter_map(|(id, panel)| Some((id.clone(), panel.dock.clone()?))).collect();
        if let Some(((chat, _), dock)) = self.chat_was.as_ref().zip(panes.right.as_ref()) {
            panels.insert(chat.clone(), dock.clone());
        }
        panels.retain(|_, dock| !is_untouched(dock));
        let layout = panes.saved(panels);
        self.writer.update(cx, |writer, cx| writer.update(layout, cx));
    }

    /// The shells of the window, those in the panels of other threads included.
    pub(super) fn terminals(&self) -> Vec<&str> {
        let shown = self.panes.iter().flat_map(|panes| panes.all_tabs());
        let away = self.panels.values().flat_map(Panel::tabs);
        shown.chain(away).filter_map(|tab| if let Tab::Terminal { terminal } = tab { Some(terminal.as_str()) } else { None }).collect()
    }

    /// Takes the tab `key` out of the window, or of the panel of a thread that is not in front.
    pub(super) fn remove_tab(&mut self, key: &str, cx: &mut Context<Self>) {
        let Some(panes) = self.panes.clone() else { return };
        if panes.contains(key) {
            return self.change(panes.remove(key), cx);
        }
        let Some(panel) = self.panels.values_mut().find(|panel| panel.has(key)) else { return };
        panel.dock = panes.with_right(panel.dock.take()).remove(key).right;
        panel.views.remove(key);
        self.save_layout(cx);
        cx.notify();
    }

    /// A tab that had a window of its own comes home to the panel it left; false when that is not away.
    pub(super) fn return_to_panel(&mut self, thread: Option<&String>, tab: &Tab, origin: &Origin, cx: &mut Context<Self>) -> bool {
        let from_panel = origin.before.group_of(&tab_key(tab)).is_some_and(|(region, _)| region == Region::Right);
        let Some((panes, panel)) = self.panes.as_ref().zip(thread.filter(|_| from_panel).and_then(|thread| self.panels.get_mut(thread))) else { return false };
        panel.dock = panes.with_right(panel.dock.take()).open_dock(Region::Right, true).restore(tab.clone(), Some(origin)).right;
        self.save_layout(cx);
        cx.notify();
        true
    }
}
