//! Device preferences shared with the CLI. Never send the saved proxy token to the window.
mod custom;
mod limits;
use super::{files, settings_path, update_settings};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::Path;

// cli/src/tui/settings_panels.rs: PROVIDER_LISTS, CONTEXT_WINDOWS.
const MODELS: &[&str] = &["anthropic", "openai-codex", "openrouter", "github-copilot", "xai-grok", "usagefleet"];
const SEARCH: &[&str] = &["searxng", "ddg"];
const WINDOWS: [u32; 11] = [0, 100_000, 200_000, 300_000, 400_000, 500_000, 600_000, 700_000, 800_000, 900_000, 1_000_000];

#[derive(Serialize, specta::Type)]
pub struct ProviderRouting {
    custom: custom::CliCustomProviders,
    behavior: SessionBehavior,
    sandbox: Sandbox,
    limits: limits::CliSessionLimits,
    pub(super) locked: Vec<String>,
    sort: String,
    providers: Vec<String>,
    search: Vec<String>,
    models: Vec<String>,
    windows: std::collections::BTreeMap<String, u32>,
    headroom: bool,
    url: String,
    has_token: bool,
    pub(super) managed: bool,
    model: String,
    thinking: String,
    default_model: String,
    default_thinking: String,
    efforts: Vec<String>,
    speed: String,
    cache_ttl: String,
    message_threads: bool,
    reviewer_model: String,
    small_model: String,
    image_model: String,
    permission_mode: String,
    rules: std::collections::BTreeMap<String, Vec<String>>,
    hidden_rules: bool,
}

#[derive(Deserialize, specta::Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RoutingEdit {
    OpenCustomProviders,
    Limit { key: String, field: String, value: Option<String> },
    Behavior { key: String, value: String },
    Exclusion { key: String, pattern: String, remove: bool },
    Sandbox { mode: Option<String>, network: Option<bool> },
    SandboxPath { path: String, remove: bool },
    Preference { key: String, value: String },
    MessageThreads { enabled: bool },
    Rule { group: String, rule: String, remove: bool },
    Sort { value: String },
    Move { search: bool, provider: String, up: bool },
    Window { target: String, forward: bool },
    Headroom { enabled: bool },
    Url { value: String },
    Token { value: String },
}

/// The CLI's `sandbox` setting: what a shell command of the agent may write and whether it reaches the network.
#[derive(Serialize, specta::Type)]
pub struct Sandbox {
    mode: String,
    network: bool,
    /// Folders outside the project that `workspace-write` may also write.
    allow_write: Vec<String>,
    /// The CLI has a sandbox on this system. Without one it refuses every shell command while a mode is on.
    supported: bool,
}

// cli/src/tools/sandbox.rs: MODES.
const SANDBOX_MODES: [&str; 3] = ["off", "workspace-write", "read-only"];

impl Sandbox {
    fn read(settings: &Value) -> Self {
        let own = &settings["sandbox"];
        let mode = match own["mode"].as_str().unwrap_or_default().trim().to_ascii_lowercase().as_str() {
            "workspace-write" | "workspace" | "on" => "workspace-write",
            "read-only" | "readonly" | "ro" => "read-only",
            _ => "off",
        };
        let mut allow_write = files::strings(&own["allow_write"]);
        allow_write.retain(|path| visible(path));
        Self { mode: mode.into(), network: own["network"].as_bool().unwrap_or(false), allow_write, supported: cfg!(unix) }
    }
}

fn sandbox(settings: &mut serde_json::Map<String, Value>) -> Result<&mut serde_json::Map<String, Value>, String> {
    settings.entry("sandbox").or_insert_with(|| json!({})).as_object_mut().ok_or("The sandbox setting must be an object.".into())
}

