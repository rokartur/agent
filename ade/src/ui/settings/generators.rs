//! The models that write titles, commit and pull request text and clean up dictation, besides the coding agent
//! (`text-generators.tsx`). Their keys go to the host and never come back.

use ade_host::forge::text::text_generation;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Entity, SharedString, Window, div, px};
use serde::Deserialize;
use serde_json::{Value, json};

use super::forms::Draft;
use super::layout::{Work, follow, press, problem};
use super::{others, policy};
use crate::host;
use crate::look::{look, text};
use crate::query::{self, Held};
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::input::Input;
use crate::ui::kit::select::{Choice, Select};
use crate::ui::kit::switch::Switch;
use crate::ui::kit::textarea::{Textarea, TextareaState};

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Generator {
    pub id: String,
    pub model: String,
    pub kind: String,
    pub base: String,
    pub enabled: bool,
    /// `temporary` for a key the host forgets when it ends, `reference` for one kept elsewhere.
    pub credential: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Config {
    pub items: Vec<Generator>,
    pub locked: bool,
    pub instructions: String,
    pub default: String,
    pub voice: String,
    pub vcs: String,
}

/// What a generator is chosen for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Task {
    Default,
    Voice,
    Vcs,
}

const PREFIX: &str = "text-generators/";

pub fn generators(project: Option<&str>, cx: &mut App) -> Held<Config> {
    let project = project.map(str::to_string);
    let key = format!("{PREFIX}{}", project.as_deref().unwrap_or_default());
    let ask = move |app| {
        let request = json!({"action": "read", "project": project});
        async move { serde_json::from_value(text_generation(app, request).await?).map_err(|error| error.to_string()) }
    };
    query::query(key, ask, cx)
}

/// Does `request`; what is read of the generators is read again unless it only asked one of them.
fn command(work: &Entity<Work>, request: Value, done: impl FnOnce(Value, &mut App) + 'static, cx: &mut App) {
    let asks = matches!(request["action"].as_str(), Some("test" | "models"));
    let done = move |answer, cx: &mut App| {
        if !asks {
            query::invalidate(PREFIX, cx);
        }
        done(answer, cx);
    };
    Work::run(work, move |cx| host::call(move |app| text_generation(app, request), cx), done, cx);
}

fn quiet(words: impl Into<SharedString>, cx: &App) -> gpui_kit::Div {
    text(div(), 400, 12., 16.).text_color(look(cx).text_secondary).child(words.into())
}

fn said(words: impl Into<SharedString>) -> gpui_kit::Stateful<gpui_kit::Div> {
    text(div(), 400, 14., 20.).id("status").role(gpui_kit::Role::Status).child(words.into())
}

/// A label with its choice at the end of the line.
fn choose(label: &'static str, now: &str, options: Vec<Choice>, disabled: bool, change: impl Fn(String, &mut Window, &mut App) + 'static) -> AnyElement {
    let select =
        Select::new(label, label, now.to_string()).options(options).disabled(disabled).max_w(px(320.)).gap(px(4.)).px(px(8.)).on_change(move |value, window, cx| change(value.to_string(), window, cx));
    text(div(), 400, 14., 20.).flex().flex_wrap().items_center().justify_between().gap(px(8.)).child(label).child(select).into_any_element()
}

/// Which generator does `task`; nothing where there is none or a policy decides.
pub fn choice(task: Task, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let held = generators(None, cx);
    follow(&held, window, cx);
    let data = held.data(cx).filter(|data| !data.locked && !data.items.is_empty())?.clone();
    let (id, label, now, words) = match task {
        Task::Default => ("default", "Text generation model", &data.default, "Choosing a generator sends the first message for titles and, by default, VCS text to its endpoint."),
        Task::Vcs => ("vcs", "Source control generator", &data.vcs, "Commit and pull request drafts can send diffs to this model. Review guides always use a coding agent."),
        Task::Voice => ("voice", "Voice generator", &data.voice, "Choose Text generator under Cleanup model to send transcripts to this model."),
    };
    let work = Work::of("generator choice", window, cx);
    let first = Choice::new("inherit", if task == Task::Default { "Coding agent" } else { "Use default" });
    let options = std::iter::once(first).chain(data.items.iter().filter(|item| item.enabled).map(|item| Choice::new(item.id.clone(), format!("{} · {}", item.kind, item.model)))).collect();
    let (busy, error) = (work.read(cx).busy, work.read(cx).problem(cx));
    let select = choose(label, if now.is_empty() { "inherit" } else { now }, options, busy, move |chosen, _, cx| {
        command(&work, json!({"action": "choose", "task": id, "id": if chosen == "inherit" { "" } else { &chosen }}), |_, _| {}, cx);
    });
    Some(div().flex().flex_col().gap(px(8.)).child(select).child(quiet(words, cx)).children(error).into_any_element())
}

