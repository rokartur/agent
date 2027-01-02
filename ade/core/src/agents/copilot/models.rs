//! Copilot's pickers: the access mode, the models with the options each has, and the custom agents.

use serde_json::Value;

use super::text;
use crate::event::{Choice, ConfigOption};

pub(super) const AUTO: &str = "auto";
pub(super) const DEFAULT_AGENT: &str = "default";

/// What Copilot offers this account in this project.
#[derive(Clone, Default)]
pub(super) struct Catalog {
    models: Vec<Value>,
    /// What Auto can favor when it picks a model.
    tiers: Vec<Value>,
    default_tier: String,
    agents: Vec<Value>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Picked {
    /// The mode the picker shows: `access`, or `plan`.
    pub mode: String,
    /// The access the user gave the session, which a plan keeps for its end only when the agent started it.
    pub access: String,
    pub model: String,
    pub effort: String,
    pub context: String,
    pub tier: String,
    pub agent: String,
}

const MODES: [(&str, &str, &str); 5] = [
    ("plan", "Plan", "Plan first. Nothing is changed until you accept the plan."),
    ("ask", "Ask", "Asks before commands and file changes."),
    ("accept-edits", "Accept edits", "Changes files in the workspace without asking, asks before the rest."),
    ("auto", "Auto", "Copilot's own review decides what it must ask about."),
    ("full-access", "Full access", "Asks about nothing, and runs the project's own hooks and servers."),
];

impl Catalog {
    /// From `models.list` and the agents Copilot found; Auto is there even when the list could not be read.
    pub fn new(listed: &Value, agents: Vec<Value>) -> Catalog {
        let rows = |value: &Value| value.as_array().cloned().unwrap_or_default();
        // Copilot lists Fusion's higher levels as models too, but runs them as levels of Auto.
        let mut models: Vec<Value> = rows(&listed["models"]).into_iter().filter(|model| model["policy"]["state"] != "disabled" && !fusion_level(&text(&model["id"]))).collect();
        if !models.iter().any(|model| model["id"] == AUTO) {
            models.insert(0, serde_json::json!({"id": AUTO, "name": "Auto"}));
        }
        let auto = &listed["auto"];
        let tiers = rows(&auto["tiers"]).into_iter().filter(|tier| tier["status"]["pickerVisible"] != false && matches!(tier["type"].as_str(), Some("auto" | "fusion"))).collect();
        let agents = agents.into_iter().filter(|agent| agent["userInvocable"] != false && agent["id"] != DEFAULT_AGENT).collect();
        Catalog { models, tiers, default_tier: text(&auto["defaultTier"]), agents }
    }

    fn model(&self, id: &str) -> Option<&Value> {
        self.models.iter().find(|model| model["id"] == id)
    }

    pub fn model_name(&self, id: &str) -> String {
        match self.model(id) {
            Some(_) if id == AUTO && self.fusion() => "Copilot Fusion".into(),
            Some(model) => text(&model["name"]),
            None => id.into(),
        }
    }

    /// Copilot still calls the model "Auto" where it runs as Fusion, and leaves the renaming to its clients.
    fn fusion(&self) -> bool {
        self.tiers.iter().any(|tier| tier["type"] == "fusion")
    }

    /// Puts `picked` on `model`, whose own defaults replace options it does not have.
    pub fn pick_model(&self, picked: &mut Picked, model: &str) -> Result<(), String> {
        let found = self.model(model).ok_or_else(|| format!("GitHub Copilot has no model {model}."))?;
        picked.model = model.into();
        if !efforts(found).any(|effort| effort == picked.effort) {
            picked.effort = text(&found["defaultReasoningEffort"]);
        }
        let Budgets { free, .. } = budgets(found);
        picked.context = if free { "long_context" } else { "default" }.into();
        Ok(())
    }

    /// The model as `session.model.switchTo` takes it.
    pub fn switch(&self, picked: &Picked) -> Value {
        // Without a decision, a conversation too large for the new model stays on the old one.
        let mut params = serde_json::json!({"modelId": picked.model, "reasoningEffort": null, "contextTier": "default", "compactionDecision": "compact"});
        if !picked.effort.is_empty() {
            params["reasoningEffort"] = picked.effort.as_str().into();
        }
        if picked.context == "long_context" {
            params["contextTier"] = "long_context".into();
        }
        if picked.model == AUTO && !picked.tier.is_empty() {
            params["autoTier"] = picked.tier.as_str().into();
        }
        params
    }

