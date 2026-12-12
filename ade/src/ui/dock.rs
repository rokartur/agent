//! The window's panes as a kit dock: the chat in the center, the diff and the files in the right dock, a tab per
//! terminal in the bottom dock. A tab drags to another group, or to a group's edge to split it; a moved tab keeps its
//! entity, so its state. `DockArea::dump` is the layout as a serializable value.

use gpui_kit::base::Placement;
use gpui_kit::component::dock::{
    BasePanel, DockArea, DockAreaState, DockLayout, DockPlacement, DockSkin, DockState, InsertTarget, NodeId, PaneRef, Panel, PanelEvent, PanelId, PanelInfo, PanelState, panel_handle, register_panel,
};
use gpui_kit::component::menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, IconName, v_flex};
use gpui_kit::*;

use crate::ui::browser::{BROWSER, Browser};
use crate::ui::files::FilesView;
use crate::ui::lane::Lane;
use crate::ui::term::{self, NewTerminal, RunScript, TerminalView, Terminals};
use crate::ui::{self, Variant};
use crate::workspace::QuickCommand;
use crate::{NewSession, OpenBrowser, ShowFiles};

/// Written into `DockArea::dump`, so a layout an older build saved can be told apart.
const LAYOUT_VERSION: usize = 1;
const RIGHT_WIDTH: Pixels = px(360.);
const POP_OUT_SIZE: Size<Pixels> = size(px(720.), px(560.));
const PLACEMENTS: [DockPlacement; 4] = [DockPlacement::Center, DockPlacement::Left, DockPlacement::Right, DockPlacement::Bottom];

pub const CHAT: &str = "Chat";
pub const DIFF: &str = "Diff";
pub const FILES: &str = "Files";
pub const OVERVIEW: &str = "Overview";
pub const TERMINAL: &str = "Terminal";
pub const LANE: &str = "Lane";

/// A tab whose content follows the shown session: the window swaps the view, the tab keeps its place in the layout.
pub struct Tab {
    name: &'static str,
    view: AnyView,
    active: bool,
    focus: FocusHandle,
    /// Wraps the title, in a hover card for the chat's.
    card: Option<Box<Wrap>>,
    place: Place,
    /// The dock `area` put it in, which its context menu splits.
    area: WeakEntity<DockArea>,
}

/// The shown session's folder and branch, drawn in each pane's header; its id is what a tab's Copy tab ID copies.
#[derive(Clone, Default, PartialEq)]
pub struct Place {
    pub session: String,
    pub cwd: String,
    pub branch: Option<String>,
    /// The terminals of that folder, which run the quick commands of the `+` menu.
    pub terminals: Option<WeakEntity<Terminals>>,
}

type Wrap = dyn Fn(AnyElement, &App) -> AnyElement;

impl Tab {
    pub fn new(name: &'static str, view: impl Into<AnyView>, cx: &mut App) -> Entity<Tab> {
        let view = view.into();
        cx.new(|cx| Tab { name, view, active: false, focus: cx.focus_handle(), card: None, place: Place::default(), area: WeakEntity::new_invalid() })
    }

    pub fn set_card(&mut self, card: impl Fn(AnyElement, &App) -> AnyElement + 'static) {
        self.card = Some(Box::new(card));
    }

    pub fn set_place(&mut self, place: Place, cx: &mut Context<Tab>) {
        if self.place != place {
            self.place = place;
            cx.notify();
        }
    }

    pub fn set_view(&mut self, view: impl Into<AnyView>, cx: &mut Context<Tab>) {
        if let Ok(files) = self.view.clone().downcast::<FilesView>() {
            files.update(cx, |files, cx| files.set_shown(false, cx));
        }
        self.view = view.into();
        self.show_files(cx);
        cx.notify();
    }

    /// The chat alone in the center draws no title row and no folder line, as before the dock: its folder and branch
    /// are in the window's title bar. Beside a lane it draws both, so the two threads start at one height.
    fn header(&self, cx: &App) -> bool {
        self.name != CHAT || self.area.upgrade().and_then(|area| area.read(cx).layout(DockPlacement::Center).map(|tree| tree.panels().count() > 1)).unwrap_or(false)
    }

