//! Where a generated key's value comes from, as the chain T3 Code shows behind its layers button: the project's own
//! settings, this device's settings.json, the repository's agent.json and the built-in default. The host resolves the
//! layers and says which one wins in the field's marker (`ade_host::settings`); this reads the marker back, and the
//! same key at device scope fills in the layers under the project's.

use ade_host::settings::{FieldKind, SettingField};
use gpui_kit::{App, SharedString};
use serde_json::Value;

use crate::i18n::{tr, tr_with};

#[derive(Clone, Debug, PartialEq)]
pub enum Marker {
    Overrides(String),
    Set(String),
    From { layer: String, value: Option<String> },
    Unset,
    Locked(String),
}

/// The marker the host writes for a key: "Overrides settings.json", "120, from settings.json", "Locked by <policy>".
pub fn parse_marker(marker: &str) -> Marker {
    let text = marker.trim();
    if let Some(layer) = text.strip_prefix("Locked by ") {
        Marker::Locked(layer.into())
    } else if let Some(layer) = text.strip_prefix("Overrides ") {
        Marker::Overrides(layer.into())
    } else if let Some(layer) = text.strip_prefix("Set in ") {
        Marker::Set(layer.into())
    } else if let Some(layer) = text.strip_prefix("From ") {
        Marker::From { layer: layer.into(), value: None }
    } else if let Some((value, layer)) = text.rsplit_once(", from ") {
        // A list's own commas come before the last ", from".
        Marker::From { layer: layer.into(), value: Some(if value == "Empty" { "" } else { value }.into()) }
    } else {
        Marker::Unset
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayerKey {
    Project,
    Device,
    Repository,
    Default,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    pub key: LayerKey,
    /// The layer's English name; a project's is its folder.
    pub label: SharedString,
    /// The value the layer sets as the page shows it, or none when it sets none or a layer over it hides it.
    pub value: Option<String>,
    /// Whether this layer's value is the one in effect.
    pub effective: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Overridden,
    Inherited,
    Device,
    Default,
    Locked,
}

/// A project whose own settings win over the device's value.
#[derive(Clone, Debug, PartialEq)]
pub struct Override {
    pub project: String,
    pub path: Option<String>,
    pub value: String,
}

/// One line that says where the value comes from: an English message and what it names.
#[derive(Clone, Debug, PartialEq)]
pub struct Summary {
    pub source: SharedString,
    pub names: Option<(&'static str, String)>,
}

impl Summary {
    pub fn text(&self, cx: &App) -> SharedString {
        match &self.names {
            Some((name, value)) => tr_with(&self.source, &[(name, value)], cx),
            None => tr(&self.source, cx),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Inheritance {
    pub state: State,
    pub summary: Summary,
    pub layers: Vec<Layer>,
    /// At device scope: the projects whose own settings win over this value.
    pub overridden_by: Vec<Override>,
}

fn scalar(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// A value as the page shows it; secrets stay as the host masked them.
pub fn display_value(field: &SettingField) -> String {
    if field.path[0] == "env" {
        return field.own.clone();
    }
    match &field.value {
        value if field.kind == FieldKind::Switch => if *value == Value::Bool(true) { "On" } else { "Off" }.into(),
        Value::Array(entries) => entries.iter().map(scalar).collect::<Vec<_>>().join(", "),
        Value::Object(_) if field.set_here && !field.own.is_empty() => field.own.clone(),
        value => scalar(value),
    }
}

pub struct Input<'a> {
    /// The page shows a project's settings, not this device's.
    pub project_scope: bool,
    /// The project's folder name.
    pub project: Option<&'a str>,
    pub field: &'a SettingField,
    /// The same key read at device scope, which gives a project's chain the value under its own.
    pub device: Option<&'a SettingField>,
    /// The projects that override the key, while the page shows this device.
    pub overrides: Vec<Override>,
}

/// The chain behind `field`.
pub fn inheritance(input: Input) -> Inheritance {
    let Input { project_scope, project, field, device, overrides } = input;
    let marker = parse_marker(&field.marker);
    let layer = match &marker {
        Marker::Overrides(layer) | Marker::From { layer, .. } => layer.as_str(),
        _ => "",
    };
    let from_t3 = ["defaultThreadEnvMode", "defaultProjectScripts"].contains(&field.path[0].as_str()) || (field.path == ["worktree", "submodules"] && layer == "t3.json");
    let order: &[LayerKey] = if project_scope { &[LayerKey::Project, LayerKey::Device, LayerKey::Repository, LayerKey::Default] } else { &[LayerKey::Device, LayerKey::Default] };
    let chain = |effective: Option<LayerKey>, values: Vec<(LayerKey, String)>| {
        order
            .iter()
            .map(|key| Layer {
                key: *key,
                label: match key {
                    LayerKey::Project => project.unwrap_or_default().to_string().into(),
                    LayerKey::Device => "This device".into(),
                    LayerKey::Repository if from_t3 => "t3.json".into(),
                    LayerKey::Repository => "agent.json".into(),
                    LayerKey::Default => "Default".into(),
                },
                // The last one said wins, as the scope's own value over what lies under it.
                value: values.iter().rev().find(|(of, _)| of == key).map(|(_, value)| value.clone()),
                effective: Some(*key) == effective,
            })
            .collect::<Vec<_>>()
    };
    let plain = |source: &'static str| Summary { source: source.into(), names: None };
    let named = |source: &'static str, name: &'static str, value: &str| Summary { source: source.into(), names: Some((name, value.into())) };

    if field.locked || matches!(marker, Marker::Locked(_)) {
        let summary = match &marker {
            Marker::Locked(policy) if !policy.is_empty() => named("Locked by {policy}", "policy", policy),
            _ if field.marker.is_empty() => plain("Locked by your organization"),
            _ => Summary { source: field.marker.clone().into(), names: None },
        };
        return Inheritance { state: State::Locked, summary, layers: Vec::new(), overridden_by: Vec::new() };
    }

    let shown = display_value(field);
    if !project_scope {
        let (state, summary, key) = if field.set_here { (State::Device, "Set on this device", LayerKey::Device) } else { (State::Default, "Built-in default", LayerKey::Default) };
        return Inheritance { state, summary: plain(summary), layers: chain(Some(key), vec![(key, shown)]), overridden_by: overrides };
    }

    // What the layers under the project hold, as far as the device's own view shows them.
    let mut values = Vec::new();
    if let Some(device) = device {
        if device.set_here {
            values.push((LayerKey::Device, display_value(device)));
        } else if parse_marker(&device.marker) != Marker::Unset {
            values.push((LayerKey::Default, display_value(device)));
        }
    }
    let source = match &marker {
        Marker::From { layer, .. } => layer.as_str(),
        _ => "default",
    };
    let (state, summary, effective) = match source {
        _ if field.set_here => (State::Overridden, plain("Overridden for this project"), Some(LayerKey::Project)),
        "settings.json" => (State::Inherited, plain("Inherited from this device"), Some(LayerKey::Device)),
        "t3.json" => (State::Inherited, named("Inherited from {layer}", "layer", source), Some(LayerKey::Repository)),
        "agent.json" => (State::Inherited, plain("Inherited from the repository's agent.json"), Some(LayerKey::Repository)),
        "default" => (State::Default, plain("Built-in default"), Some(LayerKey::Default)),
        other => (State::Inherited, named("Inherited from {layer}", "layer", other), None),
    };
    if effective == Some(LayerKey::Default) && marker == Marker::Unset {
        values.retain(|(key, _)| *key != LayerKey::Default);
    } else if let Some(key) = effective {
        values.push((key, shown));
    }
    Inheritance { state, summary, layers: chain(effective, values), overridden_by: Vec::new() }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn field(change: impl FnOnce(&mut SettingField)) -> SettingField {
        let mut field = super::super::sections::tests::field(&["hibernate_minutes"], "Hibernate minutes", 30.into());
        field.kind = FieldKind::Whole;
        field.marker = "30, from default".into();
        change(&mut field);
        field
    }

    fn set(value: impl Into<Value>, own: &str, marker: &str) -> SettingField {
        let value = value.into();
        field(|field| (field.value, field.own, field.set_here, field.marker) = (value, own.into(), true, marker.into()))
    }

    fn at_project(field: &SettingField, device: Option<&SettingField>) -> Inheritance {
        inheritance(Input { project_scope: true, project: Some("repo"), field, device, overrides: Vec::new() })
    }

    fn at_device(field: &SettingField) -> Inheritance {
        inheritance(Input { project_scope: false, project: None, field, device: None, overrides: Vec::new() })
    }

    fn layers(found: &Inheritance) -> Vec<(LayerKey, Option<&str>, bool)> {
        found.layers.iter().map(|layer| (layer.key, layer.value.as_deref(), layer.effective)).collect()
    }

    use LayerKey::*;

    #[test]
    fn a_marker_names_the_layer_the_value_comes_from() {
        let from = |layer: &str, value: Option<&str>| Marker::From { layer: layer.into(), value: value.map(Into::into) };
        for (marker, expected) in [
            ("Overrides settings.json", Marker::Overrides("settings.json".into())),
            ("Set in this project", Marker::Set("this project".into())),
            ("120, from settings.json", from("settings.json", Some("120"))),
            ("a, b, from agent.json", from("agent.json", Some("a, b"))),
            ("Empty, from default", from("default", Some(""))),
            ("From settings.json", from("settings.json", None)),
            ("Not set", Marker::Unset),
            ("Locked by /etc/agent/policy.json", Marker::Locked("/etc/agent/policy.json".into())),
            ("", Marker::Unset),
        ] {
            assert_eq!(parse_marker(marker), expected, "{marker}");
        }
    }

    #[test]
    fn the_repository_layer_names_the_planners_t3_json() {
        for (path, value) in [(&["defaultThreadEnvMode"][..], "worktree"), (&["worktree", "submodules"], "init"), (&["defaultProjectScripts"], "[]")] {
            let field = field(|field| (field.path, field.value, field.marker) = (path.iter().map(|part| part.to_string()).collect(), value.into(), "From t3.json".into()));
            let found = at_project(&field, None);
            let effective = found.layers.iter().find(|layer| layer.effective).unwrap();
            assert_eq!((effective.label.as_ref(), effective.value.as_deref()), ("t3.json", Some(value)));
        }
    }

    #[test]
    fn a_key_the_project_sets_is_an_override_over_the_devices_value() {
        let found = at_project(&set(5, "5", "Overrides settings.json"), Some(&set(120, "120", "Overrides default")));
        assert_eq!((found.state, found.summary.source.as_ref()), (State::Overridden, "Overridden for this project"));
        assert_eq!(layers(&found), [(Project, Some("5"), true), (Device, Some("120"), false), (Repository, None, false), (Default, None, false)]);
        assert_eq!(found.layers.iter().map(|layer| layer.label.as_ref()).collect::<Vec<_>>(), ["repo", "This device", "agent.json", "Default"]);
    }

    #[test]
    fn a_key_the_project_leaves_alone_comes_from_the_first_layer_that_sets_it() {
        let inherited = field(|field| (field.value, field.marker) = (120.into(), "120, from settings.json".into()));
        let found = at_project(&inherited, Some(&set(120, "120", "Overrides default")));
        assert_eq!((found.state, found.summary.source.as_ref()), (State::Inherited, "Inherited from this device"));
        assert_eq!(layers(&found), [(Project, None, false), (Device, Some("120"), true), (Repository, None, false), (Default, None, false)]);

        let prefix = |value: &str, marker: &str| field(|field| (field.path, field.value, field.marker) = (vec!["worktree".into(), "branchPrefix".into()], value.into(), marker.into()));
        let found = at_project(&prefix("repo/", "repo/, from agent.json"), Some(&prefix("ade/", "ade/, from default")));
        assert_eq!((found.state, found.summary.source.as_ref()), (State::Inherited, "Inherited from the repository's agent.json"));
        assert_eq!(layers(&found), [(Project, None, false), (Device, None, false), (Repository, Some("repo/"), true), (Default, Some("ade/"), false)]);
    }

    #[test]
    fn a_key_nothing_sets_shows_the_built_in_default() {
        let plain = field(|_| {});
        let found = at_project(&plain, Some(&plain));
        assert_eq!((found.state, found.summary.source.as_ref()), (State::Default, "Built-in default"));
        assert_eq!(layers(&found), [(Project, None, false), (Device, None, false), (Repository, None, false), (Default, Some("30"), true)]);
    }

    #[test]
    fn at_device_scope_there_are_two_layers() {
        let found = at_device(&set(120, "120", "Overrides default"));
        assert_eq!((found.state, found.summary.source.as_ref()), (State::Device, "Set on this device"));
        assert_eq!(layers(&found), [(Device, Some("120"), true), (Default, None, false)]);
        let found = at_device(&field(|_| {}));
        assert_eq!((found.state, layers(&found)), (State::Default, vec![(Device, None, false), (Default, Some("30"), true)]));
    }

    #[test]
    fn a_locked_key_says_so_and_offers_no_layers() {
        let found = at_project(&field(|field| (field.locked, field.marker) = (true, "Locked by /etc/agent/policy.json".into())), None);
        assert_eq!((found.state, found.summary.names, found.layers.len()), (State::Locked, Some(("policy", "/etc/agent/policy.json".into())), 0));
    }

    #[test]
    fn values_read_as_the_page_shows_them() {
        let mut on = set(true, "true", "Overrides default");
        on.kind = FieldKind::Switch;
        assert_eq!(display_value(&on), "On");
        assert_eq!(display_value(&set(json!(["a", "b"]), "a, b", "Overrides default")), "a, b");
        let mut secret = set(json!({ "TOKEN": "[secret]" }), "TOKEN=[secret]", "From settings.json");
        secret.path = vec!["env".into()];
        assert_eq!(at_device(&secret).layers[0].value.as_deref(), Some("TOKEN=[secret]"));
    }
}
