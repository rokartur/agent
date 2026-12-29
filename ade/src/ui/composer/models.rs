//! The models and other choices of an agent as the composer's pickers show them: the order and the hidden ones of this
//! device, the last ones used, the favorites of settings.json, and the steps between them (`model-preferences.ts`,
//! `model-picker.tsx`, the rules of `composer-controls.tsx`, `composer-sources.ts`).

use std::collections::{BTreeMap, BTreeSet};

pub use ade_core::event::Choice;
use ade_core::event::ConfigOption;
use gpui_kit::App;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::menu_items::Named;
use crate::storage;

const RECENT: usize = 5;

fn preferences_key(provider: &str) -> String {
    format!("agent.providerModelPreferences.v1:{provider}")
}

fn recent_key(provider: &str) -> String {
    format!("agent.recentModels.v1:{provider}")
}

/// Which models of a provider this device leaves out of the list, and in which order the rest stands.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Preference {
    pub hidden: Vec<String>,
    pub order: Vec<String>,
}

impl Preference {
    /// What is saved, each value once; whatever is no text is left out.
    fn read(saved: Option<&Value>) -> Preference {
        let values = |key: &str| {
            let mut kept: Vec<String> = Vec::new();
            for value in saved.and_then(|saved| saved.get(key)).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
                if !kept.iter().any(|known| known == value) {
                    kept.push(value.into());
                }
            }
            kept
        };
        Preference { hidden: values("hidden"), order: values("order") }
    }
}

pub fn preference(provider: &str, cx: &App) -> Preference {
    Preference::read(storage::load(&preferences_key(provider), cx).as_ref())
}

pub fn save_preference(provider: &str, preference: &Preference, cx: &mut App) {
    storage::save(&preferences_key(provider), preference, cx);
}

/// The last models picked, newest first.
pub fn recent(provider: &str, cx: &App) -> Vec<String> {
    Preference::read(storage::load(&recent_key(provider), cx).as_ref()).order
}

fn with_recent(recent: Vec<String>, value: &str) -> Vec<String> {
    std::iter::once(value.to_string()).chain(recent.into_iter().filter(|each| each != value)).take(RECENT).collect()
}

pub fn record_model(provider: &str, value: &str, cx: &mut App) {
    #[derive(Serialize, Deserialize)]
    struct Recent {
        order: Vec<String>,
    }
    let order = with_recent(recent(provider, cx), value);
    storage::save(&recent_key(provider), &Recent { order }, cx);
}

/// The models a picker suggests: favorites first, then in the saved order. A hidden one stays while it is in use.
pub fn ordered(option: &ConfigOption, preference: &Preference, starred: &BTreeSet<String>) -> Vec<Choice> {
    let place = |value: &String| preference.order.iter().position(|known| known == value).unwrap_or(usize::MAX);
    let mut sorted = option.choices.clone();
    sorted.sort_by_key(|choice| (!starred.contains(&choice.value), place(&choice.value)));
    sorted.retain(|choice| choice.value == option.current || !preference.hidden.contains(&choice.value));
    sorted
}

/// The Favorites tab: recent models in the order they were used, then the favorites not among them.
pub fn favorite_rows(rows: &[Choice], recent: &[String], starred: &BTreeSet<String>) -> (Vec<Choice>, Vec<Choice>) {
    let used: Vec<Choice> = recent.iter().filter_map(|value| rows.iter().find(|row| row.value == *value)).cloned().collect();
    let favorites = rows.iter().filter(|row| starred.contains(&row.value) && !used.iter().any(|known| known.value == row.value)).cloned().collect();
    (used, favorites)
}

/// The provider an agent names with a model. The CLI puts it before the account and the context; other agents may give
/// only an id with a namespace.
fn owner_of(choice: &Choice) -> Option<&str> {
    let owner = choice.description.split(" · ").next().unwrap_or_default().trim();
    if !owner.is_empty() && owner.chars().all(|char| char.is_ascii_alphanumeric() || "_.-".contains(char)) {
        return Some(owner);
    }
    choice.value.split_once('/').map(|(owner, _)| owner)
}

/// Whose model a choice is: as the agent says, else by the model's name.
pub fn provider_of(choice: &Choice) -> &str {
    owner_of(choice).or_else(|| maker_of(choice)).unwrap_or("Models")
}

/// Who made a model, by its name.
pub fn maker_of(choice: &Choice) -> Option<&'static str> {
    const FAMILIES: [(&str, &str); 11] = [
        ("claude", "anthropic"),
        ("gpt", "openai"),
        ("codex", "openai"),
        ("gemini", "google"),
        ("grok", "xai"),
        ("deepseek", "deepseek"),
        ("qwen", "qwen"),
        ("kimi", "kimi"),
        ("mistral", "mistral"),
        ("devstral", "mistral"),
        ("codestral", "mistral"),
    ];
    let name = format!("{} {}", choice.value, choice.name).to_lowercase();
    FAMILIES.iter().find(|(family, _)| name.contains(family)).map(|(_, maker)| *maker)
}

