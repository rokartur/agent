//! What is done to a transcript before it goes into the message (`Cleanup` of `voice-settings.tsx`): silence and filler
//! words left out, and a model that goes over it.

use ade_host::forge::text::text_generation;
use ade_host::speech;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{Context, Entity, SharedString, Subscription, Window};
use serde_json::json;

use super::parts::{alert, ask_again, button, choose, heading, section, small, status};
use crate::host;
use crate::i18n::tr;
use crate::query::{self, Held};
use crate::storage;
use crate::ui::kit::input::Input;
use crate::ui::kit::switch::Switch;
use crate::ui::settings::generators;
use crate::ui::voice::prefs::{self, DEFAULT_CLEANUP};
use crate::ui::voice::settings_model::Choice;

/// The cleanup model that stands for the text generator chosen for the voice.
const GENERATOR: &str = "ade:text-generator";

pub struct Cleanup {
    /// Apple's engine hears: it filters by itself.
    pub apple: bool,
    /// Whether the model that hears silence is here; not asked for with Apple's engine.
    silence: Option<(Held<bool>, Subscription)>,
    /// Whether a text generator is chosen for the voice, or for everything.
    generator: Held<bool>,
    models: Option<(Held<Vec<String>>, Subscription)>,
    installing: bool,
    problem: SharedString,
    prompt: Entity<InputState>,
    word: Entity<InputState>,
    /// The choices were written since the last frame, perhaps by another window: the fields take them over.
    written: bool,
    _heard: [Subscription; 4],
}

impl Cleanup {
    pub fn new(window: &mut Window, cx: &mut Context<Cleanup>) -> Cleanup {
        let prefs = prefs::get(cx);
        let mut field = |value: String, most: usize| cx.new(|cx| InputState::new(window, cx).default_value(value).validate(move |text, _| text.encode_utf16().count() <= most));
        let prompt = field(prefs.cleanup_prompt.unwrap_or_else(|| DEFAULT_CLEANUP.into()), 2048);
        let word = field(prefs.correction_word.unwrap_or_default(), 64);
        let generator = query::query(
            "text-generators/of the voice",
            |app| async move {
                let read = text_generation(app, json!({ "action": "read" })).await?;
                Ok(["voice", "default"].iter().any(|task| read[task].as_str().is_some_and(|id| !id.is_empty())))
            },
            cx,
        );
        let heard = [
            query::watch(&generator, cx),
            storage::observe(prefs::KEY, cx, |this, _, cx| {
                this.written = true;
                cx.notify();
            }),
            cx.subscribe(&prompt, |_, field, event, cx| {
                if let InputEvent::Change = event {
                    let text = field.read(cx).value().to_string();
                    prefs::change(|prefs| prefs.cleanup_prompt = Some(text), cx);
                }
            }),
            cx.subscribe(&word, |_, field, event, cx| {
                if let InputEvent::Change = event {
                    let text = field.read(cx).value().to_string();
                    prefs::change(|prefs| prefs.correction_word = Some(text), cx);
                }
            }),
        ];
        Cleanup { apple: false, silence: None, generator, models: None, installing: false, problem: SharedString::default(), prompt, word, written: false, _heard: heard }
    }

    fn find(&mut self, cx: &mut Context<Cleanup>) {
        if let Some((held, _)) = &self.models {
            return ask_again(held, cx);
        }
        let held = query::query("voice-cleanup-models", |_| speech::voice_cleanup_models(), cx);
        if held.data(cx).is_some() || held.error(cx).is_some() {
            ask_again(&held, cx);
        }
        let watch = query::watch(&held, cx);
        self.models = Some((held, watch));
        cx.notify();
    }

