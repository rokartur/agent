//! The sidebar's head: the button that hides it, the way back and forward in a narrow window, the search, the projects'
//! scope and a new thread (`HeaderControls` in `window-controls.tsx`, `sidebar.tsx`).

use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Div, Stateful, Toggled, Window, anchored, base, div, point};

use super::Sidebar;
use super::facts::has_filter;
use crate::i18n::tr;
use crate::look::page::px;
use crate::look::{look, radius, title_height};
use crate::ui::icons::icon;
use crate::ui::kit::tooltip::{self, Keys, Tooltip};
use crate::ui::kit::{focus_ring, focus_visible};
use crate::ui::nav::{self, Go};
use crate::ui::workspace::controls::{Tool, drags_window};
use crate::ui::workspace::title::INSET;

impl Sidebar {
    pub fn header(&mut self, cx: &mut Context<Self>) -> Stateful<Div> {
        let shown = self.shown.read(cx);
        let steps =
            shown.compact.then_some([("Go back", "arrow-left", Go::Back, shown.can_go_back, "ade::GoBack"), ("Go forward", "arrow-right", Go::Forward, shown.can_go_forward, "ade::GoForward")]);
        let steps = steps.map(|steps| {
            let tools = steps.map(|(label, icon, go, can, command)| {
                let tool = Tool::new(label, icon).small().command(command);
                if can { tool.on_click(move |_, window, cx| nav::go(go.clone(), window, cx)) } else { tool }
            });
            div().flex().flex_none().items_center().mr(px(0.21)).children(tools)
        });
        let toggle = Tool::new("Toggle main sidebar", "panel-left-close").command("ade::ToggleSidebar").on_click(|_, window, cx| nav::go(Go::Command("ade::ToggleSidebar".into()), window, cx));
        let new = Tool::new("New thread", "square-pen")
            .title("New session")
            .command("ade::NewSession")
            .round()
            .on_click(|event, window, cx| nav::go(Go::StartThread { here: event.modifiers().shift }, window, cx));
        let scope = (!self.is_empty(cx)).then(|| self.scope_trigger(cx));
        let search = Tool::new("Search", "search").command("ade::CommandPalette").round().on_click(|_, window, cx| nav::go(Go::Command("ade::CommandPalette".into()), window, cx));
        let row = drags_window(div().id("search-row")).relative().flex().flex_1().min_w_0().items_center().justify_end().gap(px(4.)).text_color(look(cx).text_secondary);
        let row = row.child(search).children(scope).child(new);
        drags_window(div().id("sidebar-header"))
            .data("class", "sidebar-header")
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .h(title_height())
            .min_w_0()
            .pl(px(INSET + 28.))
            .pr(px(12.))
            // It stays under the pointer while the sidebar slides, and the title bar has its like once it closes.
            .children(self.shown.read(cx).sidebar.then(|| anchored().position(point(px(INSET), px(12.))).child(toggle)))
            .children(steps)
            .child(row)
    }

    /// Whether there is nothing at all yet, neither a project nor a session. A list that is still read is not empty.
    pub fn is_empty(&self, cx: &App) -> bool {
        self.current(cx).is_none() && self.projects.held.data(cx).is_some_and(|projects| projects.is_empty()) && !self.facts.any_rows && !self.filtering(cx)
    }

    /// Whether the list is only a part of the user's sessions, by a chip or what is new.
    pub fn filtering(&self, cx: &App) -> bool {
        has_filter(&self.view) || self.unread_only(cx)
    }
}

/// A button of the list's tools: a glyph of 16 px in 28 by 36, a little over the middle as the web's line of text has it.
pub fn icon_button(id: &'static str, label: &'static str, glyph: &str, pressed: bool, window: &mut Window, cx: &mut Context<Sidebar>) -> base::Button {
    tooltip::tip(bare_button(id, label, glyph, pressed, window, cx), tr(label, cx))
}

/// The same for what `command` does too, with its key in the tooltip.
pub fn command_button(id: &'static str, label: &'static str, glyph: &str, command: &'static str, window: &mut Window, cx: &mut Context<Sidebar>) -> base::Button {
    Tooltip::text(tr(label, cx)).keys(Keys::Command(command.into())).on(bare_button(id, label, glyph, false, window, cx))
}

fn bare_button(id: &'static str, label: &'static str, glyph: &str, pressed: bool, window: &mut Window, cx: &mut Context<Sidebar>) -> base::Button {
    let focus = window.use_keyed_state(id, cx, |_, cx| cx.focus_handle()).read(cx).clone();
    let ring = focus_visible(&focus, window).then(|| focus_ring(radius::MD, 0., 1., cx));
    let look = look(cx);
    let (over, foreground) = (look.surface_muted, look.foreground);
    base::Button::new(id)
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
        .children(ring)
}
