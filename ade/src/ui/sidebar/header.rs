//! The sidebar's head: the button that hides it, the way back and forward in a narrow window, the search, the projects'
//! scope and a new thread (`HeaderControls` in `window-controls.tsx`, `sidebar.tsx`).

use gpui_kit::component::input as kit;
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, CursorStyle, Div, Focusable as _, KeyDownEvent, MouseButton, Role, Stateful, Toggled, Window, base, div};

use super::Sidebar;
use super::facts::has_filter;
use crate::i18n::tr;
use crate::look::page::{px, text};
use crate::look::{look, radius, title_height};
use crate::ui::icons::icon;
use crate::ui::kit::{focus_ring, focus_visible, tooltip};
use crate::ui::nav::{self, Go};
use crate::ui::workspace::controls::{Tool, drags_window};
use crate::ui::workspace::title::INSET;

impl Sidebar {
    pub fn header(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let shown = self.shown.read(cx);
        let steps = shown.compact.then_some([("Go back", "arrow-left", Go::Back, shown.can_go_back), ("Go forward", "arrow-right", Go::Forward, shown.can_go_forward)]);
        let steps = steps.map(|steps| {
            let tools = steps.map(|(label, icon, go, can)| {
                let tool = Tool::new(label, icon).small();
                if can { tool.on_click(move |_, window, cx| nav::go(go.clone(), window, cx)) } else { tool }
            });
            div().flex().flex_none().items_center().mr(px(0.21)).children(tools)
        });
        let toggle = Tool::new("Toggle main sidebar", "panel-left-close").on_click(|_, window, cx| nav::go(Go::Command("ade::ToggleSidebar".into()), window, cx));
        let new = Tool::new("New thread", "square-pen").title("New session").round().on_click(|event, window, cx| nav::go(Go::StartThread { here: event.modifiers().shift }, window, cx));
        let scope = (!self.is_empty(cx)).then(|| self.scope_trigger(cx));
        // The field comes last: while it is typed in it covers the buttons before it.
        let focused = self.search.focus_handle(cx).is_focused(window);
        let field = self.search_field(focused, window, cx);
        let (before, over) = if focused { (None, Some(field.absolute().inset_0().occlude())) } else { (Some(field), None) };
        let row = drags_window(div().id("search-row")).relative().flex().flex_1().min_w_0().items_center().justify_end().gap(px(4.)).text_color(look(cx).text_secondary);
        // Tab goes from the field to the buttons after it, also while it is drawn over them.
        let after = div().tab_group().tab_index(1).flex().flex_none().items_center().gap(px(4.)).children(scope).child(new);
        let row = row.tab_group().tab_index(0).children(before).child(after).children(over);
        drags_window(div().id("sidebar-header"))
            .data("class", "sidebar-header")
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .h(title_height())
            .min_w_0()
            .pl(px(INSET))
            .pr(px(12.))
            .child(toggle)
            .children(steps)
            .child(row)
    }

