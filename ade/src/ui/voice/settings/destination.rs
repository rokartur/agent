//! What stands under "Transcribe with" when the choice is a place away from this device (`voice-settings-destination.tsx`):
//! who gets the recording, and for a cloud provider its key and, at OpenRouter, the sign-in and the model. The page never
//! holds a saved key: it hands a new one to the host, which keeps it in the system's keychain.

use std::rc::Rc;
use std::time::Duration;

use ade_host::speech::{self, CloudVoice, KeySource, Provider, SignIn, SignInStatus, VoiceEngine};
use gpui_kit::component::input::{InputContentType, InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, AsyncWindowContext, Context, Entity, SharedString, Subscription, Task, WeakEntity, Window, div, px};

use super::parts::{alert, ask_again, button, choose, failed, held, quiet, small, status};
use crate::host;
use crate::i18n::{tr, tr_with};
use crate::look::look;
use crate::query::{self, Held};
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::input::Input;
use crate::ui::providers::secrets;
use crate::ui::voice::dictation::{AVAILABLE, STATUS};
use crate::ui::voice::prefs::{self, DEFAULT_OPENROUTER_MODEL};
use crate::ui::voice::settings_model::Choice;

pub const CHOICES: &str = "read-aloud-choices";
const CLOUD: &str = "voice-cloud";
const LONGEST: usize = 4096;

pub fn provider(id: &str) -> Option<Provider> {
    [Provider::Openai, Provider::Xai, Provider::Openrouter, Provider::Elevenlabs].into_iter().find(|provider| provider.id() == id)
}

pub fn cloud(cx: &mut App) -> Held<CloudVoice> {
    query::query(CLOUD, speech::voice_cloud, cx)
}

pub fn destination(engine: &str, engines: &[VoiceEngine], window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    if let Some(provider) = provider(engine) {
        let about = if provider == Provider::Openrouter {
            "After you stop, {environment} sends the recording to OpenRouter. OpenRouter chooses who runs your model. Agent requests zero data retention; your OpenRouter account may allow safety retention."
        } else {
            "After you stop, {environment} sends your recording and vocabulary hints, including project names, to {provider}."
        };
        let missing = "There is no {company} API key yet, so dictation cannot use it.";
        let asks = Asks { about, missing, needed: false, save: tr("Save key", cx), on_key: None };
        let model = |window: &mut Window, cx: &mut App| if provider == Provider::Openrouter { openrouter_model(window, cx) } else { gpui_kit::Empty.into_any_element() };
        return Some(cloud_key(provider, asks, model, window, cx));
    }
    if !engine.starts_with("environment:") {
        return None;
    }
    let Some(chosen) = engines.iter().find(|one| one.id == engine) else {
        return Some(alert("destination", tr("The environment chosen here is no longer linked. Link it again or choose where to transcribe.", cx), cx).into_any_element());
    };
    let words = "After you stop, the recording goes to {environment}, which transcribes it with its own local model and does not keep it. If {environment} does not answer, dictation ends with an error and nothing else is used instead.";
    Some(quiet(tr_with(words, &[("environment", &chosen.label)], cx), cx).id("destination").data("voice-destination", engine).into_any_element())
}

type Told = Rc<dyn Fn(&mut Window, &mut App)>;

/// What a page says of a provider's one key, which dictation and reading aloud share.
pub struct Asks {
    /// Messages with a place for `provider` or `company`.
    pub about: &'static str,
    pub missing: &'static str,
    /// Without a key, what is set to use the provider does nothing.
    pub needed: bool,
    pub save: SharedString,
    /// A key was just given.
    pub on_key: Option<Told>,
}

struct Open {
    sign_in: SignIn,
    _looks: Task<()>,
}

struct Key {
    provider: Provider,
    cloud: Held<CloudVoice>,
    draft: Entity<InputState>,
    busy: bool,
    problem: SharedString,
    /// The sign-in at OpenRouter that waits for its end, its code and why the last one failed.
    open: Option<Open>,
    code: Entity<InputState>,
    signing: bool,
    refused: SharedString,
    on_key: Option<Told>,
    _heard: [Subscription; 4],
}

