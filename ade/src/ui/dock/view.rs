//! The panes as they are drawn: splits with handles to resize them, groups of tabs, docks on three sides (`dock.tsx`).

use std::rc::Rc;

use ade_core::layout::{Axis, Tab};
use gpui_kit::base::ElementExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, Context, CursorStyle, Div, Empty, KeyDownEvent, MouseButton, MouseDownEvent, Pixels, Point, Role, SharedString, Stateful, StyleRefinement, Window, canvas, div, point, px,
    size,
};

use super::layout::{Dock, Group, Id, Node, Region, Zone, tab_key};
use super::selection::{self, Close};
use crate::i18n::tr;
use crate::look::{fade, grown, look, page, page_height, page_px, page_width, radius, shadow, text, title_height};
use crate::prefs;
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::{focus_ring, focus_visible, press, tooltip};
use crate::ui::nav::{Go, go};
use crate::ui::navigation::{self, MIN_PANEL_WIDTH, PANEL_WIDTH};
use crate::ui::workspace::Workspace;

/// A press that is followed: what it moves, and where it was.
pub enum Drag {
    /// The edge of the sidebar. `shown` is what the sidebar does while it is dragged.
    Rail {
        from: Pixels,
        width: f32,
        open: bool,
        shown: bool,
    },
    /// The edge of the right panel, `width` wide at the press and `now` since.
    Panel {
        from: Pixels,
        width: f32,
        now: f32,
    },
    /// The handle before child `index` of a split, `extent` long.
    Split {
        id: Id,
        index: usize,
        row: bool,
        extent: f32,
        last: Pixels,
    },
    /// The handle of the left or bottom dock, `size` large at the press.
    Dock {
        region: Region,
        from: Pixels,
        size: f32,
    },
    Tab {
        key: String,
        from: Point<Pixels>,
        moved: bool,
        drop: Option<Drop>,
    },
}

/// Where a tab lands when it is let go.
#[derive(Clone, Copy)]
pub struct Drop {
    group: Id,
    zone: Zone,
    index: Option<usize>,
    bounds: Bounds<Pixels>,
}

/// Where a group or a split was in the last frame.
#[derive(Clone, Default)]
pub struct GroupBox {
    pub bounds: Bounds<Pixels>,
    strip: Bounds<Pixels>,
    tabs: Vec<Bounds<Pixels>>,
}

impl GroupBox {
    /// Among the tabs over the strip, on a side near an edge, else in the group.
    fn drop(&self, group: Id, at: Point<Pixels>) -> Option<Drop> {
        if !self.bounds.contains(&at) {
            return None;
        }
        if self.strip.contains(&at) {
            let index = self.tabs.iter().filter(|tab| tab.center().x < at.x).count();
            return Some(Drop { group, zone: Zone::Center, index: Some(index), bounds: self.bounds });
        }
        let left = (at.x - self.bounds.left()) / self.bounds.size.width;
        let top = (at.y - self.bounds.top()) / self.bounds.size.height;
        let edge = left.min(1. - left).min(top).min(1. - top);
        let zone = if edge > 0.25 {
            Zone::Center
        } else if edge == left {
            Zone::Left
        } else if edge == 1. - left {
            Zone::Right
        } else if edge == top {
            Zone::Top
        } else {
            Zone::Bottom
        };
        Some(Drop { group, zone, index: None, bounds: self.bounds })
    }
}

/// Where Tab finds the parts of a dock, after the title bar and the strips of the other panes: the right dock's divider,
/// its strip, then what the tabs show, the center's first.
mod order {
    use super::Region;

    pub const DIVIDER: isize = 1;

    pub fn strip(region: Region) -> isize {
        if region == Region::Right { 2 } else { 0 }
    }

    pub fn content(region: Region) -> isize {
        match region {
            Region::Center => 3,
            Region::Left => 4,
            Region::Right => 5,
            Region::Bottom => 6,
        }
    }
}

impl Drop {
    fn preview(&self) -> Bounds<Pixels> {
        let Bounds { origin, size: whole } = self.bounds;
        let (wide, high) = (size(whole.width / 2., whole.height), size(whole.width, whole.height / 2.));
        match self.zone {
            Zone::Center => self.bounds,
            Zone::Left => Bounds::new(origin, wide),
            Zone::Right => Bounds::new(point(origin.x + wide.width, origin.y), wide),
            Zone::Top => Bounds::new(origin, high),
            Zone::Bottom => Bounds::new(point(origin.x, origin.y + high.height), high),
        }
    }
}

fn tab_icon(tab: &Tab) -> &'static str {
    match tab {
        Tab::File { .. } | Tab::Overview => "file-text",
        Tab::Device { .. } => "cpu",
        Tab::Chat | Tab::Lane { .. } => "message-circle",
        Tab::Terminal { .. } => "square-terminal",
        Tab::Diff | Tab::ReviewDiff { .. } => "git-branch",
        Tab::PullRequest { .. } => "git-pull-request",
        Tab::LinkedItems { .. } => "external-link",
        Tab::Subagents { .. } => "bot",
        Tab::Files => "folder",
        Tab::Browser { .. } => "globe",
    }
}