    /// The files are listed and watched while their tab shows, not while it sits behind another.
    fn show_files(&self, cx: &mut Context<Tab>) {
        if let Ok(files) = self.view.clone().downcast::<FilesView>() {
            files.update(cx, |files, cx| files.set_shown(self.active, cx));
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
        self.show_files(cx);
    }
}

impl Panel for Tab {
    fn title(&mut self, _: &mut Window, cx: &mut Context<Tab>) -> impl IntoElement {
        let (area, panel, id) = (self.area.clone(), PanelId::from(cx.entity_id()), self.place.session.clone());
        let title = div().id(SharedString::from(format!("tab-{}", self.name))).child(self.name).context_menu(move |menu, _, cx| tab_menu(menu, &area, panel, &id, cx)).into_any_element();
        match &self.card {
            Some(card) => card(title, cx),
            None => title,
        }
    }

    fn title_suffix(&mut self, _: &mut Window, _: &mut Context<Tab>) -> Option<impl IntoElement> {
        Some(new_tab_button(self.name, self.place.terminals.clone().unwrap_or_else(WeakEntity::new_invalid), &self.focus))
    }

    fn inner_padding(&self, _: &App) -> bool {
        false
    }

    fn title_bar(&self, cx: &App) -> bool {
        self.header(cx)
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
        let ring = ui::focus_ring(self.focus.is_focused(window), window, cx);
        // The right panel's tabs draw none, as in T3 Code: the chat's top bar and its details card show the folder and branch.
        let line = (self.name == CHAT && self.header(cx)).then(|| div().px_2().child(subtitle(self.name, &self.place.cwd, self.place.branch.as_deref(), cx)));
        v_flex().id(self.name).test_support().relative().size_full().children(line).child(div().flex_1().min_h_0().child(self.view.clone())).children(ring)
    }
}

/// The window's dock: `chat` in the center, `diff`, `files` and `overview` as tabs of the right dock; terminals add the
/// bottom dock.
pub fn area(chat: Entity<Tab>, diff: Entity<Tab>, files: Entity<Tab>, overview: Entity<Tab>, window: &mut Window, cx: &mut App) -> Entity<DockArea> {
    let (area, skin) = DockSkin::dock_area("ade", Some(LAYOUT_VERSION), window, cx);
    // The window's title bar has the dock toggles; the kit's copy lands on whichever group sits rightmost, a lane's.
    skin.set_toggle_button_visible(false, cx);
    for tab in [&chat, &diff, &files, &overview] {
        tab.update(cx, |tab, _| tab.area = area.downgrade());
    }
    area.update(cx, |area, cx| {
        area.set_center(DockLayout::tabs().panel_view(panel_handle(chat), cx), window, cx);
        area.set_dock(DockPlacement::Right, DockLayout::tabs().panel_view(panel_handle(diff), cx).panel_view(panel_handle(files), cx).panel_view(panel_handle(overview), cx), window, cx);
        area.set_dock_size(DockPlacement::Right, RIGHT_WIDTH, window, cx);
    });
    area
}

/// Puts a saved layout into `area`, with the window's own `tabs` (chat, diff, files, overview), the `terminals` and the `lanes`
/// in it; a tab the layout lacks goes to its default dock. A terminal tab whose terminal is not among them, another
/// worktree's or one that ended, is left out, and so is a lane whose session is not. Returns the terminals the layout
/// has no tab for.
pub fn restore(
    area: &Entity<DockArea>,
    mut state: DockAreaState,
    tabs: [&Entity<Tab>; 4],
    terminals: &[Entity<TerminalView>],
    lanes: &[Entity<Lane>],
    window: &mut Window,
    cx: &mut App,
) -> Vec<Entity<TerminalView>> {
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
        let id = saved_id(build.state(), TERMINAL);
        let (_, view) = live.iter().find(|(live, _)| Some(live.as_str()) == id).expect("a terminal tab left in the layout");
        panel_handle(view.upgrade().expect("a shown terminal"))
    });
    let open: Vec<(String, WeakEntity<Lane>)> = lanes.iter().map(|lane| (lane.read(cx).id(cx).to_string(), lane.downgrade())).collect();
    let sessions: Vec<String> = open.iter().map(|(id, _)| id.clone()).collect();
    register_panel(cx, LANE, move |build, _, _| {
        let id = saved_id(build.state(), LANE);
        let (_, lane) = open.iter().find(|(open, _)| Some(open.as_str()) == id).expect("a lane left in the layout");
        panel_handle(lane.upgrade().expect("a lane being restored"))
    });
    let gone = |child: &PanelState| match child.panel_name.as_str() {
        TERMINAL => saved_id(child, TERMINAL).is_none_or(|id| !ids.iter().any(|live| live == id)),
        LANE => saved_id(child, LANE).is_none_or(|id| !sessions.iter().any(|open| open == id)),
        // A browser tab is not restored: it would start a web view before anything asked for one.
        BROWSER => true,
        _ => false,
    };
    drop_gone(&mut state.center, &gone);
    for dock in [&mut state.left_dock, &mut state.right_dock, &mut state.bottom_dock].into_iter().flatten() {
        let mut panel = dock.panel().clone();
        drop_gone(&mut panel, &gone);
        *dock = DockState::new(panel, dock.placement(), dock.size(), dock.open());
    }
    if let Err(error) = area.update(cx, |area, cx| area.load(state, window, cx)) {
        eprintln!("ade: cannot restore the layout: {error}");
    }
    // A layout saved while a tab was popped out has no place for it.
    let right = Some(RIGHT_WIDTH);
    for (tab, placement, size) in [(tabs[0], DockPlacement::Center, None), (tabs[1], DockPlacement::Right, right), (tabs[2], DockPlacement::Right, right), (tabs[3], DockPlacement::Right, right)] {
        if area.read(cx).panel(PanelId::from(tab.entity_id())).is_none() {
            area.update(cx, |area, cx| area.add_panel_view(panel_handle(tab.clone()), placement, size, window, cx));
        }
    }
    terminals.iter().filter(|view| area.read(cx).panel(PanelId::from(view.entity_id())).is_none()).cloned().collect()
}