// Keep in step with cli/src/settings.rs and cli/src/agent/modes.rs.
const THEMES: [&str; 6] = ["auto", "dark", "light", "dark-daltonized", "light-daltonized", "ansi"];
/// two_face's themes, less ansi, base16 and base16-256: they name terminal palette slots, not colors.
const SYNTAX_THEMES: [&str; 30] = [
    "auto",
    "base16-eighties.dark",
    "base16-mocha.dark",
    "base16-ocean.dark",
    "base16-ocean.light",
    "Catppuccin Frappe",
    "Catppuccin Latte",
    "Catppuccin Macchiato",
    "Catppuccin Mocha",
    "Coldark-Cold",
    "Coldark-Dark",
    "DarkNeon",
    "Dracula",
    "GitHub",
    "gruvbox-dark",
    "gruvbox-light",
    "InspiredGitHub",
    "1337",
    "Monokai Extended",
    "Monokai Extended Bright",
    "Monokai Extended Light",
    "Monokai Extended Origin",
    "Nord",
    "OneHalfDark",
    "OneHalfLight",
    "Solarized (dark)",
    "Solarized (light)",
    "Sublime Snazzy",
    "TwoDark",
    "zenburn",
];
const WORKING_ANIMATIONS: [&str; 10] = ["star", "fill", "radar", "arc", "diamond", "flower", "scanner", "braille", "equalizer", "rainbow"];
const WINDOWS_SHELLS: &[&str] = &["auto", "bash", "pwsh", "powershell", "cmd"];
const PONYTAIL: &[&str] = &["off", "lite", "full", "ultra"];
const CAVEMAN: &[&str] = &["off", "full", "ultra", "wenyan"];
const STYLES: &[&str] = &["default", "Proactive", "Concise", "Explanatory", "Learning"];
const SOURCES: &[&str] = &["both", ".agents", ".claude"];
const EDITORS: &[&str] = &["normal", "vim"];
pub(super) const BEHAVIOR_KEYS: &[&str] = &[
    "footer_cost",
    "footer_account",
    "notifications",
    "progress_bar",
    "menu_rows",
    "working_animation",
    "theme",
    "syntax_theme",
    "group_tools",
    "custom_providers",
    "prune_sessions",
    "subagents",
    "accounts",
    "headroom_env",
    "auto_compact",
    "precompute_compaction",
    "reserve_tokens",
    "condense",
    "ponytail",
    "caveman",
    "output_style",
    "memory_mode",
    "shell",
    "shell_snapshot",
    "rtk",
    "context_source",
    "editor_mode",
    "web_search_max_uses",
    "instruction_excludes",
    "claudeMdExcludes",
];

#[derive(Serialize, specta::Type)]
struct SessionBehavior {
    footer_cost: bool,
    footer_account: bool,
    notifications: bool,
    progress_bar: bool,
    menu_rows: String,
    working_animation: String,
    theme: String,
    syntax_theme: String,
    group_tools: String,
    syntax_themes: Vec<String>,
    themes: Vec<String>,
    animations: Vec<String>,
    auto_compact: bool,
    precompute_compaction: bool,
    reserve_tokens: String,
    condense: bool,
    ponytail: String,
    caveman: String,
    output_style: String,
    memory_mode: bool,
    windows: bool,
    shell: String,
    shell_snapshot: bool,
    rtk: bool,
    context_source: String,
    editor_mode: String,
    web_search_max_uses: String,
    instruction_excludes: Vec<String>,
    claude_md_excludes: Vec<String>,
    hidden_exclusions: bool,
}

impl SessionBehavior {
    fn read(settings: &Value) -> Self {
        let choice = |key: &str, options: &[&str], default: &str| settings[key].as_str().filter(|v| options.contains(v)).unwrap_or(default).to_owned();
        let enabled = |key: &str| settings[key].as_bool().unwrap_or(true);
        let mut hidden = false;
        let mut patterns = |key: &str| {
            let mut list = files::strings(&settings[key]);
            let len = list.len();
            list.retain(|v| visible(v) && !v.trim().is_empty());
            hidden |= len != list.len();
            list
        };
        Self {
            footer_cost: enabled("footer_cost"),
            footer_account: enabled("footer_account"),
            notifications: enabled("notifications"),
            progress_bar: enabled("progress_bar"),
            menu_rows: settings["menu_rows"].as_u64().unwrap_or(6).max(1).to_string(),
            working_animation: choice("working_animation", &WORKING_ANIMATIONS, "flower"),
            theme: choice("theme", &THEMES, "auto"),
            syntax_theme: choice("syntax_theme", &SYNTAX_THEMES, "auto"),
            group_tools: choice("group_tools", &["run", "turn"], "run"),
            syntax_themes: SYNTAX_THEMES.into_iter().map(String::from).collect(),
            themes: THEMES.into_iter().map(String::from).collect(),
            animations: WORKING_ANIMATIONS.into_iter().map(String::from).collect(),
            auto_compact: enabled("auto_compact"),
            precompute_compaction: enabled("precompute_compaction"),
            reserve_tokens: settings["reserve_tokens"].as_u64().unwrap_or(16_384).max(4096).to_string(),
            condense: settings["condense"]["enabled"].as_bool().unwrap_or(true),
            ponytail: choice("ponytail", PONYTAIL, "full"),
            caveman: choice("caveman", CAVEMAN, "off"),
            output_style: choice("output_style", STYLES, "default"),
            memory_mode: enabled("memory_mode"),
            windows: cfg!(windows),
            shell: choice("shell", WINDOWS_SHELLS, "auto"),
            shell_snapshot: enabled("shell_snapshot"),
            rtk: enabled("rtk"),
            context_source: choice("context_source", SOURCES, "both"),
            editor_mode: choice("editor_mode", EDITORS, "normal"),
            web_search_max_uses: settings["web_search_max_uses"].as_u64().filter(|v| *v > 0).map(|v| v.to_string()).unwrap_or_default(),
            instruction_excludes: patterns("instruction_excludes"),
            claude_md_excludes: patterns("claudeMdExcludes"),
            hidden_exclusions: hidden,
        }
    }
}

