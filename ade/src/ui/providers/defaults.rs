//! What new sessions of the Agent CLI start with (`agent-defaults.tsx`): their model and generation on the providers
//! page, permissions and the sandbox among the tools, the effort in the chat's settings.

use std::rc::Rc;

use ade_host::tool_settings::RoutingEdit;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Focusable as _, Pixels, SharedString, Task, Window, deferred, div, px};
use serde_json::Value;

use super::parts::{failed, keys};
use crate::i18n::{tr, tr_with};
use crate::look::{look, radius, text};
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::input::Input;
use crate::ui::kit::select::{Choice, Select};
use crate::ui::kit::switch::Switch;
use crate::ui::settings::forms::{Confirm, Draft, Submit, confirm};
use crate::ui::settings::layout::{Combo, Group, Row, Section, follow};
use crate::ui::settings::limits::{self, routing, saving};
use crate::ui::settings::{behavior, policy};

/// How wide a field of a row is, as wide as a browser draws one of 20 letters.
const FIELD: Pixels = px(182.);

const PART: &str = "agent-defaults";
const LEVELS: [&str; 7] = ["off", "minimal", "low", "medium", "high", "xhigh", "max"];
const MODES: [&str; 4] = ["ask", "accept edits", "auto", "full access"];
const RULES: [&str; 3] = ["deny", "ask", "allow"];
const ISOLATIONS: [(&str, &str); 3] = [("off", "Off"), ("workspace-write", "Write in the project only"), ("read-only", "Read only")];

fn save(change: RoutingEdit, cx: &mut App) -> Task<Result<(), String>> {
    if saving(PART, cx).read(cx).busy {
        return Task::ready(Err(String::new()));
    }
    limits::save(PART, change, |_| {}, cx)
}

fn set(key: &str, value: impl Into<String>, cx: &mut App) {
    save(RoutingEdit::Preference { key: key.into(), value: value.into() }, cx).detach();
}

fn word<'a>(data: &'a Value, field: &str) -> &'a str {
    data[field].as_str().unwrap_or_default()
}

fn words(data: &Value) -> Vec<String> {
    data.as_array().into_iter().flatten().filter_map(|word| Some(word.as_str()?.to_string())).collect()
}

/// The effort a session really gets: the highest its model has that is not over the one asked for.
fn effective(efforts: &[String], asked: &str) -> String {
    let place = |level: &str| LEVELS.iter().position(|known| *known == level);
    efforts.iter().rfind(|effort| place(effort) <= place(asked)).or(efforts.first()).cloned().unwrap_or_default()
}

struct Page<'a> {
    data: &'a Value,
    disabled: bool,
}