/// The terminal id a terminal tab saved, or the session id a lane saved.
fn saved_id<'a>(panel: &'a PanelState, name: &str) -> Option<&'a str> {
    let key = if name == LANE { "session" } else { "terminal" };
    match &panel.info {
        PanelInfo::Panel(info) if panel.panel_name == name => info[key].as_str(),
        _ => None,
    }
}

/// The sessions of the lanes a saved layout holds, in layout order.
pub fn saved_lanes(state: &DockAreaState) -> Vec<String> {
    fn walk(panel: &PanelState, lanes: &mut Vec<String>) {
        lanes.extend(saved_id(panel, LANE).map(String::from));
        for child in &panel.children {
            walk(child, lanes);
        }
    }
    let mut lanes = Vec::new();
    walk(&state.center, &mut lanes);
    for dock in [&state.left_dock, &state.right_dock, &state.bottom_dock].into_iter().flatten() {
        walk(dock.panel(), &mut lanes);
    }
    lanes
}

/// Drops the tabs `gone` picks; the kit's load drops the groups this empties and clamps their shown tab.
fn drop_gone(panel: &mut PanelState, gone: &dyn Fn(&PanelState) -> bool) {
    if let PanelInfo::Tabs { active_index } = &mut panel.info {
        *active_index -= panel.children.iter().take(*active_index).filter(|child| gone(child)).count();
    }
    panel.children.retain(|child| !gone(child));
    for child in &mut panel.children {
        drop_gone(child, gone);
    }
}

/// Puts `panel` in the center, in a new group on the right of the group holding `beside`; in the center's first group
/// when `beside` is not in the dock.
pub fn add_beside<P: Panel>(area: &Entity<DockArea>, panel: Entity<P>, beside: PanelId, window: &mut Window, cx: &mut App) {
    let node = group_of(area.read(cx), beside);
    let id = PanelId::from(panel.entity_id());
    area.update(cx, |area, cx| {
        area.add_panel_view(panel_handle(panel), DockPlacement::Center, None, window, cx);
        if let Some(node) = node {
            area.move_panel(id, InsertTarget::Split { node, placement: Placement::Right, size: None }, window, cx);
        }
    });
}