/// The key's field with what may stand in it.
fn key_field(key: &Entity<Draft>, window: &mut Window, cx: &mut App) -> AnyElement {
    let input = key.read(cx).input.clone();
    input.update(cx, |input, cx| input.set_masked(true, window, cx));
    let secret = others::secret_source(&input, window, cx);
    let words = "API keys last until the app exits. To reuse a key, enter a keychain: or op:// reference. Local servers can use an empty key.";
    div().flex().flex_col().gap(px(8.)).child(Input::new(&input, "API key or secret reference").labelled()).children(secret).child(quiet(words, cx)).into_any_element()
}

#[derive(Default)]
struct Shown {
    models: Vec<String>,
    passed: bool,
    editing: bool,
}

fn entry(item: &Generator, window: &mut Window, cx: &mut App) -> AnyElement {
    let work = Work::of("work", window, cx);
    let shown = window.use_keyed_state("shown", cx, |_, _| Shown::default());
    let key = Draft::of("key", "", "", window, cx);
    let (busy, id) = (work.read(cx).busy, item.id.clone());
    let ask = {
        let (work, id) = (work.clone(), id.clone());
        move |action: &'static str, done: Box<dyn FnOnce(Value, &mut App)>, cx: &mut App| command(&work, json!({"action": action, "id": id}), done, cx)
    };
    let update = |shown: &Entity<Shown>, change: fn(&mut Shown), cx: &mut App| {
        shown.update(cx, |shown, cx| {
            change(shown);
            cx.notify();
        })
    };
    let head = div().flex().flex_wrap().items_center().gap(px(8.)).child(text(div(), 700, 14., 20.).child(format!("{} · {}", item.kind, item.model))).child({
        let ask = ask.clone();
        Switch::new("enabled", item.enabled).name(format!("Enable {}", item.model)).disabled(busy).on_change(move |_, _, cx| ask("toggle", Box::new(|_, _| {}), cx))
    });
    let kept = match item.credential.as_deref() {
        Some("temporary") => "Temporary API key",
        Some("reference") => "Secret reference",
        _ => "No key",
    };
    let small = |id: &'static str, label: &'static str, variant| Button::new(id).variant(variant).size_of(Size::Sm).label(label);
    let test = {
        let (ask, shown) = (ask.clone(), shown.clone());
        small("test", "Test", Variant::Primary).disabled(busy || !item.enabled).on_click(move |_, _, cx| {
            update(&shown, |shown| shown.passed = false, cx);
            let shown = shown.clone();
            ask("test", Box::new(move |_, cx| update(&shown, |shown| shown.passed = true, cx)), cx);
        })
    };
    let models = {
        let (ask, shown) = (ask.clone(), shown.clone());
        small("models", "Show models", Variant::Secondary).disabled(busy || !item.enabled).on_click(move |_, _, cx| {
            let shown = shown.clone();
            let list = move |list: Value, cx: &mut App| {
                shown.update(cx, |shown, cx| {
                    shown.models = serde_json::from_value(list).unwrap_or_default();
                    cx.notify();
                })
            };
            ask("models", Box::new(list), cx);
        })
    };
    let change = {
        let (shown, key) = (shown.clone(), key.clone());
        small("change key", "Change key", Variant::Secondary).disabled(busy).on_click(move |_, window, cx| {
            update(&shown, |shown| shown.editing = !shown.editing, cx);
            Draft::clear(&key, window, cx);
        })
    };
    let remove = small("remove", "Remove generator", Variant::Ghost).disabled(busy).on_click(move |_, _, cx| ask("remove", Box::new(|_, _| {}), cx));
    let now = shown.read(cx);
    let (editing, passed, list) = (now.editing, now.passed, now.models.clone());
    let edit = editing.then(|| {
        let empty = Draft::text(&key, cx).trim().is_empty();
        let field = key_field(&key, window, cx);
        let (work, id, shown) = (work.clone(), id.clone(), shown.clone());
        let save = small("save key", "Save key", Variant::Primary).disabled(busy || empty).on_click(move |_, _, cx| {
            let shown = shown.clone();
            let typed = Draft::text(&key, cx);
            command(&work, json!({"action": "key", "id": id, "key": typed}), move |_, cx| update(&shown, |shown| (shown.editing, shown.passed) = (false, false), cx), cx);
        });
        div().flex().flex_col().gap(px(8.)).items_start().child(div().w_full().child(field)).child(save)
    });
    let list = (!list.is_empty()).then(|| {
        let mut all = vec![item.model.clone()];
        all.extend(list.into_iter().filter(|model| *model != item.model));
        let (work, id, shown) = (work.clone(), id.clone(), shown.clone());
        choose("Available models", &item.model, all.into_iter().map(|model| Choice::new(model.clone(), model)).collect(), busy, move |model, _, cx| {
            let shown = shown.clone();
            command(&work, json!({"action": "model", "id": id, "model": model}), move |_, cx| update(&shown, |shown| shown.passed = false, cx), cx);
        })
    });
    let error = work.read(cx).problem(cx);
    div()
        .id("generator")
        .role(gpui_kit::Role::Region)
        .aria_label(format!("{} {}", item.kind, item.model))
        .flex()
        .flex_col()
        .gap(px(8.))
        .border_t_1()
        .border_color(look(cx).border)
        .py(px(8.))
        .child(head)
        .child(quiet(format!("{} · {kept}", item.base), cx))
        .child(div().flex().flex_wrap().gap(px(8.)).child(test).child(models).child(change).child(remove))
        .children(edit)
        .children(passed.then(|| said("Generator responded.")))
        .children(list)
        .children(error)
        .into_any_element()
}