/// What a choice is called. Agents give the levels of effort and the modes as they are in their settings.
pub fn label(choice: &Choice) -> &str {
    match if choice.name.is_empty() { choice.value.as_str() } else { &choice.name } {
        "off" => "Off",
        "none" => "None",
        "minimal" => "Minimal",
        "low" => "Low",
        "medium" => "Medium",
        "high" => "High",
        "xhigh" => "Extra High",
        "max" => "Max",
        "ultra" => "Ultra",
        "persistent" => "Persistent",
        "ask" => "Ask",
        "accept edits" => "Accept edits",
        "auto" => "Auto",
        "plan" => "Plan",
        "full access" => "Full access",
        name => name,
    }
}

/// The program an agent runs, without its folder.
pub fn program_of(command: &[String]) -> &str {
    let name = command.first().and_then(|first| first.rsplit(['\\', '/']).next()).unwrap_or_default();
    if name.len() > 4 && name.is_char_boundary(name.len() - 4) && name[name.len() - 4..].eq_ignore_ascii_case(".exe") { &name[..name.len() - 4] } else { name }
}

/// An agent of this computer: its name and command line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Harness {
    pub name: String,
    pub command: Vec<String>,
}

/// What the agent picker offers. Every thread runs on Agent, so there is nothing to pick; one another agent began keeps
/// it and can move to Agent.
pub fn harness_choices(agents: &[Harness], agent: &[String]) -> Vec<Harness> {
    let program = program_of(agent);
    if program.is_empty() || program == "agent" {
        return Vec::new();
    }
    let own = agents.iter().find(|known| known.command == agent).cloned().unwrap_or_else(|| Harness { name: program.into(), command: agent.to_vec() });
    vec![own, Harness { name: "Agent".into(), command: vec!["agent".into(), "serve".into()] }]
}

/// The name a thread's model choices are kept under.
pub fn provider_name(agents: &[Harness], agent: &[String]) -> String {
    let program = program_of(agent);
    let known = agents.iter().find(|known| known.command == agent).map(|known| known.name.clone());
    known.unwrap_or_else(|| if program.is_empty() || program == "agent" { "Agent" } else { program }.into())
}

/// The choice after the current one, or before it, around the end. None for a picker with one choice.
pub fn step(choices: &[Choice], current: &str, forward: bool) -> Option<Choice> {
    let count = choices.len();
    if count < 2 {
        return None;
    }
    let next = match (choices.iter().position(|choice| choice.value == current), forward) {
        (Some(at), true) => (at + 1) % count,
        (Some(at), false) => (at + count - 1) % count,
        (None, true) => 0,
        (None, false) => count - 1,
    };
    choices.get(next).cloned()
}

pub fn effort_of(config: &[ConfigOption]) -> Option<&ConfigOption> {
    config.iter().find(|option| option.category == "thought_level")
}

/// How many of the five bars stand for `value`; none for one the picker does not offer.
pub fn effort_bars(choices: &[Choice], value: &str) -> Option<usize> {
    let off = |value: &str| ["off", "none", "disabled"].iter().any(|name| name.eq_ignore_ascii_case(value));
    let at = choices.iter().position(|choice| choice.value == value)?;
    if off(value) {
        return Some(0);
    }
    let first = usize::from(off(&choices[0].value));
    let count = (choices.len() - first).max(1);
    Some((((at + 1 - first) * 5) as f32 / count as f32).round().clamp(1., 5.) as usize)
}