/// Puts `panel` in the right dock, opened on it.
pub fn add_right<P: Panel>(area: &Entity<DockArea>, panel: Entity<P>, window: &mut Window, cx: &mut App) {
    let id = PanelId::from(panel.entity_id());
    area.update(cx, |area, cx| area.add_panel_view(panel_handle(panel), DockPlacement::Right, Some(RIGHT_WIDTH), window, cx));
    reveal(area, id, window, cx);
}

/// Puts `panel` in `old`'s group at `old`'s index, then takes `old` out of the dock.
pub fn replace<O: Panel, P: Panel>(area: &Entity<DockArea>, old: Entity<O>, panel: Entity<P>, window: &mut Window, cx: &mut App) {
    let old_id = PanelId::from(old.entity_id());
    let (Some(node), Some((panels, _))) = (group_of(area.read(cx), old_id), tabs_of(area.read(cx), old_id)) else { return };
    let ix = panels.iter().position(|panel| *panel == old_id);
    let id = PanelId::from(panel.entity_id());
    area.update(cx, |area, cx| {
        area.add_panel_view(panel_handle(panel), DockPlacement::Center, None, window, cx);
        area.move_panel(id, InsertTarget::Tabs { node, ix, activate: true }, window, cx);
        area.remove_panel(old, window, cx);
    });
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
pub fn group_of(area: &DockArea, panel: PanelId) -> Option<NodeId> {
    PLACEMENTS.into_iter().find_map(|placement| area.layout(placement)?.find_panel_node(panel))
}

/// The `+` at the end of a pane's header, opening the new tab menu. `key` tells the panes apart.
pub fn new_tab_button(key: &str, terminals: WeakEntity<Terminals>, focus: &FocusHandle) -> impl IntoElement + use<> {
    let focus = focus.clone();
    ui::icon_button(SharedString::from(format!("new-tab-{key}")), Variant::Ghost, IconName::Plus, "New tab").dropdown_menu(move |menu, _, cx| {
        let commands = terminals.upgrade().map_or(Ok(Vec::new()), |terminals| terminals.read(cx).commands.clone());
        new_tab_menu(menu, &focus, commands)
    })
}

/// The pane's second line, under its tab strip: the folder and branch it works in. Not in the strip, where it would
/// cover the tabs of a narrow group.
pub fn subtitle(key: &str, cwd: &str, branch: Option<&str>, cx: &App) -> impl IntoElement + use<> {
    let home = std::env::var("HOME").unwrap_or_default();
    let folder = match cwd.strip_prefix(&home) {
        Some(rest) if !home.is_empty() => format!("~{rest}"),
        _ => cwd.to_string(),
    };
    let text = match branch {
        Some(branch) => format!("{folder} · {branch}"),
        None => folder,
    };
    let full = SharedString::from(cwd.to_string());
    div()
        .id(SharedString::from(format!("subtitle-{key}")))
        .test_support()
        .flex_none()
        .py_0p5()
        .truncate()
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .tooltip(move |window, cx| Tooltip::new(full.clone()).build(window, cx))
        .aria_label(text.clone())
        .child(text)
}

/// What the `+` of a pane opens: a session, a terminal, the files, the browser, and the project's scripts. Each is an action
/// dispatched from the pane, so the window runs it as it runs the same key.
fn new_tab_menu(menu: PopupMenu, pane: &FocusHandle, commands: Result<Vec<QuickCommand>, String>) -> PopupMenu {
    let menu = menu
        .action_context(pane.clone())
        .menu_with_icon("New session", IconName::Bot, Box::new(NewSession))
        .menu_with_icon("New terminal", IconName::SquareTerminal, Box::new(NewTerminal))
        .menu_with_icon("Files", IconName::Folder, Box::new(ShowFiles))
        .menu_with_icon("Browser", IconName::Globe, Box::new(OpenBrowser));
    let scripts = match commands {
        Ok(scripts) if scripts.is_empty() => return menu,
        Ok(scripts) => scripts,
        Err(error) => return menu.separator().label(error),
    };
    let mut menu = menu.separator().label("Quick commands");
    for script in scripts {
        menu = menu.menu_with_icon(script.name.clone(), IconName::Play, Box::new(RunScript { name: script.name.into() }));
    }
    menu
}

/// A tab's context menu: copy its id, split it off its group, close the group's other tabs.
pub fn tab_menu(menu: PopupMenu, area: &WeakEntity<DockArea>, panel: PanelId, id: &str, cx: &App) -> PopupMenu {
    let id = id.to_string();
    let menu = menu.item(PopupMenuItem::new("Copy tab ID").icon(IconName::Copy).on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(id.clone()))));
    let Some(dock) = area.upgrade() else { return menu };
    let alone = tabs_of(dock.read(cx), panel).is_none_or(|(panels, _)| panels.len() < 2);
    let others = !others_of(dock.read(cx), panel).is_empty();
    let act = |run: fn(&Entity<DockArea>, PanelId, &mut Window, &mut App)| {
        let area = area.clone();
        move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
            if let Some(area) = area.upgrade() {
                run(&area, panel, window, cx);
            }
        }
    };
    menu.item(PopupMenuItem::new("Split right").icon(IconName::PanelRight).disabled(alone).on_click(act(|area, panel, window, cx| split(area, panel, Placement::Right, window, cx))))
        .item(PopupMenuItem::new("Split down").icon(IconName::PanelBottom).disabled(alone).on_click(act(|area, panel, window, cx| split(area, panel, Placement::Bottom, window, cx))))
        .separator()
        .item(PopupMenuItem::new("Close other tabs").icon(IconName::Close).disabled(!others).on_click(act(close_others)))
}