/// The title the kind of a tab has.
pub fn title(tab: &Tab, cx: &App) -> SharedString {
    let name = match tab {
        Tab::Diff | Tab::ReviewDiff { .. } => "Diff",
        Tab::PullRequest { .. } => "Pull request",
        Tab::LinkedItems { .. } => "Linked items",
        Tab::Device { name: Some(name) } if !name.is_empty() => return name.clone().into(),
        Tab::Device { .. } => "Device",
        Tab::File { path, .. } => return path.rsplit('/').next().filter(|name| !name.is_empty()).unwrap_or(path).to_string().into(),
        Tab::Terminal { .. } => "Terminal",
        Tab::Lane { .. } => "Lane",
        Tab::Chat => "Chat",
        Tab::Files => "Files",
        Tab::Overview => "Overview",
        Tab::Subagents { .. } => "Subagents",
        Tab::Browser { .. } => "Browser",
    };
    tr(name, cx)
}

/// An entry of the right panel's menu and of the empty panel.
pub struct PanelItem {
    pub label: &'static str,
    pub icon: &'static str,
    pub go: Rc<dyn Fn(&mut Window, &mut App)>,
}

impl Workspace {
    /// The width of the row with the panes, the right dock included.
    pub fn row_width(&self, window: &Window, cx: &App) -> f32 {
        page_width(window, cx) - self.beside(window, cx)
    }

    /// The width of the right dock beside the panes.
    pub fn panel_width(&self, window: &Window, cx: &App) -> f32 {
        let wanted = match self.drag {
            Some(Drag::Panel { now, .. }) => now,
            _ => {
                let key = self.panel_key(cx);
                navigation::panel_width(&key, cx).or(self.panes.as_ref().and_then(|panes| Some(panes.right.as_ref()?.size as f32))).unwrap_or(PANEL_WIDTH)
            }
        };
        let viewport = page_width(window, cx);
        wanted.max(MIN_PANEL_WIDTH).min((viewport * 0.7).min(self.row_width(window, cx) - 360.).max(MIN_PANEL_WIDTH))
    }

    fn panel_key(&self, cx: &App) -> String {
        navigation::panel_key(self.chat(), look(cx).choice.shared_panel_width)
    }

    fn set_panel_width(&mut self, width: f32, cx: &mut Context<Self>) {
        let key = self.panel_key(cx);
        navigation::store_panel_width(&key, width, cx);
        self.edit(|panes| panes.size_dock(Region::Right, width.round() as u32), cx);
        cx.notify();
    }

    fn bottom_limits(&self, window: &Window, cx: &App) -> (f32, f32) {
        let viewport = page_height(window, cx);
        navigation::bottom_limits(viewport, viewport - f32::from(title_height()) * grown(cx))
    }

    /// The width of the right dock however it lies, in the interface's own pixels, and how much of that is still out of
    /// the window.
    fn right_dock(&self, window: &Window, cx: &App) -> (Pixels, Pixels) {
        let viewport = page_width(window, cx);
        let width = if !self.sheet_wide(window, cx) {
            self.panel_width(window, cx)
        } else if viewport <= 760. {
            (viewport * 0.88).min(384.)
        } else {
            (viewport * 0.42).clamp(320., 448.)
        };
        let width = page_px(width, cx);
        (width, if self.maximized() { px(0.) } else { width * (1. - self.shares.right) })
    }

    /// The left dock, the center and the bottom dock.
    pub fn panes_view(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(panes) = self.panes.clone() else { return Empty.into_any_element() };
        let notice = self.window_notice(cx);
        let empty = matches!(&panes.center, Node::Group(group) if group.tabs.is_empty());
        let center = match notice {
            Some(notice) if empty => div().flex().flex_1().min_h_0().items_center().justify_center().child(notice).into_any_element(),
            notice => div().flex().flex_col().flex_1().min_h_0().children(notice).child(div().flex().flex_1().min_h_0().child(self.node(&panes.center, Region::Center, window, cx))).into_any_element(),
        };
        let shares = self.shares;
        let row = page_px(self.row_width(window, cx), cx) - if self.sheet_wide(window, cx) { px(0.) } else { self.right_dock(window, cx).0 * self.right_share().unwrap_or(0.) };
        let left = panes.left.as_ref().filter(|dock| dock.open || shares.left > 0.).map(|dock| {
            let width = page_px(dock.size as f32, cx).min(row * 0.48);
            div()
                .flex()
                .flex_none()
                .min_h_0()
                .min_w_0()
                .w(width)
                .ml(width * (shares.left - 1.))
                .data("dock", "left")
                .child(div().flex().flex_1().min_w_0().min_h_0().child(self.node(&dock.node, Region::Left, window, cx)))
                .child(self.dock_handle(Region::Left, cx))
        });
        let (least, most) = self.bottom_limits(window, cx);
        let bottom = panes.bottom.as_ref().filter(|dock| dock.open || shares.bottom > 0.).map(|dock| {
            let height = page_px((dock.size as f32).clamp(least, most), cx);
            div()
                .flex()
                .flex_col()
                .flex_none()
                .min_h_0()
                .min_w_0()
                .h(height)
                .mb(height * (shares.bottom - 1.))
                .data("dock", "bottom")
                .child(self.dock_handle(Region::Bottom, cx))
                .child(div().flex().flex_1().min_w_0().min_h_0().child(self.node(&dock.node, Region::Bottom, window, cx)))
        });
        // A left dock slides out under the sidebar.
        div()
            .relative()
            .flex()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .when(shares.left > 0. && shares.left < 1., |row| row.overflow_hidden())
            .children(left)
            .child(div().flex().flex_col().flex_1().min_w_0().child(center).children(bottom))
            .into_any_element()
    }