/// What goes to the provider, whether there is a key, and its form; `below` is shown once there is one.
pub fn cloud_key(provider: Provider, asks: Asks, below: impl FnOnce(&mut Window, &mut App) -> AnyElement, window: &mut Window, cx: &mut App) -> AnyElement {
    let state = window.use_keyed_state(provider.id(), cx, |window, cx| Key::new(provider, window, cx));
    state.update(cx, |this, _| this.on_key = asks.on_key.clone());
    let held = state.read(cx).cloud.clone();
    let Some(cloud) = held.data(cx).cloned() else {
        let Some(error) = held.error(cx).cloned() else {
            return status("checking", tr("Checking for an API key…", cx)).into_any_element();
        };
        return failed(error, tr("Retry loading API key", cx), move |cx| ask_again(&held, cx), cx);
    };
    let Some(known) = cloud.providers.iter().find(|one| one.id == provider) else { return gpui_kit::Empty.into_any_element() };
    let company = known.company.clone();
    let words = |source: &str, cx: &App| tr_with(source, &[("environment", &"Agent"), ("provider", &company), ("company", &company)], cx);
    let (none, locked) = (known.key == KeySource::None, cloud.locked.clone());
    let place = match known.key {
        KeySource::None if asks.needed => alert("key", words(asks.missing, cx), cx),
        KeySource::None => status("key", words(asks.missing, cx)),
        KeySource::Saved => status("key", words("The {company} API key is saved in the system keychain.", cx)),
        KeySource::Reference => status("key", words("The {company} API key is read from your keychain or 1Password reference.", cx)),
    };
    let this = state.read(cx);
    let (stopped, draft, problem) = (this.busy || locked.is_some(), this.draft.clone(), this.problem.clone());
    let empty = draft.read(cx).value().trim().is_empty();
    let sign_in = (provider == Provider::Openrouter && locked.is_none()).then(|| state.update(cx, |this, cx| this.draw_sign_in(cx).into_any_element()));
    let save = {
        let state = state.clone();
        button("save", asks.save).disabled(stopped || empty).on_click(move |_, window, cx| state.update(cx, |this, cx| this.submit(window, cx)))
    };
    let remove = (!none).then(|| {
        let state = state.clone();
        Button::new("remove").size_of(Size::Sm).variant(Variant::Ghost).label(tr("Remove key", cx)).disabled(stopped).on_click(move |_, window, cx| {
            state.update(cx, |this, cx| this.change(host::call(move |app| speech::voice_cloud_key_remove(app, provider), cx), false, window, cx));
        })
    });
    let form = div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(Input::new(&draft, words("{company} API key", cx)).labelled().content(InputContentType::Password).disabled(stopped))
        .children(secrets::source(&draft, stopped, false, window, cx))
        .child(small(tr("Kept in the system keychain, never in settings.json. A keychain: or op:// reference works too.", cx), cx))
        .child(div().flex().flex_wrap().gap(px(8.)).child(save).children(remove));
    let key = match known.key {
        KeySource::None => "none",
        KeySource::Saved => "saved",
        KeySource::Reference => "reference",
    };
    div()
        .id(SharedString::from(format!("cloud {}", provider.id())))
        .data("voice-destination", provider.id())
        .data("key", key)
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(quiet(words(asks.about, cx), cx))
        .child(place)
        .children(locked.map(|reason| quiet(reason, cx)))
        .children(sign_in)
        .child(form)
        .children((!problem.is_empty()).then(|| alert("problem", problem, cx)))
        .children((!none).then(|| below(window, cx)))
        .into_any_element()
}

/// What a key changes: the engines, the composer's microphone and the voices.
fn refresh(cx: &mut App) {
    for key in [STATUS, AVAILABLE, CHOICES] {
        query::invalidate(key, cx);
    }
}

