//! How replies are read aloud (`voice-settings-reading.tsx`): with the system's voices, a local model or a cloud
//! provider. A cloud provider reads once the page has said what goes to it and it has a key: until then the choice waits
//! here and the old voice goes on, so no reading ends in a missing key.

use std::rc::Rc;
use std::time::Duration;

use ade_host::speech::reading::{self as host_reading, SpeechChoices};
use ade_host::speech::voices::{ReadingModel, ReadingModels};
use ade_host::speech::{KeySource, ModelState, Provider, VoiceModel};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, Role, SharedString, Subscription, Task, Window, div, px};

use super::destination::{Asks, CHOICES, cloud, cloud_key, provider};
use super::parts::{Act, Pressed, alert, alone, ask_again, button, choose, failed, held, model_line, quiet, small, soon, status};
use crate::host;
use crate::i18n::{tr, tr_with};
use crate::query::{self, Held};
use crate::storage;
use crate::ui::kit::button::{Button, Size};
use crate::ui::voice::prefs::{self, Reading};
use crate::ui::voice::read_aloud::{DEFAULT_LOCAL_VOICE, Reader, Status, reader};
use crate::ui::voice::settings_model::{Choice, ModelAction, model_row};
use crate::ui::voice::sound;

const PREVIEW: &str = "settings-preview";
const MODELS: &str = "read-aloud-models";

fn name(provider: Provider) -> &'static str {
    match provider {
        Provider::Openai => "OpenAI",
        Provider::Xai => "Grok TTS",
        Provider::Openrouter => "OpenRouter",
        Provider::Elevenlabs => "ElevenLabs",
    }
}

/// What to know of a local model before fetching it.
fn note(model: &str) -> Option<&'static str> {
    match model {
        "qwen3-tts-1.7b" => Some("Needs a graphics processor and about 7 GB of free memory."),
        "piper-lessac" => Some("Its voice was made from recordings licensed for research only."),
        _ => None,
    }
}

pub struct ReadAloud {
    /// The cloud provider chosen and not used yet.
    asked: Option<Provider>,
    reader: Entity<Reader>,
    /// The preview was played, so its failure is worth a word.
    played: bool,
    /// The voices of this computer: the identifier, the name and the language of each.
    voices: Vec<(String, String, String)>,
    _heard: [Subscription; 4],
}

