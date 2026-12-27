//! What an agent starts with, under its page: its models by name (`provider-model-options.tsx`), its command and mode
//! (`provider-launch-options.tsx`) and the paths of one account (`provider-profile.tsx`).

use std::collections::BTreeMap;

use ade_host::providers::defaults::{provider_agent_defaults, provider_save_agent_defaults};
use ade_host::providers::profile::{provider_profile, provider_save_profile};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Div, ElementId, Entity, SharedString, Window, div, px};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::parts::{Told, alert, arguments, field, lines, muted, names, put, read, small, start, status, summary, text_in, text_of, title, typed, verdict};
use crate::look::look;
use crate::ui::data;
use crate::ui::kit::button::Variant;
use crate::ui::kit::input::Input;
use crate::ui::kit::select::{Choice, Select};
use crate::ui::kit::textarea::Textarea;
use crate::ui::settings::layout::follow;
use crate::{host, query};

fn fields() -> Div {
    div().flex().flex_col().min_w_0().gap(px(12.)).py(px(12.))
}

/// A choice under its label, as wide as what is chosen.
fn choice(id: &'static str, name: &'static str, now: &str, options: impl IntoIterator<Item = (&'static str, &'static str)>, off: bool) -> Select {
    Select::new(id, name, now.to_string()).labelled().options(options.into_iter().map(|(value, label)| Choice::new(value, label))).disabled(off).w_auto().gap(px(4.)).px(px(8.))
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Preferences {
    default_model: String,
    fallback_model: String,
    custom_models: Vec<String>,
    names: BTreeMap<String, String>,
}

/// The names given to models, a line of `id = name` each.
fn aliases(names: &BTreeMap<String, String>) -> String {
    names.iter().map(|(id, name)| format!("{id} = {name}")).collect::<Vec<_>>().join("\n")
}

fn named(text: &str) -> Result<BTreeMap<String, String>, String> {
    let mut kept = BTreeMap::new();
    for row in names(text) {
        let pair = row.split_once('=').map(|(id, name)| (id.trim(), name.trim())).filter(|(id, name)| !id.is_empty() && !name.is_empty());
        let new = pair.is_some_and(|(id, name)| kept.insert(id.to_string(), name.to_string()).is_none());
        if !new {
            return Err("Use one model ID = display name per line. Each model can have one name.".into());
        }
    }
    Ok(kept)
}

/// The models an agent starts and falls back with, and those it is told about.
pub fn models(id: &str, locked: bool, window: &mut Window, cx: &mut App) -> AnyElement {
    let (head, open) = summary("models", "Model preferences", window, cx);
    div().child(head).children(open.then(|| preferences(id, locked, window, cx))).into_any_element()
}

fn preferences(id: &str, locked: bool, window: &mut Window, cx: &mut App) -> AnyElement {
    let (key, of) = (format!("provider-models/{id}"), id.to_string());
    let held = query::blocking(key.clone(), move |app| read::<Preferences>(provider_agent_defaults(app.state(), of.clone(), Some(true))?), cx);
    follow(&held, window, cx);
    if let Some(error) = held.error(cx).cloned() {
        return alert(error).into_any_element();
    }
    let Some(kept) = held.data(cx).map(|kept| (**kept).clone()) else {
        return status("Reading model preferences…").into_any_element();
    };
    let told = Told::of(window, cx);
    let off = locked || told.read(cx).busy;
    let primary = field("primary", &kept.default_model, "", &told, window, cx);
    let backup = field("backup", &kept.fallback_model, "", &told, window, cx);
    let custom = lines("custom", &kept.custom_models.join("\n"), "", 3, &told, window, cx);
    let labels = lines("labels", &aliases(&kept.names), "", 3, &told, window, cx);
    let form = json!([text_in(&primary, cx), text_in(&backup, cx), text_of(&custom, cx), text_of(&labels, cx)]).to_string();
    let save = {
        let (told, id) = (told.clone(), id.to_string());
        let (primary, backup, custom, labels) = (primary.clone(), backup.clone(), custom.clone(), labels.clone());
        move |_: &gpui_kit::ClickEvent, _: &mut Window, cx: &mut App| {
            let names = match named(&text_of(&labels, cx)) {
                Ok(names) => names,
                Err(why) => return Told::refuse(&told, why, cx),
            };
            let custom_models = self::names(&text_of(&custom, cx));
            let models = Preferences { default_model: typed(&primary, cx), fallback_model: typed(&backup, cx), custom_models, names };
            let (id, key) = (id.clone(), key.clone());
            let change = move |cx: &mut App| host::blocking(move |app| read::<Preferences>(provider_save_agent_defaults(app.state(), app.state(), id, json!({ "models": models }))?), cx);
            Told::save(&told, change, move |kept, cx| query::set(&key, kept, cx), cx);
        }
    };
    let said = Told::said(&told, form, cx);
    fields()
        .child(
            Input::new(&primary.read(cx).input.clone(), "Default model ID")
                .labelled()
                .description("New sessions ask the agent to confirm this model before sending. Leave blank for the agent default.")
                .disabled(off),
        )
        .child(
            Input::new(&backup.read(cx).input.clone(), "Fallback model ID")
                .labelled()
                .description("When a limit is reached, follow the account failover setting to ask first or switch automatically.")
                .disabled(off),
        )
        .child(Textarea::new(&custom.read(cx).input.clone(), "Custom model IDs").labelled().description("One supported model ID per line. The agent must accept the requested model.").disabled(off))
        .child(
            Textarea::new(&labels.read(cx).input.clone(), "Model display names")
                .labelled()
                .description("Use model ID = display name for built-in or custom models. The agent receives the original ID.")
                .disabled(off),
        )
        .children(verdict(said, "Model preferences saved.", cx))
        .child(start(small("save", "Save model preferences", Variant::Secondary).disabled(off).on_click(save)))
        .into_any_element()
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(untagged)]
enum Launch {
    /// A command of the user's own, with where it may run.
    Local {
        label: String,
        args: Vec<String>,
        accent: String,
        projects: BTreeMap<String, bool>,
    },
    BuiltIn {
        command: Vec<String>,
        args: Vec<String>,
        mode: String,
        accent: String,
    },
}

const MODES: [(&str, &str); 8] = [
    ("inherit", "Agent default"),
    ("ask", "Ask"),
    ("default", "Default"),
    ("plan", "Plan"),
    ("code", "Code"),
    ("acceptEdits", "Accept edits"),
    ("accept-edits", "Accept edits (accept-edits)"),
    ("auto", "Auto"),
];
const AVAILABLE: [(&str, &str); 3] = [("inherit", "Use global setting"), ("true", "Enabled here"), ("false", "Disabled here")];

/// What the agent starts with: nothing for one that has no such settings.
pub fn launch(id: &str, project: Option<String>, locked: bool, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let (key, of) = (launch_key(id), id.to_string());
    let held = query::blocking(key, move |app| read::<Option<Launch>>(provider_agent_defaults(app.state(), of.clone(), None)?), cx);
    follow(&held, window, cx);
    if let Some(error) = held.error(cx).cloned() {
        return Some(alert(error).into_any_element());
    }
    let kept = (**held.data(cx)?).clone()?;
    let words = if matches!(kept, Launch::Local { .. }) { "Local agent settings" } else { "Agent defaults" };
    let (head, open) = summary("launch", words, window, cx);
    let form = open.then(|| match kept {
        Launch::Local { label, args, accent, projects } => local(id, project, locked, Local { label, args, accent, projects }, window, cx),
        Launch::BuiltIn { command, args, mode, accent } => built_in(id, locked, BuiltIn { command, args, mode, accent }, window, cx),
    });
    Some(div().child(head).children(form).into_any_element())
}

fn launch_key(id: &str) -> String {
    format!("provider-launch-options/{id}")
}

/// Saves what the agent starts with, and asks again for all that shows it.
fn save_launch(told: &Entity<Told>, id: String, value: Value, cx: &mut App) {
    let of = id.clone();
    let change = move |cx: &mut App| host::blocking(move |app| read::<Option<Launch>>(provider_save_agent_defaults(app.state(), app.state(), of, value)?), cx);
    let kept = move |kept: Option<Launch>, cx: &mut App| {
        query::set(&launch_key(&id), kept, cx);
        ["providers", &format!("provider-status/{id}"), data::VIEWS].iter().for_each(|key| query::invalidate(key, cx));
    };
    Told::save(told, change, kept, cx);
}

struct BuiltIn {
    command: Vec<String>,
    args: Vec<String>,
    mode: String,
    accent: String,
}

fn built_in(id: &str, locked: bool, kept: BuiltIn, window: &mut Window, cx: &mut App) -> AnyElement {
    let told = Told::of(window, cx);
    let saves = told.read(cx).saves;
    let off = locked || told.read(cx).busy;
    let command = lines("command", &kept.command.join("\n"), "", 2, &told, window, cx);
    let args = lines("args", &kept.args.join("\n"), "", 2, &told, window, cx);
    let accent = field("accent", &kept.accent, "#9463bd", &told, window, cx);
    let first = kept.mode;
    let mode = window.use_keyed_state(ElementId::Name(format!("mode {saves} {first}").into()), cx, |_, _| first.clone());
    let now = mode.read(cx).clone();
    let form = json!([text_of(&command, cx), text_of(&args, cx), now, text_in(&accent, cx)]).to_string();
    let save = {
        let (told, id, command, args, accent, now) = (told.clone(), id.to_string(), command.clone(), args.clone(), accent.clone(), now.clone());
        move |_: &gpui_kit::ClickEvent, _: &mut Window, cx: &mut App| {
            let value = json!({"command": arguments(&text_of(&command, cx)), "args": arguments(&text_of(&args, cx)), "mode": now, "accent": text_in(&accent, cx)});
            save_launch(&told, id.clone(), value, cx);
        }
    };
    let said = Told::said(&told, form, cx);
    let pick = choice("mode", "Starting mode", if now.is_empty() { "inherit" } else { &now }, MODES, off)
        .on_change(move |value, _, cx| put(&mode, if *value == "inherit" { String::new() } else { value.to_string() }, cx));
    fields()
        .child(
            Textarea::new(&command.read(cx).input.clone(), "Agent command")
                .labelled()
                .description("Program first, then one literal argument per line. Leave empty to use the built-in command.")
                .disabled(off),
        )
        .child(
            Textarea::new(&args.read(cx).input.clone(), "Extra arguments")
                .labelled()
                .description("One argument per line, before account arguments. Keep credentials in the environment.")
                .disabled(off),
        )
        .child(pick)
        .child(muted("New local sessions must support the chosen mode before sending the first message.", cx))
        .child(Input::new(&accent.read(cx).input.clone(), "Agent accent").labelled().disabled(off))
        .children(verdict(said, "Agent defaults saved.", cx))
        .child(start(small("save", "Save agent defaults", Variant::Primary).disabled(off).on_click(save)))
        .into_any_element()
}

struct Local {
    label: String,
    args: Vec<String>,
    accent: String,
    projects: BTreeMap<String, bool>,
}

fn local(id: &str, project: Option<String>, locked: bool, kept: Local, window: &mut Window, cx: &mut App) -> AnyElement {
    let told = Told::of(window, cx);
    let saves = told.read(cx).saves;
    let off = locked || told.read(cx).busy;
    let name = id.strip_prefix("custom:").unwrap_or(id);
    let label = field("label", &kept.label, name, &told, window, cx);
    let accent = field("accent", &kept.accent, "#9463bd", &told, window, cx);
    let args = lines("args", &kept.args.join("\n"), "", 2, &told, window, cx);
    let projects = data::projects(cx);
    follow(&projects, window, cx);
    let (picked, pick) = picked_project(project, &projects, window, cx);
    // The project whose availability is changed stays chosen until that is saved.
    let changed = window.use_keyed_state(ElementId::Name(format!("available {saves}").into()), cx, |_, _| None::<String>);
    let override_ = changed.read(cx).clone();
    let stored = picked.as_ref().and_then(|cwd| kept.projects.get(cwd)).map_or("inherit".to_string(), bool::to_string);
    let current = override_.clone().unwrap_or(stored);
    let form = json!([text_in(&label, cx), text_in(&accent, cx), text_of(&args, cx), picked, current]).to_string();
    let save = {
        let (told, id, label, accent, args) = (told.clone(), id.to_string(), label.clone(), accent.clone(), args.clone());
        let (cwd, enabled) = (picked.clone(), (current != "inherit").then_some(current == "true"));
        move |_: &gpui_kit::ClickEvent, _: &mut Window, cx: &mut App| {
            let value = json!({"label": text_in(&label, cx), "accent": text_in(&accent, cx), "args": arguments(&text_of(&args, cx)), "project": cwd, "enabled": enabled});
            save_launch(&told, id.clone(), value, cx);
        }
    };
    let said = Told::said(&told, form, cx);
    let places = pick.map(|pick| {
        let available = choice("available", "Project availability", &current, AVAILABLE, off).on_change(move |value, _, cx| put(&changed, Some(value.to_string()), cx));
        [pick("Override project", off || override_.is_some()).into_any_element(), available.into_any_element()]
    });
    fields()
        .child(Input::new(&label.read(cx).input.clone(), "Display name").labelled().disabled(off))
        .child(Input::new(&accent.read(cx).input.clone(), "Agent accent").labelled().disabled(off))
        .child(Textarea::new(&args.read(cx).input.clone(), "Extra arguments").labelled().description("One literal argument per line. Changes apply when the next process starts.").disabled(off))
        .children(projects.error(cx).cloned().map(alert))
        .children(places.into_iter().flatten())
        .children(verdict(said, "Local settings saved.", cx))
        .child(start(small("save", "Save local settings", Variant::Secondary).disabled(off).on_click(save)))
        .into_any_element()
}

/// The project a part of the page is about, `first` until another is picked, and the select that picks it.
pub fn picked_project(
    first: Option<String>,
    projects: &query::Held<Vec<ade_host::projects::ProjectEntry>>,
    window: &mut Window,
    cx: &mut App,
) -> (Option<String>, Option<impl FnOnce(&'static str, bool) -> Select + use<>>) {
    let picked = window.use_keyed_state("project", cx, |_, _| first);
    let rows: Vec<(String, String)> = projects.data(cx).map(|rows| rows.iter().map(|row| (row.path.clone(), format!("{} · {}", row.name, row.path))).collect()).unwrap_or_default();
    let chosen = picked.read(cx).as_ref().filter(|path| rows.iter().any(|row| row.0 == **path)).cloned().or_else(|| rows.first().map(|row| row.0.clone()));
    let select = chosen.clone().map(|cwd| {
        move |name: &'static str, off: bool| {
            Select::new("project", name, cwd)
                .labelled()
                .options(rows.into_iter().map(|(path, label)| Choice::new(path, label)))
                .disabled(off)
                .max_w_full()
                .on_change(move |value, _, cx| put(&picked, Some(value.to_string()), cx))
        }
    });
    (chosen, select)
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Profile {
    binary_path: String,
    custom_models: Vec<String>,
    home_path: String,
    shadow_home_path: String,
    launch_args: Vec<String>,
    preset: String,
    auto_compact_window: Option<u32>,
    idle_compaction: String,
    detect_chrome: bool,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
struct Shown {
    profile: Profile,
    problem: Option<String>,
}

const PRESETS: [(&str, &str); 3] = [("default", "Claude default"), ("openrouter", "OpenRouter"), ("local", "Local router (127.0.0.1:3456)")];
const CHROME: [(&str, &str); 2] = [("manual", "Use Claude settings"), ("detect", "Detect installed extension")];
const IDLE: [(&str, &str); 3] = [("onReturn", "When you return"), ("beforeCacheExpires", "Before the cache expires (beta)"), ("off", "Never")];

fn program(id: &str) -> &'static str {
    match id {
        "muse" => "muse",
        "fx" => "fx",
        "kiro" => "kiro-cli",
        "pi" => "pi",
        "codex" => "codex",
        _ => "claude-agent-acp",
    }
}

/// Where one account of an agent runs from and with what. `launch_locked` leaves only what does not move it.
pub fn profile(id: &str, account: &str, locked: bool, launch_locked: bool, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let key = format!("provider-profile/{id}/{account}");
    let of = (id.to_string(), account.to_string());
    let held = query::blocking(key.clone(), move |app| read::<Shown>(provider_profile(app.state(), of.0.clone(), of.1.clone())?), cx);
    follow(&held, window, cx);
    if let Some(error) = held.error(cx).cloned() {
        return Some(alert(error).into_any_element());
    }
    let Shown { profile: kept, problem } = (**held.data(cx)?).clone();
    let told = Told::of(window, cx);
    let off = locked || told.read(cx).busy;
    let fixed = off || launch_locked;
    let saves = told.read(cx).saves;
    // The choices alone change this copy: the fields have their own texts.
    let edited = window.use_keyed_state(ElementId::Name(format!("profile {saves} {}", json!(kept)).into()), cx, |_, _| kept.clone());
    let now = edited.read(cx).clone();
    let window_text = kept.auto_compact_window.map(|tokens| tokens.to_string()).unwrap_or_default();
    let binary = field("binary", &kept.binary_path, program(id), &told, window, cx);
    let home = field("home", &kept.home_path, "", &told, window, cx);
    let shadow = field("shadow", &kept.shadow_home_path, "", &told, window, cx);
    let compact = field("compact", &window_text, "", &told, window, cx);
    let custom = lines("custom", &kept.custom_models.join("\n"), "", 3, &told, window, cx);
    let args = lines("args", &kept.launch_args.join("\n"), "", 2, &told, window, cx);
    let texts = [text_in(&binary, cx), text_in(&home, cx), text_in(&shadow, cx), text_in(&compact, cx), text_of(&custom, cx), text_of(&args, cx)];
    let form = json!([texts, now]).to_string();
    let save = {
        let (told, id, account, now) = (told.clone(), id.to_string(), account.to_string(), now.clone());
        move |_: &gpui_kit::ClickEvent, _: &mut Window, cx: &mut App| {
            let [binary, home, shadow, compact, custom, args] = texts.clone();
            let Ok(tokens) = tokens(&compact) else { return Told::refuse(&told, "Choose 100,000 to 1,000,000 tokens.", cx) };
            let value =
                Profile { binary_path: binary, home_path: home, shadow_home_path: shadow, auto_compact_window: tokens, custom_models: names(&custom), launch_args: arguments(&args), ..now.clone() };
            let (key, of, status) = (key.clone(), (id.clone(), account.clone()), format!("provider-status/{id}/{account}"));
            let change = move |cx: &mut App| host::blocking(move |app| read::<Shown>(provider_save_profile(app.state(), app.state(), of.0, of.1, json!(value))?), cx);
            let kept = move |shown: Shown, cx: &mut App| {
                query::set(&key, shown, cx);
                query::invalidate("providers", cx);
                query::invalidate(&status, cx);
            };
            Told::save(&told, change, kept, cx);
        }
    };
    let said = Told::said(&told, form, cx).filter(|said| said.is_err() || problem.is_none()).or_else(|| problem.map(|problem| Err(SharedString::from(problem))));
    let pick = |id: &'static str, name: &'static str, now: &str, options: Vec<(&'static str, &'static str)>, off: bool, change: fn(&mut Profile, &str)| {
        let edited = edited.clone();
        choice(id, name, now, options, off).on_change(move |value, _, cx| {
            edited.update(cx, |edited, cx| {
                change(edited, value);
                cx.notify();
            })
        })
    };
    let mut rows = vec![Input::new(&binary.read(cx).input.clone(), "Binary path").labelled().disabled(fixed).into_any_element()];
    if id == "muse" {
        let models = Textarea::new(&custom.read(cx).input.clone(), "Custom models").labelled().description("One Muse model ID per line. Refresh after saving.").disabled(off);
        rows.push(models.into_any_element());
    }
    if !matches!(id, "muse" | "kiro" | "fx") {
        let name = match id {
            "pi" => "PI_CODING_AGENT_DIR path",
            "codex" => "CODEX_HOME path",
            _ => "CLAUDE_CONFIG_DIR path",
        };
        rows.push(Input::new(&home.read(cx).input.clone(), name).labelled().disabled(fixed).into_any_element());
        match id {
            "pi" => rows.push(muted("Pair --provider with --model. Use --no-approve to keep project extensions disabled. The app manages Pi session and RPC flags.", cx).into_any_element()),
            "codex" => rows.push(
                Input::new(&shadow.read(cx).input.clone(), "Shadow home path")
                    .labelled()
                    .description("To share history, use the same CODEX_HOME path and a different shadow home for each account.")
                    .disabled(fixed)
                    .into_any_element(),
            ),
            _ => {
                let preset = if now.preset.is_empty() { "default" } else { &now.preset };
                let idle = if now.idle_compaction.is_empty() { "onReturn" } else { &now.idle_compaction };
                rows.extend([
                    pick("preset", "Router preset", preset, PRESETS.to_vec(), fixed, |profile, value| profile.preset = if value == "default" { String::new() } else { value.into() }).into_any_element(),
                    muted("Use a separate configuration directory for each router. Router presets clear inherited Claude credentials.", cx).into_any_element(),
                    Input::new(&compact.read(cx).input.clone(), "Auto-compact after")
                        .labelled()
                        .description("100,000 to 1,000,000 tokens. Leave empty for the provider default.")
                        .disabled(off)
                        .into_any_element(),
                    pick("chrome", "Claude in Chrome", if now.detect_chrome { "detect" } else { "manual" }, CHROME.to_vec(), fixed, |profile, value| profile.detect_chrome = value == "detect").into_any_element(),
                    muted("Detection lets Claude request access to your signed-in browser when its extension is installed. Use --chrome or --no-chrome below to override detection. Claude policies still apply.", cx)
                        .into_any_element(),
                    muted("To show task progress, set CLAUDE_CODE_ENABLE_TODO_TOOLS to 1 in Environment.", cx).into_any_element(),
                    pick("idle", "Compact idle threads", idle, IDLE.to_vec(), off, |profile, value| profile.idle_compaction = value.into()).into_any_element(),
                    muted("For long threads over 200,000 tokens. Automatic compaction requires a running Claude ACP bridge with idle compaction support and a one-hour cache. Changes apply on the next launch.", cx)
                        .into_any_element(),
                ]);
            }
        }
        let launch = Textarea::new(&args.read(cx).input.clone(), "Launch arguments").labelled().description("One literal argument per line. Keep credentials in the provider.").disabled(fixed);
        rows.push(launch.into_any_element());
    }
    // The name stands in the line over the fields, as a fieldset has its legend.
    let legend =
        div().flex().items_center().child(title(format!("Manual configuration · {}", if account.is_empty() { "Default" } else { account }))).child(div().h(px(1.)).flex_1().bg(look(cx).border));
    let form = fields().children(rows).children(verdict(said, "Saved. New launches use this profile.", cx)).child(start(small("save", "Save profile", Variant::Primary).disabled(off).on_click(save)));
    Some(div().flex().flex_col().min_w_0().child(legend).child(form).into_any_element())
}

/// The tokens after which a conversation is compacted; none for an empty field.
fn tokens(text: &str) -> Result<Option<u32>, ()> {
    match text.trim() {
        "" => Ok(None),
        text => text.parse().ok().filter(|tokens| (100_000..=1_000_000).contains(tokens)).map(Some).ok_or(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_has_one_name() {
        let names = named(" gpt-5 = Five \n\n o3=Three = 3\n").unwrap();
        assert_eq!(aliases(&names), "gpt-5 = Five\no3 = Three = 3");
        assert!(["gpt-5", "= Five", "gpt-5 =", "a = 1\na = 2"].iter().all(|text| named(text).is_err()));
    }

    #[test]
    fn what_an_agent_starts_with_is_told_apart() {
        let own = read::<Option<Launch>>(json!({"local": true, "label": "", "accent": "", "args": [], "projects": {"/p": true}})).unwrap();
        assert!(matches!(own, Some(Launch::Local { .. })));
        let built = read::<Option<Launch>>(json!({"command": [], "args": [], "mode": "", "accent": ""})).unwrap();
        assert!(matches!(built, Some(Launch::BuiltIn { .. })));
        assert_eq!(read::<Option<Launch>>(Value::Null).unwrap(), None);
    }

    #[test]
    fn the_window_of_compaction_has_its_bounds() {
        assert_eq!(tokens(" "), Ok(None));
        assert_eq!(tokens("200000"), Ok(Some(200_000)));
        assert!(["99999", "1000001", "many"].iter().all(|text| tokens(text).is_err()));
    }
}
