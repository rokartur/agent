//! The title bar with the thread's heading, and the window around the panes (`window-controls.tsx`,
//! `thread-heading.tsx`).

use std::rc::Rc;

use ade_host::window::SessionInfo;
use gpui_kit::base::ElementExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Bounds, ClickEvent, Context, CursorStyle, Div, MouseButton, MouseDownEvent, Pixels, SharedString, Stateful, StyleRefinement, Window, div, point, relative};

use super::controls::{Tool, drags_window};
use super::{Issue, Workspace, project_of};
use crate::i18n::tr;
use crate::look::page::{px, text};
use crate::look::{color, fade, look, page_px, page_width, radius, shadow, title_height};
use crate::prefs;
use crate::ui::appearance::backdrop;
use crate::ui::dock::layout::Region;
use crate::ui::dock::view::Drag;
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::tooltip::{self, Keys, Tooltip};
use crate::ui::kit::{context_menu, focus_ring, focus_visible};
use crate::ui::nav::Page;
use crate::ui::navigation::{self, SIDEBAR_WIDTH, is_scratch};
use crate::ui::{bots, environments, thread};

/// The room of the window's own buttons.
pub const INSET: f32 = if cfg!(target_os = "macos") { 90. } else { 12. };

fn last(path: &str) -> String {
    path.split(['/', '\\']).rfind(|part| !part.is_empty()).unwrap_or(path).into()
}

fn crumbs(session: &SessionInfo) -> Vec<String> {
    let mut crumbs = vec![last(&session.project)];
    if session.cwd != session.project {
        crumbs.push(last(&session.cwd));
    }
    crumbs.extend(session.branch.clone());
    crumbs
}

impl Workspace {
    /// What the sidebar takes of the window's width.
    pub fn beside(&self, window: &Window, cx: &App) -> f32 {
        if Self::compact(window, cx) { 0. } else { (self.sidebar_width(window, cx) + 1.) * self.shares.sidebar }
    }

    /// How much of the right dock is in the window, 0 while a bots' page is over the panes. `None` when it is not drawn.
    pub fn right_share(&self) -> Option<f32> {
        // Its header would stay in sight over that page.
        let bots = self.page.as_ref().is_some_and(|open| matches!(open.page, Page::Bots(_)));
        let dock = self.panes.as_ref().and_then(|panes| panes.right.as_ref()).filter(|_| !bots);
        let drawn = dock.is_some_and(|dock| dock.open || self.shares.right > 0.);
        drawn.then_some(self.shares.right)
    }

    /// As wide as this window lets it be: one too narrow for the width it was given does not change that.
    pub fn sidebar_width(&self, window: &Window, cx: &App) -> f32 {
        let (least, most) = Self::sidebar_limits(window, cx);
        self.width.clamp(least, most)
    }

    pub fn sidebar_limits(window: &Window, cx: &App) -> (f32, f32) {
        navigation::sidebar_limits(page_width(window, cx), look(cx).choice.interface_size)
    }

    pub fn set_sidebar_width(&mut self, width: f32, store: bool, cx: &mut Context<Self>) {
        self.width = width;
        if store {
            navigation::store_sidebar_width(width, cx);
        }
        cx.notify();
    }

    pub fn set_sidebar_width_in(&mut self, width: f32, window: &Window, store: bool, cx: &mut Context<Self>) {
        let (least, most) = Self::sidebar_limits(window, cx);
        self.set_sidebar_width(width.round().clamp(least, most), store, cx);
    }