fn ordered(group: &[&str], sort: &str, order: &[String]) -> Vec<String> {
    let mut list = group.iter().map(|name| name.to_string()).collect::<Vec<_>>();
    match sort {
        "alphabetical" => list.sort(),
        "manual" => list.sort_by_key(|name| order.iter().position(|key| key == name).unwrap_or(usize::MAX)),
        _ => {}
    }
    list
}

fn model_keys(home: &Path, settings: &Value) -> Vec<String> {
    let cache = files::read(&home.join(".agents/cache/models.json")).unwrap_or_default();
    let mut keys = Vec::new();
    for row in cache.as_array().into_iter().flatten() {
        if let (Some(provider), Some(id)) = (row["provider"].as_str(), row["id"].as_str()) {
            keys.push(format!("{provider}/{id}"));
        }
    }
    for entry in settings["custom_providers"].as_array().into_iter().flatten() {
        let Some(provider) = entry["name"].as_str() else { continue };
        for row in entry["models"].as_array().into_iter().flatten() {
            if let Some(id) = row["id"].as_str() {
                keys.push(format!("{provider}/{provider}/{id}"));
            }
        }
    }
    keys.extend(settings["context_windows"].as_object().into_iter().flat_map(|map| map.keys()).filter(|key| key.contains('/')).cloned());
    keys.sort();
    keys.dedup();
    keys.retain(|key| !key.contains(char::is_control) && ade_core::log::redact(key) == *key);
    keys
}

fn valid_url(value: &str) -> bool {
    value.is_empty()
        || crate::shell::Url::parse(value)
            .is_ok_and(|url| matches!(url.scheme(), "http" | "https") && url.has_host() && url.username().is_empty() && url.password().is_none() && url.query().is_none() && url.fragment().is_none())
            && ade_core::log::redact(value) == value
}

const EFFORTS: [&str; 9] = ["off", "minimal", "low", "medium", "high", "xhigh", "max", "ultra", "persistent"];
/// How many of them every model is offered whose list names none: the last two are for some Codex models.
const COMMON: usize = 7;
const SPEEDS: [&str; 3] = ["standard", "fast", "ultrafast"];
const TTLS: [&str; 2] = ["5m", "1h"];
const MODES: [&str; 4] = ["ask", "accept edits", "auto", "full access"];
const RULES: [&str; 3] = ["deny", "ask", "allow"];

fn visible(value: &str) -> bool {
    !value.contains(char::is_control) && ade_core::log::redact(value) == value
}

/// Follow cli/src/tui/effort.rs. A provider with no listed levels leaves the whole range available.
fn efforts(home: &Path, model: &str) -> Vec<String> {
    let cache = files::read(&home.join(".agents/cache/models.json")).unwrap_or_default();
    let listed = cache.as_array().into_iter().flatten().find(|row| row["id"] == model).map(|row| files::strings(&row["efforts"])).unwrap_or_default();
    let choices: Vec<_> = EFFORTS.into_iter().filter(|level| listed.iter().any(|e| e == level || (*level == "off" && e == "none"))).map(String::from).collect();
    if choices.is_empty() { EFFORTS[..COMMON].iter().map(ToString::to_string).collect() } else { choices }
}

