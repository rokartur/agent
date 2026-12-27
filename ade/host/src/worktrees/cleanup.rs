//! Saved device and project cleanup preferences. Running a review never deletes a checkout.
use super::*;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Triggers {
    pub worktree_after_days: Option<u32>,
    pub worktree_settled_after_days: Option<u32>,
    pub worktree_on_merge: bool,
    pub worktree_on_delete: bool,
    pub worktree_unchanged: bool,
    pub worktree_keep_when: String,
}
impl Triggers {
    pub fn rules(&self) -> Result<Rules, String> {
        if self.worktree_after_days.is_some_and(|days| !(1..=3650).contains(&days)) || self.worktree_settled_after_days.is_some_and(|days| days > 3650) {
            return Err("Use 1–3650 days for inactivity and 0–3650 days after settling.".into());
        }
        let keep = match self.worktree_keep_when.as_str() {
            "any-local-files" => recover::Keep::AnyLocal,
            "tracked-changes" => recover::Keep::EditedTracked,
            "uncommitted-changes" => recover::Keep::Uncommitted,
            _ => return Err("Choose a local file protection rule.".into()),
        };
        Ok(Rules { inactive_days: self.worktree_after_days, settled_days: self.worktree_settled_after_days, merged: false, keep })
    }
}
pub(super) fn parse(value: &Value) -> Result<Option<Triggers>, String> {
    if value.is_null() || value["mode"] == "off" {
        return Ok(None);
    }
    if value["mode"] != "custom" {
        return Err("Choose Off, Inherit or Custom cleanup.".into());
    }
    let settings: Triggers = serde_json::from_value(value["rules"].clone()).map_err(|error| error.to_string())?;
    settings.rules()?;
    Ok(Some(settings))
}

pub(super) fn effective(layers: &Layers) -> Value {
    [&layers.policy, &layers.project, &layers.user].into_iter().map(|layer| &layer["worktreeCleanup"]).find(|value| !value.is_null()).cloned().unwrap_or_default()
}

pub(super) fn settings(store: &mut Store, project: &str, scope: Option<String>, settings: Option<Value>) -> Result<Value, String> {
    if let Some(scope) = scope {
        let target = match scope.as_str() {
            "project" => Some(project),
            "environment" => None,
            _ => return Err("Unknown cleanup settings scope.".into()),
        };
        let value = settings.unwrap_or_default();
        parse(&value)?;
        store.set_key(target, &["worktreeCleanup"], (!value.is_null()).then_some(value))?;
    }
    let layers = store.layers(project);
    Ok(json!({"project":layers.project["worktreeCleanup"],"environment":layers.user["worktreeCleanup"],"effective":effective(&layers),"locked":store.locked(&["worktreeCleanup"])}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cleanup_is_inherited_disabled_or_custom_and_rejects_bad_days() {
        let custom = json!({"mode":"custom","rules":{"worktreeAfterDays":3,"worktreeSettledAfterDays":0,"worktreeOnMerge":true,"worktreeOnDelete":true,"worktreeUnchanged":false,"worktreeKeepWhen":"tracked-changes"}});
        let mut layers = Layers { user: json!({"worktreeCleanup":custom}), ..Layers::default() };
        let rules = parse(&effective(&layers)).unwrap().unwrap().rules().unwrap();
        assert_eq!(rules.keep, recover::Keep::EditedTracked);
        assert_eq!(rules.settled_days, Some(0));
        layers.project = json!({"worktreeCleanup":{"mode":"off"}});
        assert!(parse(&effective(&layers)).unwrap().is_none());
        layers.project = json!({"worktreeCleanup":custom});
        layers.project["worktreeCleanup"]["rules"]["worktreeAfterDays"] = json!(0);
        assert!(parse(&effective(&layers)).is_err());
        layers.policy = json!({"worktreeCleanup":{"mode":"off"}});
        assert!(parse(&effective(&layers)).unwrap().is_none());
    }
}
