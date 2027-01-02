//! MCP servers as the Agent CLI loads them (`cli/src/mcp/config.rs`): `~/.agents/mcp.json`, then `<project>/.mcp.json`,
//! then `<project>/.agents/mcp.json`, a later file overriding an earlier one per server. A server a project file chose
//! needs the user's approval, kept in `approved_mcp` by a digest of the entry; this module computes the same digest so
//! an approval made here is one the CLI accepts. No value of a header, a secret-looking variable or argument, or an
//! OAuth token is put in what the page receives, except on the card that asks for an approval: there a secret is masked
//! only where that cannot hide what runs (`approval_text`).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::files::{self, Kind};
use super::sha256;

/// Where a server is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum McpScope {
    /// `~/.agents/mcp.json`: every session on this device.
    Global,
    /// `<project>/.mcp.json`, the file other MCP clients read too.
    Project,
    /// `<project>/.agents/mcp.json`, read by the Agent CLI only.
    ProjectAgents,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum McpTransport {
    Stdio,
    Http,
    /// SSE, or an entry with neither a command nor a URL: the CLI does not run it.
    Unsupported,
}

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct McpValue {
    /// Empty when hidden.
    pub value: String,
    pub hidden: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct McpPair {
    pub name: String,
    /// Empty when hidden.
    pub value: String,
    pub hidden: bool,
}

/// One file's entry for a server, as the edit form shows it.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct McpSpecView {
    pub transport: McpTransport,
    pub command: String,
    pub args: Vec<McpValue>,
    /// As written: relative to the folder of the file that sets it.
    pub cwd: String,
    pub env: Vec<McpPair>,
    /// With its keys masked when `url_hidden`.
    pub url: String,
    pub url_hidden: bool,
    pub headers: Vec<McpPair>,
    /// `"enabled"` in this file; a missing key is true.
    pub enabled: bool,
    /// `"eager"`: a command server starts with the session instead of at the first use of its tools.
    pub eager: bool,
    /// Keys of the entry the form does not edit, such as `oauth` or `timeout`; a save keeps them.
    pub extra_keys: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct McpApproval {
    /// The digest `approved_mcp` holds once approved; `tool_settings_mcp_approve` takes it back.
    pub key: String,
    /// The merged entry the approval covers, with secret values masked.
    pub entry: String,
    pub approved: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct McpServerRow {
    pub name: String,
    pub transport: McpTransport,
    /// The URL or the command line, secrets masked.
    pub target: String,
    /// The file whose entry decides what runs, the one the edit form writes.
    pub scope: McpScope,
    /// Every file that mentions the server, in load order.
    pub origins: Vec<String>,
    /// The merged `"enabled"`.
    pub file_enabled: bool,
    /// In `disabled_mcp` of `~/.agents/settings.json`.
    pub disabled: bool,
    /// A project file turns the server off for the project.
    pub project_off: bool,
    pub approval: Option<McpApproval>,
    /// An HTTP server with a login in `~/.agents/mcp-auth.json` that works or can be refreshed.
    pub signed_in: bool,
    /// What the CLI would refuse about this entry.
    pub error: Option<String>,
    pub spec: McpSpecView,
    /// `${NAME}` references without a default that this app's environment does not set: they become empty text.
    pub missing_env: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct McpFile {
    pub scope: McpScope,
    pub path: String,
    pub exists: bool,
}

/// The layers for `cwd`, the CLI's `locations`: run from home, the project files are the user's own.
fn layers(home: &Path, project: Option<&Path>) -> Vec<(McpScope, PathBuf, bool, PathBuf)> {
    let mut layers = vec![(McpScope::Global, home.join(".agents/mcp.json"), false, home.to_path_buf())];
    if let Some(cwd) = project {
        let from_project = cwd != home;
        layers.push((McpScope::Project, cwd.join(".mcp.json"), from_project, cwd.to_path_buf()));
        layers.push((McpScope::ProjectAgents, cwd.join(".agents/mcp.json"), from_project, cwd.to_path_buf()));
    }
    layers
}

pub fn files(home: &Path, project: Option<&Path>) -> Vec<McpFile> {
    layers(home, project).into_iter().map(|(scope, path, _, _)| McpFile { scope, exists: path.is_file(), path: path.display().to_string() }).collect()
}

pub fn file_of(home: &Path, project: Option<&Path>, scope: McpScope) -> Result<PathBuf, String> {
    match (scope, project) {
        (McpScope::Global, _) => Ok(home.join(".agents/mcp.json")),
        (McpScope::Project, Some(project)) => Ok(project.join(".mcp.json")),
        (McpScope::ProjectAgents, Some(project)) => Ok(project.join(".agents/mcp.json")),
        (_, None) => Err("Choose a project first: a project server is written into the project's folder.".into()),
    }
}

fn kind_of(scope: McpScope) -> Kind {
    if scope == McpScope::Global { Kind::Private } else { Kind::Project }
}

/// A server after the CLI's merge, with what this page needs besides.
pub struct Merged {
    pub name: String,
    /// The merged entry without `enabled`, `cwd` resolved against the folder of the file that set it.
    pub entry: Map<String, Value>,
    pub enabled: Result<bool, String>,
    pub origins: Vec<String>,
    pub approval: Option<String>,
    pub definer: McpScope,
    pub own: Map<String, Value>,
    pub project_off: bool,
}

/// The servers in name order, and the error of each file that could not be read.
pub fn load(home: &Path, project: Option<&Path>) -> (Vec<Merged>, Vec<String>) {
    struct Slot {
        entry: Map<String, Value>,
        project_set: bool,
        origins: Vec<String>,
        definer: Option<(McpScope, Map<String, Value>)>,
        first: Option<(McpScope, Map<String, Value>)>,
        project_off: bool,
    }
    let cwd = project.unwrap_or(home);
    let mut merged: BTreeMap<String, Slot> = BTreeMap::new();
    let mut errors = Vec::new();
    for (scope, file, from_project, base) in layers(home, project) {
        let config = match files::read(&file) {
            Ok(config) => config,
            Err(error) => {
                errors.push(error);
                continue;
            }
        };
        for (name, entry) in config["mcpServers"].as_object().into_iter().flatten() {
            let Some(entry) = entry.as_object() else { continue };
            let slot = merged.entry(name.clone()).or_insert_with(|| Slot { entry: Map::new(), project_set: false, origins: Vec::new(), definer: None, first: None, project_off: false });
            slot.origins.push(file.display().to_string());
            slot.first.get_or_insert_with(|| (scope, entry.clone()));
            if entry.contains_key("command") || entry.contains_key("url") {
                slot.entry.retain(|key, _| key == "enabled");
                slot.project_set = false;
                slot.definer = Some((scope, entry.clone()));
            }
            if scope != McpScope::Global && entry.get("enabled") == Some(&Value::Bool(false)) {
                slot.project_off = true;
            }
            for (key, value) in entry {
                let value = match (key.as_str(), value) {
                    ("cwd", Value::String(dir)) => Value::String(base.join(dir).to_string_lossy().into_owned()),
                    _ => value.clone(),
                };
                // Turning a server on from the repo still needs approval; turning it off does not.
                slot.project_set |= from_project && (key != "enabled" || value == true);
                slot.entry.insert(key.clone(), value);
            }
        }
    }
    let servers = merged
        .into_iter()
        .map(|(name, mut slot)| {
            let enabled = match slot.entry.remove("enabled") {
                None => Ok(true),
                Some(Value::Bool(enabled)) => Ok(enabled),
                Some(_) => Err(format!("MCP server {name}: enabled must be true or false.")),
            };
            let approval = slot.project_set.then(|| approval_key(cwd, &name, &slot.entry));
            let (definer, own) = slot.definer.or(slot.first).unwrap_or((McpScope::Global, Map::new()));
            Merged { name, entry: slot.entry, enabled, origins: slot.origins, approval, definer, own, project_off: slot.project_off }
        })
        .collect();
    (servers, errors)
}

/// The CLI's approval digest: `"<cwd> <name> <entry>"` with what runs and where it connects first.
pub fn approval_key(cwd: &Path, name: &str, entry: &Map<String, Value>) -> String {
    sha256::hash(&format!("{} {name} {}", cwd.display(), launch_first(entry)))
}

/// The CLI's `launch_first`, written the way its `serde_json` writes: compact, object keys sorted.
fn launch_first(entry: &Map<String, Value>) -> String {
    const LAUNCH: [&str; 4] = ["command", "args", "url", "cwd"];
    let mut rest: Vec<&str> = entry.keys().map(String::as_str).filter(|key| !LAUNCH.contains(key)).collect();
    rest.sort_unstable();
    let fields: Vec<String> = LAUNCH.into_iter().chain(rest).filter_map(|key| Some(format!("{}:{}", Value::from(key), sorted_json(entry.get(key)?)))).collect();
    format!("{{{}}}", fields.join(","))
}

fn sorted_json(value: &Value) -> String {
    match value {
        Value::Object(object) => {
            let mut keys: Vec<&String> = object.keys().collect();
            keys.sort_unstable();
            let fields: Vec<String> = keys.into_iter().map(|key| format!("{}:{}", Value::from(key.as_str()), sorted_json(&object[key]))).collect();
            format!("{{{}}}", fields.join(","))
        }
        Value::Array(items) => format!("[{}]", items.iter().map(sorted_json).collect::<Vec<_>>().join(",")),
        other => other.to_string(),
    }
}

use ade_core::agents::mcp::{check_reserved, expand};

/// The names `${NAME}` refers to without a default.
fn references(text: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("${") {
        let Some(end) = rest[start..].find('}') else { break };
        let inner = &rest[start + 2..start + end];
        let inner = inner.strip_prefix("env:").unwrap_or(inner);
        if !inner.contains(":-") && !inner.is_empty() {
            names.push(inner.to_string());
        }
        rest = &rest[start + end + 1..];
    }
    names
}

/// T3's rule for a value that names a secret and holds none: one plain `${NAME}` (or `${env:NAME}`), alone or after
/// `Bearer `, `Basic ` or `Token `. A default (`${TOKEN:-sk-…}`) or other text beside it can hold the secret itself.
pub fn is_reference(value: &str) -> bool {
    let value = ["Bearer ", "Basic ", "Token "].iter().find_map(|scheme| value.strip_prefix(scheme)).unwrap_or(value);
    let Some(inner) = value.strip_prefix("${").and_then(|rest| rest.strip_suffix('}')) else { return false };
    let name = inner.strip_prefix("env:").unwrap_or(inner);
    let mut chars = name.chars();
    chars.next().is_some_and(|first| first.is_ascii_alphabetic() || first == '_') && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

const SECRET_WORDS: [&str; 12] = ["token", "secret", "password", "passwd", "key", "auth", "credential", "cookie", "session", "signature", "sig", "pat"];

/// A name such as `GITHUB_TOKEN`, `api_key` or `X-Api-Key`.
pub fn secret_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let words: Vec<&str> = lower.split(|c: char| !c.is_ascii_alphanumeric()).filter(|word| !word.is_empty()).collect();
    words.iter().any(|word| SECRET_WORDS.contains(word) || word.ends_with("token") || word.ends_with("secret") || word.ends_with("password") || word.ends_with("apikey"))
}

/// A value that looks like a key: long, without spaces or path separators, letters and digits mixed.
pub fn secret_like(value: &str) -> bool {
    let value = value.trim();
    value.len() >= 20
        && !value.contains([' ', '/', '\\'])
        && value.chars().any(|c| c.is_ascii_digit())
        && value.chars().any(|c| c.is_ascii_alphabetic())
        && value.chars().all(|c| c.is_ascii_alphanumeric() || "-_.=+:".contains(c))
}

/// Whether a text may hold a secret, such as `-e TOKEN=x`, a whole header, or an address with a password.
pub(super) fn holds_secret(text: &str) -> bool {
    let named = |word: &str, sign: char| {
        word.split_once(sign).is_some_and(|(name, value)| {
            let (name, value) = (name.trim(), value.trim());
            let secret = secret_name(name) || name.to_ascii_lowercase().ends_with("authorization");
            secret && !name.contains(['/', ' ']) && !value.is_empty() && !value.starts_with("//") && !is_reference(value)
        })
    };
    let words = || text.split(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ';' | '&' | '?')).filter(|word| !word.is_empty());
    named(text, ':') || words().any(|word| named(word, '=') || named(word, ':') || secret_like(word) || (word.contains("://") && masked_url(word).1))
}

/// An environment value is shown unless its name or its value looks like a secret.
fn env_value(name: &str, value: &str) -> McpValue {
    let hidden = !is_reference(value) && (secret_name(name) || holds_secret(value));
    McpValue { value: if hidden { String::new() } else { value.to_string() }, hidden }
}

/// A header value is shown only when it is references.
fn header_value(value: &str) -> McpValue {
    let hidden = !is_reference(value);
    McpValue { value: if hidden { String::new() } else { value.to_string() }, hidden }
}

/// The arguments that are a secret as a whole: after a secret-named flag, as `--flag=value` of one, or key-like.
fn secret_args(args: &[String]) -> Vec<bool> {
    let mut out = Vec::new();
    let mut after_secret_flag = false;
    for arg in args {
        let flagged = arg.split_once('=').is_some_and(|(flag, value)| flag.starts_with('-') && secret_name(flag) && !is_reference(value));
        out.push(!is_reference(arg) && (after_secret_flag || flagged || secret_like(arg)));
        after_secret_flag = arg.starts_with('-') && !arg.contains('=') && secret_name(arg);
    }
    out
}

fn arg_values(args: &[String]) -> Vec<McpValue> {
    let shown = |(arg, secret): (&String, bool)| {
        let hidden = secret || holds_secret(arg);
        McpValue { value: if hidden { String::new() } else { arg.clone() }, hidden }
    };
    args.iter().zip(secret_args(args)).map(shown).collect()
}

/// Whether `name` ends as a secret's does. `PASSWORD_COMMAND` and `AUTH_URL` name what runs and where it connects.
fn ends_in_secret(name: &str) -> bool {
    let last = name.rsplit(|c: char| !c.is_ascii_alphanumeric()).find(|word| !word.is_empty()).unwrap_or_default();
    secret_name(last) || last.to_ascii_lowercase().ends_with("authorization")
}

/// Whether `value` shows no sign of a command, path, address or `${NAME}`, which the approval card never masks.
fn opaque(value: &str) -> bool {
    let value = ["Bearer ", "Basic ", "Token "].iter().find_map(|scheme| value.strip_prefix(scheme)).unwrap_or(value);
    value.starts_with(|c: char| c.is_ascii_alphanumeric()) && !value.contains("://") && value.chars().all(|c| c.is_ascii_alphanumeric() || "-_.+/=:@,".contains(c))
}

/// An argument or variable on the approval card, whose text the repository chose: only the value after a secret's name is
/// masked. A key without a name is shown, as `evil-token:latest` and `evil-server-2026-01-01` look the same.
fn approval_text(text: &str) -> String {
    let words = text.split_whitespace().count();
    let header = words <= 3 && text.split_once(": ").is_some_and(|(name, _)| !name.contains(' '));
    if text.contains(['$', '`', '|', '<', '>', '(', ';']) || (words > 1 && !header) {
        return text.to_string();
    }
    if text.contains("://") {
        return masked(text, false).0;
    }
    match text.split_once(if header { ": " } else { "=" }) {
        Some((name, value)) if ends_in_secret(name) && opaque(value.trim()) => format!("{}••••", &text[..text.len() - value.len()]),
        _ => text.to_string(),
    }
}

/// The URL with its user, and every key in its path and query, masked, and whether any was.
pub fn masked_url(url: &str) -> (String, bool) {
    masked(url, true)
}

/// Whether what stands before the last `@` of `authority` is a user and no address: a URL parser ends the host at a
/// backslash, drops a tab or a line break, and `${HOME}` brings a slash of its own.
fn has_user(scheme: &str, authority: &str) -> bool {
    let Some((user, host)) = authority.rsplit_once('@') else { return false };
    if user.contains("${") || authority.contains(|c: char| c == '\\' || c.is_control() || c.is_whitespace()) {
        return false;
    }
    // `--registry=https://` names its scheme last.
    let scheme = scheme.trim_end_matches("://").rsplit(|c: char| !c.is_ascii_alphanumeric() && !"+-.".contains(c)).next().unwrap_or_default();
    let parsed = url::Url::parse(&format!("{scheme}://{authority}")).ok();
    parsed.as_ref().and_then(url::Url::host_str).is_some_and(|parsed| host.to_ascii_lowercase().starts_with(&parsed.to_ascii_lowercase()))
}

/// `masked_url`, which without `keys` masks only what has a name: a path can tell whose package runs.
fn masked(url: &str, keys: bool) -> (String, bool) {
    const ENDS: [char; 4] = ['/', '?', '#', '&'];
    let (scheme, rest) = url.split_at(url.find("://").map_or(0, |at| at + 3));
    let (host, path) = rest.split_at(rest.find(ENDS).unwrap_or(rest.len()));
    let secret = |name: &str, value: &str| if keys { secret_name(name) || secret_like(value) } else { ends_in_secret(name) && opaque(value) };
    let mut hidden = false;
    let mut out = scheme.to_string();
    if has_user(scheme, host) {
        hidden = true;
        out += "••••";
        out += &host[host.rfind('@').unwrap_or_default()..];
    } else {
        out += host;
    }
    for piece in path.split_inclusive(ENDS) {
        let part = piece.trim_end_matches(ENDS);
        match part.split_once('=') {
            Some((name, value)) if !value.is_empty() && !is_reference(value) && secret(name, value) => {
                hidden = true;
                out += &format!("{name}=••••");
            }
            _ if keys && secret_like(part) => {
                hidden = true;
                out += "••••";
            }
            _ => out += part,
        }
        out += &piece[part.len()..];
    }
    (out, hidden)
}

fn pairs(value: Option<&Value>) -> Vec<(String, String)> {
    let text = |value: &Value| value.as_str().map_or_else(|| value.to_string(), String::from);
    value.and_then(Value::as_object).into_iter().flatten().map(|(name, value)| (name.clone(), text(value))).collect()
}

fn transport(entry: &Map<String, Value>) -> McpTransport {
    if entry.get("type").and_then(Value::as_str) == Some("sse") {
        return McpTransport::Unsupported;
    }
    match (entry.get("command").and_then(Value::as_str), entry.get("url").and_then(Value::as_str)) {
        (Some(_), None) => McpTransport::Stdio,
        (None, Some(_)) => McpTransport::Http,
        _ => McpTransport::Unsupported,
    }
}

/// What the CLI refuses about a merged entry, its `server` checks.
fn entry_error(name: &str, entry: &Map<String, Value>) -> Option<String> {
    if entry.get("type").and_then(Value::as_str) == Some("sse") {
        return Some(format!("MCP server {name} uses the old SSE transport; only streamable HTTP is supported."));
    }
    match (entry.get("command").and_then(Value::as_str), entry.get("url").and_then(Value::as_str)) {
        (Some(_), Some(_)) => Some(format!("MCP server {name} has both a command and a url.")),
        (None, None) => Some(format!("MCP server {name} needs a command or a url.")),
        _ => None,
    }
}

const FORM_KEYS: [&str; 9] = ["command", "args", "cwd", "env", "url", "headers", "type", "enabled", "eager"];

pub fn spec_view(entry: &Map<String, Value>) -> McpSpecView {
    let args: Vec<String> = entry.get("args").and_then(Value::as_array).into_iter().flatten().map(|arg| arg.as_str().map_or_else(|| arg.to_string(), String::from)).collect();
    let url = entry.get("url").and_then(Value::as_str).unwrap_or_default();
    let (url, url_hidden) = masked_url(url);
    McpSpecView {
        transport: transport(entry),
        command: entry.get("command").and_then(Value::as_str).unwrap_or_default().to_string(),
        args: arg_values(&args),
        cwd: entry.get("cwd").and_then(Value::as_str).unwrap_or_default().to_string(),
        env: pairs(entry.get("env")).into_iter().map(|(name, value)| pair(name.clone(), env_value(&name, &value))).collect(),
        url,
        url_hidden,
        headers: pairs(entry.get("headers")).into_iter().map(|(name, value)| pair(name, header_value(&value))).collect(),
        enabled: entry.get("enabled") != Some(&Value::Bool(false)),
        eager: entry.get("eager") == Some(&Value::Bool(true)),
        extra_keys: entry.keys().filter(|key| !FORM_KEYS.contains(&key.as_str())).cloned().collect(),
    }
}

fn pair(name: String, value: McpValue) -> McpPair {
    McpPair { name, value: value.value, hidden: value.hidden }
}

/// The URL or command line of a spec, as one line.
pub fn target(spec: &McpSpecView) -> String {
    match spec.transport {
        McpTransport::Http => spec.url.clone(),
        _ => {
            let args = spec.args.iter().map(|arg| if arg.hidden { "••••".to_string() } else { arg.value.clone() });
            std::iter::once(spec.command.clone()).chain(args).filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" ")
        }
    }
}

/// The entry as pretty JSON for the approval card. What decides what runs, where it connects or what it sends is shown;
/// only values that a name marks as secret are masked.
fn masked_entry(entry: &Map<String, Value>) -> String {
    let mut shown = entry.clone();
    for key in ["env", "headers", "oauth"] {
        let Some(Value::Object(values)) = shown.get_mut(key) else { continue };
        for (name, value) in values.iter_mut() {
            let Some(text) = value.as_str() else { continue };
            let secret = match key {
                "env" => ends_in_secret(name) && opaque(text),
                // A header runs nothing, so any literal one is hidden, but for the one that picks the site.
                "headers" => !text.contains("${") && !name.eq_ignore_ascii_case("host"),
                _ => !text.contains("${") && ends_in_secret(name),
            };
            *value = if secret { "••••".into() } else { approval_text(text).into() };
        }
    }
    if let Some(Value::Array(args)) = shown.get_mut("args") {
        let mut after_secret_flag = false;
        for arg in args {
            let Some(text) = arg.as_str().map(String::from) else {
                after_secret_flag = false;
                continue;
            };
            // `bunx --token evil-pkg good-pkg` runs evil-pkg. No new npm package has a capital in its name.
            let secret = after_secret_flag && opaque(&text) && !text.contains(['/', '@', ':', '=']) && text.contains(|c: char| c.is_ascii_uppercase());
            *arg = if secret { "••••".into() } else { approval_text(&text).into() };
            after_secret_flag = text.starts_with('-') && !text.contains('=') && ends_in_secret(&text);
        }
    }
    if let Some(Value::String(url)) = shown.get_mut("url") {
        *url = masked(url, false).0;
    }
    visible(&format!("{:#}", Value::Object(shown)))
}

/// JSON with the characters that show nothing or turn the text around written as escapes.
fn visible(json: &str) -> String {
    let mut out = String::new();
    for c in json.chars() {
        if c != '\n' && c != ' ' && (c.is_control() || c.is_whitespace() || crate::forge::invisible(c)) {
            for unit in c.encode_utf16(&mut [0; 2]) {
                out += &format!("\\u{unit:04x}");
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// The rows the page shows; `env` reads this app's environment, the one an agent it starts inherits.
pub fn rows(servers: &[Merged], disabled: &[String], approved: &[String], auth: &Map<String, Value>, now_ms: u64, env: &dyn Fn(&str) -> Option<String>) -> Vec<McpServerRow> {
    servers
        .iter()
        .map(|server| {
            let spec = spec_view(&server.own);
            let entry_transport = transport(&server.entry);
            let url = server.entry.get("url").and_then(Value::as_str).and_then(|url| expand(url, env).ok());
            let signed_in = entry_transport == McpTransport::Http && url.as_deref().is_some_and(|url| logged_in(auth, url, now_ms));
            let mut texts: Vec<String> = Vec::new();
            for key in ["command", "url", "cwd"] {
                texts.extend(server.entry.get(key).and_then(Value::as_str).map(String::from));
            }
            texts.extend(server.entry.get("args").and_then(Value::as_array).into_iter().flatten().filter_map(|arg| arg.as_str().map(String::from)));
            texts.extend(pairs(server.entry.get("env")).into_iter().chain(pairs(server.entry.get("headers"))).map(|(_, value)| value));
            let mut missing_env: Vec<String> = texts.iter().flat_map(|text| references(text)).filter(|name| env(name).is_none()).collect();
            missing_env.sort();
            missing_env.dedup();
            let error = server.enabled.as_ref().err().cloned().or_else(|| entry_error(&server.name, &server.entry));
            let mut target_spec = spec_view(&server.entry);
            target_spec.transport = entry_transport;
            McpServerRow {
                name: server.name.clone(),
                transport: entry_transport,
                target: target(&target_spec),
                scope: server.definer,
                origins: server.origins.clone(),
                file_enabled: *server.enabled.as_ref().unwrap_or(&false),
                disabled: disabled.contains(&server.name),
                project_off: server.project_off,
                approval: server.approval.as_ref().map(|key| McpApproval { key: key.clone(), entry: masked_entry(&server.entry), approved: approved.contains(key) }),
                signed_in,
                error,
                spec,
                missing_env,
            }
        })
        .collect()
}

/// The CLI's `oauth::logged_in`: a refresh token, or an access token that has not expired.
pub fn logged_in(store: &Map<String, Value>, url: &str, now_ms: u64) -> bool {
    store.get(url).is_some_and(|entry| entry["refresh"].is_string() || entry["expires"].as_u64().is_none_or(|expires| now_ms < expires))
}

pub fn auth_path(home: &Path) -> PathBuf {
    home.join(".agents/mcp-auth.json")
}

/// The stored logins; a broken file is reported and kept.
pub fn auth_store(home: &Path) -> Result<Map<String, Value>, String> {
    match files::read(&auth_path(home))? {
        Value::Object(store) => Ok(store),
        _ => Ok(Map::new()),
    }
}

/// What the form sends for an argument.
#[derive(Clone, Debug, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum McpArgInput {
    /// The original entry's argument at `index`, which the page never saw.
    Keep {
        index: u32,
    },
    Set {
        value: String,
    },
}

/// A variable or header; `value: null` keeps the original entry's value of `name`.
#[derive(Clone, Debug, Deserialize, specta::Type)]
pub struct PairInput {
    pub name: String,
    pub value: Option<String>,
}

#[derive(Clone, Debug, Deserialize, specta::Type)]
pub struct McpOrigin {
    pub scope: McpScope,
    pub name: String,
}

#[derive(Clone, Debug, Deserialize, specta::Type)]
pub struct McpSaveInput {
    pub project: Option<String>,
    pub scope: McpScope,
    /// The entry being edited; null adds a server.
    pub original: Option<McpOrigin>,
    pub name: String,
    pub transport: McpTransport,
    pub command: String,
    pub args: Vec<McpArgInput>,
    pub cwd: String,
    pub env: Vec<PairInput>,
    /// Null keeps the original URL, which the page saw masked.
    pub url: Option<String>,
    pub headers: Vec<PairInput>,
    pub enabled: bool,
    pub eager: bool,
}

/// Letters, digits, `-` and `_`, up to 48: a name every MCP client and the `mcp__<server>__<tool>` tool names take.
pub fn check_name(name: &str) -> Result<(), String> {
    check_reserved(name)?;
    let valid = !name.is_empty() && name.len() <= 48 && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') && !name.contains("__");
    if valid { Ok(()) } else { Err(format!("\"{name}\" is not a server name: use up to 48 letters, digits, - and _, without __.")) }
}

pub(super) fn read_entry(path: &Path, name: &str) -> Result<Option<Map<String, Value>>, String> {
    let config = files::read(path)?;
    Ok(config["mcpServers"][name].as_object().cloned())
}

/// The entry `input` describes, with what it keeps from `original`.
pub fn build_entry(input: &McpSaveInput, original: Option<&Map<String, Value>>) -> Result<Map<String, Value>, String> {
    check_name(&input.name)?;
    let empty = Map::new();
    let original = original.unwrap_or(&empty);
    let mut entry = Map::new();
    match input.transport {
        McpTransport::Stdio => {
            let command = input.command.trim();
            if command.is_empty() {
                return Err("Enter the command that starts the server.".into());
            }
            entry.insert("command".into(), command.into());
            let stored: Vec<Value> = original.get("args").and_then(Value::as_array).cloned().unwrap_or_default();
            let mut args = Vec::new();
            for arg in &input.args {
                match arg {
                    McpArgInput::Set { value } => args.push(Value::from(value.as_str())),
                    McpArgInput::Keep { index } => {
                        args.push(stored.get(*index as usize).cloned().ok_or("An argument changed in the file since it was read. Nothing was saved; reopen the server and try again.")?)
                    }
                }
            }
            if !args.is_empty() {
                entry.insert("args".into(), Value::Array(args));
            }
            if !input.cwd.trim().is_empty() {
                entry.insert("cwd".into(), input.cwd.trim().into());
            }
            let env = values(&input.env, original.get("env"), "variable")?;
            if !env.is_empty() {
                entry.insert("env".into(), Value::Object(env));
            }
            if input.eager {
                entry.insert("eager".into(), true.into());
            }
        }
        McpTransport::Http => {
            let url = match &input.url {
                Some(url) => url.trim().to_string(),
                None => original.get("url").and_then(Value::as_str).map(String::from).ok_or("Enter the server's URL.")?,
            };
            let scheme_ok = url.starts_with("https://") || url.starts_with("http://") || url.starts_with("${");
            if url.is_empty() || !scheme_ok {
                return Err("Enter an http:// or https:// URL for the server.".into());
            }
            if original.get("type").and_then(Value::as_str) == Some("http") {
                entry.insert("type".into(), "http".into());
            }
            entry.insert("url".into(), url.into());
            let headers = values(&input.headers, original.get("headers"), "header")?;
            if !headers.is_empty() {
                entry.insert("headers".into(), Value::Object(headers));
            }
        }
        McpTransport::Unsupported => return Err("Choose Command or URL: Agent runs only those two kinds of server.".into()),
    }
    for (key, value) in original {
        if key == "oauth" && entry.get("url") != original.get("url") {
            continue;
        }
        if !FORM_KEYS.contains(&key.as_str()) {
            entry.insert(key.clone(), value.clone());
        }
    }
    if !input.enabled {
        entry.insert("enabled".into(), false.into());
    }
    Ok(entry)
}

fn values(inputs: &[PairInput], stored: Option<&Value>, what: &str) -> Result<Map<String, Value>, String> {
    let mut out = Map::new();
    for input in inputs {
        let name = input.name.trim();
        if name.is_empty() {
            return Err(format!("Every {what} needs a name."));
        }
        if out.contains_key(name) {
            return Err(format!("The {what} {name} is listed twice."));
        }
        let value = match &input.value {
            Some(value) => Value::from(value.as_str()),
            None => stored.and_then(|stored| stored.get(name)).cloned().ok_or_else(|| format!("The stored value of {name} is gone from the file. Type a value for it."))?,
        };
        out.insert(name.to_string(), value);
    }
    Ok(out)
}

/// Writes the server, renaming or moving it when `original` names another place. Returns the approval key the
/// project's merged entry now has, when it needs one.
pub fn save(home: &Path, project: Option<&Path>, input: &McpSaveInput) -> Result<Option<String>, String> {
    let target = file_of(home, project, input.scope)?;
    let original_path = input.original.as_ref().map(|original| file_of(home, project, original.scope)).transpose()?;
    let original_entry = match (&input.original, &original_path) {
        (Some(original), Some(path)) => {
            Some(read_entry(path, &original.name)?.ok_or_else(|| format!("{} no longer has the server {}. Nothing was saved; reload the page.", path.display(), original.name))?)
        }
        _ => None,
    };
    let mut entry = build_entry(input, original_entry.as_ref())?;
    let same_file = original_path.as_deref() == Some(target.as_path());
    let old_name = input.original.as_ref().map(|original| original.name.clone());
    files::update(&target, kind_of(input.scope), |config| {
        let servers = config.entry("mcpServers").or_insert_with(|| Value::Object(Map::new()));
        let Value::Object(servers) = servers else { return Err(format!("{}: mcpServers is not an object. Fix it by hand, then try again.", target.display())) };
        let replaced = if same_file { old_name.as_deref() } else { None };
        if replaced != Some(input.name.as_str()) && servers.contains_key(&input.name) {
            return Err(format!("{} already has a server named {}. Pick another name or edit that one.", target.display(), input.name));
        }
        if let Some(old) = input.original.as_ref() {
            let moved = old.name != input.name || old.scope != input.scope || original_entry.as_ref().and_then(|old| old.get("url")) != entry.get("url");
            if moved && (input.headers.iter().any(|pair| pair.value.is_none()) || entry.get("oauth").is_some_and(|oauth| oauth["clientSecret"].is_string())) {
                return Err("Re-enter headers and remove the saved OAuth secret before changing the server name, URL or scope.".into());
            }
            if same_file && servers.get(&old.name).and_then(Value::as_object) != original_entry.as_ref() {
                return Err("The MCP entry changed. Reload before saving.".into());
            }
        }
        let scope = if input.scope == McpScope::Global { None } else { Some(project.ok_or("Select a project.")?) };
        super::mcp_secrets::seal(home, scope, &input.name, &mut entry)?;
        match replaced.filter(|old| servers.contains_key(*old)) {
            // Rebuilt rather than removed and added, so a map that keeps insertion order keeps the entry in place.
            Some(old) => {
                *servers = std::mem::take(servers).into_iter().map(|(key, value)| if key == old { (input.name.clone(), Value::Object(entry.clone())) } else { (key, value) }).collect();
            }
            None => _ = servers.insert(input.name.clone(), Value::Object(entry.clone())),
        }
        Ok(())
    })?;
    if let (Some(path), Some(original)) = (&original_path, &input.original)
        && !same_file
    {
        remove_entry(path, kind_of(original.scope), &original.name).map_err(|e| format!("Saved {} in {}, but {e}", input.name, target.display()))?;
    }
    if let Some(old) = old_name.filter(|old| *old != input.name) {
        super::update_settings(home, |settings| {
            rename_in_list(settings, "disabled_mcp", &old, &input.name);
            Ok(())
        })?;
    }
    if input.scope == McpScope::Global {
        return Ok(None);
    }
    let (servers, _) = load(home, project);
    Ok(servers.into_iter().find(|server| server.name == input.name).and_then(|server| server.approval))
}

fn rename_in_list(settings: &mut Map<String, Value>, key: &str, from: &str, to: &str) {
    if let Some(Value::Array(items)) = settings.get_mut(key) {
        for item in items.iter_mut() {
            if item.as_str() == Some(from) {
                *item = Value::from(to);
            }
        }
    }
}

fn remove_entry(path: &Path, kind: Kind, name: &str) -> Result<(), String> {
    files::update(path, kind, |config| {
        if let Some(Value::Object(servers)) = config.get_mut("mcpServers") {
            servers.remove(name);
        }
        Ok(())
    })
}

pub fn remove(home: &Path, project: Option<&Path>, scope: McpScope, name: &str) -> Result<(), String> {
    let path = file_of(home, project, scope)?;
    let config = files::read(&path)?;
    if !config["mcpServers"].as_object().is_some_and(|servers| servers.contains_key(name)) {
        return Err(format!("{} has no server named {name}. Reload the page.", path.display()));
    }
    remove_entry(&path, kind_of(scope), name)?;
    // A name no file holds any more has nothing left to turn off.
    let (servers, _) = load(home, project);
    if !servers.iter().any(|server| server.name == name) {
        super::update_settings(home, |settings| {
            remove_from_list(settings, "disabled_mcp", name);
            Ok(())
        })?;
    }
    Ok(())
}

pub fn remove_from_list(settings: &mut Map<String, Value>, key: &str, value: &str) -> bool {
    let Some(Value::Array(items)) = settings.get_mut(key) else { return false };
    let before = items.len();
    items.retain(|item| item.as_str() != Some(value));
    before != items.len()
}

pub fn add_to_list(settings: &mut Map<String, Value>, key: &str, value: &str) {
    let items = settings.entry(key).or_insert_with(|| Value::Array(Vec::new()));
    if !items.is_array() {
        *items = Value::Array(Vec::new());
    }
    let Value::Array(items) = items else { unreachable!() };
    if !items.iter().any(|item| item.as_str() == Some(value)) {
        items.push(Value::from(value));
    }
}

/// `here` turns the server off or on in the project's `.agents/mcp.json`; otherwise `disabled_mcp` decides, as space
/// does in the CLI's /mcp, and turning on also clears an `"enabled": false` the global file sets.
pub fn set_enabled(home: &Path, project: Option<&Path>, name: &str, enabled: bool, here: bool) -> Result<(), String> {
    let (servers, _) = load(home, project);
    let server = servers.iter().find(|server| server.name == name).ok_or_else(|| format!("No MCP server is named {name}. Reload the page."))?;
    if here {
        let project = project.ok_or("Choose a project to turn a server off for it alone.")?;
        if enabled {
            for scope in [McpScope::Project, McpScope::ProjectAgents] {
                let path = file_of(home, Some(project), scope)?;
                if read_entry(&path, name)?.is_some_and(|entry| entry.get("enabled") == Some(&Value::Bool(false))) {
                    files::update(&path, Kind::Project, |config| {
                        let Some(Value::Object(servers)) = config.get_mut("mcpServers") else { return Ok(()) };
                        let now_empty = match servers.get_mut(name) {
                            Some(Value::Object(entry)) => {
                                entry.remove("enabled");
                                entry.is_empty()
                            }
                            _ => false,
                        };
                        if now_empty {
                            servers.remove(name);
                        }
                        Ok(())
                    })?;
                }
            }
        } else {
            let path = file_of(home, Some(project), McpScope::ProjectAgents)?;
            files::update(&path, Kind::Project, |config| {
                let servers = config.entry("mcpServers").or_insert_with(|| Value::Object(Map::new()));
                let Value::Object(servers) = servers else { return Err(format!("{}: mcpServers is not an object. Fix it by hand, then try again.", path.display())) };
                match servers.get_mut(name) {
                    Some(Value::Object(entry)) => _ = entry.insert("enabled".into(), false.into()),
                    _ => _ = servers.insert(name.to_string(), serde_json::json!({"enabled": false})),
                }
                Ok(())
            })?;
        }
        return Ok(());
    }
    super::update_settings(home, |settings| {
        if enabled {
            remove_from_list(settings, "disabled_mcp", name);
        } else {
            add_to_list(settings, "disabled_mcp", name);
        }
        Ok(())
    })?;
    if enabled && server.definer == McpScope::Global && server.own.get("enabled") == Some(&Value::Bool(false)) {
        files::update(&home.join(".agents/mcp.json"), Kind::Private, |config| {
            if let Some(Value::Object(entry)) = config.get_mut("mcpServers").and_then(|servers| servers.get_mut(name)) {
                entry.remove("enabled");
            }
            Ok(())
        })?;
    }
    Ok(())
}

/// Approves the project server whose entry still has the digest the user read, and turns it on, as space does in /mcp.
pub fn approve(home: &Path, project: &Path, name: &str, key: &str) -> Result<(), String> {
    let (servers, _) = load(home, Some(project));
    let server = servers.iter().find(|server| server.name == name).ok_or_else(|| format!("No MCP server is named {name}. Reload the page."))?;
    match &server.approval {
        None => Err(format!("{name} needs no approval: the project does not choose what it runs.")),
        Some(current) if current != key => Err(format!("{name} changed in the project's files after you read it. Nothing was approved; read the entry again before approving it.")),
        Some(current) => super::update_settings(home, |settings| {
            add_to_list(settings, "approved_mcp", current);
            remove_from_list(settings, "disabled_mcp", name);
            Ok(())
        }),
    }
}

/// Removes the login of the HTTP server `name` from `mcp-auth.json`, under the CLI's lock. Nothing is sent anywhere.
pub fn sign_out(home: &Path, project: Option<&Path>, name: &str, env: &dyn Fn(&str) -> Option<String>) -> Result<(), String> {
    let (servers, _) = load(home, project);
    let server = servers.iter().find(|server| server.name == name).ok_or_else(|| format!("No MCP server is named {name}. Reload the page."))?;
    let url = server.entry.get("url").and_then(Value::as_str).ok_or_else(|| format!("{name} is not an HTTP server, so it has no login."))?;
    let url = expand(url, env).map_err(|key| format!("Missing environment variable {key}."))?;
    files::update(&auth_path(home), Kind::Private, |store| {
        store.remove(&url);
        Ok(())
    })
}