    /// The window: everything in the order it lies over the other.
    pub fn window(&mut self, root: Stateful<Div>, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let bots = self.page.as_ref().is_some_and(|open| matches!(open.page, Page::Bots(_)));
        let (compact, shown, sheet, maximized) = (Self::compact(window, cx), self.sidebar_shown(window, cx), self.sheet(window, cx) && !bots, self.maximized() && !bots);
        let (back, surface) = (look(cx).background, look(cx).surface);
        let sidebar = |view: Div| view.flex_none().h_full().bg(surface).child(self.sidebar.clone());
        let dock = self.panes.as_ref().and_then(|panes| panes.right.clone()).filter(|_| self.right_share().is_some());
        let mut dock = dock.map(|dock| self.right_view(&dock, window, cx));
        let column =
            (!maximized).then(|| div().flex().flex_col().flex_1().h_full().min_w_0().child(self.title_bar(window, cx)).children(environments::notice(window, cx)).child(self.panes_view(window, cx)));
        let mode = if bots || !self.is_open(Region::Right) {
            "closed"
        } else if maximized {
            "maximized"
        } else if sheet {
            "sheet"
        } else {
            "inline"
        };
        let content =
            div().tab_group().data("class", "window-content").data("panel-mode", mode).relative().flex().flex_1().h_full().min_w_0().children(column).children(if self.sheet_wide(window, cx) {
                None
            } else {
                dock.take()
            });
        let page = self.page.as_ref().map(|open| {
            let left = if bots { self.beside(window, cx) } else { 0. };
            div().absolute().top(title_height()).right_0().bottom_0().left(page_px(left, cx)).occlude().flex().bg(back).child(open.view.clone().cached(StyleRefinement::default().size_full()))
        });
        let share = self.shares.sidebar;
        let in_sight = shown || share > 0.;
        let drawer = (compact && in_sight).then(|| {
            let width = window.viewport_size().width - px(12.);
            div()
                .id("drawer")
                .track_focus(&self.drawer_focus)
                .role(gpui_kit::Role::Dialog)
                .aria_label(tr("Threads", cx))
                .absolute()
                .inset_0()
                .overflow_hidden()
                .when(shown, |drawer| drawer.occlude())
                .bg(gpui_kit::black().opacity(0.32 * share))
                .on_mouse_down(MouseButton::Left, cx.listener(|workspace, _, window, cx| workspace.close_drawer(window, cx)))
                .on_key_down(cx.listener(|workspace, event: &gpui_kit::KeyDownEvent, window, cx| {
                    if event.keystroke.key == "escape" {
                        cx.stop_propagation();
                        workspace.close_drawer(window, cx);
                    }
                }))
                .child(sidebar(div().w(width).ml(width * (share - 1.))).id("drawer-panel").occlude().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()))
        });
        // Tab goes through the sidebar and to its edge before the rest.
        let width = page_px(self.sidebar_width(window, cx) + 1., cx);
        root.children((in_sight && !compact).then(|| sidebar(div().w(width).ml(width * (share - 1.))).tab_group().tab_index(-2)))
            .child(content)
            .children((!compact).then(|| self.rail(window, cx)))
            .children(sheet.then(|| div().id("sheet-backdrop").absolute().inset_0().occlude().on_mouse_down(MouseButton::Left, cx.listener(|workspace, _, _, cx| workspace.close_sheet(cx)))))
            .children(page)
            .children(dock)
            .children(drawer)
            .children(self.floating_page.as_ref().map(|(_, page)| page.clone()))
            .children(self.modal_view(window, cx))
            .children(self.issue_bar(cx))
            .children(self.threads_overlay(window, cx))
            .children(self.swipe_view(window, cx))
            .children(self.desktop.read(cx).over(cx))
            .child(self.desktop.clone())
            .child(self.quit.clone())
            .children(self.drag_view(cx))
    }

    pub(super) fn close_drawer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.drawer = false;
        if let Some(before) = self.before_drawer.take() {
            before.focus(window, cx);
        }
        cx.notify();
    }

    /// The edge of the sidebar: it drags its width, hides it, and brings it back.
    fn rail(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (shown, accent, width) = (self.sidebar_shown(window, cx), look(cx).system_accent, self.sidebar_width(window, cx));
        let edge = page_px(self.beside(window, cx) - 1., cx);
        let focus = window.use_keyed_state("rail-focus", cx, |_, cx| cx.focus_handle().tab_stop(true).tab_index(-1)).read(cx).clone();
        // With the keyboard its line is the ring.
        let ring = focus_visible(&focus, window).then(|| {
            gpui_kit::draws_own_focus_ring();
            look(cx).focus_outline
        });
        let lit = matches!(self.drag, Some(Drag::Rail { .. }));
        let rail =
            div()
                .id("sidebar-rail")
                .data("class", "sidebar-rail")
                .group("sidebar-rail")
                .role(gpui_kit::Role::Button)
                .aria_label(tr(if shown { "Resize Sidebar" } else { "Restore sidebar" }, cx))
                .track_focus(&focus)
                .on_key_down(cx.listener(move |workspace, event: &gpui_kit::KeyDownEvent, window, cx| {
                    let step = if event.keystroke.modifiers.shift { 1. } else { 16. };
                    let next = match event.keystroke.key.as_str() {
                        "enter" | "space" if !shown => {
                            cx.stop_propagation();
                            return workspace.toggle_sidebar(window, cx);
                        }
                        _ if !shown => return,
                        "left" => width - step,
                        "right" => width + step,
                        "home" | "enter" => SIDEBAR_WIDTH,
                        _ => return,
                    };
                    cx.stop_propagation();
                    workspace.set_sidebar_width_in(next, window, true, cx);
                }))
                .absolute()
                .occlude()
                .bottom_0()
                .map(|rail| {
                    if shown { rail.top_0().left(edge - px(8.)).w(px(16.)).cursor(CursorStyle::ResizeLeftRight) } else { rail.top(title_height()).left_0().w(px(8.)).cursor(CursorStyle::ResizeRight) }
                })
                .child(
                    div()
                        .id("rail-line")
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .map(|line| if shown { line.left(px(7.)).w(px(2.)) } else { line.left_0().w(px(3.)) })
                        .transition_eased(std::time::Duration::from_millis(150))
                        .when(lit, |line| line.bg(accent))
                        .group_hover("sidebar-rail", move |line| line.bg(ring.unwrap_or(accent)))
                        .when_some(ring, |line, ring| line.rounded_full().bg(ring)),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |workspace, event: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        if event.click_count == 2 {
                            workspace.drag = None;
                            return workspace.set_sidebar_width_in(SIDEBAR_WIDTH, window, true, cx);
                        }
                        workspace.drag = Some(Drag::Rail { from: event.position.x, width, open: shown, shown });
                        cx.notify();
                    }),
                );
        tooltip::tip(rail, tr(if shown { "Drag to resize. Double-click to reset." } else { "Click or drag to restore the sidebar." }, cx))
    }

    fn title_bar(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (compact, shown) = (Self::compact(window, cx), self.sidebar_shown(window, cx));
        let small = page_width(window, cx) <= 560.;
        let (gap, end) = if small { (6., 6.) } else { (12., 13.) };
        // Beside the sidebar it starts closer to its edge, else after the button that opens it, which stays in place.
        let (beside, closed) = (if compact { 0. } else { self.shares.sidebar }, INSET + 28. + gap);
        // The panels' buttons are in the dock's header while that is drawn, and in the same place.
        let taken = self.right_share().map_or(0., |share| if self.sheet_wide(window, cx) { 1. } else { 1. - share }) * if small { 56. } else { 64. };
        let bar = drags_window(div().id("title-bar").data("tag", "header").data("class", "window-titlebar"))
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .h(title_height())
            .min_w_0()
            .pl(px(closed + (20. - closed) * beside))
            .pr(px(end + taken))
            .gap(px(gap));
        let toggle = (!shown || compact).then(|| {
            let tool = Tool::new("Toggle main sidebar", "panel-left-open").command("ade::ToggleSidebar").on_click(cx.listener(|workspace, _, window, cx| workspace.toggle_sidebar(window, cx)));
            div().absolute().top(px(12.)).left(px(INSET) - page_px(self.beside(window, cx), cx)).child(tool)
        });
        let history = (!compact).then(|| div().flex().flex_none().items_center().mr(px(0.21)).children(self.history_tools(cx)));
        let broadcast = prefs::get(cx).broadcast_mode.then(|| {
            let (muted, foreground, secondary) = (look(cx).surface_muted, look(cx).foreground, look(cx).text_secondary);
            let button = gpui_kit::base::Button::new("broadcast")
                .accessibility_label(tr("Turn off Broadcast mode", cx))
                .flex_none()
                .rounded(radius::MD)
                .p(px(6.))
                .text_color(secondary)
                .cursor_pointer()
                .hover(move |button| button.bg(muted).text_color(foreground))
                .on_click(|_, _, cx| prefs::change(cx, |prefs| prefs.broadcast_mode = false))
                .child(icon("eye-off", 16.));
            Tooltip::text(tr("Turn off Broadcast mode", cx)).keys(Keys::Command("ade::ToggleBroadcast".into())).on(button)
        });
        if let Some(Page::Bots(place)) = self.page.as_ref().map(|open| &open.page) {
            let name = div().id("title").role(gpui_kit::Role::Heading).aria_level(2).min_w_0().truncate().child(bots::place_name(place, cx));
            return text(bar, 500, 14., 20.).children(toggle).children(history).children(broadcast).child(name);
        }
        let nothing = (self.chat().is_none() && !self.list.is_empty()).then(|| text(div().text_color(look(cx).text_muted), 500, 12., 16.).child(tr("No active thread", cx)));
        let heading = self.chat().cloned().map(|chat| self.heading(&chat, small, window, cx));
        text(bar, 500, 14., 20.).children(toggle).children(history).children(broadcast).children(nothing).children(heading)
    }

    /// Back and forward; the sidebar has them in a narrow window.
    pub fn history_tools(&self, cx: &mut Context<Self>) -> [Tool; 2] {
        [("Go back", "arrow-left", -1, "ade::GoBack"), ("Go forward", "arrow-right", 1, "ade::GoForward")].map(|(label, icon, by, command)| {
            let tool = Tool::new(label, icon).small().command(command);
            if self.visits.can_step(by, &self.list) { tool.on_click(cx.listener(move |workspace, _, window, cx| workspace.step_history(by, window, cx))) } else { tool }
        })
    }

    fn heading(&self, chat: &SessionInfo, small: bool, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let scratch = is_scratch(&chat.project);
        let draft = chat.title.is_empty();
        let crumbs = if scratch { vec![tr("No project", cx).to_string()] } else { crumbs(chat) };
        let (muted, foreground) = (look(cx).text_muted, look(cx).foreground);
        let folder = gpui_kit::base::Button::new("new-thread-here")
            .accessibility_label(crate::i18n::tr_with("New thread in {project}", &[("project", &crumbs[0])], cx))
            .flex()
            .min_w_0()
            .items_center()
            .justify_start()
            .gap(px(6.))
            .line_height(px(14.))
            .cursor_pointer()
            .hover(move |button| button.text_color(foreground))
            .on_click(cx.listener(|workspace, _, window, cx| workspace.start_thread(false, window, cx)))
            .child(icon(if scratch { "message-square-dashed" } else { "folder" }, 14.).flex_none())
            .child(div().min_w_0().truncate().child(crumbs[0].clone()));
        let trail = div()
            .id("crumbs")
            .data("class", "window-crumbs")
            .role(gpui_kit::Role::Navigation)
            .aria_label(tr("Breadcrumb", cx))
            .flex()
            .min_w_0()
            .max_w(relative(if small { 0.28 } else { 0.58 }))
            .items_center()
            .gap(px(if small { 4. } else { 12. }))
            .text_color(muted)
            .child(folder)
            .children(crumbs[1..].iter().map(|crumb| div().min_w_0().truncate().child(format!("/ {crumb}"))))
            .child(div().font_weight(gpui_kit::FontWeight::NORMAL).child("/"));
        let trail = tooltip::tip(trail, chat.cwd.clone().into());
        let id = chat.id.clone();
        drags_window(div().id("thread-heading"))
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .h_full()
            .gap(px(if small { 6. } else { 12. }))
            .when(!(draft && scratch), |heading| {
                heading.on_mouse_down(MouseButton::Right, cx.listener(move |workspace, event: &MouseDownEvent, window, cx| workspace.thread_menu(&id, event.position, false, window, cx)))
            })
            .child(trail)
            .child(self.title_field(window, cx).unwrap_or_else(|| self.thread_title(chat, window, cx)))
            .when(self.renaming.is_none(), |heading| heading.child(div().min_w(px(8.)).flex_1().self_stretch()))
            .child(self.title_tools(chat, scratch, small, window, cx))
    }

    fn thread_title(&self, chat: &SessionInfo, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let name: SharedString = if chat.title.is_empty() { tr("New thread", cx) } else { chat.title.clone().into() };
        let title = div().id("title").role(gpui_kit::Role::Heading).aria_level(2).min_w(px(8.)).truncate().line_height(px(21.875)).child(name.clone());
        let title = thread::hover_card(title, chat, window, cx);
        // Alone, the chat has no tab: its title stands for it.
        let alone = self.alone();
        let named = |part: Div| if alone { part.data("tab", "chat") } else { part };
        if chat.title.is_empty() {
            return named(div()).flex().min_w_0().items_center().child(title).into_any_element();
        }
        let focus = self.chip("title", cx);
        let muted = look(cx).text_muted;
        let lit = focus_visible(&focus, window);
        let ring = lit.then(|| focus_ring(radius::SM, 0., -2., cx));
        let bounds = window.use_keyed_state("title-bounds", cx, |_, _| Bounds::<Pixels>::default());
        let (id, at) = (chat.id.clone(), bounds.clone());
        let button = gpui_kit::base::Button::new("thread-title")
            .track_focus(&focus)
            .accessibility_label(crate::i18n::tr_with("Thread actions for {title}", &[("title", &name)], cx))
            .a11y_synthetic_children(|node| node.parent_node().set_has_popup(gpui_kit::accesskit::HasPopup::Menu))
            .child(crate::ui::kit::known_by([("aria-haspopup", "menu".to_string())]))
            .group("thread-title")
            .relative()
            .flex()
            .min_w_0()
            .max_w_full()
            .items_center()
            // The kit's own stands in the middle, and a name with too little room then reaches past its button.
            .justify_start()
            .gap(px(4.))
            .line_height(px(20.))
            .rounded(radius::SM)
            .cursor_pointer()
            .on_click(cx.listener(move |workspace, event: &ClickEvent, window, cx| {
                if event.click_count() >= 2 {
                    if !window.modifiers().modified() {
                        // The first click opened the thread's menu, or is about to: it opens once the view is free. As
                        // it closes it gives the keyboard back, unless the field has it by then.
                        let (this, id) = (cx.weak_entity(), id.clone());
                        window.defer(cx, move |window, cx| {
                            let _ = this.update(cx, |workspace, cx| workspace.rename(&id, window, cx));
                            context_menu::close(window, cx);
                        });
                    }
                    return;
                }
                let bounds = *at.read(cx);
                workspace.thread_menu(&id, point(bounds.left(), bounds.bottom() + px(4.)), true, window, cx);
            }))
            .child(title)
            .child(
                div()
                    .id("title-chevron")
                    .flex_none()
                    .text_color(muted)
                    .opacity(if lit { 1. } else { 0. })
                    .transition_eased(std::time::Duration::from_millis(150))
                    .group_hover("thread-title", |chevron| chevron.opacity(1.))
                    .child(icon("chevron-down", 14.)),
            )
            .children(ring)
            .on_prepaint(move |now, _, cx| bounds.update(cx, |bounds, _| *bounds = now));
        named(div()).data("class", "thread-title-button").flex().min_w_0().items_center().child(button).into_any_element()
    }

    fn title_tools(&self, chat: &SessionInfo, scratch: bool, small: bool, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let project = project_of(Some(chat));
        let own: Vec<AnyElement> = bots::session_bot(&chat.id, &project, window, cx).into_iter().chain(thread::plugin_status(&chat.id, window, cx)).collect();
        let mut tools = Vec::new();
        if !scratch {
            tools.push(
                Tool::new("Open browser", "globe")
                    .command("ade::OpenBrowser")
                    .on_click(cx.listener(|workspace, _, window, cx| workspace.go(super::Go::Browser { url: None, remember: false }, window, cx))),
            );
        }
        tools.push(Tool::new("New terminal", "square-terminal").on_click(cx.listener(|workspace, _, _, cx| workspace.new_terminal(None, Region::Bottom, cx))));
        tools.push(self.details_tool().on_click(cx.listener(|workspace, _, _, cx| workspace.toggle_details(cx))));
        if self.right_share().is_none() {
            tools.extend(self.panel_buttons(window, cx));
        }
        let focus = self.chip("title-tools", cx);
        let mut row =
            div().id("title-tools").group("title-tools").track_focus(&focus).flex().flex_none().items_center().gap(px(if small { 0. } else { 4. })).text_color(fade(look(cx).foreground, 0.7));
        // The first tool waits for the pointer or the keyboard, unless a bot or a plugin stands before it.
        let hides = own.is_empty() && !focus.contains_focused(window, cx);
        let first = own.is_empty();
        row = row.children(own);
        for (index, tool) in tools.into_iter().enumerate() {
            if index > 0 || !first {
                row = row.child(tool);
            } else if !small {
                row = row.child(div().flex_none().when(hides, |place| place.opacity(0.).group_hover("title-tools", |place| place.opacity(1.))).child(tool));
            }
        }
        row
    }

    fn details_tool(&self) -> Tool {
        Tool::new("Toggle thread details panel", "square-menu").command("ade::ThreadDetails").pressed(self.canvas.open)
    }

    /// The buttons of the panels: in the panel's own header while it shows, else in the title bar.
    pub fn panel_buttons(&self, window: &Window, cx: &mut Context<Self>) -> Vec<Tool> {
        let (open, maximized, sheet) = (self.is_open(Region::Right), self.maximized(), self.sheet(window, cx));
        let mut tools = Vec::new();
        if open {
            let (label, icon) = if maximized { ("Restore panel size", "minimize-2") } else { ("Maximize panel", "maximize-2") };
            tools.push(Tool::new(label, icon).id("maximize").command("ade::MaximizePanel").pressed(maximized).on_click(cx.listener(|workspace, _, _, cx| workspace.maximize(cx))));
        }
        if sheet {
            tools.push(self.details_tool().on_click(cx.listener(|workspace, _, _, cx| {
                workspace.toggle_dock(Region::Right, cx);
                workspace.toggle_details(cx);
            })));
        }
        tools.push(Tool::new("Bottom panel", "panel-bottom").title("Toggle terminal drawer").command("terminal::ToggleTerminal").pressed(self.is_open(Region::Bottom)).on_click(cx.listener(
            move |workspace, _, _, cx| {
                if sheet {
                    workspace.toggle_dock(Region::Right, cx);
                }
                workspace.toggle_dock(Region::Bottom, cx);
            },
        )));
        tools.push(
            Tool::new("Right panel", "panel-right")
                .title("Toggle right panel")
                .command("ade::TogglePanel")
                .pressed(open)
                .on_click(cx.listener(|workspace, _, _, cx| workspace.toggle_dock(Region::Right, cx))),
        );
        tools
    }

    /// The thread's menu, which the sidebar has.
    fn thread_menu(&mut self, id: &str, at: gpui_kit::Point<Pixels>, title: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.renaming.is_some() {
            return;
        }
        let (this, of) = (cx.weak_entity(), id.to_string());
        let rename = Rc::new(move |window: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |workspace, cx| workspace.rename(&of, window, cx));
        });
        self.sidebar.update(cx, |sidebar, cx| sidebar.open_menu(id, at, title, rename, window, cx));
    }

    /// Over the chat: the card of thread details and a floating device.
    pub fn over_chat(&self) -> Vec<AnyElement> {
        let card = self.card.as_ref().map(|(_, card)| card.clone().into_any_element());
        let device = self.floating_device.as_ref().map(|(_, device)| device.clone().into_any_element());
        device.into_iter().chain(card).collect()
    }

    /// In the place of a conversation that is in its own window.
    pub fn window_notice(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let id = self.chat_id().filter(|id| self.window_of(id).is_some())?;
        let (back, show) = (id.clone(), id);
        let title = text(div(), 500, 14., 20.).child(tr("This thread is in its own window", cx));
        let buttons = div()
            .flex()
            .flex_wrap()
            .justify_center()
            .gap(px(8.))
            .child(
                Button::new("bring-back").size_of(Size::Sm).child(tr("Bring back here", cx)).on_click(cx.listener(move |workspace, _, window, cx| workspace.toggle_window(back.clone(), window, cx))),
            )
            .child(
                Button::new("show-window")
                    .size_of(Size::Sm)
                    .variant(Variant::Secondary)
                    .child(tr("Show window", cx))
                    .on_click(cx.listener(move |workspace, _, window, cx| workspace.reveal(show.clone(), window, cx))),
            );
        Some(div().flex().flex_col().items_center().justify_center().gap(px(12.)).p(px(16.)).child(title).child(buttons).into_any_element())
    }

    /// The chat without a session: a choice of threads, or how to begin.
    pub fn home(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let behind = backdrop::behind(backdrop::HOME, px(0.), window, cx);
        let page = div().relative().size_full().flex().items_center().justify_center();
        let look_ = look(cx);
        let muted = look_.text_muted;
        if !self.list.is_empty() {
            return page.child(thread::none_active(cx)).into_any_element();
        }
        let (dark, accent, label) = (look_.dark, look_.window_primary, look_.window_primary_foreground);
        let shadows = if dark { vec![inset(0.12), shadow(0.24, 1., 2., 0.)] } else { vec![inset(0.16), gpui_kit::BoxShadow { color: fade(accent, 0.24), ..shadow(1., 1., 2., 0.) }] };
        let own = |button: Button| button.h(px(28.)).min_h(px(28.)).px(px(9.)).rounded(radius::LG).gap(px(6.));
        let glyph = |name: &str| icon(name, crate::look::page::length(16.)).ml(px(-4.));
        let add = own(Button::new("add-project"))
            .bg(accent)
            .text_color(label)
            .border_color(accent)
            .shadow(shadows)
            .hovered(move |button| button.bg(color::mix_srgb(accent, 0.93, gpui_kit::black())).text_color(label))
            .child(glyph("plus"))
            .child(tr("Add project", cx))
            .on_click(|_, window, cx| crate::ui::projects::add(window, cx));
        let over = look_.surface_muted;
        let start = own(Button::new("start-without"))
            .variant(Variant::Secondary)
            .bg(look_.surface_raised)
            .text_color(look_.foreground)
            .border_color(look_.border_strong)
            .shadow(vec![shadow(0.05, 1., 2., 0.)])
            .hovered(move |button| button.bg(over))
            .child(glyph("message-square-dashed").text_color(muted))
            .child(tr("Start without a project", cx))
            .on_click(cx.listener(|workspace, _, window, cx| workspace.start_in(String::new(), None, window, cx)));
        let title = text(div().text_color(look_.window_heading), 600, 30., 36.).id("home-title").role(gpui_kit::Role::Heading).child(tr("What should we work on?", cx));
        let line = text(div().mt(px(4.)).text_color(muted), 400, 14., 20.).child(tr("Add a project, or start without one.", cx));
        page.children(behind)
            .child(
                div()
                    .id("home")
                    .data("testid", "chat")
                    .relative()
                    .role(gpui_kit::Role::Region)
                    .aria_label(tr("Home", cx))
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(title)
                    .child(line)
                    .child(div().flex().mt(px(24.)).gap(px(8.)).child(add).child(start)),
            )
            .into_any_element()
    }

    /// What went wrong with the window, at its bottom, with a way to try again.
    fn issue_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let issue = self.issue.clone()?;
        let (Issue::Layout(said) | Issue::Quit(said) | Issue::Pop(_, said)) = &issue;
        let look_ = look(cx);
        let bar = div()
            .id("issue")
            .role(gpui_kit::Role::Alert)
            .occlude()
            .absolute()
            .left(px(16.))
            .right(px(16.))
            .bottom(px(16.))
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded(radius::LG)
            .border_1()
            .border_color(look_.border)
            .bg(look_.surface_raised)
            .p(px(12.))
            .child(div().flex_1().min_w_0().child(said.clone()));
        let quits = matches!(issue, Issue::Quit(_));
        let retry = Button::new("retry").size_of(Size::Sm).variant(Variant::Secondary).child(tr("Retry", cx)).on_click(cx.listener(move |workspace, _, window, cx| match &issue {
            Issue::Quit(_) => workspace.quit.update(cx, |quit, cx| quit.leave(cx)),
            Issue::Pop(tab, _) => workspace.detach(tab.clone(), window, cx),
            Issue::Layout(_) => workspace.save_now(cx),
        }));
        let dismiss = Button::new("dismiss").size_of(Size::Sm).variant(Variant::Ghost).child(tr("Dismiss", cx)).on_click(cx.listener(|workspace, _, _, cx| {
            workspace.issue = None;
            cx.notify();
        }));
        Some(text(bar, 400, 14., 20.).children(if quits { crate::ui::files::recover_drafts(cx) } else { None }).child(retry).child(dismiss).into_any_element())
    }
}

/// A highlight along the top edge, white at `alpha`.
fn inset(alpha: f32) -> gpui_kit::BoxShadow {
    gpui_kit::BoxShadow { color: gpui_kit::white().opacity(alpha), offset: point(px(0.), px(1.)), blur_radius: px(0.), spread_radius: px(0.), inset: true }
}

#[cfg(test)]
mod tests {
    use super::super::super::navigation::tests::session;
    use super::*;

    #[test]
    fn the_crumbs_name_the_project_its_worktree_and_the_branch() {
        assert_eq!(crumbs(&session("a")), ["app"]);
        let worktree = SessionInfo { cwd: "/work/app/.trees/fix/".into(), branch: Some("fix".into()), ..session("a") };
        assert_eq!(crumbs(&worktree), ["app", "fix", "fix"]);
        assert_eq!(crumbs(&SessionInfo { project: r"C:\work\site".into(), cwd: r"C:\work\site".into(), ..session("a") }), ["site"]);
    }
}
