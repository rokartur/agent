//! "Record audio" of the composer's add menu (`voice-recorder.tsx`): a recording that is attached as a WAV file instead
//! of being turned into text (T3 Code's raw audio). It uses the app's one voice input, so it and dictation never record
//! at once.

use std::rc::Rc;
use std::time::Duration;

use ade_host::speech::{DictationMode, VoiceStatus};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, EntityId, Role, Subscription, Task, Window, div, px};

use super::controller::{Phase, Sink, Sound, Voice, voice};
use super::dictation::{clock, level_meter, note, open_settings, status};
use crate::i18n::tr;
use crate::look::{look, text};
use crate::query::{self, Held};
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::dialog::{Dialog, Handle, Header, body};
use crate::ui::kit::tabular;

struct Recorder {
    voice: Entity<Voice>,
    status: Held<VoiceStatus>,
    owner: EntityId,
    /// Where the finished recording goes, and what closes the dialog after it.
    done: async_channel::Sender<Sound>,
    _tick: Task<()>,
    _heard: Vec<Subscription>,
}

/// Records the microphone into a file, which `take` gets. Nothing records before "Start recording" is pressed.
pub fn record_audio(take: impl Fn(Sound, &mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) {
    let (done, finished) = async_channel::bounded::<Sound>(1);
    let recorder = cx.new(|cx| {
        let (voice, status) = (voice(cx), status(cx));
        let owner = cx.entity_id();
        let heard = vec![
            cx.observe(&voice, |_, _, cx| cx.notify()),
            query::watch(&status, cx),
            // Leaving the thread also ends the recording: no microphone stays open without a button to stop it.
            cx.on_release(|this: &mut Recorder, cx| this.discard(cx)),
        ];
        let tick = cx.spawn(async move |this, cx| {
            while this.update(cx, |_: &mut Recorder, cx| cx.notify()).is_ok() {
                cx.background_executor().timer(Duration::from_millis(500)).await;
            }
        });
        Recorder { voice, status, owner, done, _tick: tick, _heard: heard }
    });
    let (shown, closed) = (recorder.clone(), recorder.clone());
    let dialog = Dialog::new(move |dialog, _, cx| shown.update(cx, |recorder, cx| recorder.face(dialog, cx)))
        .name(tr("Record audio", cx))
        .on_close(move |_, cx| closed.update(cx, |recorder, cx| recorder.discard(cx)))
        .open(window, cx);
    window
        .spawn(cx, async move |cx| {
            if let Ok(sound) = finished.recv().await {
                let _ = cx.update(|window, cx| {
                    take(sound, window, cx);
                    dialog.close(window, cx);
                });
            }
        })
        .detach();
}

impl Recorder {
    fn discard(&mut self, cx: &mut App) {
        let owner = self.owner;
        self.voice.update(cx, |voice, cx| {
            if voice.mine(owner) {
                voice.cancel(cx);
                voice.dismiss(cx);
            }
        });
    }

    fn start(&mut self, cx: &mut Context<Recorder>) {
        let done = self.done.clone();
        let sink = Sink { text: Rc::new(|_, _| {}), audio: Rc::new(move |sound, _| drop(done.try_send(sound))) };
        let owner = self.owner;
        self.voice.update(cx, |voice, cx| {
            voice.dismiss(cx);
            voice.start(owner, DictationMode::Audio, None, sink, cx);
        });
    }

    fn face(&mut self, dialog: &Handle, cx: &mut Context<Recorder>) -> AnyElement {
        let voice = self.voice.read(cx);
        let mine = voice.mine(self.owner);
        let phase = if mine { voice.phase } else { Phase::Idle };
        let (busy, error) = (voice.busy(self.owner), voice.error.clone().filter(|_| mine));
        let recording = matches!(phase, Phase::Preparing | Phase::Recording);
        let blocked = match self.status.data(cx) {
            _ if self.status.error(cx).is_some() => tr("This build of Agent cannot record audio yet.", cx),
            Some(status) => status.recorder.clone().map(|reason| tr(&reason, cx)).unwrap_or_default(),
            None => Default::default(),
        };
        let meter = recording.then(|| {
            text(div(), 400, 14., 20.)
                .id("recording")
                .role(Role::Group)
                .aria_label(tr("Audio recording", cx))
                .flex()
                .items_center()
                .gap(px(12.))
                .child(level_meter(&voice.levels, cx))
                .child(div().id("phase").role(Role::Status).child(tr(if phase == Phase::Preparing { "Starting…" } else { "Recording…" }, cx)))
                .child(div().font_features(tabular()).text_color(look(cx).text_secondary).child(clock(voice.elapsed(cx))))
        });
        let failed = error.map(|error| {
            let own = self.voice.clone();
            let more = (error.message != error.label).then(|| text(div(), 400, 14., 20.).text_color(look(cx).text_secondary).child(tr(&error.message, cx)));
            div().flex().flex_col().gap(px(12.)).child(note(&error, false, None, open_settings(error.code), Rc::new(move |_, cx| own.update(cx, |voice, cx| voice.dismiss(cx))), cx)).children(more)
        });
        let close = dialog.clone();
        let cancel = Button::new("cancel").variant(Variant::Ghost).label(tr(if recording { "Discard" } else { "Cancel" }, cx)).on_click(move |_, window, cx| close.close(window, cx));
        let main = if recording {
            let voice = self.voice.clone();
            Button::new("stop").variant(Variant::Primary).label(tr("Stop and attach", cx)).disabled(phase == Phase::Preparing).on_click(move |_, _, cx| voice.update(cx, |voice, cx| voice.stop(cx)))
        } else {
            let off = !blocked.is_empty() || busy || phase == Phase::Transcribing;
            Button::new("start").variant(Variant::Primary).label(tr("Start recording", cx)).disabled(off).on_click(cx.listener(|this, _, _, cx| this.start(cx)))
        };
        let says = |id: &'static str, role: Role, words: gpui_kit::SharedString| div().id(id).role(role).child(words);
        let inside = body()
            .flex()
            .flex_col()
            .gap(px(12.))
            .when(!blocked.is_empty(), |body| body.child(says("blocked", Role::Alert, blocked)))
            .when(busy, |body| body.child(says("busy", Role::Status, tr("Voice input is recording in another thread. Stop it to record audio.", cx))))
            .children(failed)
            .children(meter)
            .when(phase == Phase::Transcribing, |body| body.child(says("saving", Role::Status, tr("Saving the recording…", cx))))
            .child(div().flex().justify_end().gap(px(8.)).child(cancel).child(main));
        div()
            .child(Header::new(dialog).title(tr("Record audio", cx)).description(tr("Record from the microphone and attach the recording to this message.", cx)))
            .child(inside)
            .into_any_element()
    }
}
