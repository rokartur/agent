//! The Voice page of Settings (`voice-settings.tsx`), and where the composer's `/voice settings` leads: the engine voice
//! input uses on this device, the CLI's `/voice settings` (the language and the local model, with its downloads) and how
//! replies are read aloud. The language and a whisper model live in `~/.agents/settings.json`, so the CLI and the app
//! share them; a model the CLI cannot run is the app's own setting, and the engine and the read-aloud choices are this
//! device's own (`super::prefs`).

mod cleanup;
mod destination;
mod microphone;
pub mod parts;
mod reading;
#[cfg(test)]
mod tests;
mod words;

use std::collections::HashMap;
use std::rc::Rc;

use ade_host::media::{PrivacyPane, media_open_privacy};
use ade_host::speech::{self, ModelState, Speech, VoiceStatus};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, FocusHandle, Focusable as _, KeyDownEvent, Keystroke, Role, SharedString, Subscription, Task, Window, div, px};

use self::cleanup::Cleanup;
use self::microphone::Microphones;
use self::parts::{Act, Pressed, alert, alone, button, choose, heading, line, model_line, quiet, section, small, soon, status};
use self::reading::ReadAloud;
use super::dictation::{AVAILABLE, STATUS};
use super::prefs::{self, ShortcutMode, UNLOAD_TIMES, VoiceLook};
use super::reading::SPEEDS;
use super::settings_model::{Choice, ModelAction, ModelRow, engine_choices, engine_line, filter_choices, language_choices, language_note, model_rows};
use super::{dictation, read_aloud};
use crate::host;
use crate::i18n::{tr, tr_with};
use crate::look::{look, text};
use crate::query::{self, Held};
use crate::storage;
use crate::ui::keys;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::input::Input;
use crate::ui::kit::switch::Switch;

/// The page, whole; `project` is the one of the chat, whose own words it lists too.
pub fn settings_page(project: Option<&str>, window: &mut Window, cx: &mut App) -> AnyElement {
    let key = SharedString::from(format!("voice settings {}", project.unwrap_or_default()));
    window.use_keyed_state(key, cx, |window, cx| Page::new(project.map(str::to_string), window, cx)).into_any_element()
}

/// Providers: takes the key from 1Password or the keychain in place of the text typed (`SecretSource`).
fn secret_source(_key: &Entity<InputState>, _disabled: bool, _: &mut Window, _: &mut App) -> Option<AnyElement> {
    None
}

/// Settings: which text generator cleans up transcripts (`GeneratorChoice` of `text-generators.tsx`).
fn generator_choice(_: &mut Window, _: &mut App) -> Option<AnyElement> {
    None
}

/// Lets go of the loaded speech model and voice.
fn unload(cx: &App) -> Task<()> {
    host::blocking(|app| speech::voice_model_unload(app.state::<Speech>()), cx)
}

struct Page {
    project: Option<String>,
    status: Held<VoiceStatus>,
    /// Why the last change was refused; empty for none.
    problem: SharedString,
    importing: bool,
    /// How many models were on their way at the last answer.
    fetching: Option<usize>,
    /// Asks how far a download is.
    next: Option<Task<()>>,
    filter: String,
    search: Entity<InputState>,
    pressed: Pressed,
    /// The search and the list under it, and each row of the list.
    models: FocusHandle,
    rows: HashMap<String, FocusHandle>,
    microphones: Entity<Microphones>,
    cleanup: Entity<Cleanup>,
    reading: Entity<ReadAloud>,
    _heard: [Subscription; 4],
}