impl ReadAloud {
    pub fn new(window: &mut Window, cx: &mut Context<ReadAloud>) -> ReadAloud {
        let reader = reader(window, cx);
        let heard = [
            cx.observe(&reader, |_, _, cx| cx.notify()),
            storage::observe(prefs::KEY, cx, |_, _, cx| cx.notify()),
            // A voice is added in the system's settings: the list is read again on the way back, as Chromium does.
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    this.voices = sound::voices();
                    cx.notify();
                }
            }),
            cx.on_release(|this, cx| this.reader.update(cx, |reader, cx| reader.stop(Some(PREVIEW), cx))),
        ];
        ReadAloud { asked: None, reader, played: false, voices: sound::voices(), _heard: heard }
    }

    /// Shows what `provider` takes, before it reads.
    pub fn ask(&mut self, provider: Provider, cx: &mut Context<ReadAloud>) {
        self.asked = Some(provider);
        cx.notify();
    }

    fn engage(&mut self, engine: &str, cx: &mut Context<ReadAloud>) {
        self.asked = None;
        self.reader.update(cx, |reader, cx| reader.stop(None, cx));
        prefs::change(|prefs| prefs.read_aloud_engine = Some(engine.into()), cx);
        cx.notify();
    }

    fn system_voice(&self, selected: Option<String>, cx: &App) -> AnyElement {
        // An earlier version kept a voice by its name.
        let known = selected.as_ref().and_then(|selected| self.voices.iter().find(|(id, name, _)| id == selected || name == selected));
        let missing = selected.is_some() && known.is_none();
        let gone = selected.as_ref().filter(|_| missing).map(|selected| Choice { disabled: true, ..Choice::new(format!("local:{selected}"), tr("Voice unavailable", cx)) });
        let value = known.map(|(id, ..)| id).or(selected.as_ref()).map_or("auto".to_string(), |id| format!("local:{id}"));
        let voices = self.voices.iter().map(|(id, name, language)| Choice::new(format!("local:{id}"), format!("{name} ({language})")));
        let choices: Vec<_> = std::iter::once(Choice::new("auto", tr("System default", cx))).chain(gone).chain(voices).collect();
        let words = if missing { "This voice is no longer available. Choose another voice to read aloud." } else { "Word timing is estimated when the voice does not report word boundaries." };
        choose("voice", tr("System voice", cx), value, choices, |value, _, cx| {
            let voice = value.strip_prefix("local:").map(str::to_string);
            prefs::change(|prefs| prefs.read_aloud_voice = voice, cx);
        })
        .description(tr(words, cx))
        .into_any_element()
    }

    /// Reads a sentence with the voice chosen.
    fn preview(&self, cx: &mut Context<ReadAloud>) -> AnyElement {
        let state = self.reader.read(cx);
        let playing = state.is(PREVIEW);
        let error = (self.played && state.status == Status::Error).then(|| alert("failed", tr(&state.error, cx), cx));
        let play = button("preview", tr(if playing { "Stop preview" } else { "Play preview" }, cx)).on_click(cx.listener(move |this, _, _, cx| {
            this.played = true;
            let words = tr("This is the voice that reads replies to you.", cx);
            this.reader.update(cx, |reader, cx| if playing { reader.stop(Some(PREVIEW), cx) } else { _ = reader.read_text(PREVIEW, words, 0, cx) });
        }));
        div().flex().flex_col().items_start().gap(px(8.)).child(play).children(error).into_any_element()
    }

    fn cloud(&self, provider: Provider, active: bool, choice: Reading, window: &mut Window, cx: &mut Context<ReadAloud>) -> AnyElement {
        let keys = cloud(cx);
        let reference = keys.data(cx).is_some_and(|cloud| cloud.providers.iter().any(|one| one.id == provider && one.key == KeySource::Reference));
        let me = cx.entity();
        let engage: Rc<dyn Fn(&mut Window, &mut App)> = Rc::new(move |_, cx| me.update(cx, |this, cx| this.engage(provider.id(), cx)));
        let about = if provider == Provider::Openrouter {
            "The text of each reply you read aloud goes to OpenRouter, which passes it to the company that runs the model and bills your account. Dictation shares this key."
        } else {
            "The text of each reply you read aloud goes to {company}, which bills your API key for it. Dictation shares this key."
        };
        let asks = Asks {
            about,
            missing: "There is no {company} API key yet, so it cannot read aloud.",
            needed: active,
            save: if active { tr("Save key", cx) } else { tr_with("Save and use {name}", &[("name", &name(provider))], cx) },
            on_key: (!active).then(|| engage.clone()),
        };
        let below = move |window: &mut Window, cx: &mut App| {
            if active {
                return cloud_voices(provider, provider != Provider::Openrouter && reference, choice, window, cx);
            }
            let engage = engage.clone();
            alone(Button::new("use").size_of(Size::Sm).label(tr_with("Use {name}", &[("name", &name(provider))], cx)).on_click(move |_, window, cx| engage(window, cx))).into_any_element()
        };
        let form = cloud_key(provider, asks, below, window, cx);
        div().id("read with").data("read-aloud", provider.id()).data("active", active).flex().flex_col().gap(px(12.)).child(form).into_any_element()
    }
}

impl Render for ReadAloud {
    fn render(&mut self, window: &mut Window, cx: &mut Context<ReadAloud>) -> impl IntoElement {
        let prefs = prefs::get(cx);
        let engine = prefs.read_aloud_engine.unwrap_or_else(|| "system".into());
        let shown = self.asked.map_or(engine.clone(), |asked| asked.id().to_string());
        let clouds = [Provider::Xai, Provider::Openrouter, Provider::Elevenlabs];
        let choices = [Choice::new("off", tr("Off", cx)), Choice::new("system", tr("System voices", cx)), Choice::new("local", tr("Local voice", cx))]
            .into_iter()
            .chain(clouds.map(|provider| Choice::new(provider.id(), name(provider))));
        let (me, now) = (cx.entity(), engine.clone());
        let with = choose("engine", tr("Read with", cx), shown.clone(), choices, move |next, _, cx| {
            me.update(cx, |this, cx| match provider(next).filter(|_| next != now) {
                Some(provider) => this.ask(provider, cx),
                None => this.engage(next, cx),
            })
        })
        .description(tr("What reads replies aloud. Saved on this device.", cx));
        let mut own = prefs.read_aloud_choices.unwrap_or_default();
        let choice = own.remove(&shown).unwrap_or_default();
        let asked = self.asked.is_some();
        let voice = match (shown.as_str(), provider(&shown)) {
            ("system", _) => Some(self.system_voice(prefs.read_aloud_voice, cx)),
            ("local", _) => Some(local_voice(choice, window, cx)),
            (_, Some(provider)) => Some(self.cloud(provider, !asked, choice, window, cx)),
            _ => None,
        };
        let reads = !asked && engine != "off";
        let preview = reads.then(|| self.preview(cx));
        let timing = if reads && engine != "system" { word_timing(window, cx) } else { None };
        div().flex().flex_col().gap(px(12.)).child(with).children(voice).children(preview).children(timing)
    }
}

