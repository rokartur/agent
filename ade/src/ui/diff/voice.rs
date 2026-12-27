//! Dictation into a comment (`review-voice.tsx`): the microphone beside its field, with a meter while it records and
//! what went wrong.

use std::rc::Rc;
use std::time::Duration;

use ade_host::speech::DictationMode;
use gpui_kit::component::input::TextareaState;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, Focusable as _, KeystrokeEvent, Role, SharedString, Subscription, Window, div};

use crate::look::look;
use crate::query::{self, Held};
use crate::ui::data;
use crate::ui::forge::parts::xs;
use crate::ui::navigation::is_scratch;
use crate::ui::voice::controller::{Phase, Release, Sink, Voice, voice};
use crate::ui::voice::dictation::{VoiceButton, available, insert, level_meter};

/// The recording of one field: it goes with the field, so no late words reach another comment.
struct Microphone {
    voice: Entity<Voice>,
    available: Held<bool>,
    field: Entity<TextareaState>,
    project: Option<String>,
    _heard: Vec<Subscription>,
}

impl Microphone {
    fn new(field: Entity<TextareaState>, project: Option<String>, window: &mut Window, cx: &mut Context<Microphone>) -> Microphone {
        let (voice, available, this, owner) = (voice(cx), available(cx), cx.weak_entity(), cx.entity_id());
        let heard = vec![
            cx.observe(&voice, |_, _, cx| cx.notify()),
            query::watch(&available, cx),
            // Before the field has the key, and before Escape closes the comment.
            cx.intercept_keystrokes(move |event, window, cx| {
                let _ = this.update(cx, |this, cx| this.key(event, window, cx));
            }),
            cx.observe_window_activation(window, |this, window, cx| {
                if !window.is_window_active() {
                    this.voice.update(cx, |voice, cx| voice.released(Release::Away, cx));
                }
            }),
            cx.on_release(move |this, cx| {
                this.voice.update(cx, |voice, cx| {
                    if voice.mine(owner) {
                        voice.cancel(cx);
                    }
                });
            }),
        ];
        Microphone { voice, available, field, project, _heard: heard }
    }

    fn key(&mut self, event: &KeystrokeEvent, window: &mut Window, cx: &mut Context<Microphone>) {
        let (stroke, owner) = (&event.keystroke, cx.entity_id());
        if !self.there(cx) || !self.field.focus_handle(cx).is_focused(window) {
            return;
        }
        let held = stroke.modifiers;
        if stroke.key == "d" && held.secondary(cx) && held.shift && held.number_of_modifiers() == 2 {
            cx.stop_propagation();
            let before = self.voice.read(cx).session();
            self.toggle(window, cx);
            self.voice.update(cx, |voice, cx| voice.pressed(before, stroke, cx));
            // Only the views around the field hear a key go up, so the chord is watched until it is let go.
            cx.spawn_in(window, async move |this, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_millis(40)).await;
                    let gone = this.update_in(cx, |this, window, cx| {
                        let now = window.modifiers();
                        let gone = !held.is_subset_of(&now);
                        if gone {
                            this.voice.update(cx, |voice, cx| voice.released(Release::Modifiers(now), cx));
                        }
                        gone
                    });
                    if !matches!(gone, Ok(false)) {
                        return;
                    }
                }
            })
            .detach();
        } else if stroke.key == "escape" && self.voice.read(cx).mine(owner) && self.voice.read(cx).active() {
            cx.stop_propagation();
            self.voice.update(cx, |voice, cx| voice.cancel(cx));
        }
    }

    fn there(&self, cx: &App) -> bool {
        self.available.data(cx).is_some_and(|there| **there)
    }

    fn toggle(&mut self, window: &mut Window, cx: &mut Context<Microphone>) {
        let owner = cx.entity_id();
        let (mine, busy, active) = {
            let voice = self.voice.read(cx);
            (voice.mine(owner), voice.busy(owner), voice.active())
        };
        if busy {
            return;
        }
        if mine && active {
            return self.voice.update(cx, |voice, cx| voice.stop(cx));
        }
        let (field, handle) = (self.field.downgrade(), window.window_handle());
        let text = move |words: String, cx: &mut App| {
            let field = field.clone();
            // The words may come while the window is being drawn.
            cx.defer(move |cx| {
                let Some(field) = field.upgrade() else { return };
                let _ = handle.update(cx, |_, window, cx| insert(&field, &words, window, cx));
            });
        };
        let sink = Sink { text: Rc::new(text), audio: Rc::new(|_, _| {}) };
        let project = self.project.clone();
        self.voice.update(cx, |voice, cx| {
            voice.dismiss(cx);
            voice.start(owner, DictationMode::Transcribe, project, sink, cx);
        });
    }
}

impl Render for Microphone {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Microphone>) -> impl IntoElement {
        let owner = cx.entity_id();
        let voice = self.voice.read(cx);
        let (mine, busy) = (voice.mine(owner), voice.busy(owner));
        let phase = if mine { voice.phase } else { Phase::Idle };
        let meter = (phase == Phase::Recording).then(|| level_meter(&voice.levels, cx));
        let error = voice.error.as_ref().filter(|_| mine).map(|error| SharedString::from(error.message.clone()));
        let danger = look(cx).danger;
        let this = cx.weak_entity();
        let button = VoiceButton::new("voice-input", phase, move |window, cx| drop(this.update(cx, |this, cx| this.toggle(window, cx)))).busy(busy);
        let error = error.map(|error| xs(div()).id("voice-error").role(Role::Alert).aria_label(error.clone()).text_color(danger).child(error));
        div().flex().items_center().child(button).children(meter).children(error)
    }
}

/// The microphone of a comment's field, None where nothing can be dictated. The project of `session` has words it should
/// know.
pub fn comment(field: &Entity<TextareaState>, session: &str, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let own = field.clone();
    let project = data::session(session, cx).map(|session| session.project).filter(|project| !is_scratch(project));
    let microphone = window.use_keyed_state(("microphone", field.entity_id()), cx, |window, cx| Microphone::new(own, project, window, cx));
    microphone.read(cx).there(cx).then(|| microphone.into_any_element())
}