/// Moves `panel` into a new group on the `placement` side of its own; a tab alone in its group stays.
pub fn split(area: &Entity<DockArea>, panel: PanelId, placement: Placement, window: &mut Window, cx: &mut App) {
    if tabs_of(area.read(cx), panel).is_none_or(|(panels, _)| panels.len() < 2) {
        return;
    }
    let Some(node) = group_of(area.read(cx), panel) else { return };
    area.update(cx, |area, cx| area.move_panel(panel, InsertTarget::Split { node, placement, size: None }, window, cx));
}

/// Closes the lanes, browsers and terminals beside `panel` in its group, asking first while a terminal runs; the window's other
/// tabs stay.
pub fn close_others(area: &Entity<DockArea>, panel: PanelId, window: &mut Window, cx: &mut App) {
    let mut terminals = Vec::new();
    for view in others_of(area.read(cx), panel) {
        if let Ok(lane) = view.clone().downcast::<Lane>() {
            area.update(cx, |area, cx| area.remove_panel(lane, window, cx));
        } else if let Ok(browser) = view.clone().downcast::<Browser>() {
            area.update(cx, |area, cx| area.remove_panel(browser, window, cx));
        } else if let Ok(terminal) = view.downcast::<TerminalView>() {
            terminals.push(terminal.read(cx).terminal.clone());
        }
    }
    term::close(terminals, false, window, cx);
}

/// The lanes, browsers and terminals beside `panel` in its group: the tabs Close other tabs closes.
fn others_of(area: &DockArea, panel: PanelId) -> Vec<AnyView> {
    let Some((panels, _)) = tabs_of(area, panel) else { return Vec::new() };
    let closable = |view: &AnyView| view.clone().downcast::<Lane>().is_ok() || view.clone().downcast::<Browser>().is_ok() || view.clone().downcast::<TerminalView>().is_ok();
    panels.into_iter().filter(|other| *other != panel).filter_map(|other| Some(area.panel(other)?.view())).filter(closable).collect()
}

#[cfg(test)]
mod tests {
    use super::{PanelInfo, PanelState, TERMINAL, drop_gone, saved_id};

    #[test]
    fn a_gone_terminal_leaves_its_group_and_the_shown_tab_stays() {
        let terminal = |id: &str| PanelState { info: PanelInfo::panel(serde_json::json!({ "terminal": id })), ..PanelState::new(TERMINAL) };
        let mut group = PanelState { info: PanelInfo::tabs(2), children: vec![terminal("a"), terminal("gone"), terminal("b")], ..PanelState::new("TabPanel") };
        drop_gone(&mut group, &|child| saved_id(child, TERMINAL) == Some("gone"));
        assert_eq!(group.children, [terminal("a"), terminal("b")]);
        assert_eq!(group.info, PanelInfo::tabs(1));
    }
}
