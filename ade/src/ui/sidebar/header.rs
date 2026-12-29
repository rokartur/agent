//! The sidebar's head: the button that hides it, the way back and forward in a narrow window, the search, the projects'
//! scope, the list's switches and a new thread (`HeaderControls` in `window-controls.tsx`, `sidebar.tsx`).

use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Div, Stateful, Window, anchored, base, div, point};

use super::Sidebar;
use super::facts::has_filter;
use crate::i18n::tr;
use crate::look::page::px;
use crate::look::{look, title_height};
use crate::ui::icons::icon;
use crate::ui::kit::menu::{Align, Item, Menu};
use crate::ui::nav::{self, Go};
use crate::ui::workspace::controls::{Opener, Tool, drags_window};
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
        let row = row.child(search).children(scope).child(self.view_options(cx)).child(new);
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

    /// The list's own switches.
    fn view_options(&self, cx: &mut Context<Self>) -> Menu {
        type Flip = fn(&mut Sidebar, &mut Window, &mut Context<Sidebar>);
        let view = &self.view;
        let filters: Flip = |sidebar, _, cx| {
            sidebar.chips = !sidebar.chips;
            cx.notify();
        };
        let options: [(&str, &str, bool, Flip); 4] = [
            ("folder", "Group by project", view.by_project, |sidebar, window, cx| sidebar.show(|view| view.by_project = !view.by_project, window, cx)),
            ("funnel", "Filters", self.chips || has_filter(view), filters),
            ("archive", "Show archived", view.show_archived, |sidebar, window, cx| sidebar.show(|view| view.show_archived = !view.show_archived, window, cx)),
            ("eye-off", "Show hidden projects", view.show_hidden, |sidebar, window, cx| sidebar.show(|view| view.show_hidden = !view.show_hidden, window, cx)),
        ];
        let changed = !view.by_project || options[1..].iter().any(|(_, _, on, _)| *on);
        let label = tr(if changed { "View options, changed" } else { "View options" }, cx);
        let this = cx.weak_entity();
        Menu::new("view-options").align(Align::End).trigger(move |trigger| Opener { id: "view-options-trigger", label, trigger, sign: icon("eye", 16.).into_any_element(), dot: changed }).content(
            move |items, _, cx| {
                let secondary = look(cx).text_secondary;
                items.items(options.map(|(glyph, name, on, flip)| {
                    let this = this.clone();
                    Item::new(tr(name, cx)).leading(div().text_color(secondary).child(icon(glyph, 16.))).checked(on).on_select(move |window, cx| {
                        let _ = this.update(cx, |sidebar, cx| flip(sidebar, window, cx));
                    })
                }))
            },
        )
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