    pub fn options(&self, picked: &Picked) -> Vec<ConfigOption> {
        let mut options = vec![option("mode", "Mode", "mode", &picked.mode, MODES.iter().map(|(value, name, description)| choice(value, name, description)).collect())];
        let mut models: Vec<Choice> = self.models.iter().map(|model| choice(&text(&model["id"]), &self.model_name(&text(&model["id"])), &notice(model))).collect();
        if !models.iter().any(|model| model.value == picked.model) {
            models.push(choice(&picked.model, &picked.model, ""));
        }
        options.push(option("model", "Model", "model", &picked.model, models));
        if let Some(model) = self.model(&picked.model) {
            let efforts: Vec<Choice> = efforts(model).map(|effort| choice(effort, effort_label(effort), "")).collect();
            if !efforts.is_empty() {
                options.push(option("effort", "Reasoning", "thought_level", &picked.effort, efforts));
            }
            let Budgets { standard, long, free } = budgets(model);
            if let (Some(standard), Some(long)) = (standard, long) {
                let choices = vec![choice("default", &tokens(standard), ""), choice("long_context", &tokens(long), if free { "" } else { "Costs more per token" })];
                options.push(option("contextWindow", "Context Window", "other", &picked.context, choices));
            }
        }
        if picked.model == AUTO {
            options.extend(self.tier_option(picked));
        }
        if !self.agents.is_empty() {
            let named = |agent: &Value| {
                let (id, name) = (text(&agent["id"]), text(&agent["displayName"]));
                choice(&id, if name.trim().is_empty() { &id } else { name.trim() }, text(&agent["description"]).trim())
            };
            let choices = std::iter::once(choice(DEFAULT_AGENT, "Default", "")).chain(self.agents.iter().map(named)).collect();
            options.push(option("agent", "Agent", "other", &picked.agent, choices));
        }
        options
    }