/// Reads with `choice` of `engine` from now on.
fn pick(engine: &str, choice: Reading, window: &Window, cx: &mut App) {
    reader(window, cx).update(cx, |reader, cx| reader.stop(None, cx));
    prefs::change(|prefs| drop(prefs.read_aloud_choices.get_or_insert_default().insert(engine.into(), choice)), cx);
}

/// The choices of a list, with the one saved when the list has it no more.
fn kept(listed: Vec<Choice>, value: &str) -> Vec<Choice> {
    let gone = !listed.iter().any(|choice| choice.value == value);
    gone.then(|| Choice { disabled: true, ..Choice::new(value, value) }).into_iter().chain(listed).collect()
}

/// The model and voice of a cloud provider, as it lists them. `asks` for one whose key is the user's own item, which may
/// take a prompt to open: listing waits for a press.
fn cloud_voices(provider: Provider, asks: bool, choice: Reading, window: &mut Window, cx: &mut App) -> AnyElement {
    let wanted = window.use_keyed_state("wanted", cx, |_, _| false);
    if asks && !*wanted.read(cx) {
        let choose = button("choose", tr("Choose a voice", cx)).on_click(move |_, _, cx| {
            wanted.update(cx, |wanted, cx| {
                *wanted = true;
                cx.notify();
            });
        });
        return alone(choose).into_any_element();
    }
    let engine = provider.id();
    let ask = |cx: &mut App| query::query(format!("{CHOICES}/{engine}"), move |app| host_reading::read_aloud_choices(app, engine.into()), cx).fresh_for(Duration::from_secs(600), cx);
    let listed: Held<SpeechChoices> = held("voices", ask, window, cx);
    let Some(list) = listed.data(cx).cloned() else {
        let Some(error) = listed.error(cx).cloned() else {
            return status("loading", tr("Loading voices…", cx)).into_any_element();
        };
        return failed(error, tr("Retry loading voices", cx), move |cx| ask_again(&listed, cx), cx);
    };
    let model = choice.model.clone().or_else(|| list.models.first().map(|model| model.id.clone()));
    let own: &[String] = list.models.iter().find(|one| Some(&one.id) == model.as_ref()).map_or(&[], |one| &one.voices);
    let spoken: Vec<Choice> = if own.is_empty() { list.voices.iter().map(|one| Choice::new(&one.id, &one.name)).collect() } else { own.iter().map(|id| Choice::new(id, id)).collect() };
    let voice = choice.voice.clone().or_else(|| spoken.first().map(|one| one.value.clone())).filter(|_| !spoken.is_empty());
    let lost = model.clone().filter(|model| !list.models.iter().any(|one| one.id == *model)).or_else(|| voice.clone().filter(|voice| !spoken.iter().any(|one| one.value == *voice)));
    let models = model.map(|model| {
        let models = kept(list.models.iter().map(|one| Choice::new(&one.id, &one.name)).collect(), &model);
        // A model with voices of its own does not lend them to the next one.
        let voice = choice.voice.clone().filter(|_| own.is_empty());
        choose("model", tr("Voice model", cx), model, models, move |next, window, cx| pick(engine, Reading { model: Some(next.into()), voice: voice.clone() }, window, cx))
    });
    let voices = voice.map(|voice| {
        let voices = kept(spoken, &voice);
        let model = choice.model.clone();
        choose("voice", tr("Voice", cx), voice, voices, move |next, window, cx| pick(engine, Reading { model: model.clone(), voice: Some(next.into()) }, window, cx))
    });
    let lost = lost.map(|lost| alert("gone", tr_with("{company} no longer lists {name}. Choose another to read aloud.", &[("company", &name(provider)), ("name", &lost)], cx), cx));
    div().flex().flex_col().gap(px(12.)).children(models).children(voices).children(lost).into_any_element()
}

/// The models that read on this device, and a change to them with why it failed.
struct Models {
    listed: Held<ReadingModels>,
    problem: SharedString,
    pressed: Pressed,
    importing: bool,
    /// Asks how far a download is.
    next: Option<Task<()>>,
    _heard: [Subscription; 2],
}