    /// The right dock: beside the panes from the window's top, over them in a narrow window, or in their place.
    pub fn right_view(&self, dock: &Dock, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (sheet, maximized) = (self.sheet_wide(window, cx), self.maximized());
        let (back, border) = (look(cx).background, look(cx).border);
        let (width, out) = self.right_dock(window, cx);
        let view = div()
            .id("right-dock")
            .data("dock", "right")
            .relative()
            .flex()
            .flex_none()
            .min_h_0()
            .min_w_0()
            .h_full()
            .bg(back)
            .when(!maximized, |view| view.border_l_1().border_color(border))
            .role(if sheet { Role::Dialog } else { Role::Region })
            .aria_label(tr("Workspace panel", cx));
        let view = if maximized {
            view.w_full()
        } else if sheet {
            view.absolute().top_0().bottom_0().right(-out).w(width).occlude().shadow(vec![gpui_kit::BoxShadow { offset: point(px(-2.), px(0.)), ..shadow(0.04, 0., 12., 0.) }]).on_key_down(
                cx.listener(|workspace, event: &KeyDownEvent, _, cx| {
                    if event.keystroke.key == "escape" && !event.is_held {
                        cx.stop_propagation();
                        workspace.close_sheet(cx);
                    }
                }),
            )
        } else {
            view.w(width).mr(-out)
        };
        let view = view.child(div().flex().flex_1().min_w_0().min_h_0().child(self.node(&dock.node, Region::Right, window, cx)));
        if sheet || maximized { view.into_any_element() } else { view.child(self.panel_divider(window, cx)).into_any_element() }
    }