/// The form of a new generator.
struct Adding {
    kind: String,
}

const KINDS: [&str; 4] = ["OpenAI", "Anthropic", "OpenRouter", "Custom"];

fn adding(adding: &Entity<Option<Adding>>, window: &mut Window, cx: &mut App) -> AnyElement {
    let kind = adding.read(cx).as_ref().map(|adding| adding.kind.clone()).unwrap_or_default();
    let work = Work::of("adding", window, cx);
    let model = Draft::of("model", "", "", window, cx);
    let base = Draft::of("base", "", "http://127.0.0.1:11434/v1", window, cx);
    let key = Draft::of("new key", "", "", window, cx);
    let busy = work.read(cx).busy;
    let types = {
        let (adding, base, key) = (adding.clone(), base.clone(), key.clone());
        choose("Generator type", &kind, KINDS.map(|kind| Choice::new(kind, kind)).into(), busy, move |kind, window, cx| {
            adding.update(cx, |adding, cx| {
                *adding = Some(Adding { kind });
                cx.notify();
            });
            Draft::clear(&base, window, cx);
            Draft::clear(&key, window, cx);
        })
    };
    let custom = kind == "Custom";
    let filled = |draft: &Entity<Draft>, cx: &App| !Draft::text(draft, cx).trim().is_empty();
    let able = !busy && filled(&model, cx) && if custom { filled(&base, cx) } else { filled(&key, cx) };
    let address = custom.then(|| Input::new(&base.read(cx).input.clone(), "OpenAI-compatible base URL").labelled());
    let field = key_field(&key, window, cx);
    let save = {
        let (adding, work, model) = (adding.clone(), work.clone(), model.clone());
        Button::new("save generator").size_of(Size::Sm).label("Save generator").disabled(!able).on_click(move |_, _, cx| {
            let text = |draft: &Entity<Draft>, cx: &App| Draft::text(draft, cx);
            let request = json!({"action": "add", "kind": kind, "model": text(&model, cx), "base": text(&base, cx), "key": text(&key, cx)});
            let adding = adding.clone();
            command(&work, request, move |_, cx| close(&adding, cx), cx);
        })
    };
    let cancel = {
        let adding = adding.clone();
        Button::new("cancel").variant(Variant::Ghost).size_of(Size::Sm).label("Cancel").disabled(busy).on_click(move |_, _, cx| close(&adding, cx))
    };
    let error = work.read(cx).problem(cx);
    div()
        .id("add")
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(types)
        .children(address)
        .child(Input::new(&model.read(cx).input.clone(), "Generator model ID").labelled())
        .child(field)
        .child(div().flex().gap(px(8.)).child(save).child(cancel))
        .children(error)
        .into_any_element()
}