/// The models `@` offers in a message, as `model:account` where an account serves them.
pub fn mentions(config: &[ConfigOption], agent: &[String]) -> Vec<Named> {
    let program = program_of(agent).to_lowercase();
    let mut models = BTreeMap::new();
    let mut order = Vec::new();
    for choice in config.iter().filter(|option| option.category == "model").flat_map(|option| &option.choices) {
        let instance = owner_of(choice).unwrap_or(if program == "opencode" { "opencode" } else { "" });
        let slug = choice.value.strip_prefix(instance).and_then(|rest| rest.strip_prefix('/')).filter(|_| !instance.is_empty()).unwrap_or(&choice.value);
        let id = if instance.is_empty() || slug.contains(':') { slug.to_string() } else { format!("{slug}:{instance}") };
        if id.is_empty() || id.contains(|char: char| char.is_whitespace() || char == '@') {
            continue;
        }
        if models.insert(id.clone(), label(choice).to_string()).is_none() {
            order.push(id);
        }
    }
    order.into_iter().map(|id| Named { label: models[&id].clone(), id, more: Default::default() }).collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn choice(value: &str, description: &str) -> Choice {
        Choice { value: value.into(), name: String::new(), description: description.into(), audio_input: None }
    }

    fn option(category: &str, current: &str, values: &[&str]) -> ConfigOption {
        ConfigOption {
            id: category.into(),
            name: category.into(),
            category: category.into(),
            current: current.into(),
            choices: values.iter().map(|value| choice(value, "")).collect(),
            ..Default::default()
        }
    }

    fn values(rows: &[Choice]) -> Vec<&str> {
        rows.iter().map(|row| row.value.as_str()).collect()
    }

    #[test]
    fn a_damaged_preference_is_empty_and_a_double_counts_once() {
        assert_eq!(Preference::read(Some(&json!({ "hidden": ["a", 1, "a"], "order": "b" }))), Preference { hidden: vec!["a".into()], order: vec![] });
        assert_eq!(Preference::read(None), Preference::default());
    }

    #[test]
    fn favorites_come_first_and_a_hidden_model_stays_while_in_use() {
        let models = option("model", "c", &["a", "b", "c", "d"]);
        let preference = Preference { hidden: vec!["a".into(), "c".into()], order: vec!["d".into(), "b".into()] };
        assert_eq!(values(&ordered(&models, &preference, &BTreeSet::from(["c".into()]))), ["c", "d", "b"]);
        let (recent, favorites) = favorite_rows(&models.choices, &["d".into(), "x".into(), "a".into()], &BTreeSet::from(["a".into(), "b".into()]));
        assert_eq!((values(&recent), values(&favorites)), (vec!["d", "a"], vec!["b"]));
        assert_eq!(with_recent(["a", "b", "c", "d", "e"].map(String::from).to_vec(), "c"), ["c", "a", "b", "d", "e"]);
        assert_eq!(with_recent(["a", "b", "c", "d", "e"].map(String::from).to_vec(), "z"), ["z", "a", "b", "c", "d"]);
    }

    #[test]
    fn a_model_names_its_provider_first_in_its_description() {
        assert_eq!(provider_of(&choice("gpt", "codex · Work · 400K")), "codex");
        assert_eq!(provider_of(&choice("xai/grok", "Fast and small")), "xai");
        assert_eq!(provider_of(&choice("composer-2", "Fast and small")), "Models");
        assert_eq!(provider_of(&choice("gpt-6-sol", "")), "openai");
        assert_eq!(provider_of(&Choice { name: "Claude Opus 5.6".into(), ..choice("opus", "The strongest one") }), "anthropic");
    }

    #[test]
    fn a_level_is_written_out() {
        assert_eq!(["xhigh", "ultra", "gpt-6-sol"].map(|value| label(&choice(value, "")).to_string()), ["Extra High", "Ultra", "gpt-6-sol"]);
    }

    #[test]
    fn only_a_thread_of_another_agent_can_change_it() {
        let command = |line: &str| line.split(' ').map(String::from).collect::<Vec<_>>();
        assert!(harness_choices(&[], &command("/bin/agent serve")).is_empty());
        assert!(harness_choices(&[], &command("C:\\bin\\agent.exe serve")).is_empty());
        let known = [Harness { name: "OpenCode".into(), command: command("opencode acp") }];
        let names = |agent: &str| harness_choices(&known, &command(agent)).into_iter().map(|harness| harness.name).collect::<Vec<_>>();
        assert_eq!(names("opencode acp"), ["OpenCode", "Agent"]);
        assert_eq!(names("/x/gemini --acp"), ["gemini", "Agent"]);
        assert_eq!(provider_name(&known, &command("opencode acp")), "OpenCode");
        assert_eq!(provider_name(&known, &command("agent serve")), "Agent");
    }

    #[test]
    fn a_step_goes_around_the_end() {
        let efforts = option("thought_level", "high", &["low", "medium", "high"]).choices;
        let next = |current: &str, forward: bool| step(&efforts, current, forward).unwrap().value;
        assert_eq!([next("high", true), next("low", false), next("low", true), next("gone", true)], ["low", "high", "medium", "low"]);
        assert_eq!(step(&efforts[..1], "low", true), None);
    }

    #[test]
    fn five_bars_stand_for_any_number_of_levels() {
        let bars = |values: &[&str], value: &str| effort_bars(&option("thought_level", "", values).choices, value);
        assert_eq!([bars(&["off", "low", "high"], "off"), bars(&["off", "low", "high"], "high")], [Some(0), Some(5)]);
        assert_eq!([bars(&["low", "medium", "high"], "low"), bars(&["low", "medium", "high"], "medium")], [Some(2), Some(3)]);
        assert_eq!(bars(&["low"], "gone"), None);
    }

    #[test]
    fn a_mentioned_model_carries_its_account() {
        let mut config = vec![option("model", "", &["gpt-5", "xai/grok", "a b", "c:own"])];
        config[0].choices[0].description = "codex · Work".into();
        let ids = |agent: &str| mentions(&config, &[agent.to_string()]).into_iter().map(|model| model.id).collect::<Vec<_>>();
        assert_eq!(ids("agent"), ["gpt-5:codex", "grok:xai", "c:own"]);
        assert_eq!(ids("opencode"), ["gpt-5:codex", "grok:xai", "c:own"]);
    }
}
