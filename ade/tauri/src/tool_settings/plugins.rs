//! Agent CLI plugins (`cli/src/plugins.rs`, `plugins/README.md`): the installed ones read from
//! `~/.agents/plugins/<name>/plugin.json`, the bundled ones from `agent plugin list`, on/off in `disabled_plugins` and
//! their declared settings in `plugin_settings`. Install, update and remove run the real `agent plugin` command, so
//! the result is the CLI's own.

use std::io::Read;
use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::files;
use super::mcp::secret_name;

/// How long `agent plugin update` may take: it can fetch the bundled plugin from `main`.
const RUN_TIMEOUT: Duration = Duration::from_secs(120);
const LIST_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum PluginSettingValue {
    Bool(bool),
    String(String),
    /// A text value whose key looks like a secret: set, and kept out of the page.
    Hidden,
}

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct PluginSettingRow {
    pub key: String,
    pub description: String,
    /// `bool` or `string`, the type of the manifest's default.
    pub kind: String,
    pub value: PluginSettingValue,
    /// The user set a value of the right type; otherwise the default applies.
    pub set: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct PluginRow {
    pub name: String,
    pub version: String,
    pub description: String,
    pub author: Option<String>,
    pub installed: bool,
    /// Installed and not in `disabled_plugins`.
    pub enabled: bool,
    /// Bundled into the CLI, so `agent plugin install <name>` works without a folder.
    pub bundled: bool,
    /// The folder it was installed from, which `agent plugin update` copies again.
    pub source: Option<String>,
    pub settings: Vec<PluginSettingRow>,
    /// Commands, tools and /login providers the manifest declares, as names.
    pub commands: Vec<String>,
    pub tools: Vec<String>,
    pub providers: Vec<String>,
    /// A manifest the CLI would refuse.
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct PluginsView {
    pub plugins: Vec<PluginRow>,
    /// The `agent` command was found and listed the bundled plugins.
    pub cli: bool,
    /// Why the bundled plugins could not be listed.
    pub cli_error: Option<String>,
    pub dir: String,
}

#[derive(Clone, Copy, Debug, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum PluginAction {
    Install,
    Update,
    Remove,
}

#[derive(Clone, Debug, Deserialize, specta::Type)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum PluginValue {
    Bool(bool),
    String(String),
}

/// The CLI's `check_name`.
pub fn check_name(name: &str) -> Result<(), String> {
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') {
        return Err(format!("{name} is not a plugin name: use lowercase letters, digits and dashes."));
    }
    Ok(())
}

struct Manifest {
    version: String,
    description: String,
    author: Option<String>,
    settings: Vec<Value>,
    commands: Vec<String>,
    tools: Vec<String>,
    providers: Vec<String>,
}