    fn panel_divider(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let focus = window.use_keyed_state("panel-divider", cx, |_, cx| cx.focus_handle().tab_stop(true)).read(cx).clone();
        // With the keyboard its line is the ring.
        let ring = focus_visible(&focus, window).then(|| look(cx).focus_outline);
        let accent = ring.unwrap_or(look(cx).accent);
        let lit = matches!(self.drag, Some(Drag::Panel { .. })) || ring.is_some();
        let limit = navigation::panel_limit(page_width(window, cx), self.row_width(window, cx));
        let width = self.panel_width(window, cx);
        div()
            .id("panel-divider")
            .group("panel-divider")
            .track_focus(&focus.tab_index(order::DIVIDER))
            .role(Role::Splitter)
            .aria_label(tr("Resize workspace panel", cx))
            .aria_numeric_value(width.round().into())
            .aria_min_numeric_value(MIN_PANEL_WIDTH.into())
            .aria_max_numeric_value(width.max(limit).round().into())
            .absolute()
            .top_0()
            .bottom_0()
            .left(px(-5.))
            .w(px(9.))
            .occlude()
            .cursor(CursorStyle::ResizeLeftRight)
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(px(3.))
                    .right(px(3.))
                    .when(ring.is_some(), |line| line.rounded_full())
                    .when(lit, |line| line.bg(accent))
                    .group_hover("panel-divider", move |line| line.bg(accent)),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |workspace, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    if event.click_count == 2 {
                        workspace.drag = None;
                        return workspace.set_panel_width(PANEL_WIDTH, cx);
                    }
                    workspace.drag = Some(Drag::Panel { from: event.position.x, width, now: width });
                    cx.notify();
                }),
            )
            .on_key_down(cx.listener(move |workspace, event: &KeyDownEvent, _, cx| {
                let step = if event.keystroke.modifiers.shift { 1. } else { 16. };
                let next = match event.keystroke.key.as_str() {
                    "left" => width + step,
                    "right" => width - step,
                    "home" => MIN_PANEL_WIDTH,
                    "end" => limit,
                    "enter" => return workspace.set_panel_width(PANEL_WIDTH, cx),
                    "escape" if workspace.drag.is_some() => {
                        cx.stop_propagation();
                        return workspace.cancel_drag(cx);
                    }
                    _ => return,
                };
                cx.stop_propagation();
                workspace.set_panel_width(next.clamp(MIN_PANEL_WIDTH, limit), cx);
            }))
    }

    /// A line that is dragged: 2 px, blue under the pointer.
    fn handle(&self, id: impl Into<gpui_kit::ElementId>, row: bool, cx: &App) -> Stateful<Div> {
        let (line, accent) = (look(cx).border_subtle, look(cx).accent);
        let line = div().id(id).role(Role::Splitter).flex_none().bg(line).hover(move |handle| handle.bg(accent));
        if row { line.w(px(2.)).cursor(CursorStyle::ResizeLeftRight) } else { line.h(px(2.)).cursor(CursorStyle::ResizeUpDown) }
    }

    fn dock_handle(&self, region: Region, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let row = region != Region::Bottom;
        self.handle(if row { "left-handle" } else { "bottom-handle" }, row, cx).on_mouse_down(
            MouseButton::Left,
            cx.listener(move |workspace, event: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                let size = workspace.panes.as_ref().and_then(|panes| panes.dock(region)).map_or(0., |dock| dock.size as f32);
                let (least, most) = workspace.bottom_limits(window, cx);
                workspace.drag = Some(if row { Drag::Dock { region, from: event.position.x, size } } else { Drag::Dock { region, from: event.position.y, size: size.clamp(least, most) } });
                cx.notify();
            }),
        )
    }

    fn node(&self, node: &Node, region: Region, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (id, axis, sizes, children) = match node {
            Node::Group(group) => return self.group(group, region, window, cx),
            Node::Split { id, axis, sizes, children } => (*id, *axis, sizes, children),
        };
        let row = axis == Axis::Row;
        let boxes = self.boxes.clone();
        let mut view =
            div().flex().flex_1().min_h_0().min_w_0().when(!row, |view| view.flex_col()).relative().on_prepaint(move |bounds, _, _| boxes.borrow_mut().entry(id).or_default().bounds = bounds);
        for (index, child) in children.iter().enumerate() {
            if index > 0 {
                view = view.child(self.handle(("split", id * 64 + index as u64), row, cx).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |workspace, event: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        let extent = workspace.boxes.borrow().get(&id).map_or(px(1.), |split| if row { split.bounds.size.width } else { split.bounds.size.height });
                        workspace.drag = Some(Drag::Split { id, index, row, extent: f32::from(extent), last: if row { event.position.x } else { event.position.y } });
                        cx.notify();
                    }),
                ));
            }
            let share = sizes.get(index).copied().unwrap_or(1) as f32;
            let mut place = div().flex().min_h_0().min_w_0().flex_basis(px(0.)).flex_shrink_1();
            place.style().flex_grow = Some(share);
            view = view.child(place.child(self.node(child, region, window, cx)));
        }
        view.into_any_element()
    }

    /// Whether the chat stands alone in the center: then the title bar is its heading and it has no strip.
    pub fn alone(&self) -> bool {
        self.panes.as_ref().is_some_and(|panes| matches!(&panes.center, Node::Group(group) if group.tabs == [Tab::Chat]) && !panes.is_open(Region::Left))
    }

    fn group(&self, group: &Group, region: Region, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let id = group.id;
        let first = region == Region::Right && self.panes.as_ref().and_then(|panes| panes.right.as_ref()).is_some_and(|dock| dock.node.groups().first().is_some_and(|first| first.id == id));
        let alone = region == Region::Center && self.alone();
        let look_ = look(cx);
        let (raised, background, border) = (look_.surface_raised, look_.background, look_.border_subtle);
        let shown = group.shown().cloned();
        let name = match &shown {
            Some(Tab::Device { .. }) => tr("Device tabs", cx),
            Some(tab) => title(tab, cx),
            None => tr("Empty pane", cx),
        };
        let boxes = self.boxes.clone();
        let count = group.tabs.len();
        let strip = (!alone).then(|| self.strip(group, first, window, cx));
        let header = match strip {
            None => None,
            Some(strip) if first => Some(
                super::super::workspace::controls::drags_window(div().id(("panel-header", id)))
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(title_height())
                    .min_w_0()
                    .gap(page::px(2.))
                    .pl(page::px(8.))
                    .pr(page::px(13.))
                    .child(strip)
                    .children(self.panel_menu(window, cx))
                    // In place while the dock slides, and its tabs slide under them.
                    .child(
                        div()
                            .relative()
                            .right(self.right_dock(window, cx).1)
                            .bg(look(cx).background)
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(page::px(4.))
                            .ml_auto()
                            .text_color(fade(look(cx).foreground, 0.7))
                            .children(self.panel_buttons(window, cx)),
                    )
                    .into_any_element(),
            ),
            Some(strip) => Some(div().flex().flex_none().items_center().child(strip).children(self.lane_menu(shown.as_ref(), window, cx)).into_any_element()),
        };
        let content = match &shown {
            Some(tab) => self.content(tab, region, window, cx),
            None if region == Region::Right => self.empty_panel(cx),
            None => {
                let line = div().p(px(16.)).text_color(look(cx).text_secondary).child(tr("Drop a tab here.", cx));
                text(line, 400, 14., 20.).into_any_element()
            }
        };
        div()
            .id(("group", id))
            .data("group", id)
            .role(Role::Region)
            .aria_label(name)
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .border_color(border)
            .on_prepaint(move |bounds, _, _| {
                let mut boxes = boxes.borrow_mut();
                let group = boxes.entry(id).or_default();
                group.bounds = bounds;
                group.tabs.resize(count, Bounds::default());
                if alone {
                    group.strip = Bounds::default();
                }
            })
            .children(header.map(|header| div().flex_none().min_w_0().tab_group().tab_index(order::strip(region)).child(header)))
            .child(
                div()
                    .tab_group()
                    .tab_index(if shown.is_some() { order::content(region) } else { order::strip(region) })
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .justify_center()
                    .bg(if alone { background } else { raised })
                    .child(content),
            )
            .into_any_element()
    }

    /// The tab in front of a group.
    fn content(&self, tab: &Tab, region: Region, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let back = look(cx).background;
        let ground = div()
            .data("tab-content", tab_key(tab))
            .relative()
            .size_full()
            .overflow_hidden()
            .when(*tab == Tab::Chat || region == Region::Right && self.sheet_wide(window, cx), |ground| ground.bg(back));
        let chat = *tab == Tab::Chat;
        let Some(open) = self.tabs.get(&tab_key(tab)) else {
            if chat && self.chat().is_none() {
                return ground.child(self.home(window, cx)).into_any_element();
            }
            return ground.into_any_element();
        };
        let ground = ground.track_focus(&open.ground).child(open.view.view().cached(StyleRefinement::default().size_full()));
        if !chat {
            return ground.into_any_element();
        }
        let (size, this) = (self.chat_size.clone(), cx.weak_entity());
        ground
            .on_prepaint(move |bounds, window, _| {
                if size.replace(Some(bounds.size)) != Some(bounds.size) {
                    window.on_next_frame(move |_, cx| drop(this.update(cx, |_, cx| cx.notify())));
                }
            })
            .children(self.over_chat())
            .into_any_element()
    }

    fn strip(&self, group: &Group, first: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let id = group.id;
        let (border, raised, muted) = (look(cx).border_subtle, look(cx).surface_raised, look(cx).text_muted);
        let scroll = window.use_keyed_state(("strip-scroll", id), cx, |_, _| (gpui_kit::ScrollHandle::new(), None::<(usize, usize)>));
        let (handle, revealed) = scroll.read(cx).clone();
        if revealed != Some((group.active, group.tabs.len())) {
            handle.scroll_to_item(group.active);
            scroll.update(cx, |scroll, _| scroll.1 = Some((group.active, group.tabs.len())));
        }
        let boxes = self.boxes.clone();
        let mut strip = div()
            .id(("strip", id))
            .data("strip", id)
            .role(Role::TabList)
            .relative()
            .flex()
            .min_w_0()
            .items_center()
            .gap(px(4.))
            .h(px(40.))
            .overflow_x_scroll()
            .track_scroll(&handle)
            .when(!first, |strip| strip.flex_1().px(px(8.)).border_b_1().border_color(border).bg(raised));
        for index in 0..group.tabs.len() {
            strip = strip.child(self.tab(group, index, first, window, cx));
        }
        let place = |tab: &Tab| self.place(tab);
        if let Some(tab @ (Tab::Lane { .. } | Tab::Terminal { .. })) = group.shown()
            && let Some(session) = place(tab)
        {
            let note = div().id(("subtitle", id)).data("subtitle", id).ml_auto().truncate().px(px(8.)).text_color(muted).child(session.branch.clone().unwrap_or_else(|| session.folder.clone()));
            strip = strip.child(tooltip::tip(text(note, 400, 12., 16.), session.cwd.clone().into()));
        }
        // Outside the strip's own scrolling, which would move the measure along.
        div().relative().flex().min_w_0().when(!first, |frame| frame.flex_1()).on_prepaint(move |bounds, _, _| boxes.borrow_mut().entry(id).or_default().strip = bounds).child(strip).into_any_element()
    }

    fn tab(&self, group: &Group, index: usize, first: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let tab = &group.tabs[index];
        let (id, key) = (group.id, tab_key(tab));
        if let Some(field) = self.renaming_device(&key, window, cx) {
            return field;
        }
        let open = self.tabs.get(&key);
        let status = open.and_then(|open| open.status.as_ref()).map(|status| status.read(cx).clone()).unwrap_or_default();
        let place = self.place(tab);
        let label: SharedString = match (&status.title, tab) {
            (Some(title), _) if !title.is_empty() => title.clone(),
            (_, Tab::Lane { .. }) => place.map_or_else(|| tr("Session", cx), |session| session.title.clone().into()),
            _ => title(tab, cx),
        };
        let tip = status.tip.clone().or_else(|| match tab {
            Tab::Terminal { .. } => place.map(|session| session.cwd.clone().into()),
            _ => None,
        });
        let chosen = group.active == index || selection::selected(group, self.selection.as_ref()).contains(tab);
        let focus = self.chip(&key, cx);
        let ring = focus_visible(&focus, window).then(|| focus_ring(radius::MD, 0., -2., cx));
        let look = look(cx);
        let (foreground, secondary, accent) = (look.foreground, look.text_secondary, look.accent);
        let boxes = self.boxes.clone();
        let (pressed, closed, doubled, keyed) = (key.clone(), tab.clone(), tab.clone(), key.clone());
        let taken = focus.clone();
        let chip = div()
            .id(SharedString::from(format!("tab-{key}")))
            .data("tab", &key)
            .data("active-tab", group.active == index)
            .track_focus(&focus)
            .role(Role::Tab)
            .aria_label(label.clone())
            .aria_selected(chosen)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .max_w(px(192.))
            .rounded(radius::MD)
            .map(|chip| if first { chip.h(page::px(24.)).px(page::px(8.)).gap(page::px(4.)) } else { chip.h(px(28.)).px(px(10.)).gap(px(6.)) });
        let name = div().data("tag", "span").data("class", "truncate").min_w_0().truncate().child(label.clone()).into_any_element();
        let name = match place.filter(|_| matches!(tab, Tab::Chat | Tab::Lane { .. })) {
            Some(session) => crate::ui::thread::hover_card(name, session, window, cx),
            None => name,
        };
        let chip = page::text(chip, if chosen && !first { 500 } else { 400 }, 13., 19.5)
            .map(
                |chip| {
                    if chosen { chip.text_color(foreground).bg(fade(foreground, if first { 0.03 } else { 0.07 })) } else { chip.text_color(secondary).hover(move |chip| chip.text_color(foreground)) }
                },
            )
            .on_prepaint(move |bounds, _, _| {
                if let Some(place) = boxes.borrow_mut().entry(id).or_default().tabs.get_mut(index) {
                    *place = bounds;
                }
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |workspace, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    // A pressed button has the keyboard: the keys for tabs mean its group from here on.
                    taken.focus(window, cx);
                    if event.click_count == 2 {
                        workspace.drag = None;
                        return workspace.tab_doubled(&doubled, window, cx);
                    }
                    workspace.activate(id, index, event.modifiers.shift, cx);
                    if !event.modifiers.shift {
                        workspace.drag = Some(Drag::Tab { key: pressed.clone(), from: event.position, moved: false, drop: None });
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |workspace, _, window, cx| {
                    cx.stop_propagation();
                    let tabs = workspace.panes.as_ref().and_then(|panes| panes.group(id)).map(|group| selection::targets(group, &closed, workspace.selection.as_ref(), Close::One));
                    workspace.request_close(tabs.unwrap_or_default(), window, cx);
                }),
            )
            .on_key_down(cx.listener(move |workspace, event: &KeyDownEvent, _, cx| {
                if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                    cx.stop_propagation();
                    workspace.activate(id, index, event.keystroke.modifiers.shift, cx);
                }
            }))
            .child(icon(status.icon.unwrap_or(tab_icon(tab)), 14.).flex_none())
            .when(status.working, |chip| chip.child(div().id("working").role(Role::Image).aria_label(tr("Agent working", cx)).flex_none().size(px(8.)).rounded_full().bg(accent)))
            .child(name)
            .when(status.audible, |chip| chip.child(self.mute_button(keyed, label, status.muted, cx)))
            .children(ring);
        let chip = match tip {
            Some(tip) => tooltip::tip(chip, tip),
            None => chip,
        };
        self.with_tab_menu(chip, group, index, cx)
    }

    fn mute_button(&self, key: String, label: SharedString, muted: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let foreground = look(cx).foreground;
        let name = format!("{} {label}", tr(if muted { "Unmute" } else { "Mute" }, cx));
        div()
            .id("mute")
            .role(Role::Button)
            .aria_label(name)
            .relative()
            .flex_none()
            .rounded(radius::SM)
            .cursor_pointer()
            .hover(move |button| button.bg(fade(foreground, 0.1)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |workspace, _, window, cx| workspace.mute(&key, !muted, window, cx)))
            .child(icon("volume-2", 14.))
            .when(muted, |button| {
                button.child(
                    canvas(
                        |_, _, _| {},
                        |bounds, _, window, _| {
                            // A line across the glyph, turned by 45 degrees.
                            let (middle, half) = (bounds.center(), bounds.size.width / 2. * std::f32::consts::FRAC_1_SQRT_2);
                            let mut line = gpui_kit::PathBuilder::stroke(px(1.));
                            line.move_to(middle + point(-half, half));
                            line.line_to(middle + point(half, -half));
                            if let Ok(line) = line.build() {
                                let color = window.text_style().color;
                                window.paint_path(line, color);
                            }
                        },
                    )
                    .absolute()
                    .inset_0(),
                )
            })
    }

    /// Shows the tab at `index`, or chooses the tabs up to it with shift.
    pub fn activate(&mut self, id: Id, index: usize, range: bool, cx: &mut Context<Self>) {
        let Some(group) = self.panes.as_ref().and_then(|panes| panes.group(id)) else { return };
        if range {
            self.selection = selection::range(group, index);
            return cx.notify();
        }
        let Some(key) = group.tabs.get(index).map(tab_key) else { return };
        self.selection = None;
        self.visited(&key, cx);
        self.edit(|panes| panes.activate(id, index), cx);
        cx.notify();
    }

    /// What the empty right panel and its menu offer.
    pub fn panel_items(&self, _: &App) -> Vec<PanelItem> {
        let Some(chat) = self.chat() else { return Vec::new() };
        let id = chat.id.clone();
        let item = |label, icon, to: Go| PanelItem { label, icon, go: Rc::new(move |window: &mut Window, cx: &mut App| go(to.clone(), window, cx)) };
        let mut items = vec![item("Browser", "globe", Go::Browser { url: None, remember: false })];
        if chat.side_parent.is_none() && chat.private.is_none() {
            items.push(item("Side chat", "message-circle", Go::Command("ade::SideChat".into())));
        }
        items.push(item("Terminal", "square-terminal", Go::Terminal { owner: Some(id.clone()), panel: true }));
        items.push(item("Files", "folder", Go::Command("ade::ShowFiles".into())));
        if crate::ui::data::is_local_project(chat) && chat.remote_host.is_none() && chat.remote_cwd.is_none() {
            items.push(item("Diff", "git-branch", Go::Tab(Tab::ReviewDiff { session: id.clone() })));
            items.push(item("Pull request", "git-pull-request", Go::Tab(Tab::PullRequest { session: id.clone() })));
            items.push(item("Linked items", "external-link", Go::Tab(Tab::LinkedItems { session: id.clone() })));
            items.push(item("Issues", "info", Go::Command("ade::ShowIssues".into())));
        }
        items.push(item("Subagents", "bot", Go::Tab(Tab::Subagents { session: id })));
        if ade_host::features::phones() {
            items.push(item("Device", "cpu", Go::FloatDevice(false)));
        }
        items.push(item("Overview", "file-text", Go::Tab(Tab::Overview)));
        items
    }

    fn empty_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let muted = look(cx).text_muted;
        let items = self.panel_items(cx).into_iter().map(|item| {
            let go = item.go;
            Button::new(item.label)
                .variant(Variant::Ghost)
                .size_of(Size::Md)
                .justify_start()
                .child(icon(item.icon, 16.).text_color(muted))
                .child(tr(item.label, cx))
                .on_click(move |_, window, cx| go(window, cx))
        });
        div().flex().flex_col().w_full().max_w(px(256.)).mx_auto().gap(px(2.)).p(px(16.)).children(items).into_any_element()
    }

    pub fn close_sheet(&mut self, cx: &mut Context<Self>) {
        self.toggle_dock(Region::Right, cx);
        self.focus_tab("chat", cx);
    }

    /// Lets go without a change.
    pub fn cancel_drag(&mut self, cx: &mut Context<Self>) {
        if let Some(Drag::Rail { width, .. }) = self.drag {
            self.set_sidebar_width(width, false, cx);
        }
        self.drag = None;
        cx.notify();
    }

    fn dragged(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let limit = navigation::panel_limit(page_width(window, cx), self.row_width(window, cx));
        let Some(mut drag) = self.drag.take() else { return };
        // The pointer moves in the interface's pixels, the widths are in the page's.
        let grown = grown(cx);
        let (collapses, heights) = (navigation::sidebar_collapses(Self::sidebar_limits(window, cx)), self.bottom_limits(window, cx));
        match &mut drag {
            Drag::Rail { from, width, open, shown } => {
                let next = if *open { *width } else { 0. } + f32::from(at.x - *from) * grown;
                *shown = next >= if *open { collapses } else { 48. };
                let next = if *shown { next } else { *width };
                self.set_sidebar_width_in(next, window, false, cx);
            }
            Drag::Panel { from, width, now } => *now = (*width + f32::from(*from - at.x) * grown).round().clamp(MIN_PANEL_WIDTH, limit),
            Drag::Split { id, index, row, extent, last } => {
                let to = if *row { at.x } else { at.y };
                let moved = f32::from(to - *last) / *extent;
                let sizes = self.panes.as_ref().and_then(|panes| panes.sizes(*id)).map(|sizes| resized(sizes, *index, moved));
                if let Some(sizes) = sizes {
                    *last = to;
                    self.edit(|panes| panes.resize(*id, &sizes), cx);
                }
            }
            Drag::Dock { region, from, size } => {
                let size = if *region == Region::Bottom { (*size + f32::from(*from - at.y) * grown).clamp(heights.0, heights.1) } else { (*size + f32::from(at.x - *from) * grown).max(160.) };
                let size = size.round();
                self.edit(|panes| panes.size_dock(*region, size as u32), cx);
            }
            Drag::Tab { from, moved, drop, .. } => {
                let (x, y) = (f32::from(at.x - from.x), f32::from(at.y - from.y));
                if *moved || x.hypot(y) >= 4. {
                    *moved = true;
                    let shown: Vec<Id> = self.panes.iter().flat_map(|panes| panes.shown_groups()).map(|group| group.id).collect();
                    let boxes = self.boxes.borrow();
                    *drop = shown.iter().find_map(|id| boxes.get(id)?.drop(*id, at));
                }
            }
        }
        self.drag = Some(drag);
        cx.notify();
    }

    fn dropped(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        match self.drag.take() {
            Some(Drag::Rail { from, width, open, .. }) => {
                let moved = f32::from(at.x - from) * grown(cx);
                let next = if open { width } else { 0. } + moved;
                let click = !open && moved.abs() < 4.;
                let show = click || next >= if open { navigation::sidebar_collapses(Self::sidebar_limits(window, cx)) } else { 48. };
                self.set_sidebar_width_in(if show && !click { next } else { width }, window, true, cx);
                if show != open {
                    self.toggle_sidebar(window, cx);
                }
            }
            Some(Drag::Panel { width, now, .. }) if width != now => self.set_panel_width(now, cx),
            Some(Drag::Tab { key, drop: Some(drop), .. }) => {
                self.edit(|panes| panes.move_tab(&key, drop.group, drop.zone, drop.index), cx);
            }
            _ => {}
        }
        cx.notify();
    }

    /// What follows a press, over the whole window: nothing under it hears the pointer.
    pub fn drag_view(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let drag = self.drag.as_ref()?;
        let (cursor, preview) = match drag {
            Drag::Rail { .. } | Drag::Panel { .. } | Drag::Split { row: true, .. } | Drag::Dock { region: Region::Left | Region::Right | Region::Center, .. } => (CursorStyle::ResizeLeftRight, None),
            Drag::Split { .. } | Drag::Dock { .. } => (CursorStyle::ResizeUpDown, None),
            Drag::Tab { moved, drop, .. } => (if *moved { CursorStyle::ClosedHand } else { CursorStyle::Arrow }, drop.map(|drop| drop.preview())),
        };
        let accent = look(cx).accent;
        let preview = preview
            .map(|bounds| div().absolute().left(bounds.left()).top(bounds.top()).w(bounds.size.width).h(bounds.size.height).rounded(radius::MD).border_2().border_color(accent).bg(fade(accent, 0.15)));
        let (moved, ended) = (cx.weak_entity(), cx.weak_entity());
        let follow = press::follow(
            cursor,
            move |at, window, cx| drop(moved.update(cx, |workspace, cx| workspace.dragged(at, window, cx))),
            move |at, window, cx| drop(ended.update(cx, |workspace, cx| workspace.dropped(at, window, cx))),
        );
        Some(div().absolute().inset_0().children(preview).child(follow).into_any_element())
    }

    /// Whether a conversation may go to a window of its own.
    pub fn thread_windows(cx: &App) -> bool {
        prefs::get(cx).thread_popout_windows_enabled
    }
}

