//! The levels of `/effort`, chosen first and saved then (`session-effort.tsx`).

use gpui_kit::prelude::*;
use gpui_kit::{Context, FocusHandle, KeyDownEvent, Render, Role, SharedString, Window, div, px};

use super::parts::{Desk, GROUPS, NextGroup, PreviousGroup, bind_groups, plain_key, small};
use crate::look::look;
use crate::ui::kit::button::Variant;
use crate::ui::kit::native_check::NativeCheck;

pub struct Effort {
    desk: Desk,
    levels: Vec<String>,
    level: usize,
    ultracode: bool,
    focus: Vec<FocusHandle>,
}

/// The level `key` goes to, None for a key that goes to none.
fn moved(level: usize, count: usize, key: &str) -> Option<usize> {
    match key {
        "up" | "left" | "k" | "h" => Some(level.saturating_sub(1)),
        "down" | "right" | "j" | "l" => Some((level + 1).min(count - 1)),
        key => key.parse::<usize>().ok().filter(|number| (1..=count.min(9)).contains(number)).map(|number| number - 1),
    }
}

/// `max` is never saved: the agent has it for one session only.
fn command(level: &str, session: bool, ultracode: bool) -> String {
    format!("/effort {level} {} {}", if session || level == "max" { "session" } else { "save" }, if ultracode { "on" } else { "off" })
}

impl Effort {
    pub fn new(desk: Desk, levels: Vec<String>, level: usize, ultracode: bool, cx: &mut Context<Effort>) -> Effort {
        bind_groups(cx);
        Effort { desk, focus: levels.iter().map(|_| cx.focus_handle()).collect(), levels, level, ultracode }
    }

    pub fn first(&self) -> Option<FocusHandle> {
        self.focus.get(self.level).cloned()
    }

    fn apply(&self, session: bool, window: &mut Window, cx: &mut Context<Effort>) {
        if !self.desk.pending(cx) {
            self.desk.run(command(&self.levels[self.level], session, self.ultracode), window, cx);
        }
    }

    fn toggle(&mut self, cx: &mut Context<Effort>) {
        if !self.desk.pending(cx) {
            self.ultracode = !self.ultracode;
            cx.notify();
        }
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Effort>) {
        if self.desk.pending(cx) || !plain_key(event) {
            return;
        }
        let key = event.keystroke.key.as_str();
        if let Some(level) = moved(self.level, self.levels.len(), key) {
            self.level = level;
            self.focus[level].focus(window, cx);
            cx.notify();
        } else if key == "enter" || key == "s" {
            if !event.is_held {
                self.apply(key == "s", window, cx);
            }
        } else {
            return;
        }
        cx.stop_propagation();
    }
}

impl Render for Effort {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Effort>) -> impl IntoElement {
        let (pending, secondary) = (self.desk.pending(cx), look(cx).text_secondary);
        let levels: Vec<_> = self
            .levels
            .iter()
            .enumerate()
            .map(|(at, level)| {
                let chosen = at == self.level;
                // One stop for the Tab key; the arrows go between them.
                let focus = self.focus[at].clone().tab_stop(chosen);
                let click = cx.listener(move |this: &mut Effort, _, _, cx: &mut Context<Effort>| {
                    this.level = at;
                    cx.notify();
                });
                small(("level", at), if chosen { Variant::Primary } else { Variant::Secondary }, SharedString::from(level.clone()), pending, click)
                    .track_focus(&focus)
                    .pressed(chosen)
                    .finish(|button| button.role(Role::RadioButton))
            })
            .collect();
        let group = div()
            .id("levels")
            .role(Role::RadioGroup)
            .aria_label("Effort level")
            .key_context(GROUPS)
            .flex()
            .flex_wrap()
            .gap(px(4.))
            .capture_key_down(cx.listener(Self::key))
            .on_action(cx.listener(|this, _: &NextGroup, _, cx| this.toggle(cx)))
            .on_action(|_: &PreviousGroup, _, cx| cx.propagate())
            .children(levels);
        let save = (self.levels[self.level] != "max").then(|| small("save", Variant::Primary, "Save (Enter)", pending, cx.listener(|this, _, window, cx| this.apply(false, window, cx))));
        let session = small("session", Variant::Secondary, "This session only (S)", pending, cx.listener(|this, _, window, cx| this.apply(true, window, cx)));
        let told = "Ultracode · Request a workflow on every task in this session";
        let toggle = cx.processor(|this: &mut Effort, on: bool, _, cx| {
            this.ultracode = on;
            cx.notify();
        });
        let ultracode = NativeCheck::new("ultracode", told, self.ultracode, toggle).disabled(pending).label(told);
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(group)
            .child(ultracode)
            .child(div().text_color(secondary).child("Use arrows or a number to choose a level. Tab toggles Ultracode. Esc cancels."))
            .child(div().flex().gap(px(8.)).children(save).child(session))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrows_letters_and_numbers_choose_a_level() {
        assert_eq!(["up", "h", "down", "l", "3", "5", "0", "x"].map(|key| moved(1, 4, key)), [Some(0), Some(0), Some(2), Some(2), Some(2), None, None, None]);
        assert_eq!((moved(0, 4, "left"), moved(3, 4, "j")), (Some(0), Some(3)));
    }

    #[test]
    fn the_highest_level_is_for_this_session_only() {
        assert_eq!(command("high", false, true), "/effort high save on");
        assert_eq!(command("high", true, false), "/effort high session off");
        assert_eq!(command("max", false, false), "/effort max session off");
    }
}