/// The CLI's `parse_manifest` checks, keeping what the page shows.
fn parse_manifest(text: &str) -> Result<Manifest, String> {
    let json: Value = serde_json::from_str(text).map_err(|e| format!("not valid JSON: {e}"))?;
    if !json["command"].as_array().is_some_and(|command| command.iter().any(Value::is_string)) {
        return Err("`command` needs at least the program to run.".into());
    }
    if json["providers"].as_array().into_iter().flatten().any(|entry| !entry["name"].is_string() || entry["type"] != "usagefleet") {
        return Err(r#"every entry in `providers` needs a `name` and the `type` "usagefleet"."#.into());
    }
    let names = |key: &str| -> Vec<String> { json[key].as_array().into_iter().flatten().filter_map(|entry| entry["name"].as_str().map(String::from)).collect() };
    let settings: Vec<Value> = json["settings"].as_array().cloned().unwrap_or_default();
    if settings.iter().any(|entry| !entry["key"].is_string() || !(entry["default"].is_boolean() || entry["default"].is_string())) {
        return Err("every entry in `settings` needs a `key` and a boolean or string `default`.".into());
    }
    let text = |key: &str| json[key].as_str().unwrap_or_default().to_string();
    Ok(Manifest {
        version: text("version"),
        description: text("description"),
        author: json["author"].as_str().filter(|author| !author.is_empty()).map(String::from),
        settings,
        commands: names("commands"),
        tools: names("tools"),
        providers: names("providers"),
    })
}

fn setting_rows(declared: &[Value], values: &Value) -> Vec<PluginSettingRow> {
    declared
        .iter()
        .map(|entry| {
            let key = entry["key"].as_str().unwrap_or_default().to_string();
            let default = &entry["default"];
            let value = &values[&key];
            // The CLI's `setting`: the user's value when it has the default's type.
            let set = !value.is_null() && value.is_boolean() == default.is_boolean() && value.is_string() == default.is_string();
            let effective = if set { value } else { default };
            let value = match effective {
                Value::Bool(on) => PluginSettingValue::Bool(*on),
                Value::String(_) if secret_name(&key) => PluginSettingValue::Hidden,
                other => PluginSettingValue::String(other.as_str().unwrap_or_default().to_string()),
            };
            PluginSettingRow { kind: if default.is_boolean() { "bool".into() } else { "string".into() }, description: entry["description"].as_str().unwrap_or_default().to_string(), key, value, set }
        })
        .collect()
}

/// `agent plugin list` rows the CLI marks `available`: bundled and not installed. Name, version, description.
fn bundled(output: &str) -> Vec<(String, String, String)> {
    output
        .lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            let (name, version, state) = (words.next()?, words.next()?, words.next()?);
            let description = words.collect::<Vec<_>>().join(" ");
            (check_name(name).is_ok() && ["available", "enabled", "disabled"].contains(&state)).then(|| (name.to_string(), version.to_string(), description))
        })
        .collect()
}

pub fn view(home: &Path, settings: &Value, list: Result<String, String>) -> PluginsView {
    let dir = home.join(".agents/plugins");
    let disabled = files::strings(&settings["disabled_plugins"]);
    let values = &settings["plugin_settings"];
    let mut plugins = Vec::new();
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.path().is_dir())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| check_name(name).is_ok())
        .collect();
    names.sort();
    let (listed, cli_error) = match &list {
        Ok(output) => (bundled(output), None),
        Err(error) => (Vec::new(), Some(error.clone())),
    };
    for name in &names {
        let path = dir.join(name).join("plugin.json");
        let manifest =
            std::fs::read_to_string(&path).map_err(|e| format!("Cannot read {}: {e}", path.display())).and_then(|text| parse_manifest(&text).map_err(|e| format!("{}: {e}", path.display())));
        let source = std::fs::read_to_string(dir.join(name).join(".installed-from")).ok().map(|source| source.trim().to_string()).filter(|source| !source.is_empty());
        let bundled = listed.iter().any(|(listed, _, _)| listed == name);
        let row = match manifest {
            Ok(manifest) => PluginRow {
                name: name.clone(),
                version: manifest.version,
                description: manifest.description,
                author: manifest.author,
                installed: true,
                enabled: !disabled.contains(name),
                bundled,
                source,
                settings: setting_rows(&manifest.settings, &values[name]),
                commands: manifest.commands,
                tools: manifest.tools,
                providers: manifest.providers,
                error: None,
            },
            Err(error) => PluginRow {
                name: name.clone(),
                version: String::new(),
                description: String::new(),
                author: None,
                installed: true,
                enabled: !disabled.contains(name),
                bundled,
                source,
                settings: Vec::new(),
                commands: Vec::new(),
                tools: Vec::new(),
                providers: Vec::new(),
                error: Some(error),
            },
        };
        plugins.push(row);
    }
    for (name, version, description) in listed {
        if names.contains(&name) {
            continue;
        }
        plugins.push(PluginRow {
            name,
            version,
            description,
            author: None,
            installed: false,
            enabled: false,
            bundled: true,
            source: None,
            settings: Vec::new(),
            commands: Vec::new(),
            tools: Vec::new(),
            providers: Vec::new(),
            error: None,
        });
    }
    PluginsView { plugins, cli: list.is_ok(), cli_error, dir: dir.display().to_string() }
}