    fn install(&mut self, cx: &mut Context<Cleanup>) {
        (self.installing, self.problem) = (true, SharedString::default());
        cx.notify();
        let installed = host::call(|_| speech::voice_silence_model(true), cx);
        cx.spawn(async move |this, cx| {
            let installed = installed.await;
            let _ = this.update(cx, |this, cx| {
                this.installing = false;
                match (installed, &this.silence) {
                    (Ok(_), Some((held, _))) => ask_again(held, cx),
                    (Ok(_), None) => {}
                    (Err(error), _) => this.problem = error.into(),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for Cleanup {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Cleanup>) -> impl IntoElement {
        let apple = self.apple;
        if !apple && self.silence.is_none() {
            let held = query::query("voice-silence-model", |_| speech::voice_silence_model(false), cx);
            let watch = query::watch(&held, cx);
            self.silence = Some((held, watch));
        }
        let prefs = prefs::get(cx);
        if std::mem::take(&mut self.written) {
            // What is typed here is saved at once: then both are the same already.
            for (field, saved) in [(&self.prompt, prefs.cleanup_prompt.as_deref().unwrap_or(DEFAULT_CLEANUP)), (&self.word, prefs.correction_word.as_deref().unwrap_or_default())] {
                if field.read(cx).value() != saved {
                    field.update(cx, |field, cx| field.set_value(saved.to_string(), window, cx));
                }
            }
        }
        let silence = self.silence.as_ref().map(|(held, _)| held.clone());
        let here = !apple && silence.as_ref().is_some_and(|held| held.data(cx).is_some_and(|here| **here));
        let asking = silence.as_ref().is_some_and(|held| held.read(cx).loading);
        let models = self.models.as_ref().map(|(held, _)| held.clone());
        let found = models.as_ref().and_then(|held| held.data(cx)).cloned();
        let unfound = models.as_ref().and_then(|held| held.error(cx)).cloned();
        let finding = models.as_ref().is_some_and(|held| held.read(cx).loading);
        let model = prefs.cleanup_model.unwrap_or_default();

        let mut names: Vec<String> = found.iter().flat_map(|found| found.iter().cloned()).collect();
        if !model.is_empty() && !names.contains(&model) {
            names.push(model.clone());
        }
        names.retain(|name| name != GENERATOR);
        let generated = model == GENERATOR || self.generator.data(cx).is_some_and(|chosen| **chosen);
        let choices = std::iter::once(Choice::new("off", tr("Off", cx)))
            .chain(generated.then(|| Choice::new(GENERATOR, "Text generator")))
            .chain(names.into_iter().map(|name| Choice::new(name.clone(), name)))
            .collect::<Vec<_>>();

        section("cleanup", tr("Transcript cleanup", cx), 8.)
            .child(heading(tr("Transcript cleanup", cx)))
            .children(apple.then(|| small(tr("Apple Speech skips filtering and only uses dictionaries with cleanup.", cx), cx)))
            .child(Switch::new("silence", here && prefs.silence_filtering != Some(false)).label(tr("Filter silence", cx)).disabled(!here).on_change(|on, _, cx| {
                prefs::change(|prefs| prefs.silence_filtering = Some(on), cx);
                super::unload(cx).detach();
            }))
            .children((!apple && !here).then(|| {
                let label = tr(if self.installing { "Installing…" } else { "Install Silero VAD (885 KB)" }, cx);
                button("install", label).w_full().disabled(self.installing || asking).on_click(cx.listener(|this, _, _, cx| this.install(cx)))
            }))
            .children((!self.problem.is_empty()).then(|| alert("problem", self.problem.clone(), cx)))
            .child(
                Switch::new("fillers", !apple && prefs.remove_fillers != Some(false))
                    .label(tr("Remove filler words", cx))
                    .disabled(apple)
                    .on_change(|on, _, cx| prefs::change(|prefs| prefs.remove_fillers = Some(on), cx)),
            )
            .child(small(tr("Choose an installed Ollama model to edit transcripts locally. Skip keeps the original text.", cx), cx))
            .child(button("find", tr("Find local Ollama models", cx)).w_full().disabled(finding).on_click(cx.listener(|this, _, _, cx| this.find(cx))))
            .children(unfound.map(|error| alert("unfound", error, cx)))
            .children(found.as_ref().is_some_and(|found| found.is_empty()).then(|| status("none", tr("No local GGUF models found.", cx))))
            .children(generators::choice(generators::Task::Voice, window, cx))
            .child(choose("model", tr("Cleanup model", cx), if model.is_empty() { "off".to_string() } else { model.clone() }, choices, |value, _, cx| {
                let model = if value == "off" { String::new() } else { value.to_string() };
                prefs::change(|prefs| prefs.cleanup_model = Some(model), cx);
            }))
            .when(!model.is_empty(), |section| section.child(Input::new(&self.prompt, tr("Cleanup instructions", cx)).labelled()).child(Input::new(&self.word, tr("Correction word", cx)).labelled()))
    }
}
