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