impl Models {
    fn of(id: &'static str, window: &mut Window, cx: &mut App) -> Entity<Models> {
        window.use_keyed_state(id, cx, |window, cx| {
            let listed = query::blocking(MODELS, |app| Ok(host_reading::read_aloud_models(app.state())), cx);
            // What an earlier visit found stays in view while the disk is read again.
            if listed.data(cx).is_some() {
                listed.update(cx, |listed, cx| listed.refetch(cx));
            }
            let reader = reader(window, cx);
            let mut failed = reader.read(cx).status == Status::Error;
            let heard = [
                cx.observe(&*listed, |this: &mut Models, _, cx| this.look(cx)),
                cx.observe(&reader, move |_, reader, cx| {
                    // A reading that finds the engine damaged removes it, and the models then need a download.
                    let now = reader.read(cx).status == Status::Error;
                    if now && !failed {
                        query::invalidate(MODELS, cx);
                    }
                    failed = now;
                }),
            ];
            let mut this = Models { listed, problem: SharedString::default(), pressed: Pressed::default(), importing: false, next: None, _heard: heard };
            this.look(cx);
            this
        })
    }

    fn look(&mut self, cx: &mut Context<Models>) {
        let fetching = self.listed.data(cx).is_some_and(|all| all.models.iter().chain([&all.word_timing]).any(|model| model.state == ModelState::Downloading));
        self.next = fetching.then(|| soon(&self.listed, cx));
        cx.notify();
    }

    fn apply(&mut self, change: Task<Result<ReadingModels, String>>, cx: &mut Context<Models>) {
        cx.spawn(async move |this, cx| {
            let changed = change.await;
            let _ = this.update(cx, |this, cx| {
                this.problem = match changed {
                    Ok(models) => {
                        query::set(MODELS, models, cx);
                        SharedString::default()
                    }
                    Err(error) => error.into(),
                };
                cx.notify();
            });
        })
        .detach();
    }

    /// Does `action`, once it is asked for the second time when it deletes.
    fn act(&mut self, action: ModelAction, id: &str, window: &Window, cx: &mut Context<Models>) {
        if action == ModelAction::Delete && !self.pressed.now(window, cx).is(id, action) {
            self.pressed = Pressed::new(Some((id.to_string().into(), action)), "", window, cx);
            return cx.notify();
        }
        self.pressed = Pressed::default();
        cx.notify();
        let id = id.to_string();
        let change = match action {
            ModelAction::Use => return,
            ModelAction::Cancel => host::blocking(move |app| Ok(host_reading::read_aloud_model_cancel(app.state(), id)), cx),
            ModelAction::Delete => host::call(move |app| host_reading::read_aloud_model_delete(app, id), cx),
            ModelAction::Download | ModelAction::Resume => host::blocking(move |app| host_reading::read_aloud_model_download(app.state(), id), cx),
        };
        self.apply(change, cx);
    }

