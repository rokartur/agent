//! The agent's open request for a permission, over the message field: one of its answers, and for `agent` a note with it
//! (`permission-card.tsx`, `permission-keys.ts`).

use std::rc::Rc;
use std::time::{Duration, Instant};

use ade_core::event::PermissionOption;
use gpui_kit::component::input as field;
use gpui_kit::component::input::{InputEvent, TextareaState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, FocusHandle, Focusable as _, FontWeight, KeyDownEvent, Render, Role, ScrollHandle, SharedString, Subscription, Task, Window, div, px, transparent_black,
};
use serde_json::{Value, json};

use super::children::REJECT_WITH_NOTE;
use super::reply::{GROUPS, NextGroup, bind_groups};
use super::rows::Permission;
use super::tools::tool_preview;
use crate::i18n::tr;
use crate::look::{fade, look, mono_family, text};
use crate::ui::composer::pill::Pill;
use crate::ui::keys::composing;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::textarea::Textarea;
use crate::ui::kit::toast_stack::{self, Toast};

/// Words typed for the message as the request opened are not an answer to it.
const SETTLING: Duration = Duration::from_millis(400);
const ORDER: [&str; 3] = ["allow_once", "allow_always", "reject_once"];

pub type Send = Rc<dyn Fn(Value, &mut App) -> Task<Result<(), String>>>;

/// What a key does with the answers, in the terminal's keys: Y, A and N stand for its first three.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Press {
    /// The answer of this place.
    Choose(usize),
    /// Opens the note with it.
    Note(usize),
    Go(usize),
    /// Heard, and nothing to do.
    Nothing,
}

fn press(key: &str, options: &[PermissionOption], focused: Option<usize>, held: bool, settling: bool) -> Option<Press> {
    let key = match key {
        "y" => "1",
        "a" => "2",
        "n" => "3",
        key => key,
    };
    let kind = |kind: &str| options.iter().position(|option| option.kind == kind);
    let note = options.iter().position(|option| option.id == REJECT_WITH_NOTE);
    if let Some(note) = note
        && ["4", "tab"].contains(&key)
    {
        let at = if key == "4" { note } else { focused.unwrap_or(0) };
        return Some(if held { Press::Nothing } else { Press::Note(at) });
    }
    let at = focused.unwrap_or(0);
    let chosen = match key {
        "down" => return Some(Press::Go((at + 1).min(options.len().saturating_sub(1)))),
        "up" => return Some(Press::Go(at.saturating_sub(1))),
        "enter" => focused.or_else(|| kind("allow_once")),
        "escape" => kind("reject_once"),
        "1" => kind(ORDER[0]),
        "2" => kind(ORDER[1]),
        "3" => kind(ORDER[2]),
        _ => return None,
    };
    // Saying no cannot do harm, so it needs no rest.
    let early = held || settling && key != "3" && key != "escape";
    Some(chosen.filter(|_| !early).map_or(Press::Nothing, Press::Choose))
}

/// The answer as the agent reads it.
fn answer(option: &str, note: &str) -> Value {
    let mut value = json!({"outcome": {"outcome": "selected", "optionId": option}});
    if !note.trim().is_empty() {
        value["_meta"] = json!({"agent": {"note": note.trim()}});
    }
    value
}

pub struct PermissionCard {
    asks: Permission,
    send: Send,
    busy: bool,
    error: SharedString,
    /// The answer that a note is written for.
    noted: Option<usize>,
    note: gpui_kit::Entity<TextareaState>,
    root: FocusHandle,
    rows: Vec<FocusHandle>,
    scroll: ScrollHandle,
    opened: Instant,
    _heard: Subscription,
}

