//! Per-device defaults, then explicit per-project choices. Never take instructions
//! to enable skills from repository files or a remote session's project path.
use ade_core::store::{Layers, Store};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

const KEY: &str = "disabledSkills";

#[derive(serde::Serialize)]
pub struct Rules {
    environment: BTreeSet<String>,
    project: BTreeMap<String, bool>,
    locked: bool,
}

impl Rules {
    fn read(layers: Layers) -> Result<Self, String> {
        let locked = layers.policy.get(KEY).is_some();
        let base = if locked { &layers.policy } else { &layers.user };
        let environment = base.get(KEY).cloned().map(serde_json::from_value).transpose().map_err(|_| "Check disabledSkills in the device settings.")?.unwrap_or_default();
        let project = if locked {
            BTreeMap::new()
        } else {
            layers.project.get(KEY).cloned().map(serde_json::from_value).transpose().map_err(|_| "Check disabledSkills in the project settings.")?.unwrap_or_default()
        };
        Ok(Self { environment, project, locked })
    }

    fn effective(self) -> Vec<String> {
        let mut names = self.environment;
        for (name, off) in self.project {
            if off {
                names.insert(name);
            } else {
                names.remove(&name);
            }
        }
        names.into_iter().collect()
    }
}

pub(crate) fn disabled(store: &Store, project: &str) -> Result<Vec<String>, String> {
    Ok(Rules::read(store.layers(project))?.effective())
}

#[derive(serde::Deserialize)]
pub struct Edit {
    name: String,
    here: bool,
    disabled: Option<bool>,
}

#[tauri::command]
pub fn provider_skills(store: tauri::State<'_, std::sync::Mutex<Store>>, project: Option<String>, change: Option<Edit>) -> Result<Rules, String> {
    let mut store = store.lock().unwrap();
    let path = project.as_deref().unwrap_or_default();
    let mut rules = Rules::read(store.layers(path))?;
    if let Some(Edit { name, here, disabled }) = change {
        if rules.locked {
            return Err("Device policy locks skill visibility.".into());
        }
        if name.trim().is_empty() || name.len() > 256 || name.contains(['*', '?', '\n', '\r', '\0']) {
            return Err("Enter an exact skill name without wildcards.".into());
        }
        if here {
            if path.is_empty() || (store.project(path).is_none() && !store.sessions().iter().any(|session| session.remote_host().is_none() && !session.private && session.project() == path)) {
                return Err("Select a local project first.".into());
            }
            if let Some(value) = disabled {
                rules.project.insert(name, value);
            } else {
                rules.project.remove(&name);
            }
            store.set_key(Some(path), &[KEY], Some(json!(rules.project)))?;
        } else {
            if disabled == Some(true) {
                rules.environment.insert(name);
            } else {
                rules.environment.remove(&name);
            }
            store.set_key(None, &[KEY], Some(json!(rules.environment)))?;
        }
    }
    Ok(rules)
}

/// OpenCode reads its final permission overlay from the process environment.
/// Preserve all unrelated restrictions, and refuse ambiguous existing policies.
pub(crate) fn opencode(launch: &mut ade_core::agents::Launch, names: &[String]) -> Result<(), String> {
    if names.is_empty() {
        return Ok(());
    }
    const VAR: &str = "OPENCODE_PERMISSION";
    const ERROR: &str = "Cannot merge skill visibility with OPENCODE_PERMISSION. Check its JSON rules.";
    let original = launch.var(VAR).map(str::to_owned).or_else(|| std::env::var(VAR).ok());
    let mut permission: Value = match original {
        Some(raw) => serde_json::from_str(&raw).map_err(|_| ERROR)?,
        None => json!({}),
    };
    let skill = permission.as_object_mut().ok_or(ERROR)?.entry("skill").or_insert_with(|| json!({}));
    if let Some(action) = skill.as_str() {
        *skill = json!({"*":action});
    }
    let rules = skill.as_object_mut().ok_or(ERROR)?;
    for name in names {
        if name.contains(['*', '?']) {
            return Err("Only exact skill names are supported.".into());
        }
        rules.insert(name.clone(), json!("deny"));
    }
    launch.env.retain(|(k, _)| k != VAR);
    launch.env.push((VAR.into(), permission.to_string()));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn project_can_restore_one_skill_but_not_override_policy() {
        let layers = |policy: Value| Layers { policy, defaults: Value::Null, user: json!({"disabledSkills":["a","b"]}), project: json!({"disabledSkills":{"a":false,"c":true}}) };
        assert_eq!(Rules::read(layers(json!({}))).unwrap().effective(), ["b", "c"]);
        assert_eq!(Rules::read(layers(json!({"disabledSkills":["a"]}))).unwrap().effective(), ["a"]);
        assert!(Rules::read(layers(json!({"disabledSkills":12}))).is_err());
    }

    #[test]
    fn disabling_a_skill_preserves_other_permissions() {
        let mut launch = ade_core::agents::Launch::default();
        launch.env.push(("OPENCODE_PERMISSION".into(), r#"{"bash":"deny","skill":"ask"}"#.into()));
        opencode(&mut launch, &["reports".into()]).unwrap();
        let result: Value = serde_json::from_str(launch.var("OPENCODE_PERMISSION").unwrap()).unwrap();
        assert_eq!(result, json!({"bash":"deny","skill":{"*":"ask","reports":"deny"}}));
        assert!(opencode(&mut launch, &["*".into()]).is_err());
    }
}