fn view(home: &Path, settings: &Value) -> ProviderRouting {
    let text = |key: &str| settings[key].as_str().filter(|value| visible(value)).unwrap_or_default().to_owned();
    let choice = |key: &str, options: &[&str], default: &str| settings[key].as_str().filter(|v| options.contains(v)).unwrap_or(default).to_owned();
    let model = settings["model"].as_str().filter(|v| visible(v)).unwrap_or("claude-opus-5-5").to_owned();
    let default_model = text("default_model");
    let efforts = efforts(home, if default_model.is_empty() { &model } else { &default_model });
    let mut hidden_rules = false;
    let rules = RULES
        .into_iter()
        .map(|group| {
            let mut items = files::strings(&settings["permissions"][group]);
            let len = items.len();
            items.retain(|rule| visible(rule));
            hidden_rules |= items.len() != len;
            (group.to_owned(), items)
        })
        .collect();
    let permission_mode = match text("permission_mode").trim().to_ascii_lowercase().as_str() {
        "edits" | "accept-edits" | "accept edits" => "accept edits",
        "full" | "full-access" | "full access" | "yolo" => "full access",
        "auto" => "auto",
        _ => "ask",
    }
    .into();
    let order = files::strings(&settings["provider_order"]);
    let sort = settings["provider_sort"].as_str().filter(|v| matches!(*v, "manual" | "alphabetical")).unwrap_or("default");
    let url = settings["headroom_url"].as_str().filter(|url| valid_url(url)).unwrap_or_default();
    let providers = ordered(MODELS, sort, &order);
    let models = model_keys(home, settings);
    let windows = providers.iter().chain(&models).filter_map(|target| Some((target.clone(), u32::try_from(settings["context_windows"][target].as_u64()?).ok()?))).collect();
    ProviderRouting {
        managed: false,
        locked: vec![],
        custom: custom::read(settings),
        behavior: SessionBehavior::read(settings),
        sandbox: Sandbox::read(settings),
        limits: limits::read(home, settings),
        model,
        default_model,
        efforts,
        thinking: choice("thinking", &EFFORTS, "high"),
        default_thinking: choice("default_thinking", &EFFORTS, ""),
        speed: choice("speed", &SPEEDS, if settings["speed"].is_null() && settings["fast"] == true { "fast" } else { "standard" }),
        cache_ttl: choice("cache_ttl", &TTLS, "5m"),
        message_threads: settings["message_threads"].as_bool().unwrap_or(true),
        reviewer_model: text("reviewer_model"),
        small_model: text("small_model"),
        image_model: text("image_model"),
        permission_mode,
        rules,
        hidden_rules,
        sort: sort.into(),
        providers,
        search: ordered(SEARCH, sort, &order),
        models,
        windows,
        headroom: settings["headroom"] == true,
        url: url.trim_end_matches('/').into(),
        has_token: settings["headroom_token"].as_str().is_some_and(|s| !s.is_empty()),
    }
}