impl Page<'_> {
    #[allow(clippy::too_many_arguments)]
    fn choice(
        &self,
        title: &'static str,
        about: impl Into<SharedString>,
        now: &str,
        choices: &[&'static str],
        available: &[String],
        disabled: bool,
        choose: impl Fn(&str, &mut Window, &mut App) + 'static,
    ) -> AnyElement {
        let options = choices.iter().map(|choice| Choice::new(*choice, *choice).disabled(!available.is_empty() && !available.iter().any(|known| known == choice)));
        let select = Select::new("select", title, now.to_string()).options(options).disabled(self.disabled || disabled).on_change(move |value, window, cx| choose(value, window, cx));
        Row::new(title).description(about).control(Combo(select)).into_any_element()
    }

    /// A model by its id, with the known ones that match offered under the field.
    fn model(&self, field: &'static str, title: &'static str, about: &'static str, window: &mut Window, cx: &mut App) -> AnyElement {
        let pinned = if field == "model" { word(self.data, "default_model") } else { "" };
        let stored = if pinned.is_empty() { word(self.data, field) } else { pinned }.to_string();
        let disabled = self.disabled || !pinned.is_empty();
        let known = if field == "image_model" { Vec::new() } else { ids(&words(&self.data["models"])) };
        let control = window.with_id(field, |window| {
            let draft = Draft::of("model", &stored, "Automatic", window, cx);
            let typed = Draft::text(&draft, cx).trim().to_string();
            let able = !disabled && typed != stored && !(field == "model" && typed.is_empty());
            let submit = move |value: &str, cx: &mut App| set(field, value.trim(), cx);
            Draft::on_submit(&draft, able.then(|| Rc::new(move |typed: String, _: &mut Window, cx: &mut App| submit(&typed, cx)) as Submit), cx);
            let offers = offers(&draft, &typed, &known, window, cx);
            let input = Input::new(&draft.read(cx).input.clone(), title).disabled(disabled).w_full();
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(div().relative().min_w_0().w(FIELD).child(input).children(offers))
                .child(Button::new("save").variant(Variant::Secondary).size_of(Size::Sm).label("Save").name(format!("Save {title}")).disabled(!able).on_click(move |_, _, cx| submit(&typed, cx)))
        });
        Row::new(title).description(if pinned.is_empty() { about } else { "Pinned by default_model in your CLI settings." }).child(control).into_any_element()
    }

    fn generation(&self, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
        let threads = Switch::new("switch", self.data["message_threads"] == true)
            .name("Message threads")
            .disabled(self.disabled)
            .on_change(|enabled, _, cx| save(RoutingEdit::MessageThreads { enabled }, cx).detach());
        let speed = "Faster tiers cost more. Anthropic uses fast for both faster tiers. Unsupported models keep standard speed.";
        let cache = "Anthropic charges more for one-hour writes and keeps the cache through longer breaks.";
        vec![
            self.model("model", "Default model", "A trusted project can override the model for its sessions.", window, cx),
            self.model("small_model", "Small model", "Leave empty for the provider’s small model, used for titles, video descriptions and compaction.", window, cx),
            self.model("image_model", "Image model", "ImageGenerate uses your ChatGPT login. Leave empty for gpt-image-2.", window, cx),
            self.choice("Generation speed", speed, word(self.data, "speed"), &["standard", "fast", "ultrafast"], &[], false, |value, _, cx| set("speed", value, cx)),
            self.choice("Prompt cache lifetime", cache, word(self.data, "cache_ttl"), &["5m", "1h"], &[], false, |value, _, cx| set("cache_ttl", value, cx)),
            Row::new("Message threads")
                .description("Anthropic keeps the conversation and receives only new messages. Headroom and ANTHROPIC_BASE_URL disable this.")
                .control(threads)
                .into_any_element(),
        ]
    }

    fn effort(&self) -> AnyElement {
        let (pinned, model) = (word(self.data, "default_thinking"), word(self.data, "default_model"));
        let model = if model.is_empty() { word(self.data, "model") } else { model };
        let about = format!("{}Available levels depend on {model}.", if pinned.is_empty() { "" } else { "Pinned by default_thinking. " });
        let efforts = words(&self.data["efforts"]);
        let now = effective(&efforts, if pinned.is_empty() { word(self.data, "thinking") } else { pinned });
        self.choice("Thinking", about, &now, &LEVELS, &efforts, !pinned.is_empty(), |value, _, cx| set("thinking", value, cx))
    }

    fn permissions(&self, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
        let about = "Ask before tool calls, accept workspace edits, use an automatic reviewer or run without approval. Projects cannot change this mode.";
        let mode = self.choice("Permission mode", about, word(self.data, "permission_mode"), &MODES, &[], false, |value, window, cx| {
            if value != "full access" {
                return set("permission_mode", value, cx);
            }
            let ask = Confirm {
                title: "Allow full access?".into(),
                description: "New Agent CLI sessions can run commands and edit files without asking. Deny rules still apply.".into(),
                button: "Allow full access".into(),
                danger: true,
            };
            confirm(ask, |_, cx| save(RoutingEdit::Preference { key: "permission_mode".into(), value: "full access".into() }, cx), window, cx);
        });
        let mut rows = vec![mode, self.model("reviewer_model", "Reviewer model", "Auto mode uses the small model when this is empty.", window, cx), self.rules(window, cx)];
        rows.extend(self.sandbox(window, cx));
        rows
    }

    fn rules(&self, window: &mut Window, cx: &mut App) -> AnyElement {
        let group = window.use_keyed_state("rule group", cx, |_, _| "deny".to_string());
        let draft = Draft::of("rule", "", "Bash(cargo test*)", window, cx);
        let (mono, quiet, disabled) = (look(cx).mono.clone(), look(cx).text_secondary, self.disabled);
        let mut known = Vec::new();
        for of in RULES {
            for (at, rule) in words(&self.data["rules"][of]).into_iter().enumerate() {
                let taken = rule.clone();
                let remove = Button::new("remove").variant(Variant::Ghost).size_of(Size::Sm).label("Remove").name(format!("Remove {of} {rule}")).disabled(disabled).on_click(move |_, window, cx| {
                    let ask = Confirm { title: format!("Remove {of} rule?").into(), description: taken.clone().into(), button: "Remove rule".into(), danger: true };
                    let rule = taken.clone();
                    confirm(ask, move |_, cx| save(RoutingEdit::Rule { group: of.into(), rule: rule.clone(), remove: true }, cx), window, cx);
                });
                let line = text(div(), 400, 14., 20.)
                    .id(SharedString::from(format!("{of}{at}")))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(div().text_color(quiet).child(of))
                    .child(div().min_w_0().flex_1().font(mono.clone()).child(rule))
                    .child(remove);
                known.push(line);
            }
        }
        let (now, typed) = (group.read(cx).clone(), Draft::text(&draft, cx));
        let choose = Select::new("rule action", "Rule action", now.clone())
            .options(RULES.map(|of| Choice::new(of, of)))
            .disabled(disabled)
            .on_change(move |value, _, cx| super::parts::put(&group, value.to_string(), cx));
        let add = Button::new("add rule").variant(Variant::Secondary).size_of(Size::Sm).label(format!("Add {now} rule")).disabled(disabled || typed.trim().is_empty());
        let (input, held) = (draft.read(cx).input.clone(), draft.clone());
        let add = add.on_click(move |_, window, cx| {
            let kept = save(RoutingEdit::Rule { group: now.clone(), rule: typed.trim().into(), remove: false }, cx);
            emptied(kept, &held, typed.clone(), window, cx);
        });
        let form = div().flex().flex_wrap().items_center().gap(px(8.)).child(choose).child(Input::new(&input, "Tool rule").disabled(disabled).w(FIELD)).child(add);
        let hidden = (self.data["hidden_rules"] == true).then(|| text(div(), 400, 14., 20.).child("Some rules contain private values. Edit those in the CLI settings file."));
        let about = "Deny takes priority in every mode. Ask overrides saved approvals in ask and auto modes. Allow never covers combined shell commands, substitutions or redirects.";
        Row::new("Permission rules").description(about).child(div().flex().flex_col().gap(px(8.)).children(known).children(hidden).child(form)).into_any_element()
    }

    /// The CLI's `/sandbox`: the operating system keeps the agent's shell commands inside.
    fn sandbox(&self, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
        let (own, disabled) = (&self.data["sandbox"], self.disabled);
        let (mode, supported) = (word(own, "mode").to_string(), own["supported"] == true);
        let on = mode != "off";
        let about = if supported {
            "macOS Seatbelt or bubblewrap on Linux limits what shell commands can write. The project's .git stays read-only. Without a working sandbox the commands are refused."
        } else {
            "Not available on Windows. While a mode is on, the agent's shell commands are refused."
        };
        let title = tr("Shell sandbox", cx);
        let options = ISOLATIONS.map(|(value, label)| Choice::new(value, tr(label, cx)).disabled(!supported && value != "off"));
        let select = Select::new("select", title.clone(), mode.clone()).options(options).disabled(disabled || (!supported && !on));
        let select = select.on_change(|mode, _, cx| save(RoutingEdit::Sandbox { mode: Some(mode.to_string()), network: None }, cx).detach());
        let mut rows = vec![Row::new(title).description(tr(about, cx)).control(Combo(select)).into_any_element()];
        let title = tr("Network in the sandbox", cx);
        let switch = Switch::new("switch", own["network"] == true).name(title.clone()).disabled(disabled || !on);
        let switch = switch.on_change(|network, _, cx| save(RoutingEdit::Sandbox { mode: None, network: Some(network) }, cx).detach());
        let about = "Opens or blocks every host. Blocked commands cannot download packages or call any server.";
        rows.push(Row::new(title).description(tr(about, cx)).control(switch).into_any_element());
        if mode == "workspace-write" {
            rows.push(self.folders(&words(&own["allow_write"]), window, cx));
        }
        rows
    }

    fn folders(&self, folders: &[String], window: &mut Window, cx: &mut App) -> AnyElement {
        let (mono, disabled) = (look(cx).mono.clone(), self.disabled);
        let known: Vec<_> = folders
            .iter()
            .map(|path| {
                let (says, path) = (tr_with("Remove {path}", &[("path", path)], cx), path.clone());
                let line = text(div(), 400, 14., 20.).id(SharedString::from(path.clone())).flex().items_center().gap(px(8.)).child(div().min_w_0().flex_1().font(mono.clone()).child(path.clone()));
                let remove = Button::new("remove").variant(Variant::Ghost).size_of(Size::Sm).label(tr("Remove", cx)).name(says).disabled(disabled);
                line.child(remove.on_click(move |_, _, cx| save(RoutingEdit::SandboxPath { path: path.clone(), remove: true }, cx).detach()))
            })
            .collect();
        let draft = Draft::of("folder", "", "~/shared", window, cx);
        let able = !disabled && !Draft::text(&draft, cx).trim().is_empty();
        let held = draft.clone();
        let add: Submit = Rc::new(move |typed, window, cx| {
            let kept = save(RoutingEdit::SandboxPath { path: typed.trim().into(), remove: false }, cx);
            emptied(kept, &held, typed.clone(), window, cx);
        });
        Draft::on_submit(&draft, able.then(|| add.clone()), cx);
        let input = Input::new(&draft.read(cx).input.clone(), tr("Folder the sandbox may write", cx)).disabled(disabled).w(FIELD);
        let button =
            Button::new("add folder").variant(Variant::Secondary).size_of(Size::Sm).label(tr("Add folder", cx)).disabled(!able).on_click(move |_, window, cx| add(Draft::text(&draft, cx), window, cx));
        let form = div().flex().items_center().gap(px(8.)).child(input).child(button);
        Row::new(tr("Other folders the sandbox may write", cx))
            .description(tr("Besides the project, the temporary folder and the Agent CLI's cache.", cx))
            .child(div().flex().flex_col().gap(px(8.)).children(known).child(form))
            .into_any_element()
    }
}