    fn import(&mut self, window: &mut Window, cx: &mut Context<Models>) {
        self.importing = true;
        cx.notify();
        let caller = host::caller(window, cx);
        let taken = host::call(move |app| host_reading::read_aloud_model_import(app, caller), cx);
        cx.spawn_in(window, async move |this, cx| {
            let taken = taken.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.importing = false;
                match taken {
                    Ok(None) => {}
                    Ok(Some((model, models))) => {
                        query::set(MODELS, models, cx);
                        this.problem = SharedString::default();
                        pick("local", Reading { model: Some(model), voice: None }, window, cx);
                    }
                    Err(error) => this.problem = error.into(),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

/// `model` as the models of dictation are listed.
fn listed(model: &ReadingModel) -> VoiceModel {
    VoiceModel {
        name: model.name.clone(),
        bytes: model.bytes,
        speed: 0,
        accuracy: 0,
        known: true,
        state: model.state,
        received: model.received,
        problem: model.problem.clone(),
        languages: model.languages.clone(),
        detects: true,
        translates: false,
        license: model.license.clone(),
    }
}

/// The model that finds the word that sounds, for a voice whose sound the app has; the system's voices give none.
fn word_timing(window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let state = Models::of("word timing", window, cx);
    let models = state.read(cx).listed.data(cx).filter(|models| models.unavailable.is_none())?.clone();
    let model = &models.word_timing;
    let title = tr("Word timing", cx);
    let mut row = model_row(&VoiceModel { name: title.to_string(), ..listed(model) }, "", "");
    row.actions.retain(|action| *action != ModelAction::Use);
    let this = state.read(cx);
    let (confirming, problem) = (this.pressed.now(window, cx).is(&model.id, ModelAction::Delete), this.problem.clone());
    let words = "Marks each word as it is heard and starts right at the word you pick. Without it the marked word is an estimate, as it always is for words outside the Latin alphabet. It runs on this device and is for non-commercial use only.";
    let id = model.id.clone();
    let act: Act = Rc::new(move |action, window, cx| state.update(cx, |this, cx| this.act(action, &id, window, cx)));
    let line = model_line(&row, Some(tr(words, cx)), confirming, None, act, window, cx);
    let problem = (!problem.is_empty()).then(|| alert("problem", problem, cx).px(px(8.)));
    Some(div().id("word timing").data("word-timing", "").role(Role::List).aria_label(title).flex().flex_col().child(line).children(problem).into_any_element())
}

/// The models that read on this device, with their downloads.
fn local_voice(choice: Reading, window: &mut Window, cx: &mut App) -> AnyElement {
    let state = Models::of("local voices", window, cx);
    let held = state.read(cx).listed.clone();
    let Some(models) = held.data(cx).cloned() else {
        return match held.error(cx).cloned() {
            Some(error) => alert("unread", error, cx).into_any_element(),
            None => status("looking", tr("Looking for local voices…", cx)).into_any_element(),
        };
    };
    if let Some(reason) = &models.unavailable {
        return alert("unavailable", reason.clone(), cx).into_any_element();
    }
    let chosen = models.models.iter().find(|model| model.id == choice.model.as_deref().unwrap_or(DEFAULT_LOCAL_VOICE)).cloned();
    let fetching = chosen.as_ref().is_some_and(|model| model.state == ModelState::Downloading);
    let here = chosen.as_ref().filter(|model| model.state == ModelState::Installed);
    let wanting = here.is_none().then(|| match chosen.as_ref().filter(|_| fetching) {
        Some(model) => status("waits", tr_with("{name} reads aloud once it is downloaded.", &[("name", &model.name)], cx)),
        None => alert("none", tr("There is no local voice yet. Download one below to read aloud with it.", cx), cx),
    });
    let voices = here.filter(|model| model.voices.len() > 1).map(|model| {
        let voice = model.voices.iter().find(|one| Some(&one.id) == choice.voice.as_ref()).unwrap_or(&model.voices[0]);
        let id = model.id.clone();
        choose("voice", tr("Voice", cx), voice.id.clone(), model.voices.iter().map(|one| Choice::new(&one.id, &one.name)), move |next, window, cx| {
            pick("local", Reading { model: Some(id.clone()), voice: Some(next.into()) }, window, cx)
        })
    });
    let this = state.read(cx);
    let (importing, problem, pressed) = (this.importing, this.problem.clone(), this.pressed.now(window, cx));
    let import = {
        let state = state.clone();
        button("import", tr(if importing { "Checking model…" } else { "Use existing" }, cx)).disabled(importing).on_click(move |_, window, cx| state.update(cx, |this, cx| this.import(window, cx)))
    };
    // The first voice fetched is the one to read with.
    let first = here.is_none() && !fetching;
    let using = chosen.as_ref().map(|model| model.name.clone()).unwrap_or_default();
    let rows: Vec<_> = models
        .models
        .iter()
        .map(|model| {
            let (state, id) = (state.clone(), model.id.clone());
            let other = chosen.as_ref().is_none_or(|chosen| chosen.id != id);
            let act: Act = Rc::new(move |action, window, cx| {
                let fetches = matches!(action, ModelAction::Download | ModelAction::Resume);
                if action == ModelAction::Use || fetches && first && other {
                    pick("local", Reading { model: Some(id.clone()), voice: None }, window, cx);
                }
                state.update(cx, |this, cx| this.act(action, &id, window, cx));
            });
            let confirming = pressed.is(&model.id, ModelAction::Delete);
            model_line(&model_row(&listed(model), &using, ""), note(&model.id).map(|note| tr(note, cx)), confirming, None, act, window, cx)
        })
        .collect();
    div()
        .id("local")
        .data("read-aloud", "local")
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(quiet(tr("Replies are read on this device and nothing is sent anywhere. Voices are kept in ~/.agents/models/voices.", cx), cx))
        .children(wanting)
        .children(voices)
        .child(alone(import))
        .child(small(tr("Select the file of a model in the list (.gguf); what else it needs is downloaded. Downloads check the Hugging Face cache first.", cx), cx))
        .children((!problem.is_empty()).then(|| alert("problem", problem, cx)))
        .child(div().id("voices").role(Role::List).aria_label(tr("Local voices", cx)).flex().flex_col().children(rows))
        .into_any_element()
}
