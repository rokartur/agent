//! The settings page as both ADE apps generate it from `Settings`: a page per group of keys, each key's field kind and
//! choices read from the serialized defaults, and where its value comes from across the layers.

use serde_json::{Value, json};

use crate::store::Settings;

/// Keys with a page of their own instead of a generated one.
pub const OWN_PAGES: [&str; 5] = ["agents", "mcp_servers", "env", "appearance", "theme"];

/// A leaf key of `Settings`: its path, its default, which gives the field's kind, and the values an enum key takes.
pub struct Key {
    pub path: Vec<String>,
    pub default: Value,
    pub choices: Vec<String>,
}

impl Key {
    pub fn pointer(&self) -> String {
        self.path.iter().map(|key| format!("/{key}")).collect()
    }
}

/// A layer of the lookup as the page reads it: its name and its keys. The first is the scope the page writes to.
pub type Layer = (&'static str, Value);

/// Every leaf key of `Settings` under its page title, read from the serialized defaults.
pub fn schema(defaults: &Value) -> Vec<(String, Vec<Key>)> {
    let mut general = Vec::new();
    let mut groups = Vec::new();
    for (name, value) in defaults.as_object().expect("Settings serialize to an object") {
        if OWN_PAGES.contains(&name.as_str()) {
            continue;
        }
        let mut keys = Vec::new();
        leaves(vec![name.clone()], value, defaults, &mut keys);
        if value.is_object() {
            groups.push((label(name), keys));
        } else {
            general.extend(keys);
        }
    }
    groups.insert(0, ("General".to_string(), general));
    groups
}

fn leaves(path: Vec<String>, value: &Value, defaults: &Value, keys: &mut Vec<Key>) {
    if let Value::Object(object) = value {
        for (name, value) in object {
            leaves([path.clone(), vec![name.clone()]].concat(), value, defaults, keys);
        }
        return;
    }
    let choices = if value.is_string() { choices(&path, defaults) } else { Vec::new() };
    keys.push(Key { path, default: value.clone(), choices });
}

/// The values of an enum key, read from serde's error for a value no variant has: "expected one of `all`, `failed`".
pub fn choices(path: &[String], defaults: &Value) -> Vec<String> {
    let mut probe = defaults.clone();
    let pointer: String = path.iter().map(|key| format!("/{key}")).collect();
    *probe.pointer_mut(&pointer).expect("the key is in the defaults") = Value::String("\u{1}".into());
    let Err(error) = serde_json::from_value::<Settings>(probe) else { return Vec::new() };
    let error = error.to_string();
    let Some((_, expected)) = error.split_once("unknown variant").and_then(|(_, rest)| rest.split_once("expected")) else { return Vec::new() };
    expected.split('`').skip(1).step_by(2).map(str::to_string).collect()
}

/// The value at `pointer` when `layer` sets it.
pub fn set<'a>(layer: &'a Value, pointer: &str) -> Option<&'a Value> {
    layer.pointer(pointer).filter(|value| !value.is_null())
}

/// Where the value at `pointer` comes from: the scope's own layer overrides the first layer under it that sets the key,
/// or the key is inherited from that layer.
pub fn marker(pointer: &str, layers: &[Layer]) -> String {
    let ((own_name, own), below) = layers.split_first().expect("the scope's own layer");
    let inherited = below.iter().find_map(|(name, layer)| set(layer, pointer).map(|value| (name, value)));
    match (set(own, pointer), inherited) {
        (Some(_), Some((name, _))) => format!("Overrides {name}"),
        (Some(_), None) => format!("Set in {own_name}"),
        (None, Some((name, value))) => match text(value) {
            empty if empty.is_empty() => format!("Empty, from {name}"),
            shown => format!("{shown}, from {name}"),
        },
        (None, None) => "Not set".to_string(),
    }
}

/// A key's name as a label: `branchPrefix` and `branch_prefix` are "Branch prefix".
pub fn label(key: &str) -> String {
    let mut words = String::new();
    for character in key.chars() {
        match character {
            '_' => words.push(' '),
            upper if upper.is_uppercase() => {
                words.push(' ');
                words.extend(upper.to_lowercase());
            }
            other => words.push(other),
        }
    }
    let mut characters = words.chars();
    characters.next().map(|first| first.to_uppercase().chain(characters).collect()).unwrap_or_default()
}

pub fn text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Array(items) => items.iter().map(text).collect::<Vec<_>>().join(", "),
        Value::Object(variables) => {
            // By name, however the file has them.
            let mut variables: Vec<_> = variables.iter().collect();
            variables.sort_by_key(|(key, _)| *key);
            variables.into_iter().map(|(key, value)| format!("{key}={}", text(value))).collect::<Vec<_>>().join(", ")
        }
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// Typed text as the value it sets, in the shape of the key's `default`: a comma list, `KEY=value` pairs, or text.
/// None when empty, so the layers under it show through.
pub fn parse(typed: &str, default: &Value) -> Option<Value> {
    if typed.trim().is_empty() {
        return None;
    }
    let items = typed.split(',').map(str::trim).filter(|item| !item.is_empty());
    match default {
        Value::Array(_) => Some(items.map(|item| Value::String(item.to_string())).collect()),
        Value::Object(_) => Some(Value::Object(items.filter_map(|item| item.split_once('=')).map(|(key, value)| (key.trim().to_string(), Value::String(value.trim().to_string()))).collect())),
        _ => Some(Value::String(typed.to_string())),
    }
}

/// ACP's `McpServer` for `name` and what was typed for it: an http server for a URL, else a command line split on
/// whitespace.
pub fn mcp_server(name: &str, target: &str) -> Result<Value, String> {
    crate::agents::mcp::check_reserved(name)?;
    if name.trim().is_empty() || target.trim().is_empty() {
        return Err("An MCP server needs a name and a command or URL.".into());
    }
    if target.starts_with("http://") || target.starts_with("https://") {
        return Ok(json!({"type": "http", "name": name, "url": target, "headers": []}));
    }
    let mut words = target.split_whitespace();
    let command = words.next().expect("target is not empty");
    Ok(json!({"name": name, "command": command, "args": words.collect::<Vec<_>>(), "env": []}))
}