fn close(adding: &Entity<Option<Adding>>, cx: &mut App) {
    adding.update(cx, |adding, cx| {
        *adding = None;
        cx.notify();
    });
}

/// The fold with every generator and the form of a new one.
pub fn fold(window: &mut Window, cx: &mut App) -> AnyElement {
    let open = window.use_keyed_state("text generators open", cx, |_, _| false);
    let shown = *open.read(cx);
    let button = press("text generators", "Text generators", px(4.), 1., window, cx);
    // The triangle of a `<details>`.
    let summary =
        text(button, 500, 14., 20.).gap(px(6.)).aria_expanded(shown).child(icon(if shown { "chevron-down" } else { "chevron-right" }, 12.)).child("Text generators").on_click(move |_, _, cx| {
            open.update(cx, |open, cx| {
                *open = !*open;
                cx.notify();
            })
        });
    let inset = super::layout::Frame::of(window, cx).inset;
    let held = generators(None, cx);
    follow(&held, window, cx);
    let new = window.use_keyed_state("adding generator", cx, |_, _| None::<Adding>);
    let mut body = Vec::new();
    if shown {
        body.extend(held.error(cx).cloned().map(|error| problem(error, cx).into_any_element()));
        if let Some(data) = held.data(cx).cloned() {
            if data.locked {
                body.extend(policy::managed_by(window, cx));
            } else {
                body.extend(choice(Task::Default, window, cx));
                body.extend(
                    data.items
                        .iter()
                        .map(|item| window.with_id(SharedString::from(item.id.clone()), |window| div().id(SharedString::from(item.id.clone())).child(entry(item, window, cx)).into_any_element()))
                        .collect::<Vec<_>>(),
                );
                body.push(if new.read(cx).is_some() {
                    adding(&new, window, cx)
                } else {
                    let add = Button::new("add generator").variant(Variant::Secondary).size_of(Size::Sm).label("Add generator").on_click(move |_, _, cx| {
                        new.update(cx, |new, cx| {
                            *new = Some(Adding { kind: "OpenAI".into() });
                            cx.notify();
                        })
                    });
                    div().flex().child(add).into_any_element()
                });
            }
        }
    }
    div().id("generators").data("tag", "details").flex().flex_col().gap(px(12.)).mx(px(inset)).child(div().flex().child(summary)).children(body).into_any_element()
}

/// The chat's part: the model for titles, and what the project tells it.
pub(super) fn thread(project: Option<&str>, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let held = generators(project, cx);
    follow(&held, window, cx);
    let data = held.data(cx).filter(|data| !data.locked && !data.items.is_empty())?.clone();
    let model = choice(Task::Default, window, cx);
    let instructions = project.map(|project| window.with_id(SharedString::from(project.to_string()), |window| title_instructions(project.to_string(), &data.instructions, window, cx)));
    Some(div().id("thread generator").flex().flex_col().gap(px(12.)).py(px(12.)).children(model).children(instructions).into_any_element())
}

fn title_instructions(project: String, stored: &str, window: &mut Window, cx: &mut App) -> AnyElement {
    let work = Work::of("instructions", window, cx);
    let stored: SharedString = stored.to_string().into();
    let first = stored.clone();
    let state = window.use_keyed_state(gpui_kit::ElementId::Name(format!("instructions {stored}").into()), cx, move |window, cx| {
        let input = cx.new(|cx| TextareaState::new(window, cx).default_value(first));
        let typed = cx.observe(&input, |_, _, cx| cx.notify());
        (input, typed)
    });
    let input = state.read(cx).0.clone();
    let typed = input.read(cx).value().to_string();
    let (busy, error, changed) = (work.read(cx).busy, work.read(cx).problem(cx), typed != *stored);
    let save = Button::new("save instructions").variant(Variant::Secondary).size_of(Size::Sm).label("Save title instructions").disabled(busy || !changed).on_click(move |_, _, cx| {
        command(&work, json!({"action": "instructions", "project": project, "text": typed}), |_, _| {}, cx);
    });
    div().flex().flex_col().gap(px(12.)).child(Textarea::new(&input, "Thread title instructions for this project").labelled()).child(div().flex().child(save)).children(error).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_locked_answer_has_no_generators() {
        let locked: Config = serde_json::from_value(json!({"locked": true, "items": [], "default": "", "vcs": "", "voice": ""})).unwrap();
        assert_eq!(locked, Config { locked: true, ..Config::default() });
    }
}
