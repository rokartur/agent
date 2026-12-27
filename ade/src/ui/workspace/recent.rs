//! Going through the recent threads while a modifier is held, as ctrl-tab does with windows (`recent-threads.tsx`).

use ade_host::window::SessionInfo;
use gpui_kit::prelude::*;
use gpui_kit::{Context, Modifiers, MouseButton, Role, ScrollHandle, Window, div, px};

use super::Workspace;
use crate::look::{look, radius, raised};

#[derive(Default)]
pub struct Recent {
    /// The threads that are no side conversation, the one last in front first.
    order: Vec<String>,
    switcher: Option<Switcher>,
}

struct Switcher {
    order: Vec<String>,
    selected: String,
    /// What is held; letting it go opens the selected one.
    held: Modifiers,
    scroll: ScrollHandle,
}

impl Recent {
    /// The list changed, or `current` came to the front.
    pub fn note(&mut self, list: &[SessionInfo], current: Option<&str>) {
        let valid: Vec<&str> = list.iter().filter(|session| session.side_parent.is_none()).map(|session| session.id.as_str()).collect();
        let mut order: Vec<String> = Vec::new();
        for id in current.into_iter().chain(self.order.iter().map(String::as_str)).chain(valid.iter().copied()) {
            if valid.contains(&id) && !order.iter().any(|known| known == id) {
                order.push(id.into());
            }
        }
        self.order = order;
        if let Some(switcher) = &mut self.switcher {
            switcher.order.retain(|id| valid.contains(&id.as_str()));
            if switcher.order.len() < 2 || !switcher.order.contains(&switcher.selected) {
                self.switcher = None;
            }
        }
    }

    /// Selects the thread `by` places on. Without a modifier to let go of it answers the thread to open at once.
    fn step(&mut self, by: isize, current: Option<&str>, held: Modifiers) -> Option<String> {
        let order = self.switcher.as_ref().map_or(&self.order, |switcher| &switcher.order);
        if order.len() < 2 {
            return None;
        }
        let from = self.switcher.as_ref().map(|switcher| switcher.selected.as_str()).or(current);
        let at = order.iter().position(|id| Some(id.as_str()) == from).unwrap_or(0) as isize;
        let selected = order[(at + by).rem_euclid(order.len() as isize) as usize].clone();
        // Shift turns the direction around and is let go of in between.
        let held = Modifiers { shift: false, ..held };
        if !held.modified() {
            return Some(selected);
        }
        let scroll = self.switcher.take().map(|switcher| switcher.scroll).unwrap_or_default();
        self.switcher = Some(Switcher { order: self.order.clone(), selected, held, scroll });
        None
    }

    pub fn cancel(&mut self) -> bool {
        self.switcher.take().is_some()
    }

    fn released(&mut self, now: Modifiers) -> Option<String> {
        let held = self.switcher.as_ref()?.held;
        let still = held.control && now.control || !held.control && (held.platform && now.platform || !held.platform && held.alt && now.alt);
        if still { None } else { self.switcher.take().map(|switcher| switcher.selected) }
    }
}

impl Workspace {
    pub fn step_threads(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        let current = self.chat_id();
        match self.threads.step(by, current.as_deref(), window.modifiers()) {
            Some(id) => self.visit(id, window, cx),
            None => cx.notify(),
        }
    }

    pub fn modifiers(&mut self, event: &gpui_kit::ModifiersChangedEvent, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.threads.released(event.modifiers) {
            self.visit(id, window, cx);
        }
    }

    pub fn threads_overlay(&self, window: &Window, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let switcher = self.threads.switcher.as_ref()?;
        let look = look(cx);
        let (over, border, back, color) = (look.accent, look.border, look.surface_raised, look.foreground);
        switcher.scroll.scroll_to_item(switcher.order.iter().position(|id| *id == switcher.selected).unwrap_or(0));
        let rows = switcher.order.iter().map(|id| {
            let title = self.session(id).map(|session| session.title.clone()).filter(|title| !title.is_empty()).unwrap_or_else(|| id.clone());
            let open = id.clone();
            div()
                .id(gpui_kit::SharedString::from(id.clone()))
                .role(Role::ListBoxOption)
                .aria_selected(*id == switcher.selected)
                .flex_none()
                .h(px(36.))
                .px(px(12.))
                .py(px(8.))
                .truncate()
                .rounded(radius::LG)
                .cursor_pointer()
                .when(*id == switcher.selected, |row| row.bg(over))
                .hover(move |row| row.bg(over))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |workspace, _, window, cx| {
                    workspace.threads.cancel();
                    workspace.visit(open.clone(), window, cx);
                }))
                .child(title)
        });
        let list = div()
            .id("recent-threads")
            .role(Role::ListBox)
            .aria_label("Recent sessions")
            .track_scroll(&switcher.scroll)
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .max_h(window.viewport_size().height * 0.6)
            .w(px(320.))
            .max_w_full()
            .p(px(4.))
            .rounded(radius::XL)
            .border_1()
            .border_color(border)
            .bg(back)
            .text_color(color)
            .shadow(raised())
            .children(rows);
        Some(
            div()
                .absolute()
                .inset_0()
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .bg(gpui_kit::black().opacity(0.2))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|workspace, _, _, cx| {
                        workspace.threads.cancel();
                        cx.notify();
                    }),
                )
                .child(list),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::navigation::tests::session;
    use super::*;

    fn order(recent: &Recent) -> Vec<&str> {
        recent.order.iter().map(String::as_str).collect()
    }

    #[test]
    fn the_thread_last_in_front_is_first_and_one_that_is_gone_leaves() {
        let mut recent = Recent::default();
        let side = SessionInfo { side_parent: Some("a".into()), ..session("side") };
        let list = [session("a"), session("b"), session("c"), side];
        recent.note(&list, Some("b"));
        assert_eq!(order(&recent), ["b", "a", "c"]);
        recent.note(&list, Some("c"));
        assert_eq!(order(&recent), ["c", "b", "a"]);
        recent.note(&list[1..], Some("c"));
        assert_eq!(order(&recent), ["c", "b"]);
    }

    #[test]
    fn holding_the_modifier_goes_round_and_letting_it_go_opens_the_selected_one() {
        let mut recent = Recent::default();
        let list = ["a", "b", "c"].map(session);
        recent.note(&list, Some("a"));
        let held = Modifiers { control: true, ..Default::default() };
        assert_eq!(recent.step(1, Some("a"), held), None);
        assert_eq!(recent.step(1, Some("a"), held), None);
        assert_eq!(recent.step(1, Some("a"), Modifiers { shift: true, ..held }), None);
        assert_eq!(recent.step(-1, Some("a"), held), None);
        assert_eq!(recent.released(held), None);
        assert_eq!(recent.released(Modifiers::default()).as_deref(), Some("c"));
        assert_eq!(recent.step(1, Some("a"), Modifiers::default()).as_deref(), Some("b"));
        // The selected one leaves the list while the modifier is held.
        recent.step(1, Some("a"), held);
        recent.note(&[session("a"), session("c")], Some("a"));
        assert_eq!(recent.released(Modifiers::default()), None);
    }
}