pub(super) fn preferences(home: &Path, change: Option<RoutingEdit>) -> Result<ProviderRouting, String> {
    if let Some(RoutingEdit::OpenCustomProviders) = change {
        let path = custom::editable_path(home)?;
        crate::outside::open(path).map_err(|e| format!("Cannot open the CLI settings file: {e}"))?;
    } else if let Some(change) = change {
        update_settings(home, move |settings| {
            match change {
                RoutingEdit::OpenCustomProviders => unreachable!(),
                RoutingEdit::Limit { key, field, value } => limits::edit(home, settings, key, field, value)?,
                RoutingEdit::Behavior { key, value } => {
                    let parsed = match key.as_str() {
                        "menu_rows" => json!(value.parse::<u8>().ok().filter(|n| matches!(*n, 4 | 6 | 8 | 10 | 12)).ok_or("Unknown CLI setting or choice.")?),
                        "shell" if cfg!(windows) && WINDOWS_SHELLS.contains(&value.as_str()) => json!(value),
                        "theme" if THEMES.contains(&value.as_str()) => json!(value),
                        "working_animation" if WORKING_ANIMATIONS.contains(&value.as_str()) => json!(value),
                        "syntax_theme" if SYNTAX_THEMES.contains(&value.as_str()) => json!(value),
                        "group_tools" if matches!(value.as_str(), "run" | "turn") => json!(value),
                        "footer_cost" | "footer_account" | "notifications" | "progress_bar" => json!(value.parse::<bool>().map_err(|_| "Expected on or off.")?),
                        "ponytail" if PONYTAIL.contains(&value.as_str()) => json!(value),
                        "caveman" if CAVEMAN.contains(&value.as_str()) => json!(value),
                        "output_style" if STYLES.contains(&value.as_str()) => json!(value),
                        "context_source" if SOURCES.contains(&value.as_str()) => json!(value),
                        "editor_mode" if EDITORS.contains(&value.as_str()) => json!(value),
                        "reserve_tokens" => json!(value.parse::<u64>().ok().filter(|n| *n >= 4096).ok_or("Reserve at least 4096 tokens.")?),
                        "web_search_max_uses" if value.is_empty() => Value::Null,
                        "web_search_max_uses" => json!(value.parse::<u64>().ok().filter(|n| *n > 0).ok_or("Enter a positive search limit or leave it empty.")?),
                        "auto_compact" | "precompute_compaction" | "memory_mode" | "rtk" | "shell_snapshot" | "condense" => {
                            let flag = value.parse::<bool>().map_err(|_| "Expected on or off.")?;
                            if key == "precompute_compaction" && flag && settings.get("auto_compact") == Some(&Value::Bool(false)) {
                                return Err("Turn on automatic compaction first.".into());
                            }
                            json!(flag)
                        }
                        _ => return Err("Unknown CLI setting or choice.".into()),
                    };
                    if key == "condense" {
                        settings.entry(key).or_insert_with(|| json!({})).as_object_mut().ok_or("The condense setting must be an object.")?.insert("enabled".into(), parsed);
                    } else {
                        settings.insert(key, parsed);
                    }
                }
                RoutingEdit::Exclusion { key, pattern, remove } => {
                    if !matches!(key.as_str(), "instruction_excludes" | "claudeMdExcludes") || !visible(&pattern) || pattern.trim().is_empty() {
                        return Err("Enter a single file pattern without credentials.".into());
                    }
                    let entries = settings.entry(key).or_insert_with(|| json!([])).as_array_mut().ok_or("Instruction exclusions must be a list.")?;
                    if remove {
                        let at = entries.iter().position(|v| v == &pattern).ok_or("The pattern changed. Reopen settings.")?;
                        entries.remove(at);
                    } else if !entries.iter().any(|v| v == &pattern) {
                        entries.push(json!(pattern));
                    }
                }
                RoutingEdit::Sandbox { mode, network } => {
                    if mode.as_deref().is_some_and(|mode| !SANDBOX_MODES.contains(&mode)) {
                        return Err("Unknown sandbox mode.".into());
                    }
                    let own = sandbox(settings)?;
                    own.extend(mode.map(|mode| ("mode".into(), json!(mode))));
                    own.extend(network.map(|network| ("network".into(), json!(network))));
                }
                RoutingEdit::SandboxPath { path, remove } => {
                    let path = path.trim();
                    // The CLI opens nothing for a relative path, so it must not look saved.
                    if !visible(path) || !(path.starts_with("~/") || Path::new(path).is_absolute()) {
                        return Err("Enter a full folder path, or one that starts with ~/.".into());
                    }
                    let entries = sandbox(settings)?.entry("allow_write").or_insert_with(|| json!([])).as_array_mut().ok_or("The allow_write list must be an array.")?;
                    if remove {
                        let at = entries.iter().position(|v| v == path).ok_or("The folder list changed. Reopen settings.")?;
                        entries.remove(at);
                    } else if !entries.iter().any(|v| v == path) {
                        entries.push(json!(path));
                    }
                }
                RoutingEdit::Preference { key, value } => {
                    let value = value.trim();
                    if !visible(value) {
                        return Err("Use a single value without credentials.".into());
                    }
                    let valid = match key.as_str() {
                        "model" | "thinking" => {
                            let current = view(home, &Value::Object(settings.clone()));
                            if key == "model" {
                                current.default_model.is_empty() && !value.is_empty()
                            } else {
                                current.default_thinking.is_empty() && current.efforts.iter().any(|level| level == value)
                            }
                        }
                        "reviewer_model" | "small_model" | "image_model" => true,
                        "speed" => SPEEDS.contains(&value),
                        "cache_ttl" => TTLS.contains(&value),
                        "permission_mode" => MODES.contains(&value),
                        _ => false,
                    };
                    if !valid {
                        return Err("This preference is pinned or unavailable. Check your CLI settings.".into());
                    }
                    settings.insert(key, json!(value));
                }
                RoutingEdit::MessageThreads { enabled } => {
                    settings.insert("message_threads".into(), json!(enabled));
                }
                RoutingEdit::Rule { group, rule, remove } => {
                    if !RULES.contains(&group.as_str()) || !visible(&rule) {
                        return Err("Choose a permission list and a rule without credentials.".into());
                    }
                    if !remove && let Some(message) = super::hooks::rule_error(&rule) {
                        return Err(message);
                    }
                    let permissions = settings.entry("permissions").or_insert_with(|| json!({})).as_object_mut().ok_or("The permissions setting must be an object.")?;
                    let entries = permissions.entry(group).or_insert_with(|| json!([])).as_array_mut().ok_or("This permission list must be an array.")?;
                    if remove {
                        let i = entries.iter().position(|v| v == &rule).ok_or("The rule changed. Reopen settings.")?;
                        entries.remove(i);
                    } else if !entries.iter().any(|v| v == &rule) {
                        entries.push(json!(rule));
                    }
                }
                RoutingEdit::Sort { value } => {
                    if !matches!(value.as_str(), "default" | "manual" | "alphabetical") {
                        return Err("Unknown provider sort.".into());
                    }
                    settings.insert("provider_sort".into(), json!(value));
                }
                RoutingEdit::Move { search, provider, up } => {
                    let group = if search { SEARCH } else { MODELS };
                    let mut order = files::strings(settings.get("provider_order").unwrap_or(&Value::Null));
                    let mut list = ordered(group, settings.get("provider_sort").and_then(Value::as_str).unwrap_or_default(), &order);
                    let index = list.iter().position(|name| name == &provider).ok_or("Unknown provider.")?;
                    let next = if up { index.saturating_sub(1) } else { (index + 1).min(list.len() - 1) };
                    list.swap(index, next);
                    order.retain(|name| !list.contains(name));
                    list.extend(order);
                    settings.insert("provider_order".into(), json!(list));
                    settings.insert("provider_sort".into(), json!("manual"));
                }
                RoutingEdit::Window { target, forward } => {
                    if !MODELS.contains(&target.as_str()) && !model_keys(home, &Value::Object(settings.clone())).contains(&target) {
                        return Err("Select a provider or a catalog model.".into());
                    }
                    let windows = settings.entry("context_windows").or_insert_with(|| json!({})).as_object_mut().ok_or("The context_windows setting must be an object.")?;
                    let old = windows.get(&target).and_then(Value::as_u64).unwrap_or(0);
                    let next = WINDOWS.iter().position(|n| u64::from(*n) == old).map(|i| if forward { (i + 1) % WINDOWS.len() } else { (i + WINDOWS.len() - 1) % WINDOWS.len() }).unwrap_or(0);
                    if next == 0 {
                        windows.remove(&target);
                    } else {
                        windows.insert(target, json!(WINDOWS[next]));
                    }
                }
                RoutingEdit::Headroom { enabled } => {
                    settings.insert("headroom".into(), json!(enabled));
                }
                RoutingEdit::Url { value } => {
                    let url = value.trim().trim_end_matches('/');
                    if !valid_url(url) {
                        return Err("Use an HTTP or HTTPS address without credentials, query or fragment.".into());
                    }
                    settings.insert("headroom_url".into(), json!(url));
                }
                RoutingEdit::Token { value } => {
                    if value.trim().contains(char::is_control) {
                        return Err("Enter a single line.".into());
                    }
                    settings.insert("headroom_token".into(), json!(value.trim()));
                }
            }
            Ok(())
        })?;
    }
    Ok(view(home, &files::read(&settings_path(home))?))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn opening_settings_preserves_order_and_headroom_stays_private() {
        let home = tempfile::tempdir().unwrap();
        let path = settings_path(home.path());
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let original = r#"{"provider_order":["xai-grok","ddg","future"],"provider_sort":"manual","headroom_token":"example-private-marker","unknown":{"ok":true}}"#;
        std::fs::write(&path, original).unwrap();
        let view = preferences(home.path(), None).unwrap();
        assert_eq!(view.providers[0], "xai-grok");
        assert_eq!(view.providers[1], "anthropic");
        assert_eq!(view.search[0], "ddg");
        assert!(view.has_token);
        assert!(!serde_json::to_string(&view).unwrap().contains("example-private-marker"));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
        let change = |edit| preferences(home.path(), Some(edit));
        let next = change(RoutingEdit::Move { search: true, provider: "ddg".into(), up: false }).unwrap();
        assert_eq!(next.search[0], "searxng");
        assert_eq!(next.providers, view.providers);
        assert_eq!(files::read(&path).unwrap()["provider_order"], json!(["searxng", "ddg", "xai-grok", "future"]));
        assert!(change(RoutingEdit::Url { value: "https://example.test/?secret=hidden".into() }).is_err());
        assert_eq!(files::read(&path).unwrap()["unknown"]["ok"], true);
        assert_eq!(files::read(&path).unwrap()["headroom_token"], "example-private-marker");
    }
}