/// The shares of a split once the handle before child `index` moved by the part `moved` of its length; neither side of
/// the handle gets less than a twentieth.
fn resized(sizes: &[u32], index: usize, moved: f32) -> Vec<u32> {
    let total: u32 = sizes.iter().sum();
    let least = total as f32 * 0.05;
    let mut sizes = sizes.to_vec();
    let (before, after) = (sizes[index - 1] as f32, sizes[index] as f32);
    let next = (before + (moved * total as f32).round()).max(least);
    sizes[index - 1] = next.round() as u32;
    sizes[index] = (after - (next - before)).max(least).round() as u32;
    sizes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_handle_moves_shares_between_its_two_sides() {
        assert_eq!(resized(&[500, 500], 1, 0.1), [600, 400]);
        assert_eq!(resized(&[500, 300, 200], 2, -0.1), [500, 200, 300]);
        assert_eq!(resized(&[500, 500], 1, -0.9), [50, 950]);
        assert_eq!(resized(&[500, 500], 1, 0.9), [1400, 50]);
    }

    #[test]
    fn a_tab_lands_among_the_tabs_of_a_strip_or_on_the_side_of_a_near_edge() {
        let bounds = |x: f32, y: f32, w: f32, h: f32| Bounds::new(point(px(x), px(y)), size(px(w), px(h)));
        let group = GroupBox { bounds: bounds(100., 0., 400., 400.), strip: bounds(100., 0., 400., 40.), tabs: vec![bounds(108., 6., 80., 28.), bounds(192., 6., 80., 28.)] };
        let at = |x: f32, y: f32| group.drop(7, point(px(x), px(y))).map(|drop| (drop.zone, drop.index));
        assert_eq!([at(120., 20.), at(170., 20.), at(400., 20.)], [Some((Zone::Center, Some(0))), Some((Zone::Center, Some(1))), Some((Zone::Center, Some(2)))]);
        assert_eq!([at(110., 200.), at(490., 200.), at(300., 60.), at(300., 390.)], [Zone::Left, Zone::Right, Zone::Top, Zone::Bottom].map(|zone| Some((zone, None))));
        assert_eq!((at(300., 200.), at(50., 200.)), (Some((Zone::Center, None)), None));
        assert_eq!(group.drop(7, point(px(490.), px(200.))).unwrap().preview(), bounds(300., 0., 200., 400.));
    }
}