    fn tier_option(&self, picked: &Picked) -> Option<ConfigOption> {
        let usable: Vec<&Value> = self.tiers.iter().filter(|tier| tier["status"]["enabled"] == true).collect();
        if usable.len() < if self.fusion() { 1 } else { 2 } {
            return None;
        }
        let default = usable.iter().find(|tier| tier["id"] == self.default_tier.as_str()).unwrap_or(&usable[0]);
        let current = if picked.tier.is_empty() { text(&default["id"]) } else { picked.tier.clone() };
        let choices = usable.iter().map(|tier| choice(&text(&tier["id"]), &text(&tier["displayName"]), &text(&tier["description"]))).collect();
        Some(option("autoTier", if self.fusion() { "Effort Level" } else { "Tier" }, "other", &current, choices))
    }
}

/// Copilot runs these levels only in its experimental mode.
pub(super) fn fusion_level(id: &str) -> bool {
    id.starts_with("hydrafusion")
}

fn option(id: &str, name: &str, category: &str, current: &str, choices: Vec<Choice>) -> ConfigOption {
    ConfigOption { id: id.into(), name: name.into(), category: category.into(), current: current.into(), choices, ..Default::default() }
}

fn choice(value: &str, name: &str, description: &str) -> Choice {
    Choice { value: value.into(), name: name.into(), description: description.into(), audio_input: None }
}

fn efforts(model: &Value) -> impl Iterator<Item = &str> {
    model["supportedReasoningEfforts"].as_array().into_iter().flatten().filter_map(Value::as_str)
}

fn effort_label(effort: &str) -> &str {
    match effort {
        "none" => "None",
        "minimal" => "Minimal",
        "low" => "Low",
        "medium" => "Medium",
        "high" => "High",
        "xhigh" => "Extra High",
        "max" => "Max",
        other => other,
    }
}

/// The prompt sizes of a model, which Copilot itself measures a conversation against.
struct Budgets {
    standard: Option<u64>,
    long: Option<u64>,
    /// The long one costs the same per token.
    free: bool,
}

fn budgets(model: &Value) -> Budgets {
    let prices = &model["billing"]["tokenPrices"];
    let (standard, long) = (prices["maxPromptTokens"].as_u64(), prices["longContext"]["maxPromptTokens"].as_u64());
    if standard.zip(long).is_none_or(|(standard, long)| long <= standard) {
        return Budgets { standard: model["capabilities"]["limits"]["max_prompt_tokens"].as_u64(), long: None, free: false };
    }
    let same = |price: &str| prices["longContext"][price].is_null() || prices["longContext"][price] == prices[price];
    Budgets { standard, long, free: ["inputPrice", "outputPrice", "cacheReadPrice", "cacheWritePrice", "cacheWrite1hPrice"].into_iter().all(same) }
}

fn tokens(count: u64) -> String {
    match count {
        1_000_000.. => format!("{}M", (count as f64 / 100_000.).round() / 10.),
        _ => format!("{}K", (count as f64 / 1_000.).round()),
    }
}

/// What GitHub publishes about a model, such as how long its provider keeps data.
fn notice(model: &Value) -> String {
    let messages = ["warningMessages", "issues", "infoMessages"].into_iter().flat_map(|list| model[list].as_array().into_iter().flatten()).map(|message| &message["message"]);
    let mut texts: Vec<&str> = Vec::new();
    for text in std::iter::once(&model["warningText"]["dataRetention"]).chain(messages).filter_map(Value::as_str).map(str::trim) {
        if !text.is_empty() && !texts.contains(&text) {
            texts.push(text);
        }
    }
    texts.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn catalog() -> Catalog {
        let listed = json!({
            "models": [
                {"id": "auto", "name": "Auto"},
                {"id": "gpt", "name": "GPT", "supportedReasoningEfforts": ["low", "high"], "defaultReasoningEffort": "high",
                 "billing": {"tokenPrices": {"maxPromptTokens": 128_000, "inputPrice": 1, "longContext": {"maxPromptTokens": 1_050_000, "inputPrice": 2}}}},
                {"id": "sonnet", "name": "Sonnet", "warningText": {"dataRetention": "Kept 30 days."}, "capabilities": {"limits": {"max_prompt_tokens": 200_000}}},
                {"id": "off", "name": "Off", "policy": {"state": "disabled"}},
                {"id": "hydrafusion-max", "name": "Max"}
            ],
            "auto": {"defaultTier": "balance", "tiers": [
                {"id": "speed", "type": "auto", "displayName": "Speed", "status": {"enabled": true}},
                {"id": "balance", "type": "auto", "displayName": "Balance", "status": {"enabled": true}},
                {"id": "hidden", "type": "auto", "displayName": "Hidden", "status": {"enabled": true, "pickerVisible": false}},
                {"id": "best", "type": "auto", "displayName": "Best", "status": {"enabled": false}}
            ]}
        });
        Catalog::new(&listed, vec![json!({"id": "reviewer", "displayName": " ", "description": "Reviews"}), json!({"id": "inner", "displayName": "Inner", "userInvocable": false})])
    }

    fn values<'a>(options: &'a [ConfigOption], id: &str) -> Vec<&'a str> {
        options.iter().filter(|option| option.id == id).flat_map(|option| option.choices.iter().map(|choice| choice.value.as_str())).collect()
    }

    #[test]
    fn a_model_shows_only_the_options_it_has() {
        let catalog = catalog();
        let mut picked = Picked { mode: "ask".into(), model: AUTO.into(), agent: DEFAULT_AGENT.into(), ..Picked::default() };
        let auto = catalog.options(&picked);
        assert_eq!(values(&auto, "model"), ["auto", "gpt", "sonnet"], "a disabled model and Fusion's levels are left out");
        assert_eq!(values(&auto, "autoTier"), ["speed", "balance"]);
        assert_eq!(auto.iter().find(|option| option.id == "autoTier").unwrap().current, "balance");
        assert_eq!(values(&auto, "agent"), ["default", "reviewer"]);
        assert!(values(&auto, "effort").is_empty() && values(&auto, "contextWindow").is_empty());

        picked.effort = "xhigh".into();
        catalog.pick_model(&mut picked, "gpt").unwrap();
        let gpt = catalog.options(&picked);
        assert_eq!((picked.effort.as_str(), picked.context.as_str()), ("high", "default"), "an effort the model lacks gives way to its default");
        assert_eq!(values(&gpt, "effort"), ["low", "high"]);
        let window = gpt.iter().find(|option| option.id == "contextWindow").unwrap();
        assert_eq!(window.choices.iter().map(|choice| (choice.name.as_str(), choice.description.as_str())).collect::<Vec<_>>(), [("128K", ""), ("1.1M", "Costs more per token")]);
        assert!(values(&gpt, "autoTier").is_empty());

        catalog.pick_model(&mut picked, "sonnet").unwrap();
        assert!(values(&catalog.options(&picked), "contextWindow").is_empty());
        assert!(catalog.pick_model(&mut picked, "off").is_err());
    }

    #[test]
    fn a_switch_names_the_tier_for_auto_only_and_clears_the_old_effort() {
        let catalog = catalog();
        let mut picked = Picked { model: AUTO.into(), tier: "speed".into(), ..Picked::default() };
        assert_eq!(catalog.switch(&picked), json!({"modelId": "auto", "reasoningEffort": null, "contextTier": "default", "compactionDecision": "compact", "autoTier": "speed"}));
        catalog.pick_model(&mut picked, "gpt").unwrap();
        picked.context = "long_context".into();
        assert_eq!(catalog.switch(&picked), json!({"modelId": "gpt", "reasoningEffort": "high", "contextTier": "long_context", "compactionDecision": "compact"}));
    }

    #[test]
    fn a_plan_with_fusion_renames_auto_and_its_tiers() {
        let listed = json!({"auto": {"tiers": [{"id": "balance", "type": "fusion", "displayName": "Standard", "status": {"enabled": true}}, {"id": "hydrafusion", "type": "fusion", "displayName": "High", "status": {"enabled": false}}]}});
        let catalog = Catalog::new(&listed, Vec::new());
        let options = catalog.options(&Picked { model: AUTO.into(), ..Picked::default() });
        assert_eq!(options[1].choices[0].name, "Copilot Fusion");
        assert_eq!((options[2].name.as_str(), options[2].current.as_str()), ("Effort Level", "balance"));
    }
}