impl Key {
    fn new(provider: Provider, window: &mut Window, cx: &mut Context<Key>) -> Key {
        let hint = tr("Enter API key", cx);
        let mut field = |masked: bool, hint: SharedString| cx.new(|cx| InputState::new(window, cx).masked(masked).placeholder(hint).validate(|text, _| text.encode_utf16().count() <= LONGEST));
        let (draft, code) = (field(true, hint), field(false, SharedString::default()));
        let cloud = cloud(cx);
        let heard = [
            query::watch(&cloud, cx),
            cx.subscribe_in(&draft, window, |this, _, event, window, cx| match event {
                InputEvent::PressEnter { .. } => this.submit(window, cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            }),
            cx.subscribe_in(&code, window, |this, _, event, window, cx| match event {
                InputEvent::PressEnter { .. } => this.finish(window, cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            }),
            cx.on_release(|this, cx| this.leave(cx)),
        ];
        Key { provider, cloud, draft, busy: false, problem: SharedString::default(), open: None, code, signing: false, refused: SharedString::default(), on_key: None, _heard: heard }
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Key>) {
        let key = self.draft.read(cx).value().trim().to_string();
        let locked = self.cloud.data(cx).is_none_or(|cloud| cloud.locked.is_some());
        if !key.is_empty() && !self.busy && !locked {
            let provider = self.provider;
            self.change(host::call(move |app| speech::voice_cloud_key_set(app, provider, key), cx), true, window, cx);
        }
    }

    /// Takes the keys as they stand after a change; `given` for one that gave a key.
    fn change(&mut self, asked: Task<Result<CloudVoice, String>>, given: bool, window: &mut Window, cx: &mut Context<Key>) {
        self.busy = true;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let answer = asked.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                cx.notify();
                match answer {
                    Err(error) => this.problem = error.into(),
                    Ok(cloud) => {
                        query::set(CLOUD, cloud, cx);
                        this.draft.update(cx, |draft, cx| draft.set_value("", window, cx));
                        this.problem = SharedString::default();
                        refresh(cx);
                        if given {
                            this.told(window, cx);
                        }
                    }
                }
            });
        })
        .detach();
    }

    fn told(&self, window: &mut Window, cx: &mut Context<Key>) {
        if let Some(on_key) = self.on_key.clone() {
            window.defer(cx, move |window, cx| on_key(window, cx));
        }
    }

    /// Signs in on OpenRouter's page, which makes a key for this app. It comes back by itself; a browser that cannot
    /// reach this computer shows a code to paste instead.
    fn sign_in(&mut self, paste: bool, window: &mut Window, cx: &mut Context<Key>) {
        (self.signing, self.refused) = (true, SharedString::default());
        self.code.update(cx, |code, cx| code.set_value("", window, cx));
        cx.notify();
        let started = host::call(move |app| speech::voice_openrouter_sign_in(app, paste), cx);
        cx.spawn_in(window, async move |this, cx| {
            let started = started.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.signing = false;
                this.leave(cx);
                match started {
                    Err(error) => this.refused = error.into(),
                    Ok(sign_in) => {
                        let id = sign_in.id.clone();
                        let looks = cx.spawn_in(window, async move |this, cx| {
                            loop {
                                cx.background_executor().timer(Duration::from_secs(1)).await;
                                if settle(&this, &id, cx).await {
                                    return;
                                }
                            }
                        });
                        this.open = Some(Open { sign_in, _looks: looks });
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Gives up the sign-in that is open.
    fn leave(&mut self, cx: &mut App) {
        if let Some(open) = self.open.take() {
            host::blocking(move |app| speech::voice_openrouter_cancel(app.state(), open.sign_in.id), cx).detach();
        }
    }

    fn finish(&mut self, window: &mut Window, cx: &mut Context<Key>) {
        let code = self.code.read(cx).value().trim().to_string();
        let Some(id) = self.open.as_ref().map(|open| open.sign_in.id.clone()).filter(|_| !code.is_empty() && !self.signing) else { return };
        self.signing = true;
        cx.notify();
        let asked = id.clone();
        let sent = host::call(move |app| speech::voice_openrouter_finish(app, asked, code), cx);
        cx.spawn_in(window, async move |this, cx| {
            // Either way the sign-in is over, and its status says how it ended.
            let _ = sent.await;
            settle(&this, &id, cx).await;
            let _ = this.update(cx, |this, cx| {
                this.signing = false;
                cx.notify();
            });
        })
        .detach();
    }

    fn ended(&mut self, status: SignInStatus, reason: Option<String>, window: &mut Window, cx: &mut Context<Key>) {
        self.leave(cx);
        cx.notify();
        self.refused = match (status, reason) {
            (SignInStatus::Pending, _) => return,
            (SignInStatus::SignedIn, _) => {
                self.problem = SharedString::default();
                query::invalidate(CLOUD, cx);
                refresh(cx);
                self.told(window, cx);
                SharedString::default()
            }
            // A key that OpenRouter gave and the keychain refused has a reason of its own.
            (SignInStatus::Unavailable, Some(reason)) => tr(&reason, cx),
            (SignInStatus::Unavailable, None) => tr("Couldn’t reach OpenRouter. Try again.", cx),
            (SignInStatus::Rejected, _) => tr("OpenRouter didn’t accept this sign-in. Sign in again.", cx),
            (SignInStatus::Expired, _) => tr("This OpenRouter sign-in expired. Sign in again.", cx),
        };
    }

    fn draw_sign_in(&self, cx: &mut Context<Key>) -> impl IntoElement {
        let (open, pasting) = (self.open.is_some(), self.open.as_ref().is_some_and(|open| open.sign_in.paste_code));
        let again = tr(if open { "Sign in again" } else { "Sign in with OpenRouter" }, cx);
        let start = button("sign in", again).disabled(self.signing).on_click(cx.listener(|this, _, window, cx| this.sign_in(false, window, cx)));
        let instead = (open && !pasting).then(|| {
            let button = Button::new("use code").size_of(Size::Sm).variant(Variant::Ghost).label(tr("Use a code instead", cx)).disabled(self.signing);
            button.on_click(cx.listener(|this, _, window, cx| this.sign_in(true, window, cx)))
        });
        let code = pasting.then(|| {
            let empty = self.code.read(cx).value().trim().is_empty();
            let finish = button("finish", tr("Finish", cx)).disabled(self.signing || empty).on_click(cx.listener(|this, _, window, cx| this.finish(window, cx)));
            div().flex().flex_wrap().items_end().gap(px(8.)).child(Input::new(&self.code, tr("Code from OpenRouter", cx)).labelled().disabled(self.signing)).child(finish)
        });
        let secondary = look(cx).text_secondary;
        div()
            .flex()
            .flex_col()
            .items_start()
            .gap(px(8.))
            .child(div().flex().flex_wrap().items_center().gap(px(8.)).child(start).children(instead))
            .children((open && !pasting).then(|| status("waits", tr("Finish signing in on OpenRouter, then come back here.", cx)).text_color(secondary)))
            .children(code)
            .children((!self.refused.is_empty()).then(|| alert("refused", self.refused.clone(), cx)))
            .child(small(tr("or paste an API key", cx), cx))
    }
}

/// Takes how the sign-in `id` stands; true once it is over.
async fn settle(this: &WeakEntity<Key>, id: &str, cx: &mut AsyncWindowContext) -> bool {
    let asked = id.to_string();
    let Ok(stands) = this.update(cx, |_, cx| host::blocking(move |app| speech::voice_openrouter_status(app.state(), asked), cx)) else { return true };
    let (status, reason) = stands.await;
    if status == SignInStatus::Pending {
        return false;
    }
    let _ = this.update_in(cx, |this, window, cx| {
        // The code's answer and the look at it may both bring the end: the first one shows it.
        if this.open.as_ref().is_some_and(|open| open.sign_in.id == id) {
            this.ended(status, reason, window, cx);
        }
    });
    true
}

/// The OpenRouter model that transcribes, of those it runs with zero data retention.
fn openrouter_model(window: &mut Window, cx: &mut App) -> AnyElement {
    let models = held("cloud models", |cx| query::query("voice-cloud-models", speech::voice_cloud_models, cx).fresh_for(Duration::from_secs(600), cx), window, cx);
    let Some(listed) = models.data(cx).cloned() else {
        let Some(error) = models.error(cx).cloned() else {
            return status("loading", tr("Loading transcription models…", cx)).into_any_element();
        };
        return failed(error, tr("Retry loading models", cx), move |cx| ask_again(&models, cx), cx);
    };
    let model = prefs::get(cx).openrouter_model.unwrap_or_else(|| DEFAULT_OPENROUTER_MODEL.into());
    let gone = !listed.iter().any(|one| one.id == model);
    let choices = gone.then(|| Choice { disabled: true, ..Choice::new(&model, &model) }).into_iter().chain(listed.iter().map(|one| Choice::new(&one.id, &one.name)));
    let select = choose("model", tr("OpenRouter model", cx), model.clone(), choices, |model, _, cx| prefs::change(|prefs| prefs.openrouter_model = Some(model.into()), cx))
        .description(tr("The OpenRouter model that transcribes your dictation.", cx));
    let words = gone.then(|| alert("gone", tr_with("OpenRouter no longer lists {model}. Dictation stays off until you choose another model.", &[("model", &model)], cx), cx));
    div().flex().flex_col().gap(px(12.)).child(select).children(words).into_any_element()
}