/// Empties `draft` once what it held is kept.
fn emptied(kept: Task<Result<(), String>>, draft: &gpui_kit::Entity<Draft>, sent: String, window: &mut Window, cx: &mut App) {
    let draft = draft.clone();
    window
        .spawn(cx, async move |cx| {
            if kept.await.is_ok() {
                let _ = cx.update(|window, cx| Draft::sent(&draft, &sent, window, cx));
            }
        })
        .detach();
}

/// The models' ids without their providers, each once.
fn ids(models: &[String]) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for model in models {
        let id = model.split_once('/').map_or(model.as_str(), |(_, id)| id);
        if !ids.iter().any(|known| known == id) {
            ids.push(id.into());
        }
    }
    ids
}

const OFFERED: usize = 8;

/// The known ids that have what is typed in them; one that stands there whole needs no offer.
fn matching<'a>(known: &'a [String], typed: &str) -> Vec<&'a String> {
    let typed = typed.to_lowercase();
    if typed.is_empty() || known.iter().any(|id| id.to_lowercase() == typed) {
        return Vec::new();
    }
    known.iter().filter(|id| id.to_lowercase().contains(&typed)).take(OFFERED).collect()
}

/// Takes the offer at this place of the list.
type Take = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// What the system's `<datalist>` was: ids to pick with the arrows and Enter, or the pointer, while the field is typed in.
fn offers(draft: &gpui_kit::Entity<Draft>, typed: &str, known: &[String], window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let input = draft.read(cx).input.clone();
    let focus = input.focus_handle(cx);
    let marked = window.use_keyed_state("marked", cx, |_, _| None::<usize>);
    let left = window.use_keyed_state("dismissed", cx, |_, _| None::<String>);
    let dirty = draft.read(cx).input.read(cx).value().as_ref() != "" && focus.is_focused(window) && left.read(cx).as_deref() != Some(typed);
    let found: Vec<SharedString> = if dirty { matching(known, typed).into_iter().cloned().map(Into::into).collect() } else { Vec::new() };
    let found = Rc::new(found);
    let at = marked.read(cx).filter(|at| *at < found.len());
    let take: Take = {
        let (found, input, marked) = (found.clone(), input, marked.clone());
        Rc::new(move |at, window, cx| {
            input.update(cx, |input, cx| input.set_value(found[at].clone(), window, cx));
            super::parts::put(&marked, None, cx);
        })
    };
    let (count, picks, now) = (found.len(), take.clone(), typed.to_string());
    let pressed = move |key: &gpui_kit::Keystroke, window: &mut Window, cx: &mut App| {
        if count == 0 || key.modifiers.modified() {
            return false;
        }
        match (key.key.as_str(), at) {
            ("down", _) => super::parts::put(&marked, Some(at.map_or(0, |at| (at + 1) % count)), cx),
            ("up", _) => super::parts::put(&marked, Some(at.map_or(count - 1, |at| (at + count - 1) % count)), cx),
            ("escape", _) => super::parts::put(&left, Some(now.clone()), cx),
            ("enter", Some(at)) => picks(at, window, cx),
            _ => return false,
        }
        true
    };
    keys(&focus, pressed, window, cx);
    if found.is_empty() {
        return None;
    }
    let (border, ground, over) = (look(cx).border, look(cx).surface_raised, look(cx).surface_muted);
    let rows = found.iter().enumerate().map(|(row, id)| {
        let take = take.clone();
        text(div(), 400, 14., 20.)
            .id(row)
            .role(gpui_kit::Role::ListBoxOption)
            .aria_label(id.clone())
            .aria_selected(at == Some(row))
            .rounded(radius::MD)
            .px(px(8.))
            .py(px(4.))
            .cursor_pointer()
            .hover(move |style| style.bg(over))
            .when(at == Some(row), |line| line.bg(over))
            // Before the press takes the focus from the field.
            .on_mouse_down(gpui_kit::MouseButton::Left, move |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
                take(row, window, cx);
            })
            .child(id.clone())
    });
    let list = div()
        .id("models")
        .role(gpui_kit::Role::ListBox)
        .aria_label("Models")
        .absolute()
        .top(px(36.))
        .left_0()
        .right_0()
        .occlude()
        .rounded(radius::LG)
        .border_1()
        .border_color(border)
        .bg(ground)
        .p(px(4.))
        .shadow(vec![crate::look::shadow(0.12, 4., 16., 0.)])
        .children(rows.collect::<Vec<_>>());
    Some(deferred(list).with_priority(1).into_any_element())
}