#[cfg(test)]
mod preference_tests {
    #[test]
    fn windows_shell_is_writable_only_on_windows_and_only_with_known_values() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        let save = |value: &str| preferences(home, Some(RoutingEdit::Behavior { key: "shell".into(), value: value.into() }));
        assert_eq!(SessionBehavior::read(&json!({"shell":"unknown"})).shell, "auto");
        assert!(save("unknown").is_err());
        for value in ["auto", "bash", "pwsh", "powershell", "cmd"] {
            let view = SessionBehavior::read(&json!({"shell":value}));
            assert_eq!(view.windows, cfg!(windows));
            assert_eq!(view.shell, value);
            if cfg!(windows) {
                assert_eq!(save(value).unwrap().behavior.shell, value);
            } else {
                assert!(save(value).is_err());
            }
        }
    }

    #[test]
    fn the_sandbox_and_the_editor_mode_are_the_cli_s_own_keys() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        let path = settings_path(home);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, json!({"sandbox":{"allow_domains":["example.com"]},"future":1}).to_string()).unwrap();
        let change = |edit| preferences(home, Some(edit));
        let initial = preferences(home, None).unwrap();
        assert_eq!((initial.sandbox.mode.as_str(), initial.sandbox.network, initial.behavior.editor_mode.as_str()), ("off", false, "normal"));
        assert_eq!(initial.sandbox.supported, cfg!(unix));
        let mode = |mode: &str| RoutingEdit::Sandbox { mode: Some(mode.into()), network: None };
        for name in ["workspace-write", "read-only", "off"] {
            assert_eq!(change(mode(name)).unwrap().sandbox.mode, name);
        }
        assert!(change(mode("everything")).is_err());
        assert!(change(RoutingEdit::Sandbox { mode: None, network: Some(true) }).unwrap().sandbox.network);
        let folder = |path: &str, remove| RoutingEdit::SandboxPath { path: path.into(), remove };
        assert!(change(folder("shared", false)).is_err() && change(folder("", false)).is_err());
        assert_eq!(change(folder(" ~/shared ", false)).unwrap().sandbox.allow_write, ["~/shared"]);
        assert_eq!(files::read(&path).unwrap()["sandbox"], json!({"allow_domains":["example.com"],"mode":"off","network":true,"allow_write":["~/shared"]}));
        assert!(change(folder("~/shared", true)).unwrap().sandbox.allow_write.is_empty());
        assert!(change(folder("~/shared", true)).is_err());
        let keys = |value: &str| RoutingEdit::Behavior { key: "editor_mode".into(), value: value.into() };
        assert_eq!(change(keys("vim")).unwrap().behavior.editor_mode, "vim");
        assert!(change(keys("emacs")).is_err());
        assert_eq!((&files::read(&path).unwrap()["editor_mode"], &files::read(&path).unwrap()["future"]), (&json!("vim"), &json!(1)));
    }

    #[test]
    fn terminal_display_defaults_and_choices_match_the_cli() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        let initial = preferences(home, None).unwrap().behavior;
        assert!(initial.footer_account && initial.footer_cost && initial.notifications && initial.progress_bar);
        assert_eq!((&*initial.menu_rows, &*initial.working_animation, &*initial.theme, &*initial.syntax_theme, &*initial.group_tools), ("6", "flower", "auto", "auto", "run"));
        let save = |key: &str, value: &str| preferences(home, Some(RoutingEdit::Behavior { key: key.into(), value: value.into() }));
        for key in ["menu_rows", "working_animation", "theme", "syntax_theme", "group_tools", "footer_cost", "footer_account", "notifications", "progress_bar"] {
            assert!(save(key, "not-valid").is_err());
        }
        for (key, value) in [("footer_account", "false"), ("theme", "ansi"), ("syntax_theme", "Dracula"), ("menu_rows", "8"), ("working_animation", "radar")] {
            save(key, value).unwrap();
        }
        let current = save("group_tools", "turn").unwrap().behavior;
        assert!(!current.footer_account && current.footer_cost);
        assert_eq!((&*current.menu_rows, &*current.working_animation, &*current.theme, &*current.syntax_theme, &*current.group_tools), ("8", "radar", "ansi", "Dracula", "turn"));
    }

    #[test]
    fn cli_behavior_keeps_other_settings_and_validates_each_edit() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        let path = settings_path(home);
        let save = |key: &str, value: &str| preferences(home, Some(RoutingEdit::Behavior { key: key.into(), value: value.into() }));
        let initial = preferences(home, None).unwrap().behavior;
        assert!(initial.auto_compact && initial.precompute_compaction && initial.memory_mode && initial.condense && initial.shell_snapshot && initial.rtk);
        assert_eq!((initial.reserve_tokens.as_str(), initial.ponytail.as_str(), initial.caveman.as_str(), initial.context_source.as_str()), ("16384", "full", "off", "both"));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, json!({"condense":{"future":1},"instruction_excludes":["first","hidden\nline"]}).to_string()).unwrap();
        assert!(!save("condense", "false").unwrap().behavior.condense);
        assert_eq!(files::read(&path).unwrap()["condense"]["future"], 1);
        for (key, value) in [("web_search_max_uses", "0"), ("reserve_tokens", "4095"), ("caveman", "super"), ("memory_mode", "1"), ("permissions", "true"), ("output_style", "custom")] {
            assert!(save(key, value).is_err());
        }
        assert_eq!(save("web_search_max_uses", "3").unwrap().behavior.web_search_max_uses, "3");
        save("web_search_max_uses", "").unwrap();
        assert!(files::read(&path).unwrap()["web_search_max_uses"].is_null());
        save("auto_compact", "false").unwrap();
        assert!(save("precompute_compaction", "true").is_err());
        let exclude = |key: &str, remove| preferences(home, Some(RoutingEdit::Exclusion { key: key.into(), pattern: "docs/**".into(), remove }));
        assert!(exclude("permissions", false).is_err());
        let added = exclude("instruction_excludes", false).unwrap().behavior;
        assert!(added.hidden_exclusions);
        assert_eq!(added.instruction_excludes, ["first", "docs/**"]);
        exclude("instruction_excludes", true).unwrap();
        assert_eq!(files::read(&path).unwrap()["instruction_excludes"], json!(["first", "hidden\nline"]));
    }

    use super::*;
    #[test]
    fn cli_settings_keep_pins_model_efforts_and_permission_rules() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        let path = settings_path(home);
        let save = |key: &str, value: &str| preferences(home, Some(RoutingEdit::Preference { key: key.into(), value: value.into() }));
        let defaults = preferences(home, None).unwrap();
        assert_eq!((defaults.model.as_str(), defaults.thinking.as_str(), defaults.permission_mode.as_str()), ("claude-opus-5-5", "high", "ask"));
        assert!(defaults.message_threads);
        std::fs::create_dir_all(home.join(".agents/cache")).unwrap();
        std::fs::write(home.join(".agents/cache/models.json"), json!([{"id":"test","provider":"fixture","efforts":["none","medium","high"]}]).to_string()).unwrap();
        std::fs::write(&path, json!({"default_model":"test","future":12,"permissions":{"deny":["Edit(src/**)"],"future":["untouched"]}}).to_string()).unwrap();
        assert!(save("model", "other").is_err());
        assert!(save("thinking", "max").is_err());
        assert_eq!(save("thinking", "medium").unwrap().efforts, ["off", "medium", "high"]);
        assert!(save("headroom_token", "x").is_err());
        assert!(save("speed", "invalid").is_err());
        let rule = |s: &str, remove| preferences(home, Some(RoutingEdit::Rule { group: "allow".into(), rule: s.into(), remove }));
        assert!(rule("Unknown(words)", false).is_err());
        assert_eq!(rule("Bash(cargo test*)", false).unwrap().rules["allow"], ["Bash(cargo test*)"]);
        assert!(rule("Bash(cargo test*)", true).unwrap().rules["allow"].is_empty());
        let saved = files::read(&path).unwrap();
        assert_eq!(saved["future"], 12);
        assert_eq!(saved["permissions"], json!({"deny":["Edit(src/**)"],"future":["untouched"],"allow":[]}));
    }
}
