//! `/btw` of a served session in a dialog of its own (`serve-side-question.tsx`). It lives as long as its question and
//! never sends anything to the conversation; the one way into the draft is its Insert.

use std::rc::Rc;

use ade_host::ipc::{SessionAction, SessionReply, session_action};
use gpui_kit::base::TextSelection;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, FocusHandle, Keystroke, Role, ScrollHandle, SharedString, Subscription, Task, Window, div, px, relative};

use crate::host;
use crate::i18n::tr;
use crate::look::{look, text};
use crate::ui::keys;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::dialog::{Dialog, Handle, Header, body};
use crate::ui::kit::input::Input;
use crate::ui::kit::selectable::selectable;
use crate::ui::thread::prose::linked;
use crate::ui::thread::reply::{mono, opens, pane, scroll};

const INSERT: &str = "/btw insert";
const CANCEL: &str = "/btw cancel";

type Tell = Rc<dyn Fn(String, &mut Window, &mut App)>;

pub struct SideQuestion {
    session: SharedString,
    /// What was asked last, until its answer shows.
    question: String,
    answer: Option<SessionReply>,
    error: SharedString,
    /// Counts what was asked and left: an answer to anything earlier is nobody's.
    revision: u64,
    follow: Entity<InputState>,
    words: (FocusHandle, ScrollHandle),
    dialog: Option<Handle>,
    /// Puts an answer into the draft.
    insert: Tell,
    report: Tell,
    _heard: Vec<Subscription>,
}

/// The words of a question without its command.
fn question(command: &str) -> &str {
    let words = command.strip_prefix("/btw").unwrap_or(command).trim_start();
    words.strip_prefix("follow").filter(|more| more.is_empty() || more.starts_with(char::is_whitespace)).unwrap_or(words).trim_start()
}

impl SideQuestion {
    pub fn new(session: &str, insert: Tell, report: Tell, window: &mut Window, cx: &mut Context<SideQuestion>) -> SideQuestion {
        let follow = cx.new(|cx| InputState::new(window, cx));
        let (this, owner) = (cx.weak_entity(), window.window_handle());
        let heard = vec![
            cx.subscribe_in(&follow, window, |this, _, event, window, cx| match event {
                InputEvent::PressEnter { .. } if !keys::held(cx) => this.ask(window, cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            }),
            cx.intercept_keystrokes(move |event, window, cx| {
                if window.window_handle() == owner && !keys::taken(cx) && this.update(cx, |this, cx| this.key(&event.keystroke, window, cx)).unwrap_or(false) {
                    keys::take(cx);
                }
            }),
            // Leaving a disconnected session already drops its private conversation on the host.
            cx.on_release(|this: &mut SideQuestion, cx| {
                if this.dialog.is_some() {
                    this.tell(CANCEL, cx).detach();
                }
            }),
        ];
        SideQuestion {
            session: session.to_string().into(),
            question: String::new(),
            answer: None,
            error: SharedString::default(),
            revision: 0,
            follow,
            words: (cx.focus_handle(), ScrollHandle::new()),
            dialog: None,
            insert,
            report,
            _heard: heard,
        }
    }

    /// Takes a `/btw`; false for any other command.
    pub fn handle(&mut self, command: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let command = command.trim();
        if command != "/btw" && !command.starts_with("/btw ") {
            return false;
        }
        if command == CANCEL {
            self.close(window, cx)
        } else {
            self.send(command.into(), window, cx)
        }
        true
    }

    fn tell(&self, command: &str, cx: &App) -> Task<Result<SessionReply, String>> {
        let (id, command) = (self.session.to_string(), command.to_string());
        host::call(move |app| session_action(app, id, SessionAction::Command, command), cx)
    }

    fn waiting(&self) -> bool {
        self.answer.is_none() && self.error.is_empty()
    }

    fn offers(&self, command: &str) -> Option<SharedString> {
        self.answer.as_ref()?.choices.iter().find(|choice| choice.command == command).map(|choice| choice.label.clone().into())
    }

    /// What the field under the answer is for.
    fn asks(&self, cx: &App) -> SharedString {
        tr(if self.offers(CANCEL).is_some() { "Ask a follow-up" } else { "Ask a side question" }, cx)
    }

    fn send(&mut self, command: String, window: &mut Window, cx: &mut Context<Self>) {
        self.revision += 1;
        let revision = self.revision;
        self.question = question(&command).into();
        (self.answer, self.error) = (None, SharedString::default());
        cx.notify();
        self.show(window, cx);
        let asked = self.tell(&command, cx);
        cx.spawn_in(window, async move |this, cx| {
            let answer = asked.await;
            let _ = this.update_in(cx, |this, window, cx| {
                if this.revision != revision {
                    return;
                }
                match answer {
                    Ok(SessionReply { draft: Some(draft), .. }) if command == INSERT => {
                        let insert = this.insert.clone();
                        this.close(window, cx);
                        window.defer(cx, move |window, cx| insert(draft, window, cx));
                    }
                    Ok(answer) => this.answer = Some(answer),
                    Err(error) => this.error = error.into(),
                }
                let asks = this.asks(cx);
                this.follow.update(cx, |follow, cx| follow.set_placeholder(asks, window, cx));
                cx.notify();
            });
        })
        .detach();
    }

    fn ask(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let words = self.follow.read(cx).value().trim().to_string();
        if self.waiting() || words.is_empty() {
            return;
        }
        // Only a conversation that can be ended goes on.
        let command = if self.offers(CANCEL).is_some() { format!("/btw follow {words}") } else { format!("/btw {words}") };
        self.follow.update(cx, |follow, cx| follow.set_value("", window, cx));
        self.send(command, window, cx);
    }

    fn show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.dialog.is_some() {
            return;
        }
        let (this, closed) = (cx.entity(), cx.weak_entity());
        let dialog = Dialog::new(move |dialog, _, cx| {
            let head = Header::new(dialog).title("/btw").description(tr("This side question stays out of the main conversation.", cx));
            // Its own Ctrl+C, from the close button too: elsewhere the key closes a dialog.
            div().key_context("SideQuestion").child(head).child(body().child(this.clone()))
        })
        .name("/btw")
        .w(px(672.))
        .max_w(relative(0.94))
        .on_close(move |window, cx| {
            let _ = closed.update(cx, |this, cx| {
                // Not when it closed the dialog itself.
                if this.dialog.take().is_some() {
                    this.leave(window, cx);
                }
            });
        })
        .open(window, cx);
        self.dialog = Some(dialog);
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(dialog) = self.dialog.take() {
            // It draws this view, which is being changed now.
            window.defer(cx, move |window, cx| dialog.close(window, cx));
        }
        self.leave(window, cx);
    }