    /// An icon until it is used: then the field opens over the room the title bar leaves.
    fn search_field(&self, focused: bool, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let look = look(cx);
        let over = look.surface_muted;
        let some = !self.view.query.is_empty();
        let field = self.search.clone();
        let inside = kit::Input::new(&self.search)
            .appearance(false)
            .bordered(false)
            .focus_bordered(false)
            .role(Role::SearchInput)
            .aria_label(tr("Search threads", cx))
            .p_0()
            .pl(px(28.))
            .h(px(28.))
            .text_size(px(14.))
            .line_height(px(21.));
        text(div().id("search").data("field", ""), 500, 14., 21.)
            .relative()
            .flex()
            .items_center()
            .h(px(28.))
            .min_w(px(28.))
            .flex_basis(px(28.))
            .when(!focused, |label| label.overflow_hidden())
            .rounded(radius::LG)
            .cursor(CursorStyle::IBeam)
            .when(some && !focused, |label| label.flex_grow_1())
            .when(focused, |label| label.bg(over))
            .hover(move |label| label.bg(over))
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                cx.stop_propagation();
                field.update(cx, |field, cx| field.focus(window, cx));
            })
            .capture_key_down(cx.listener(|sidebar, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() && !sidebar.view.query.is_empty() {
                    cx.stop_propagation();
                    sidebar.clear_search(window, cx);
                }
            }))
            .child(div().absolute().left(px(6.)).top(px(6.)).child(icon("search", 16.)))
            // Beside the icon there is a pixel of the field also while it is closed: a field without a size is no field to a
            // screen reader.
            // The browser's text stands half a pixel lower.
            .child(div().relative().top(px(0.5)).flex_1().min_w(px(29.)).text_color(look.foreground).child(inside))
            .children(some.then(|| self.clear_button(window, cx)))
            // Its room is there before it: the text would scroll to the caret first, and the button would then cover that.
            .when(focused && !some, |label| label.child(div().flex_none().size(px(20.))))
            .children(focused.then(|| focus_ring(radius::LG, 0., 0., cx)))
    }

    fn clear_button(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let focus = window.use_keyed_state("clear-focus", cx, |_, cx| cx.focus_handle()).read(cx).clone();
        let ring = focus_visible(&focus, window).then(|| focus_ring(radius::SM, 0., -1., cx));
        let look = look(cx);
        let (over, foreground) = (look.surface_muted, look.foreground);
        base::Button::new("clear")
            .track_focus(&focus)
            .accessibility_label(tr("Clear thread search", cx))
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(20.))
            .rounded(radius::SM)
            .cursor_default()
            .text_color(look.text_muted)
            .hover(move |button| button.bg(over).text_color(foreground))
            .on_click(cx.listener(|sidebar, _, window, cx| {
                sidebar.clear_search(window, cx);
                sidebar.search.update(cx, |field, cx| field.focus(window, cx));
            }))
            .child(icon("close", 12.))
            .children(ring)
    }

    pub fn clear_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |field, cx| field.set_value("", window, cx));
        self.show(|view| view.query.clear(), window, cx);
    }

    /// Whether there is nothing at all yet, neither a project nor a session. A list that is still read is not empty.
    pub fn is_empty(&self, cx: &App) -> bool {
        self.current(cx).is_none() && self.projects.held.data(cx).is_some_and(|projects| projects.is_empty()) && !self.facts.any_rows && !self.filtering(cx)
    }

    /// Whether the list is only a part of the user's sessions, by a search, a chip or what is new.
    pub fn filtering(&self, cx: &App) -> bool {
        !self.view.query.is_empty() || has_filter(&self.view) || self.unread_only(cx)
    }
}

/// A button of the list's tools: a glyph of 16 px in 28 by 36, a little over the middle as the web's line of text has it.
pub fn icon_button(id: &'static str, label: &'static str, glyph: &str, pressed: bool, window: &mut Window, cx: &mut Context<Sidebar>) -> base::Button {
    let focus = window.use_keyed_state(id, cx, |_, cx| cx.focus_handle()).read(cx).clone();
    let ring = focus_visible(&focus, window).then(|| focus_ring(radius::MD, 0., 1., cx));
    let look = look(cx);
    let (over, foreground) = (look.surface_muted, look.foreground);
    let button = base::Button::new(id)
        .track_focus(&focus)
        .accessibility_label(tr(label, cx))
        .aria_toggled(if pressed { Toggled::True } else { Toggled::False })
        .relative()
        .flex()
        .flex_none()
        .items_start()
        .h(gpui_kit::px(36.))
        .px(gpui_kit::px(6.))
        .pt(gpui_kit::px(8.))
        .rounded(radius::MD)
        .text_color(if pressed { foreground } else { look.text_secondary })
        .hover(move |button| button.bg(over).text_color(foreground))
        .child(icon(glyph, 16.))
        .children(ring);
    tooltip::tip(button, tr(label, cx))
}
