//! Device-local model preferences. Names are presentation only. Protocol requests
//! always use the provider's id and the model picker from the current session.
use super::{RunPath, catalog, config};
use ade_core::{
    event::{Choice, ConfigOption, Event, Record},
    store::Store,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Preferences {
    pub default_model: String,
    pub fallback_model: String,
    pub custom_models: Vec<String>,
    names: BTreeMap<String, String>,
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 160 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-/:@".contains(&b)) && ade_core::log::redact(id) == id
}

impl Preferences {
    fn validate(&self) -> Result<(), String> {
        if self.custom_models.len() > 128 || self.names.len() > 256 || self.custom_models.iter().collect::<BTreeSet<_>>().len() != self.custom_models.len() {
            return Err("Choose up to 128 distinct custom models and 256 display names.".into());
        }
        if self.custom_models.iter().chain(self.names.keys()).any(|key| !valid_id(key))
            || [&self.default_model, &self.fallback_model].iter().any(|id| !id.is_empty() && !valid_id(id))
            || self.names.values().any(|s| s.trim().is_empty() || s.len() > 160 || s.chars().any(char::is_control) || ade_core::log::redact(s) != *s)
        {
            return Err("Check the model identifiers and names. Do not include credentials.".into());
        }
        Ok(())
    }

    fn remove_stale(&mut self, prior: &Self) {
        for id in prior.custom_models.iter().filter(|id| !self.custom_models.contains(*id)) {
            if self.default_model == *id {
                self.default_model.clear();
            }
            if self.fallback_model == *id {
                self.fallback_model = self.default_model.clone();
            }
            self.names.remove(id);
        }
    }

    pub(crate) fn apply(&self, options: &mut [ConfigOption]) {
        for option in options.iter_mut().filter(|o| o.category == "model" && !o.via_mode) {
            for value in &self.custom_models {
                if !option.choices.iter().any(|c| c.value == *value) {
                    option.choices.push(Choice { value: value.clone(), name: value.clone(), description: "Custom model".to_string(), ..Default::default() });
                }
            }
            for item in &mut option.choices {
                if let Some(name) = self.names.get(&item.value) {
                    item.name = name.clone();
                }
            }
        }
    }

    fn replacement(&self, current: &ConfigOption) -> Option<String> {
        if self.fallback_model.is_empty() || current.current == self.fallback_model {
            return None;
        }
        let available = |id: &str| current.choices.iter().any(|item| item.value == id && (item.description != "Custom model" || self.custom_models.iter().any(|key| key == id)));
        let id = if available(&self.fallback_model) { &self.fallback_model } else { &self.default_model };
        (!id.is_empty() && current.current != *id && available(id)).then(|| id.clone())
    }
}

pub(super) fn load(store: &Store, id: &str) -> Preferences {
    let settings = if store.locked(&["providers"]) { store.policy.settings["providers"].clone() } else { store.layers("").user["providers"].clone() };
    serde_json::from_value::<Preferences>(settings["modelPreferences"][id].clone()).ok().filter(|prefs| prefs.validate().is_ok()).unwrap_or_default()
}

pub(super) fn save(store: &mut Store, id: &str, mut prefs: Preferences) -> Result<Preferences, String> {
    let provider = catalog::find(store, id)?;
    if catalog::run_path(&provider.command) == RunPath::Terminal || ade_core::agents::attaches(&provider.command) {
        return Err("Use the agent's own model settings.".into());
    }
    prefs.validate()?;
    prefs.remove_stale(&load(store, id));
    store.set_key(None, &["providers", "modelPreferences", id], Some(serde_json::json!(&prefs)))?;
    Ok(prefs)
}

pub(crate) fn for_command(store: &Store, command: &[String]) -> Preferences {
    if ade_core::agents::attaches(command) || catalog::run_path(command) == RunPath::Terminal {
        return Preferences::default();
    }
    catalog::all(&config::read(store).custom).into_iter().find(|p| p.command == command).map(|p| load(store, &p.id)).unwrap_or_default()
}

pub(super) fn fallback(store: &Store, command: &[String], records: &[Record]) -> Option<String> {
    let options = records.iter().rev().take_while(|r| !matches!(r.event, Event::Handoff { .. })).find_map(|r| match &r.event {
        Event::Config { options } => Some(options),
        _ => None,
    })?;
    for_command(store, command).replacement(options.iter().find(|o| o.category == "model" && !o.via_mode)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_identifiers_survive_renaming_and_a_removed_backup_uses_the_default() {
        let mut prefs =
            Preferences { default_model: "normal".into(), fallback_model: "custom".into(), custom_models: vec!["custom".into()], names: BTreeMap::from([("normal".into(), "Regular".into())]) };
        let mut option = ConfigOption { category: "model".into(), current: "normal".into(), choices: vec![Choice { value: "normal".into(), ..Default::default() }], ..Default::default() };
        prefs.apply(std::slice::from_mut(&mut option));
        prefs.apply(std::slice::from_mut(&mut option));
        assert_eq!(option.choices.len(), 2);
        assert_eq!((&option.choices[0].value[..], &option.choices[0].name[..]), ("normal", "Regular"));
        assert_eq!(prefs.replacement(&option).as_deref(), Some("custom"));
        let previous = std::mem::take(&mut prefs.custom_models);
        prefs.remove_stale(&Preferences { custom_models: previous, ..Default::default() });
        assert_eq!(prefs.fallback_model, "normal");
        assert_eq!(prefs.replacement(&option), None);
        option.current = "other".into();
        assert_eq!(prefs.replacement(&option).as_deref(), Some("normal"));
        prefs.custom_models.push("not an id".into());
        assert!(prefs.validate().is_err());
    }
}