    /// Ends the question on the host. The dialog is closed: what goes wrong is told by the message field.
    fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.revision += 1;
        let (revision, left) = (self.revision, self.tell(CANCEL, cx));
        cx.spawn_in(window, async move |this, cx| {
            if let Err(error) = left.await {
                let report = this.read_with(cx, |this, _| (this.revision == revision).then(|| this.report.clone())).ok().flatten();
                if let Some(report) = report {
                    let _ = cx.update(|window, cx| report(error, window, cx));
                }
            }
        })
        .detach();
    }

    fn interrupt(&mut self, cx: &mut Context<Self>) {
        self.revision += 1;
        self.error = tr("Side question interrupted.", cx);
        cx.notify();
        let (revision, left) = (self.revision, self.tell(CANCEL, cx));
        cx.spawn(async move |this, cx| {
            if let Err(error) = left.await {
                let _ = this.update(cx, |this, cx| {
                    if this.revision == revision {
                        this.error = error.into();
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    /// The keys of the terminal's panel, wherever the focus is in the dialog.
    fn key(&mut self, stroke: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.dialog.as_ref().is_some_and(|dialog| dialog.contains_focused(window, cx)) || self.follow.read(cx).is_composing() {
            return false;
        }
        let modifiers = stroke.modifiers;
        if modifiers.control && modifiers.number_of_modifiers() == 1 && stroke.key == "c" {
            // What is chosen is copied instead.
            if !self.follow.read(cx).selected_range().is_empty() || !TextSelection::selected_text(window, cx).is_empty() {
                return false;
            }
            match (keys::held(cx), self.waiting()) {
                (true, _) => {}
                (false, true) => self.interrupt(cx),
                (false, false) => self.close(window, cx),
            }
            return true;
        }
        if modifiers.number_of_modifiers() > 0 {
            return false;
        }
        if stroke.key == "tab" {
            let inserts = self.offers(INSERT).is_some();
            if inserts && !keys::held(cx) {
                self.send(INSERT.into(), window, cx);
            }
            return inserts;
        }
        let page: f32 = self.words.1.bounds().size.height.into();
        let by = match stroke.key.as_str() {
            "up" => -20.,
            "down" => 20.,
            "pageup" => -page,
            "pagedown" => page,
            _ => return false,
        };
        scroll(&self.words.1, by);
        cx.notify();
        true
    }
}

impl Render for SideQuestion {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (waiting, danger) = (self.waiting(), look(cx).danger);
        let words = self.answer.as_ref().map_or(&self.question, |answer| &answer.text).clone();
        let words = (!words.is_empty()).then(|| {
            let words = linked("links", words, &opens(&self.session));
            pane("history", false, &self.words.0, &self.words.1, window, cx, mono(cx).child(selectable("history-text", words))).min_h(px(32.))
        });
        let asks = self.asks(cx);
        let follow = (!waiting).then(|| {
            let empty = self.follow.read(cx).value().trim().is_empty();
            let ask = Button::new("ask").size_of(Size::Sm).label(tr("Ask", cx)).disabled(empty).on_click(cx.listener(|this, _, window, cx| this.ask(window, cx)));
            div().flex().items_center().gap(px(8.)).child(div().flex_1().min_w_0().child(Input::new(&self.follow, asks))).child(ask)
        });
        let insert = self
            .offers(INSERT)
            .map(|label| Button::new("insert").size_of(Size::Sm).variant(Variant::Secondary).label(label).on_click(cx.listener(|this, _, window, cx| this.send(INSERT.into(), window, cx))));
        let done = Button::new("done").size_of(Size::Sm).label(tr(if waiting { "Cancel" } else { "Done" }, cx)).on_click(cx.listener(|this, _, window, cx| this.close(window, cx)));
        text(div(), 400, 14., 20.)
            .id("side-question")
            .flex()
            .flex_col()
            .gap(px(12.))
            .max_h(window.viewport_size().height * 0.72)
            .children(words)
            .children(waiting.then(|| div().id("waiting").role(Role::Status).child(tr("Waiting for Agent…", cx))))
            .children((!self.error.is_empty()).then(|| div().id("problem").role(Role::Alert).text_color(danger).child(self.error.clone())))
            .children(follow)
            .child(div().flex().flex_wrap().justify_end().gap(px(8.)).children(insert).child(done))
    }
}

#[cfg(test)]
mod tests {
    use super::question;

    #[test]
    fn a_question_is_shown_without_its_command() {
        assert_eq!(["/btw", "/btw why", "/btw follow and then?", "/btw followers of it"].map(question), ["", "why", "and then?", "followers of it"]);
    }
}