impl PermissionCard {
    pub fn new(asks: Permission, send: Send, window: &mut Window, cx: &mut Context<PermissionCard>) -> PermissionCard {
        bind_groups(cx);
        let note = cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 5));
        let heard = cx.subscribe(&note, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        let rows = asks.options.iter().map(|_| cx.focus_handle()).collect();
        PermissionCard {
            asks,
            send,
            busy: false,
            error: SharedString::default(),
            noted: None,
            note,
            root: cx.focus_handle(),
            rows,
            scroll: ScrollHandle::new(),
            opened: cx.background_executor().now(),
            _heard: heard,
        }
    }

    /// Its keys are heard only while the focus is in it: a digit typed in another field must never answer the request.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        self.root.focus(window, cx);
    }

    fn choose(&mut self, at: usize, window: &mut Window, cx: &mut Context<PermissionCard>) {
        let Some(option) = self.asks.options.get(at).cloned().filter(|_| !self.busy) else { return };
        if option.id == REJECT_WITH_NOTE && self.noted.is_none() {
            self.write(at, window, cx);
            return;
        }
        (self.busy, self.error) = (true, SharedString::default());
        cx.notify();
        let note = if self.noted.is_some() { self.note.read(cx).value().to_string() } else { String::new() };
        let sent = (self.send)(answer(&option.id, &note), cx);
        let title = self.asks.title.clone();
        cx.spawn_in(window, async move |this, cx| {
            let sent = sent.await;
            let _ = this.update_in(cx, |this, window, cx| match sent {
                Ok(()) if option.kind == "reject_once" => drop(toast_stack::show(Toast::warning(format!("Denied {title}")), window, cx)),
                Ok(()) => {}
                Err(error) => {
                    (this.busy, this.error) = (false, error.into());
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn write(&mut self, at: usize, window: &mut Window, cx: &mut Context<PermissionCard>) {
        self.noted = Some(at);
        self.note.focus_handle(cx).focus(window, cx);
        cx.notify();
    }

    fn back(&mut self, window: &mut Window, cx: &mut Context<PermissionCard>) {
        if let Some(focus) = self.noted.take().and_then(|at| self.rows.get(at)) {
            focus.focus(window, cx);
        }
        cx.notify();
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<PermissionCard>) {
        if let Some(at) = self.noted {
            self.choose(at, window, cx);
        }
    }

    fn act(&mut self, press: Press, window: &mut Window, cx: &mut Context<PermissionCard>) {
        match press {
            Press::Choose(at) => self.choose(at, window, cx),
            Press::Note(at) => self.write(at, window, cx),
            Press::Go(at) => {
                if let Some(row) = self.rows.get(at) {
                    row.focus(window, cx);
                }
            }
            Press::Nothing => {}
        }
    }

    fn focused(&self, window: &Window) -> Option<usize> {
        self.rows.iter().position(|row| row.is_focused(window))
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<PermissionCard>) {
        let (stroke, held) = (&event.keystroke, event.is_held);
        let modifiers = stroke.modifiers;
        if self.busy || modifiers.platform || modifiers.shift || composing(stroke) {
            return;
        }
        // Control+C backs out by one level, as in the terminal.
        let cancel = modifiers.control && !modifiers.alt && stroke.key == "c";
        if self.noted.is_some() {
            let breaks = modifiers.alt && !modifiers.control && stroke.key == "enter" || modifiers.control && !modifiers.alt && stroke.key == "j";
            if breaks && self.note.focus_handle(cx).is_focused(window) {
                self.note.update(cx, |note, cx| note.replace("\n", window, cx));
            } else if cancel || stroke.key == "escape" && !modifiers.modified() {
                if !held {
                    self.back(window, cx);
                }
            } else {
                return;
            }
        } else {
            if modifiers.alt || modifiers.control && !cancel {
                return;
            }
            let key = if cancel { "escape" } else { stroke.key.as_str() };
            let now = cx.background_executor().now();
            let settling = now.duration_since(self.opened) < SETTLING;
            if settling && !cancel && key.chars().count() == 1 {
                self.opened = now;
            }
            if ["pageup", "pagedown"].contains(&key) {
                let high = f32::from(self.scroll.bounds().size.height);
                if self.scroll.max_offset().y <= px(0.) {
                    return;
                }
                super::reply::scroll(&self.scroll, high * if key == "pageup" { -0.875 } else { 0.875 });
                cx.notify();
            } else if let Some(press) = press(key, &self.asks.options, self.focused(window), held, settling) {
                self.act(press, window, cx);
            } else {
                return;
            }
        }
        cx.stop_propagation();
        window.prevent_default();
    }

    fn answers(&self, cx: &mut Context<PermissionCard>) -> AnyElement {
        let foreground = look(cx).foreground;
        let buttons: Vec<_> = self
            .asks
            .options
            .iter()
            .enumerate()
            .map(|(at, option)| {
                let label = if option.name.is_empty() { option.id.clone() } else { option.name.clone() };
                Button::new(("answer", at))
                    .data("permission-option", &option.id)
                    .size_of(Size::Sm)
                    .variant(Variant::Secondary)
                    .label(label)
                    .disabled(self.busy)
                    .track_focus(&self.rows[at])
                    .flex_grow(1.)
                    .min_h(px(28.))
                    .rounded(px(10.))
                    .border_1()
                    .border_color(transparent_black())
                    .bg(fade(foreground, 0.07))
                    .text_color(foreground)
                    .text_size(px(12.))
                    .hovered(move |button| button.bg(fade(foreground, 0.1)).border_color(fade(foreground, 0.19)))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.choose(at, window, cx)))
            })
            .collect();
        div().flex().flex_wrap().gap(px(4.)).children(buttons).into_any_element()
    }

    fn writing(&self, option: &PermissionOption, cx: &mut Context<PermissionCard>) -> AnyElement {
        let label = if option.id == REJECT_WITH_NOTE {
            "What should the agent do instead?".to_string()
        } else {
            format!("{}: note for the agent", if option.name.is_empty() { &option.id } else { &option.name })
        };
        let button = |id: &'static str, label: &'static str, variant: Variant| Button::new(id).size_of(Size::Sm).variant(variant).label(label).disabled(self.busy);
        div()
            .flex()
            .flex_wrap()
            .items_end()
            .w_full()
            .gap(px(8.))
            .capture_action(cx.listener(|this, _: &field::Escape, window, cx| {
                cx.stop_propagation();
                this.back(window, cx);
            }))
            .capture_action(cx.listener(|this, enter: &field::Enter, window, cx| {
                if !enter.shift {
                    cx.stop_propagation();
                    this.submit(window, cx);
                }
            }))
            .child(div().flex_1().min_w(px(192.)).child(Textarea::new(&self.note, label).labelled().disabled(self.busy).max_h(px(128.))))
            .child(button("back", "Back", Variant::Secondary).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.back(window, cx))))
            .child(button("send", "Send", Variant::Primary).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.submit(window, cx))))
            .into_any_element()
    }
}

