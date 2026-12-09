//! The window's panes as a kit dock: the chat in the center, the diff and the files in the right dock, a tab per
//! terminal in the bottom dock. A tab drags to another group, or to a group's edge to split it; a moved tab keeps its
//! entity, so its state. `DockArea::dump` is the layout as a serializable value.

use gpui_kit::component::dock::{BasePanel, DockArea, DockLayout, DockPlacement, DockSkin, PaneRef, Panel, PanelEvent, PanelId, panel_handle};
use gpui_kit::*;

use crate::ui::files::FilesView;

/// Written into `DockArea::dump`, so a layout an older build saved can be told apart.
const LAYOUT_VERSION: usize = 1;
const RIGHT_WIDTH: Pixels = px(360.);
const PLACEMENTS: [DockPlacement; 4] = [DockPlacement::Center, DockPlacement::Left, DockPlacement::Right, DockPlacement::Bottom];

pub const CHAT: &str = "Chat";
pub const DIFF: &str = "Diff";
pub const FILES: &str = "Files";

/// A tab whose content follows the shown session: the window swaps the view, the tab keeps its place in the layout.
pub struct Tab {
    name: &'static str,
    view: AnyView,
    active: bool,
    focus: FocusHandle,
}

impl Tab {
    pub fn new(name: &'static str, view: impl Into<AnyView>, cx: &mut App) -> Entity<Tab> {
        let view = view.into();
        cx.new(|cx| Tab { name, view, active: false, focus: cx.focus_handle() })
    }

    pub fn set_view(&mut self, view: impl Into<AnyView>, cx: &mut Context<Tab>) {
        self.view = view.into();
        self.refresh_files(cx);
        cx.notify();
    }

    /// The files are listed while their tab shows, not while it sits behind another.
    fn refresh_files(&self, cx: &mut Context<Tab>) {
        if let (true, Ok(files)) = (self.active, self.view.clone().downcast::<FilesView>()) {
            files.update(cx, |files, cx| files.refresh(cx));
        }
    }
}

impl BasePanel for Tab {
    fn panel_name(&self) -> &'static str {
        self.name
    }

    fn closable(&self, _: &App) -> bool {
        false
    }

    fn set_active(&mut self, active: bool, _: &mut Window, cx: &mut Context<Tab>) {
        self.active = active;
        self.refresh_files(cx);
    }
}

impl Panel for Tab {
    fn title(&mut self, _: &mut Window, _: &mut Context<Tab>) -> impl IntoElement {
        self.name
    }

    fn inner_padding(&self, _: &App) -> bool {
        false
    }

    /// The chat alone in its group draws no title row, as before the dock.
    fn title_bar(&self, _: &App) -> bool {
        self.name != CHAT
    }
}

impl EventEmitter<PanelEvent> for Tab {}

impl Focusable for Tab {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Tab {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Tab>) -> impl IntoElement {
        let ring = crate::ui::arc::focus_ring(self.focus.is_focused(window), window, cx);
        div().id(self.name).test_support().relative().size_full().child(self.view.clone()).children(ring)
    }
}

/// The window's dock: `chat` in the center, `diff` and `files` as tabs of the right dock; terminals add the bottom dock.
pub fn area(chat: Entity<Tab>, diff: Entity<Tab>, files: Entity<Tab>, window: &mut Window, cx: &mut App) -> Entity<DockArea> {
    let (area, _) = DockSkin::dock_area("ade", Some(LAYOUT_VERSION), window, cx);
    area.update(cx, |area, cx| {
        area.set_center(DockLayout::tabs().panel_view(panel_handle(chat), cx), window, cx);
        area.set_dock(DockPlacement::Right, DockLayout::tabs().panel_view(panel_handle(diff), cx).panel_view(panel_handle(files), cx), window, cx);
        area.set_dock_size(DockPlacement::Right, RIGHT_WIDTH, window, cx);
    });
    area
}

/// Shows `panel` in its group, opening the dock it sits in when that is closed; returns the tab the group showed before.
pub fn reveal(area: &Entity<DockArea>, panel: PanelId, window: &mut Window, cx: &mut App) -> Option<PanelId> {
    let shown = tabs_of(area.read(cx), panel).map(|(panels, active)| panels[active]);
    area.update(cx, |area, cx| {
        for placement in [DockPlacement::Left, DockPlacement::Right, DockPlacement::Bottom] {
            if !area.is_dock_open(placement) && area.layout(placement).is_some_and(|tree| tree.contains_panel(panel)) {
                area.toggle_dock(placement, window, cx);
            }
        }
        area.select_panel(panel, window, cx);
    });
    shown
}

/// Shows the tab `by` steps from the shown one, in the group holding focus when it has several tabs, else in the one
/// holding `fallback`; returns the tab shown before and the one shown now.
pub fn step(area: &Entity<DockArea>, fallback: PanelId, by: isize, window: &mut Window, cx: &mut App) -> Option<(PanelId, PanelId)> {
    let dock = area.read(cx);
    let focused = PLACEMENTS
        .into_iter()
        .filter_map(|placement| dock.layout(placement))
        .flat_map(|tree| tree.panels().collect::<Vec<_>>())
        .find(|panel| dock.panel(*panel).is_some_and(|view| view.focus_handle(cx).contains_focused(window, cx)));
    // A lone tab, the chat's most often, has nothing to step to: the keys then step the fallback's group.
    let (panels, active) = focused.and_then(|panel| tabs_of(dock, panel)).filter(|(panels, _)| panels.len() > 1).or_else(|| tabs_of(dock, fallback))?;
    let next = panels[(active as isize + by).rem_euclid(panels.len() as isize) as usize];
    reveal(area, next, window, cx);
    Some((panels[active], next))
}

/// The shown tab of each group in the window's open docks, left to right then the bottom dock.
pub fn shown_panels(area: &Entity<DockArea>, cx: &App) -> Vec<PanelId> {
    let area = area.read(cx);
    let mut shown = Vec::new();
    for placement in [DockPlacement::Left, DockPlacement::Center, DockPlacement::Right, DockPlacement::Bottom] {
        if placement != DockPlacement::Center && !area.is_dock_open(placement) {
            continue;
        }
        let Some(tree) = area.layout(placement) else { continue };
        for panel in tree.panels() {
            if let Some((panels, active)) = tabs_of(area, panel).filter(|(panels, _)| panels[0] == panel) {
                shown.push(panels[active]);
            }
        }
    }
    shown
}

/// The tabs of the group holding `panel`, and the index of the shown one.
fn tabs_of(area: &DockArea, panel: PanelId) -> Option<(Vec<PanelId>, usize)> {
    PLACEMENTS.into_iter().find_map(|placement| {
        let tree = area.layout(placement)?;
        match tree.find_node(tree.find_panel_node(panel)?)?.kind() {
            PaneRef::Tabs { panels, active_ix } => Some((panels.to_vec(), active_ix)),
            PaneRef::Split { .. } => None,
        }
    })
}

/// The group holding `panel`, wherever it sits.
#[cfg(test)]
pub fn group_of(area: &DockArea, panel: PanelId) -> Option<gpui_kit::component::dock::NodeId> {
    PLACEMENTS.into_iter().find_map(|placement| area.layout(placement)?.find_panel_node(panel))
}