impl Page {
    fn new(project: Option<String>, window: &mut Window, cx: &mut Context<Page>) -> Page {
        let status = dictation::status(cx);
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("tiny, large, q5, parakeet, canary, moonshine"));
        let me = cx.weak_entity();
        let handle = window.window_handle();
        let heard = [
            cx.observe(&*status, |this, _, cx| this.look(cx)),
            storage::observe(prefs::KEY, cx, |_, _, cx| cx.notify()),
            cx.subscribe(&search, |this, _, event, cx| {
                if let InputEvent::Change = event {
                    this.pressed = Pressed::default();
                    cx.notify();
                }
            }),
            // Before the search field's own keys, which would take the arrows, Enter and Escape.
            cx.intercept_keystrokes(move |event, window, cx| {
                if window.window_handle() != handle || keys::taken(cx) {
                    return;
                }
                if me.update(cx, |this, cx| this.key(&event.keystroke, window, cx)).unwrap_or_default() {
                    keys::take(cx);
                }
            }),
        ];
        let mut this = Page {
            microphones: cx.new(|cx| Microphones::new(project.clone(), cx)),
            cleanup: cx.new(|cx| Cleanup::new(window, cx)),
            reading: cx.new(|cx| ReadAloud::new(window, cx)),
            project,
            status,
            problem: SharedString::default(),
            importing: false,
            fetching: None,
            next: None,
            filter: "auto".into(),
            search,
            pressed: Pressed::default(),
            models: cx.focus_handle(),
            rows: HashMap::new(),
            _heard: heard,
        };
        this.look(cx);
        this
    }

    fn look(&mut self, cx: &mut Context<Page>) {
        cx.notify();
        let Some(status) = self.status.data(cx) else { return };
        let fetching = status.models.iter().filter(|model| model.state == ModelState::Downloading).count();
        if self.fetching.replace(fetching) != Some(fetching) && fetching == 0 {
            // A model that has arrived may be the one voice input waited for: the composers' microphones ask again.
            query::invalidate(AVAILABLE, cx);
        }
        self.next = (fetching > 0).then(|| soon(&self.status, cx));
    }

    /// Shows the state the host answers a change with, or why it was refused.
    fn apply(&mut self, change: Task<Result<VoiceStatus, String>>, cx: &mut Context<Page>) {
        cx.spawn(async move |this, cx| {
            let changed = change.await;
            let _ = this.update(cx, |this, cx| {
                this.problem = match changed {
                    Ok(status) => {
                        query::set(STATUS, status, cx);
                        query::invalidate(AVAILABLE, cx);
                        SharedString::default()
                    }
                    Err(error) => error.into(),
                };
                cx.notify();
            });
        })
        .detach();
    }

    fn set(&mut self, language: Option<String>, model: Option<String>, cx: &mut Context<Page>) {
        let change = host::blocking(move |app| speech::voice_settings_set(app.clone(), app.state(), language, model), cx);
        self.apply(change, cx);
    }

    fn unload(&mut self, cx: &mut Context<Page>) {
        let unloaded = unload(cx);
        cx.spawn(async move |this, cx| {
            unloaded.await;
            let _ = this.update(cx, |this, cx| {
                this.problem = SharedString::default();
                cx.notify();
            });
        })
        .detach();
    }

    fn import(&mut self, window: &Window, cx: &mut Context<Page>) {
        self.importing = true;
        cx.notify();
        let caller = host::caller(window, cx);
        let taken = host::call(move |app| async move { speech::voice_model_import(app.clone(), app.state(), caller).await }, cx);
        cx.spawn(async move |this, cx| {
            let taken = taken.await;
            let _ = this.update(cx, |this, cx| {
                this.importing = false;
                match taken {
                    Ok(None) => {}
                    Ok(Some(status)) => {
                        query::set(STATUS, status, cx);
                        query::invalidate(AVAILABLE, cx);
                        this.problem = SharedString::default();
                    }
                    Err(error) => this.problem = error.into(),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn privacy(&mut self, pane: PrivacyPane, cx: &mut Context<Page>) {
        let opened = host::blocking(move |_| media_open_privacy(pane), cx);
        cx.spawn(async move |this, cx| {
            if let Err(error) = opened.await {
                let _ = this.update(cx, |this, cx| {
                    this.problem = error.into();
                    cx.notify();
                });
            }
        })
        .detach();
    }

    // The models.

    fn listed(&self, cx: &App) -> Vec<ModelRow> {
        self.status.data(cx).map(|status| model_rows(status, &self.search.read(cx).value(), &self.filter)).unwrap_or_default()
    }

    /// Does `action`. A model is hundreds of megabytes that take minutes to fetch again, so deleting takes a second press.
    fn act(&mut self, action: ModelAction, name: &str, window: &Window, cx: &mut Context<Page>) {
        cx.notify();
        if action == ModelAction::Delete && !self.pressed.now(window, cx).is(name, action) {
            self.pressed = Pressed::new(Some((name.to_string().into(), action)), "", window, cx);
            return;
        }
        self.pressed = Pressed::default();
        let name = name.to_string();
        let change = match action {
            ModelAction::Use => return self.set(None, Some(name), cx),
            ModelAction::Cancel => host::blocking(move |app| Ok(speech::voice_model_cancel(app.clone(), app.state(), name)), cx),
            ModelAction::Delete => host::blocking(move |app| speech::voice_model_delete(app.clone(), app.state(), name), cx),
            // A download and its resuming are one command: it goes on from the part that is there.
            ModelAction::Download | ModelAction::Resume => host::blocking(move |app| speech::voice_model_download(app.clone(), app.state(), name), cx),
        };
        self.apply(change, cx);
    }

    /// Which row has the keyboard's focus, itself or one of its buttons.
    fn focused(&self, rows: &[ModelRow], window: &Window, cx: &App) -> Option<usize> {
        rows.iter().position(|row| self.rows.get(&row.model.name).is_some_and(|focus| focus.contains_focused(window, cx)))
    }

    /// A key inside the search and its list; true when it was one of theirs.
    fn key(&mut self, stroke: &Keystroke, window: &mut Window, cx: &mut Context<Page>) -> bool {
        if !self.models.contains_focused(window, cx) || stroke.modifiers.modified() || !matches!(stroke.key.as_str(), "up" | "down" | "enter" | "escape") {
            return false;
        }
        let rows = self.listed(cx);
        let at = self.focused(&rows, window, cx);
        let asked = self.pressed.now(window, cx).what.is_some();
        self.pressed = Pressed::default();
        cx.notify();
        match stroke.key.as_str() {
            "escape" if at.is_some() || asked => {
                self.search.focus_handle(cx).focus(window, cx);
                true
            }
            "up" | "down" if !rows.is_empty() => {
                let next = match (at, stroke.key.as_str()) {
                    (Some(at), "down") => (at + 1).min(rows.len() - 1),
                    (Some(at), _) => at.saturating_sub(1),
                    (None, _) => 0,
                };
                if let Some(focus) = self.rows.get(&rows[next].model.name) {
                    focus.clone().focus(window, cx);
                }
                true
            }
            "enter" => {
                let row = &rows.get(at.unwrap_or_default());
                // On a button of the row, Enter presses that button.
                let pressing = row.is_some_and(|row| at.is_some() && !self.rows.get(&row.model.name).is_some_and(|focus| focus.is_focused(window)));
                let Some(row) = row.filter(|_| !pressing) else { return false };
                let first = row.actions.iter().find(|action| matches!(action, ModelAction::Use | ModelAction::Download | ModelAction::Resume));
                if let Some(first) = first {
                    self.act(*first, &row.model.name, window, cx);
                }
                true
            }
            _ => false,
        }
    }

    /// Ctrl+D twice deletes a model or ends its download; held down it counts once. Any other key is a change of mind.
    fn typed(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Page>) {
        let stroke = &event.keystroke;
        if stroke.is_modifier_key() {
            return;
        }
        if stroke.key != "d" || !stroke.modifiers.control || stroke.modifiers.number_of_modifiers() != 1 {
            self.pressed = Pressed::default();
            return cx.notify();
        }
        cx.stop_propagation();
        if event.is_held {
            return;
        }
        let rows = self.listed(cx);
        let Some(row) = rows.get(self.focused(&rows, window, cx).unwrap_or_default()) else { return };
        let name = &row.model.name;
        cx.notify();
        if row.in_use {
            self.pressed = Pressed::new(None, "In use: pick another model first", window, cx);
            return;
        }
        let Some(&action) = row.actions.iter().find(|action| matches!(action, ModelAction::Cancel | ModelAction::Delete)) else {
            self.pressed = Pressed::default();
            return;
        };
        if self.pressed.now(window, cx).is(name, action) {
            return self.act(action, name, window, cx);
        }
        let notice = if action == ModelAction::Cancel { format!("Press Ctrl+D again to cancel the download of {name}.") } else { format!("Press Ctrl+D again to delete {name}.") };
        self.pressed = Pressed::new(Some((name.clone().into(), action)), notice, window, cx);
    }

    // The sections.

    fn input(&mut self, answer: &VoiceStatus, window: &mut Window, cx: &mut Context<Page>) -> AnyElement {
        let prefs = prefs::get(cx);
        let (chosen, streaming) = (prefs.engine.clone(), prefs.streaming);
        let secondary = look(cx).text_secondary;
        let mut choices = engine_choices(&answer.engines, answer.engine.as_deref(), if chosen == "off" { "auto" } else { &chosen });
        choices.push(Choice::new("off", tr("Off", cx)));
        let me = cx.entity();
        let engine = choose("engine", tr("Transcribe with", cx), chosen.clone(), choices, move |id, _, cx| {
            prefs::change(|prefs| prefs.engine = id.into(), cx);
            if id != "auto" && id != "whisper" {
                me.update(cx, |this, cx| this.unload(cx));
            }
        })
        .description("What listens when you press the microphone or run /voice. Saved on this device.");
        let engines = answer.engines.iter().map(|engine| {
            let live = if engine.id == "whisper" { streaming } else { engine.live };
            let words = engine_line(engine.available, live, engine.reason.as_deref());
            text(div(), 400, 14., 20.)
                .id(SharedString::from(engine.id.clone()))
                .role(Role::ListItem)
                .data("available", engine.available)
                .child(gpui_kit::StyledText::new(format!("{} — {words}", engine.label)).with_highlights([
                    (0..engine.label.len(), gpui_kit::HighlightStyle { font_weight: Some(gpui_kit::FontWeight::MEDIUM), ..Default::default() }),
                    (engine.label.len()..engine.label.len() + words.len() + " — ".len(), gpui_kit::HighlightStyle { color: Some(secondary), ..Default::default() }),
                ]))
        });
        let engines = div().id("engines").role(Role::List).aria_label("Voice engines").flex().flex_col().gap(px(4.)).children(engines);
        let privacy = cfg!(target_os = "macos").then(|| {
            let open = |id: &'static str, label: &'static str, pane: PrivacyPane, cx: &mut Context<Page>| {
                Button::new(id).size_of(Size::Sm).variant(Variant::Ghost).label(label).on_click(cx.listener(move |this, _, _, cx| this.privacy(pane, cx)))
            };
            div()
                .flex()
                .flex_wrap()
                .gap(px(8.))
                .child(open("microphone settings", "Open Microphone settings", PrivacyPane::Microphone, cx))
                .child(open("speech settings", "Open Speech Recognition settings", PrivacyPane::SpeechRecognition, cx))
        });
        section("voice-input", "Voice input", 12.)
            .child(heading("Voice input"))
            .child(engine)
            .children(destination::destination(&chosen, &answer.engines, window, cx))
            .child(engines)
            .child(Switch::new("raw", prefs.raw_audio).label(tr("Raw audio", cx)).on_change(|on, _, cx| prefs::change(|prefs| prefs.raw_audio = on, cx)))
            .child(quiet(tr("Attach a WAV recording instead of transcribing. Models without audio input use dictation.", cx), cx))
            .children(answer.recorder.as_ref().map(|reason| quiet(format!("Audio recordings: {reason}"), cx)))
            .children(privacy)
            .into_any_element()
    }

    fn advanced(&self, window: &mut Window, cx: &mut Context<Page>) -> AnyElement {
        let prefs = prefs::get(cx);
        let (mode, words) = match prefs.shortcut_mode {
            ShortcutMode::Auto => ("auto", "Tap to toggle, hold to talk."),
            ShortcutMode::Hold => ("hold", "Record while held."),
            ShortcutMode::Toggle => ("toggle", "Tap to start, tap to stop."),
        };
        let modes = [("auto", "Auto"), ("hold", "Hold"), ("toggle", "Toggle")].map(|(value, label)| Choice::new(value, tr(label, cx)));
        let shortcut = choose("shortcut", tr("Dictation shortcut", cx), mode, modes, |mode, _, cx| {
            let mode = match mode {
                "hold" => ShortcutMode::Hold,
                "toggle" => ShortcutMode::Toggle,
                _ => ShortcutMode::Auto,
            };
            prefs::change(|prefs| prefs.shortcut_mode = mode, cx);
        });
        let looks = [("characters", "Characters"), ("dots", "Dots")].map(|(value, label)| Choice::new(value, tr(label, cx)));
        let shown = if prefs.look == VoiceLook::Dots { "dots" } else { "characters" };
        let effect = choose("effect", tr("Recording effect", cx), shown, looks, |shown, _, cx| {
            let look = if shown == "dots" { VoiceLook::Dots } else { VoiceLook::Characters };
            prefs::change(|prefs| prefs.look = look, cx);
        });
        section("advanced", tr("Advanced", cx), 12.)
            .child(heading(tr("Advanced", cx)))
            .child(shortcut.description(tr(words, cx)))
            .child(effect.description(tr("What your voice is drawn with in the message field.", cx)))
            .children(self.project.clone().map(|project| words::speech_dictionary(Some(project), window, cx)))
            .into_any_element()
    }

    fn local(&mut self, answer: &VoiceStatus, window: &mut Window, cx: &mut Context<Page>) -> AnyElement {
        let prefs = prefs::get(cx);
        let model = answer.models.iter().find(|model| model.name == answer.model);
        let me = cx.entity();
        let runtime = |change: fn(&mut prefs::MediaPrefs, String)| {
            let me = me.clone();
            move |value: &str, _: &mut Window, cx: &mut App| {
                prefs::change(|prefs| change(prefs, value.into()), cx);
                me.update(cx, |this, cx| this.unload(cx));
            }
        };
        let speeds = [("auto", "Auto"), ("gpu:default", "GPU"), ("cpu", "CPU")].map(|(value, label)| Choice::new(value, tr(label, cx)));
        let acceleration = choose("acceleration", tr("Speech acceleration", cx), prefs.acceleration.clone(), speeds, runtime(|prefs, value| prefs.acceleration = value));
        let times = ["Immediately", "2 minutes", "5 minutes", "10 minutes", "15 minutes", "1 hour", "Never"];
        let times = UNLOAD_TIMES.into_iter().zip(times).map(|(value, label)| Choice::new(value, tr(label, cx)));
        let timeout = choose("timeout", tr("Unload model", cx), prefs.unload_timeout.clone(), times.collect::<Vec<_>>(), runtime(|prefs, value| prefs.unload_timeout = value));
        let hears: &[String] = model.map_or(&[], |model| &model.languages);
        let language = {
            let me = me.clone();
            let words = if hears.is_empty() {
                "The language whisper listens for. Automatic detection takes about 0.2 s longer and can misread a clip of a second or two."
            } else {
                "The language the model listens for."
            };
            choose("language", "Language", answer.language.clone(), language_choices(&answer.language, hears), move |code, _, cx| {
                me.update(cx, |this, cx| this.set(Some(code.into()), None, cx))
            })
            .description(tr(words, cx))
        };
        let translates = model.is_some_and(|model| model.translates);
        let note = model.and_then(|model| Some((language_note(model, &answer.language)?, model))).map(|(note, model)| {
            status("language note", tr_with(note, &[("model", &model.name), ("language", &answer.language)], cx)).text_color(look(cx).text_secondary)
        });
        let filter = choose(
            "filter",
            tr("Filter by language", cx),
            self.filter.clone(),
            std::iter::once(Choice::new("auto", tr("All languages", cx))).chain(filter_choices(&answer.models)).collect::<Vec<_>>(),
            move |code, _, cx| {
                me.update(cx, |this, cx| {
                    this.filter = code.into();
                    cx.notify();
                })
            },
        );
        section("local-models", tr("Local models", cx), 12.)
            .child(heading(tr("Local models", cx)))
            .child(acceleration.description(tr("If acceleration fails, the model runs once more on CPU.", cx)))
            .child(timeout)
            .child(alone(button("unload", tr("Unload now", cx)).on_click(cx.listener(|this, _, _, cx| this.unload(cx)))))
            .child(Switch::new("streaming", prefs.streaming).label(tr("Streaming transcription", cx)).on_change(|on, _, cx| prefs::change(|prefs| prefs.streaming = on, cx)))
            .child(quiet(
                tr("The language and a Whisper model are shared with /voice in Agent CLI. A Parakeet, Canary or Moonshine model is used by this app only. Models are kept in ~/.agents/models.", cx),
                cx,
            ))
            .child(language)
            .child(
                Switch::new("translate", translates && prefs.translate)
                    .label(tr("Translate to English", cx))
                    .disabled(!translates)
                    .on_change(|on, _, cx| prefs::change(|prefs| prefs.translate = on, cx)),
            )
            .child(small(tr("Translation requires a multilingual Whisper model other than Turbo, or a Canary model.", cx), cx))
            .children(note)
            .child(
                line("Model in use: ")
                    .id("in use")
                    .flex()
                    .items_baseline()
                    .child(text(div(), 400, 12., 16.).font_family(look(cx).mono.family.clone()).child(answer.model.clone())),
            )
            .child(
                button("import", tr(if self.importing { "Checking model…" } else { "Use existing" }, cx))
                    .w_full()
                    .disabled(self.importing)
                    .on_click(cx.listener(|this, _, window, cx| this.import(window, cx))),
            )
            .child(small(
                tr("Select a file of a model in the list: Whisper as GGML (.bin), or Parakeet, Canary or Moonshine as GGUF (.gguf). Downloads check Handy and Hugging Face caches first.", cx),
                cx,
            ))
            .child(filter)
            .child(self.list(window, cx))
            .into_any_element()
    }

    fn list(&mut self, window: &mut Window, cx: &mut Context<Page>) -> AnyElement {
        let rows = self.listed(cx);
        let pressed = self.pressed.now(window, cx);
        let me = cx.entity();
        let lines: Vec<_> = rows
            .iter()
            .map(|row| {
                let name = row.model.name.clone();
                let focus = self.rows.entry(name.clone()).or_insert_with(|| cx.focus_handle()).clone();
                let confirming = pressed.is(&name, ModelAction::Delete);
                let me = me.clone();
                let act: Act = Rc::new(move |action, window, cx| me.update(cx, |this, cx| this.act(action, &name, window, cx)));
                model_line(row, None, confirming, Some(&focus), act, window, cx)
            })
            .collect();
        let secondary = look(cx).text_secondary;
        div()
            .id("models")
            .track_focus(&self.models.clone().tab_stop(false))
            .on_key_down(cx.listener(Page::typed))
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(Input::new(&self.search, "Find a model").labelled())
            .child(small("↑ ↓ to select · Enter to use or download · Ctrl+D twice to delete or cancel", cx))
            .children((!pressed.notice.is_empty()).then(|| status("notice", pressed.notice.clone()).text_color(secondary)))
            .child(div().id("list").role(Role::List).aria_label(tr("Local models", cx)).data("voice-models", "").flex().flex_col().children(lines))
            .children(rows.is_empty().then(|| quiet("No matching models.", cx)))
            .into_any_element()
    }

    fn aloud(&self, cx: &mut Context<Page>) -> AnyElement {
        let prefs = prefs::get(cx);
        let speeds = SPEEDS.map(|speed| Choice::new(speed.to_string(), format!("{speed}×")));
        let speed = choose("speed", "Speed", prefs.read_aloud_rate.to_string(), speeds, |rate, window, cx| {
            if let Ok(rate) = rate.parse() {
                read_aloud::reader(window, cx).update(cx, |reader, cx| reader.set_rate(rate, cx));
            }
        });
        section("read-aloud", "Read aloud", 12.)
            .child(heading("Read aloud"))
            .child(self.reading.clone())
            .child(speed)
            .child(Switch::new("skip", prefs.skip_code_blocks).label("Skip code blocks").on_change(|on, _, cx| prefs::change(|prefs| prefs.skip_code_blocks = on, cx)))
            .into_any_element()
    }
}

impl Render for Page {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Page>) -> impl IntoElement {
        let Some(answer) = self.status.data(cx).cloned() else {
            return match self.status.error(cx).cloned() {
                Some(error) => alert("unread", format!("Voice settings could not be read: {error}"), cx).into_any_element(),
                None => status("reading", "Reading voice settings…").text_color(look(cx).text_secondary).into_any_element(),
            };
        };
        let chosen = prefs::get(cx).engine;
        let apple = if chosen == "auto" { answer.engine.as_deref() == Some("apple") } else { chosen == "apple" };
        self.cleanup.update(cx, |cleanup, _| cleanup.apple = apple);
        self.microphones.update(cx, |microphones, _| microphones.blocked = answer.recorder.clone());
        div()
            .id("voice settings")
            .data("voice-settings", "")
            .flex()
            .flex_col()
            .gap(px(24.))
            .children((!self.problem.is_empty()).then(|| alert("problem", self.problem.clone(), cx)))
            .child(self.input(&answer, window, cx))
            .child(self.microphones.clone())
            .child(self.cleanup.clone())
            .child(words::speech_dictionary(None, window, cx))
            .child(self.advanced(window, cx))
            .child(self.local(&answer, window, cx))
            .child(self.aloud(cx))
            .into_any_element()
    }
}
