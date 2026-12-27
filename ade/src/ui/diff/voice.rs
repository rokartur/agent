//! Dictation into a comment (`review-voice.tsx`).

use std::rc::Rc;
use std::time::Duration;

use ade_host::speech::DictationMode;
use gpui_kit::component::input::TextareaState;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, Focusable as _, KeystrokeEvent, Role, Subscription, Task, Window, div};

use crate::look::{look, text};
use crate::query::{self, Held};
use crate::ui::voice::controller::{Phase, Release, Sink, Voice, voice};
use crate::ui::voice::dictation::{VoiceButton, available, insert, level_meter};
use crate::ui::{data, keys, nav, navigation};

/// How often it is looked whether the keys of a held recording are still down: they go up in the field, not here.
const HELD: Duration = Duration::from_millis(30);

/// The microphone beside one comment's field. It goes away with the field, and its recording with it: words that come
/// late never land in a different comment.
struct CommentVoice {
    field: Entity<TextareaState>,
    voice: Entity<Voice>,
    available: Held<bool>,
    _held: Task<()>,
    _heard: Vec<Subscription>,
}

impl CommentVoice {
    fn new(field: Entity<TextareaState>, window: &mut Window, cx: &mut Context<CommentVoice>) -> CommentVoice {
        let (voice, available) = (voice(cx), available(cx));
        let (this, own) = (cx.weak_entity(), window.window_handle());
        let heard = vec![
            cx.observe(&voice, |_, _, cx| cx.notify()),
            query::watch(&available, cx),
            cx.intercept_keystrokes(move |event, window, cx| {
                if window.window_handle() == own && !keys::taken(cx) && this.update(cx, |this, cx| this.key(event, window, cx)).unwrap_or(false) {
                    keys::take(cx);
                }
            }),
            cx.on_release(|this, cx| {
                let owner = this.owner();
                this.voice.update(cx, |voice, cx| {
                    if voice.mine(owner) {
                        voice.cancel(cx);
                    }
                });
            }),
        ];
        CommentVoice { field, voice, available, _held: Task::ready(()), _heard: heard }
    }

    /// Who records: the field, of which there is one for each comment.
    fn owner(&self) -> gpui_kit::EntityId {
        self.field.entity_id()
    }

    fn toggle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let owner = self.owner();
        let voice = self.voice.read(cx);
        if voice.busy(owner) {
            return;
        }
        if voice.mine(owner) && voice.active() {
            return self.voice.update(cx, |voice, cx| voice.stop(cx));
        }
        // The project whose dictionary the words are written by.
        let chat = nav::shown(window, cx).read(cx).session.clone().and_then(|id| data::session(&id, cx));
        let project = chat.map(|chat| chat.project).filter(|project| !project.is_empty() && !navigation::is_scratch(project));
        let (field, own) = (self.field.downgrade(), window.window_handle());
        let text = move |words: String, cx: &mut App| {
            let field = field.clone();
            // The words may come while the window is being drawn.
            cx.defer(move |cx| {
                let Some(field) = field.upgrade() else { return };
                let _ = own.update(cx, |_, window, cx| insert(&field, &words, window, cx));
            });
        };
        self.voice.update(cx, |voice, cx| {
            voice.dismiss(cx);
            voice.start(owner, DictationMode::Transcribe, project, Sink { text: Rc::new(text), audio: Rc::new(|_, _| {}) }, cx);
        });
    }

    /// A key of the comment's field, before the field has it.
    fn key(&mut self, event: &KeystrokeEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.there(cx) || !self.field.focus_handle(cx).is_focused(window) {
            return false;
        }
        let (stroke, held) = (&event.keystroke, event.keystroke.modifiers);
        if stroke.key == "d" && held.secondary(cx) && held.shift && !held.alt && held.number_of_modifiers() == 2 {
            if !keys::held(cx) {
                let before = self.voice.read(cx).session();
                self.toggle(window, cx);
                self.voice.update(cx, |voice, cx| voice.pressed(before, stroke, cx));
                self.watch_release(window, cx);
            }
            return true;
        }
        let voice = self.voice.read(cx);
        if stroke.key == "escape" && voice.mine(self.owner()) && voice.active() {
            self.voice.update(cx, |voice, cx| voice.cancel(cx));
            return true;
        }
        false
    }

    fn watch_release(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A busy app looks late: a short press must not count as held for that.
        let mut last = cx.background_executor().now();
        self._held = cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(HELD).await;
                let down = this.update_in(cx, |this, window, cx| {
                    let (away, now) = (!window.is_window_active(), window.modifiers());
                    let down = !away && now.modified();
                    if down {
                        last = cx.background_executor().now();
                    }
                    this.voice.update(cx, |voice, cx| voice.released_at(if away { Release::Away } else { Release::Modifiers(now) }, last, cx));
                    down
                });
                if !down.unwrap_or(false) {
                    return;
                }
            }
        });
    }

    /// Whether this device can hear at all.
    fn there(&self, cx: &App) -> bool {
        self.available.data(cx).is_some_and(|there| **there)
    }
}

impl Render for CommentVoice {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let owner = self.owner();
        let voice = self.voice.read(cx);
        let mine = voice.mine(owner);
        let (phase, busy) = (if mine { voice.phase } else { Phase::Idle }, voice.busy(owner));
        let error = voice.error.as_ref().filter(|_| mine).map(|error| error.message.clone());
        let meter = (phase == Phase::Recording).then(|| level_meter(&voice.levels, cx));
        let this = cx.weak_entity();
        let button = VoiceButton::new("voice-input", phase, move |window, cx| drop(this.update(cx, |this, cx| this.toggle(window, cx)))).busy(busy);
        let danger = look(cx).danger;
        let error = error.map(|error| text(div(), 400, 12., 16.).id("voice-error").role(Role::Alert).aria_label(error.clone()).text_color(danger).child(error));
        div().flex().items_center().child(button).children(meter).children(error)
    }
}

/// The microphone of a comment's field, None where nothing can be dictated.
pub fn comment(field: &Entity<TextareaState>, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let own = field.clone();
    let voice = window.use_keyed_state(("comment-voice", field.entity_id()), cx, |window, cx| CommentVoice::new(own, window, cx));
    voice.read(cx).there(cx).then(|| voice.into_any_element())
}