impl Render for PermissionCard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<PermissionCard>) -> impl IntoElement {
        let look = look(cx);
        let (warning, danger, mono) = (look.warning, look.danger, mono_family(cx));
        let command = self.asks.tool["rawInput"]["command"].as_str() == Some(&self.asks.title);
        // The title of a command is often the command itself: shown once, as one.
        let mut tool = self.asks.tool.clone();
        if command && let Some(tool) = tool.as_object_mut() {
            tool.remove("rawInput");
        }
        let who = self.asks.subagent.clone();
        let named = who.as_ref().map_or_else(|| self.asks.title.clone(), |who| format!("{who} · {}", self.asks.title));
        // One text, so that a long title wraps under the name.
        let bold = who.map(|who| (0..who.len() + " ·".len(), gpui_kit::HighlightStyle { font_weight: Some(FontWeight::BOLD), ..Default::default() }));
        let title = text(div(), 400, if command { 12. } else { 13. }, 20.).when(command, |title| title.font_family(mono)).child(gpui_kit::StyledText::new(named.clone()).with_highlights(bold));
        let words = text(div(), 400, 13., 20.)
            .id("permission-text")
            .data("permission-text", "")
            .mb(px(8.))
            .flex()
            .flex_col()
            .gap(px(8.))
            // One that is higher scrolls here, so the answers under it stay on the screen.
            .max_h((window.viewport_size().height * 0.4).min(px(320.)))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .px(px(4.))
            .child(title)
            .children(tool_preview(&tool, cx));
        let answers = match self.noted.and_then(|at| self.asks.options.get(at)).cloned() {
            Some(option) => self.writing(&option, cx),
            None => self.answers(cx),
        };
        let error = (!self.error.is_empty()).then(|| div().id("permission-error").role(Role::Alert).pt(px(8.)).text_color(danger).child(self.error.clone()));
        let pill = Pill::new("permission", tr("Waiting for approval", cx)).icon_in("triangle-alert", warning).wide().open(true).child(words).child(answers).children(error);
        div()
            .id("permission-card")
            .role(Role::Group)
            .aria_label(named)
            .track_focus(&self.root)
            .when(self.noted.is_none(), |card| card.key_context(GROUPS))
            .flex()
            .flex_col()
            .flex_none()
            .max_w_full()
            .mx_auto()
            .capture_key_down(cx.listener(Self::key))
            .on_action(cx.listener(|this, _: &NextGroup, window, cx| {
                let press = press("tab", &this.asks.options, this.focused(window), false, false).filter(|_| !this.busy && this.noted.is_none());
                match press {
                    Some(press) => this.act(press, window, cx),
                    None => cx.propagate(),
                }
            }))
            .child(pill)
    }
}