/// Runs `agent <args>` with this app's environment and returns its stdout, or its error.
pub fn run_cli(args: &[&str], timeout: Duration) -> Result<String, String> {
    let mut command = ade_core::agents::attach::isolated("agent");
    command.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            "The agent command is not on this app's PATH. Install the Agent CLI, then reopen the page.".to_string()
        } else {
            format!("Cannot start agent: {e}")
        }
    })?;
    let mut stdout = child.stdout.take().expect("piped");
    let mut stderr = child.stderr.take().expect("piped");
    let out = std::thread::spawn(move || {
        let mut text = String::new();
        let _ = stdout.read_to_string(&mut text);
        text
    });
    let err = std::thread::spawn(move || {
        let mut text = String::new();
        let _ = stderr.read_to_string(&mut text);
        text
    });
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() > timeout => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("agent {} took longer than {} s and was stopped. Run it in a terminal to see what it waits for.", args.join(" "), timeout.as_secs()));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(e) => return Err(format!("Cannot wait for agent: {e}")),
        }
    };
    let stdout = out.join().unwrap_or_default();
    let stderr = err.join().unwrap_or_default();
    if status.success() {
        Ok(stdout)
    } else {
        let message = stderr.lines().find(|line| !line.trim().is_empty()).unwrap_or("").trim().trim_start_matches("error: ").to_string();
        Err(if message.is_empty() { format!("agent {} failed ({status}).", args.join(" ")) } else { message })
    }
}

pub fn list() -> Result<String, String> {
    run_cli(&["plugin", "list"], LIST_TIMEOUT)
}

/// `agent plugin install|update|remove <target>`: a bundled name, or for install a plugin folder.
pub fn run(action: PluginAction, target: &str) -> Result<String, String> {
    let target = target.trim();
    match action {
        PluginAction::Install if target.contains(['/', '\\']) => {
            let folder = Path::new(target);
            if !folder.is_absolute() {
                return Err("Enter the plugin folder's full path.".into());
            }
            if !folder.join("plugin.json").is_file() {
                return Err(format!("{target} has no plugin.json. Choose the plugin's folder."));
            }
        }
        _ => check_name(target)?,
    }
    let verb = match action {
        PluginAction::Install => "install",
        PluginAction::Update => "update",
        PluginAction::Remove => "remove",
    };
    run_cli(&["plugin", verb, target], RUN_TIMEOUT).map(|output| output.trim().to_string())
}

pub fn set_enabled(settings: &mut Map<String, Value>, name: &str, enabled: bool) -> Result<(), String> {
    check_name(name)?;
    if enabled {
        super::mcp::remove_from_list(settings, "disabled_plugins", name);
    } else {
        super::mcp::add_to_list(settings, "disabled_plugins", name);
    }
    Ok(())
}

/// Sets a declared setting; a value of another type than the default is refused, since the CLI would ignore it.
pub fn set_value(home: &Path, settings: &mut Map<String, Value>, name: &str, key: &str, value: &PluginValue) -> Result<(), String> {
    check_name(name)?;
    let path = home.join(".agents/plugins").join(name).join("plugin.json");
    let text = std::fs::read_to_string(&path).map_err(|e| format!("Cannot read {}: {e}. Is {name} installed?", path.display()))?;
    let manifest = parse_manifest(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    let declared = manifest.settings.iter().find(|entry| entry["key"] == key).ok_or_else(|| format!("{name} has no setting named {key}."))?;
    let value = match (value, &declared["default"]) {
        (PluginValue::Bool(on), Value::Bool(_)) => Value::Bool(*on),
        (PluginValue::String(text), Value::String(_)) => Value::String(text.clone()),
        _ => return Err(format!("{key} takes a {}.", if declared["default"].is_boolean() { "switch" } else { "text" })),
    };
    let all = settings.entry("plugin_settings").or_insert_with(|| Value::Object(Map::new()));
    if !all.is_object() {
        *all = Value::Object(Map::new());
    }
    let own = all.as_object_mut().expect("made an object").entry(name).or_insert_with(|| Value::Object(Map::new()));
    if !own.is_object() {
        *own = Value::Object(Map::new());
    }
    own.as_object_mut().expect("made an object").insert(key.to_string(), value);
    Ok(())
}

#[cfg(test)]
pub(super) fn bundled_for_test(output: &str) -> Vec<(String, String, String)> {
    bundled(output)
}
