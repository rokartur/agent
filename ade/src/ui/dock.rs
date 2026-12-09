//! The window's panes as a kit dock: the chat in the center, the diff and the files in the right dock, a tab per
//! terminal in the bottom dock. A tab drags to another group, or to a group's edge to split it; a moved tab keeps its
//! entity, so its state. `DockArea::dump` is the layout as a serializable value.

use gpui_kit::component::dock::{
    BasePanel, DockArea, DockAreaState, DockLayout, DockPlacement, DockSkin, DockState, PaneRef, Panel, PanelEvent, PanelId, PanelInfo, PanelState, panel_handle, register_panel,
};
use gpui_kit::*;

use crate::ui::files::FilesView;
use crate::ui::term::TerminalView;

/// Written into `DockArea::dump`, so a layout an older build saved can be told apart.
const LAYOUT_VERSION: usize = 1;
const RIGHT_WIDTH: Pixels = px(360.);
const POP_OUT_SIZE: Size<Pixels> = size(px(720.), px(560.));
const PLACEMENTS: [DockPlacement; 4] = [DockPlacement::Center, DockPlacement::Left, DockPlacement::Right, DockPlacement::Bottom];

pub const CHAT: &str = "Chat";
pub const DIFF: &str = "Diff";
pub const FILES: &str = "Files";
pub const TERMINAL: &str = "Terminal";

/// A tab whose content follows the shown session: the window swaps the view, the tab keeps its place in the layout.
pub struct Tab {
    name: &'static str,
    view: AnyView,
    active: bool,
    focus: FocusHandle,
    /// Wraps the title, in a hover card for the chat's.
    card: Option<Box<Wrap>>,
}

type Wrap = dyn Fn(AnyElement, &App) -> AnyElement;

impl Tab {
    pub fn new(name: &'static str, view: impl Into<AnyView>, cx: &mut App) -> Entity<Tab> {
        let view = view.into();
        cx.new(|cx| Tab { name, view, active: false, focus: cx.focus_handle(), card: None })
    }