/// The card of `asks` for the message field, whose own focus `within` it takes over when it opens.
pub fn card(asks: &Permission, within: &FocusHandle, send: Send, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = SharedString::from(format!("permission-{}", asks.request));
    let (asks, within) = (asks.clone(), within.clone());
    window
        .use_keyed_state(id, cx, move |window, cx| {
            let card = PermissionCard::new(asks, send, window, cx);
            let free = window.focused(cx).is_none() || within.contains_focused(window, cx);
            if free && !crate::ui::kit::dialog::any_open(window, cx) {
                let root = card.root.clone();
                window.defer(cx, move |window, cx| root.focus(window, cx));
            }
            card
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(note: bool) -> Vec<PermissionOption> {
        let mut options = vec![("a", "allow_once"), ("b", "allow_always"), ("c", "reject_once")];
        options.extend(note.then_some((REJECT_WITH_NOTE, "reject_once")));
        options.into_iter().map(|(id, kind)| serde_json::from_value(json!({"id": id, "name": id, "kind": kind})).unwrap()).collect()
    }

    #[test]
    fn letters_and_digits_choose_as_in_the_terminal() {
        let pressed = |key| press(key, &options(false), None, false, false);
        assert_eq!(["y", "a", "n", "1", "2", "3", "escape", "enter"].map(pressed), [0, 1, 2, 0, 1, 2, 2, 0].map(|at| Some(Press::Choose(at))));
        assert_eq!(["4", "tab", "x"].map(pressed), [None; 3]);
        assert_eq!(press("enter", &options(false), Some(1), false, false), Some(Press::Choose(1)));
        assert_eq!((press("down", &options(false), None, false, false), press("up", &options(false), Some(0), false, false)), (Some(Press::Go(1)), Some(Press::Go(0))));
    }

    #[test]
    fn a_request_that_just_opened_can_only_be_refused() {
        let pressed = |key| press(key, &options(false), None, false, true);
        assert_eq!(["y", "2", "enter", "n", "escape"].map(pressed), [Some(Press::Nothing), Some(Press::Nothing), Some(Press::Nothing), Some(Press::Choose(2)), Some(Press::Choose(2))]);
        assert_eq!(press("n", &options(false), None, true, false), Some(Press::Nothing));
    }

    #[test]
    fn a_note_goes_with_the_answer_that_has_the_focus() {
        assert_eq!(press("4", &options(true), Some(1), false, false), Some(Press::Note(3)));
        assert_eq!(press("tab", &options(true), Some(1), false, false), Some(Press::Note(1)));
        assert_eq!(press("tab", &options(true), None, false, false), Some(Press::Note(0)));
    }

    #[test]
    fn an_empty_note_is_not_sent() {
        assert_eq!(answer("a", " \n"), json!({"outcome": {"outcome": "selected", "optionId": "a"}}));
        assert_eq!(answer("a", " no ")["_meta"], json!({"agent": {"note": "no"}}));
    }

    /// A window with a card alone, its focus in it, and what it sent; `refused` is what the agent says to it.
    fn stage<'a>(note: bool, refused: Option<&'static str>, cx: &'a mut gpui_kit::TestAppContext) -> (Rc<std::cell::RefCell<Vec<Value>>>, &'a mut gpui_kit::VisualTestContext) {
        crate::host::tests::host(cx, |_| {});
        cx.update(crate::ui::kit::install);
        let sent = Rc::<std::cell::RefCell<Vec<Value>>>::default();
        let answers = sent.clone();
        let (_, cx) = cx.add_window_view(move |window, cx| {
            crate::look::install(crate::look::Choice::default(), window, cx);
            let asks = Permission {
                subagent: None,
                request: json!(1),
                title: "rm -r build".into(),
                options: options(note),
                tool: json!({"kind": "execute", "rawInput": {"command": "rm -r build"}}),
                answer: None,
            };
            let send: Send = Rc::new(move |value, _| {
                answers.borrow_mut().push(value);
                Task::ready(refused.map_or(Ok(()), |refused| Err(refused.to_string())))
            });
            let card = cx.new(|cx| PermissionCard::new(asks, send, window, cx));
            card.read(cx).root.clone().focus(window, cx);
            gpui_kit::base::Root::new(card, window, cx)
        });
        cx.run_until_parked();
        (sent, cx)
    }

    #[gpui_kit::test]
    fn words_typed_as_the_request_opens_allow_nothing(cx: &mut gpui_kit::TestAppContext) {
        let (sent, cx) = stage(false, None, cx);
        cx.simulate_keystrokes("y enter");
        assert!(sent.borrow().is_empty());
        cx.executor().advance_clock(SETTLING);
        cx.simulate_keystrokes("y");
        cx.run_until_parked();
        assert_eq!(sent.take(), [answer("a", "")]);
        // It is on its way: a second answer would be to nothing.
        cx.simulate_keystrokes("n");
        assert!(sent.borrow().is_empty());
    }

    #[gpui_kit::test]
    fn an_answer_the_agent_did_not_take_can_be_given_again(cx: &mut gpui_kit::TestAppContext) {
        let (sent, cx) = stage(false, Some("The session has ended."), cx);
        cx.simulate_keystrokes("n");
        cx.run_until_parked();
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert_eq!(sent.take(), [answer("c", ""), answer("c", "")]);
    }

    #[gpui_kit::test]
    fn a_note_is_written_and_sent_with_the_refusal(cx: &mut gpui_kit::TestAppContext) {
        let (sent, cx) = stage(true, None, cx);
        cx.simulate_keystrokes("4");
        cx.run_until_parked();
        cx.simulate_input("keep it");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(sent.take(), [answer(REJECT_WITH_NOTE, "keep it")]);
    }
}