/// The sections of `area` (appearance, providers, tools, chat, general, labs).
pub fn agent_defaults(area: &'static str, locked: bool, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let held = routing(cx);
    follow(&held, window, cx);
    let Some(data) = held.data(cx).cloned().filter(|data| data["efforts"].is_array()) else { return Vec::new() };
    let now = saving(PART, cx);
    let (busy, error, managed) = (now.read(cx).busy, now.read(cx).error.clone(), data["managed"] == true);
    let page = Page { data: &data, disabled: locked || busy || managed };
    let own = match area {
        "providers" => Some(("Models and generation", page.generation(window, cx))),
        "tools" => Some(("Agent permissions", page.permissions(window, cx))),
        "chat" => Some(("Reasoning effort", vec![page.effort()])),
        _ => None,
    };
    let titled = own.is_some();
    let mut body = Vec::new();
    if let Some((title, rows)) = own {
        let about = match if managed { policy::managed_by(window, cx) } else { None } {
            Some(by) => by,
            None => div().child("Applies to new Agent CLI sessions on this device.").into_any_element(),
        };
        body.push(Section::new(tr(title, cx)).id(format!("agent-defaults-{area}")).description(about).child(Group::new().children(rows)).into_any_element());
    }
    if area != "providers" {
        body.extend(behavior::sections(area, &data, locked || busy || managed, window, cx));
    }
    if managed && !titled {
        body.extend(policy::managed_by(window, cx).map(|by| text(div(), 400, 12., 16.).child(by).into_any_element()));
    }
    if !error.is_empty() {
        body.push(failed(error, cx).into_any_element());
    }
    body
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| word.to_string()).collect()
    }

    #[test]
    fn a_session_gets_the_highest_effort_its_model_has_under_the_one_asked_for() {
        let efforts = list(&["low", "medium", "high"]);
        assert_eq!(effective(&efforts, "max"), "high");
        assert_eq!(effective(&efforts, "medium"), "medium");
        assert_eq!(effective(&efforts, "off"), "low", "none is as low");
        assert_eq!(effective(&[], "off"), "");
    }

    #[test]
    fn a_model_is_offered_once_and_not_when_it_stands_there_whole() {
        let known = ids(&list(&["openai/gpt-5", "openai-codex/gpt-5", "openrouter/meta/llama", "local"]));
        assert_eq!(known, ["gpt-5", "meta/llama", "local"]);
        assert_eq!(matching(&known, "GPT"), ["gpt-5"]);
        assert!(matching(&known, "gpt-5").is_empty() && matching(&known, "").is_empty());
    }
}