    pub fn set_card(&mut self, card: impl Fn(AnyElement, &App) -> AnyElement + 'static) {
        self.card = Some(Box::new(card));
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
    fn title(&mut self, _: &mut Window, cx: &mut Context<Tab>) -> impl IntoElement {
        let title = self.name.into_any_element();
        match &self.card {
            Some(card) => card(title, cx),
            None => title,
        }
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

/// Puts a saved layout into `area`, with the window's own `tabs` (chat, diff, files) and the `terminals` in it; a tab
/// the layout lacks goes to its default dock. A
/// terminal tab whose terminal is not among them, another worktree's or one that ended, is left out. Returns the
/// terminals the layout has no tab for.
pub fn restore(area: &Entity<DockArea>, mut state: DockAreaState, tabs: [&Entity<Tab>; 3], terminals: &[Entity<TerminalView>], window: &mut Window, cx: &mut App) -> Vec<Entity<TerminalView>> {
    if state.version != Some(LAYOUT_VERSION) {
        return Vec::new();
    }
    for tab in tabs {
        let tab = tab.downgrade();
        let name = tab.upgrade().expect("the window's tab").read(cx).name;
        register_panel(cx, name, move |_, _, _| panel_handle(tab.upgrade().expect("the window's tab outlives its layout")));
    }
    let live: Vec<(String, WeakEntity<TerminalView>)> = terminals.iter().map(|view| (view.read(cx).terminal.id.clone(), view.downgrade())).collect();
    let ids: Vec<String> = live.iter().map(|(id, _)| id.clone()).collect();
    register_panel(cx, TERMINAL, move |build, _, _| {
        let id = terminal_id(build.state());
        let (_, view) = live.iter().find(|(live, _)| Some(live.as_str()) == id).expect("a terminal tab left in the layout");
        panel_handle(view.upgrade().expect("a shown terminal"))
    });
    drop_gone_terminals(&mut state.center, &ids);
    for dock in [&mut state.left_dock, &mut state.right_dock, &mut state.bottom_dock].into_iter().flatten() {
        let mut panel = dock.panel().clone();
        drop_gone_terminals(&mut panel, &ids);
        *dock = DockState::new(panel, dock.placement(), dock.size(), dock.open());
    }
    if let Err(error) = area.update(cx, |area, cx| area.load(state, window, cx)) {
        eprintln!("ade: cannot restore the layout: {error}");
    }
    // A layout saved while a tab was popped out has no place for it.
    for (tab, placement, size) in [(tabs[0], DockPlacement::Center, None), (tabs[1], DockPlacement::Right, Some(RIGHT_WIDTH)), (tabs[2], DockPlacement::Right, Some(RIGHT_WIDTH))] {
        if area.read(cx).panel(PanelId::from(tab.entity_id())).is_none() {
            area.update(cx, |area, cx| area.add_panel_view(panel_handle(tab.clone()), placement, size, window, cx));
        }
    }
    terminals.iter().filter(|view| area.read(cx).panel(PanelId::from(view.entity_id())).is_none()).cloned().collect()
}

fn terminal_id(panel: &PanelState) -> Option<&str> {
    match &panel.info {
        PanelInfo::Panel(info) if panel.panel_name == TERMINAL => info["terminal"].as_str(),
        _ => None,
    }
}

/// The kit's load drops the groups this empties and clamps their shown tab.
fn drop_gone_terminals(panel: &mut PanelState, live: &[String]) {
    let gone = |child: &PanelState| child.panel_name == TERMINAL && terminal_id(child).is_none_or(|id| !live.iter().any(|live| live == id));
    if let PanelInfo::Tabs { active_index } = &mut panel.info {
        *active_index -= panel.children.iter().take(*active_index).filter(|child| gone(child)).count();
    }
    panel.children.retain(|child| !gone(child));
    for child in &mut panel.children {
        drop_gone_terminals(child, live);
    }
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
    let focused = focused(area, window, cx);
    let dock = area.read(cx);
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

/// The tab holding focus, when one does.
pub fn focused(area: &Entity<DockArea>, window: &Window, cx: &App) -> Option<PanelId> {
    let dock = area.read(cx);
    PLACEMENTS
        .into_iter()
        .filter_map(|placement| dock.layout(placement))
        .flat_map(|tree| tree.panels().collect::<Vec<_>>())
        .find(|panel| dock.panel(*panel).is_some_and(|view| view.focus_handle(cx).contains_focused(window, cx)))
}

/// Moves `panel` out of `main` into a window of its own, entity and state included; closing that window puts it back
/// in the dock it left.
// shortcut: it goes back to its dock, not to its old group or index; keep the `NodeId` once splits make that matter.
pub fn pop_out<P: Panel>(main: &Entity<DockArea>, panel: Entity<P>, title: SharedString, window: &mut Window, cx: &mut App) {
    let id = PanelId::from(panel.entity_id());
    let Some(placement) = placement_of(main.read(cx), id) else { return };
    let size = main.read(cx).dock_size(placement);
    main.update(cx, |area, cx| area.remove_panel(panel.clone(), window, cx));
    let (main, home) = (main.clone(), window.window_handle());
    let options = WindowOptions {
        titlebar: Some(TitlebarOptions { title: Some(title), ..Default::default() }),
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, POP_OUT_SIZE, cx))),
        ..Default::default()
    };
    cx.open_window(options, move |window, cx| {
        let (area, _) = DockSkin::dock_area("ade-pop-out", None, window, cx);
        area.update(cx, |area, cx| area.set_center(DockLayout::tabs().panel_view(panel_handle(panel.clone()), cx), window, cx));
        let popped = area.clone();
        window.on_window_should_close(cx, move |window, cx| {
            popped.update(cx, |area, cx| area.remove_panel(panel.clone(), window, cx));
            let _ = home.update(cx, |_, window, cx| {
                main.update(cx, |area, cx| area.add_panel_view(panel_handle(panel.clone()), placement, size, window, cx));
                reveal(&main, id, window, cx);
            });
            true
        });
        cx.new(|cx| gpui_kit::base::Root::new(area, window, cx))
    })
    .detach();
}

/// The dock holding `panel`; None once it moved to a window of its own.
pub fn placement_of(area: &DockArea, panel: PanelId) -> Option<DockPlacement> {
    PLACEMENTS.into_iter().find(|placement| area.layout(*placement).is_some_and(|tree| tree.contains_panel(panel)))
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

#[cfg(test)]
mod tests {
    use super::{PanelInfo, PanelState, TERMINAL, drop_gone_terminals};

    #[test]
    fn a_gone_terminal_leaves_its_group_and_the_shown_tab_stays() {
        let terminal = |id: &str| PanelState { info: PanelInfo::panel(serde_json::json!({ "terminal": id })), ..PanelState::new(TERMINAL) };
        let mut group = PanelState { info: PanelInfo::tabs(2), children: vec![terminal("a"), terminal("gone"), terminal("b")], ..PanelState::new("TabPanel") };
        drop_gone_terminals(&mut group, &["a".into(), "b".into()]);
        assert_eq!(group.children, [terminal("a"), terminal("b")]);
        assert_eq!(group.info, PanelInfo::tabs(1));
    }
}
