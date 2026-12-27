//! This computer's settings as a linked one reads and changes them (ADR 0010): a closed list of keys, what each needs
//! of the link's access, and the change itself, written by the same functions as a change made in this window. All of it
//! is checked here, on the computer that is changed; the other one's window only shows what it was told.
//!
//! The right to do any of it is the link's own (`Inbound::settings`), given with the invitation. Not on the list, at
//! any access: which program runs for an agent and with which arguments, and folders, for they name things of one
//! computer; and what only a window reads.

use ade_core::agents;
use ade_core::event::{SECRET, mode_within};
use ade_core::log::redact;
use ade_core::store::Store;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::providers::defaults;
use crate::settings::{self as page, FieldKind, McpEntry, SettingField, SettingsGroup};

use super::access::Access;

/// A computer's settings for another one: what it may read, and what of that it may change (`SettingField::locked`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, specta::Type)]
pub struct HostSettings {
    pub pages: Vec<SettingsGroup>,
    pub mcp_servers: Vec<McpEntry>,
    /// Why the MCP servers cannot be changed; empty when they can.
    pub mcp_locked: String,
    /// The projects whose own settings can be read and changed; none when a project's were asked for.
    pub projects: Vec<HostProject>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct HostProject {
    pub path: String,
    pub name: String,
    /// The same for every checkout of the project, on any computer; empty for a folder without a known remote.
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(deny_unknown_fields)]
pub struct Change {
    /// A project's own settings, or the computer's `settings.json`.
    pub project: Option<String>,
    pub edit: Edit,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Edit {
    /// Null goes back to what the layers under the scope say.
    Set {
        path: Vec<String>,
        value: Value,
    },
    /// A text field's key, as it was typed.
    Type {
        path: Vec<String>,
        typed: String,
    },
    AddServer {
        name: String,
        target: String,
    },
    RemoveServer {
        name: String,
    },
}

/// Why a change is refused before it reaches the settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub code: &'static str,
    pub message: String,
}

/// The routes a link reads and changes them through.
pub const READ: &str = "settings";
pub const CHANGE: &str = "settings-set";
/// Every refusal's code starts with this: the link works, so the other computer does not mark it as failing.
pub const REFUSED: &str = "settings_";

fn refusal(code: &'static str, message: impl Into<String>) -> Refusal {
    Refusal { code, message: message.into() }
}

/// What a key needs of a link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Needs {
    /// Any access that changes something.
    Any,
    /// Turning it on gives agents or other computers more, which takes full access; turning it off does not.
    FullToTurnOn,
    /// It decides what runs on that computer.
    Full,
    /// The mode an agent's sessions start in: no looser than the link's own.
    Mode,
}

/// The closed list. None is not on it.
fn needs(path: &[&str]) -> Option<Needs> {
    Some(match path {
        ["defaultThreadEnvMode" | "newWorktreesStartFromOrigin" | "resume_on_start" | "keep_awake" | "run_in_background" | "hibernate_minutes" | "handoff_tokens" | "promptSuggestionsEnabled"] => {
            Needs::Any
        }
        ["notifications", "notificationMode" | "inAppNotificationsEnabled" | "finished" | "needsYou"] => Needs::Any,
        ["worktree", "branchPrefix" | "branchNamingMode" | "branchNamePrefix" | "branchNameInstructions" | "startFrom" | "sparse" | "submodules" | "repositories"] => Needs::Any,
        ["wake", "checks" | "review" | "merge" | "conflict" | "command"] => Needs::Any,
        ["enableAgentBrowserAccess" | "enablePreviewTunnel"] => Needs::FullToTurnOn,
        ["env" | "defaultProjectScripts" | "mcp_servers"] | ["scripts", "setup" | "cleanup"] | ["worktree", "shared"] => Needs::Full,
        ["agents", name, "mode"] if agents::KNOWN.iter().any(|known| known.name == *name) => Needs::Mode,
        _ => return None,
    })
}

const READ_ONLY: &str = "This link reads only, so it changes no settings.";
const FULL: &str = "Only a link with full access may change this.";

/// Whether a link of `access` may make `change`. The policy and the value itself are the settings' to check.
pub fn allowed(access: Access, change: &Change) -> Result<(), Refusal> {
    let level = |message: &str| Err(refusal("settings_level", message));
    if !access.operates() {
        return level(READ_ONLY);
    }
    let servers = ["mcp_servers".to_string()];
    let (path, value) = match &change.edit {
        Edit::Set { path, value } => (path.as_slice(), Some(value)),
        Edit::Type { path, .. } => (path.as_slice(), None),
        Edit::AddServer { .. } | Edit::RemoveServer { .. } => (servers.as_slice(), None),
    };
    let path: Vec<&str> = path.iter().map(String::as_str).collect();
    // A list or a map comes as its own edit or as typed text, which is checked entry by entry; whole it can only go back.
    let whole = |value: &&Value| match path[..] {
        ["mcp_servers"] => true,
        ["env" | "defaultProjectScripts"] => !value.is_null(),
        _ => false,
    };
    let needs = needs(&path).filter(|_| value.filter(whole).is_none()).ok_or_else(|| refusal("settings_key", "This setting cannot be changed from another computer."))?;
    if let Some(name) = secret_in(change) {
        return Err(refusal(
            "settings_secret",
            format!("{name} looks like a secret, and secrets are not sent to another computer. Set it there, or give keychain:<service> or op://vault/item/field."),
        ));
    }
    match needs {
        Needs::Any => Ok(()),
        Needs::FullToTurnOn if access == Access::Full || value == Some(&Value::Bool(false)) => Ok(()),
        Needs::Full if access == Access::Full => Ok(()),
        Needs::FullToTurnOn => level("Only a link with full access may turn this on."),
        Needs::Full => level(FULL),
        Needs::Mode if change.project.is_some() => Err(refusal("settings_key", "An agent's starting mode is a setting of the computer, not of a project.")),
        Needs::Mode => {
            let limit = access.mode().unwrap_or("plan");
            match value {
                Some(Value::String(mode)) if mode_within(mode, limit) => Ok(()),
                // Without a mode of its own an agent starts in the one it brings, which may be looser.
                Some(Value::Null) if access == Access::Full => Ok(()),
                Some(Value::Null) => level(FULL),
                _ => level(&format!("This link allows {limit} at most.")),
            }
        }
    }
}

/// What in `change` looks like a secret in clear text, by its name or as "This value". A mask and a reference to a
/// secret store are not one.
fn secret_in(change: &Change) -> Option<String> {
    let shown = |text: &str| (masked(text) != text).then(|| "This value".to_string());
    match &change.edit {
        Edit::Type { path, typed } if path == &["env"] => typed.split(',').find_map(|item| {
            let (key, value) = item.split_once('=')?;
            let (key, value) = (key.trim(), value.trim());
            let kept = value.is_empty() || value == SECRET || value.starts_with("keychain:") || value.starts_with("op://");
            (!kept && (crate::providers::config::sensitive(key) || redact(item) != item)).then(|| key.to_string())
        }),
        Edit::Type { typed, .. } => shown(typed),
        Edit::Set { value, .. } => shown(&value.to_string()),
        Edit::AddServer { name, target } => shown(name).or_else(|| shown(target)),
        Edit::RemoveServer { .. } => None,
    }
}

/// `text` with what looks like a secret masked: what the log leaves out, and in a command or a URL the value of any
/// variable, flag or parameter with a word for a secret in its name (`STRIPE_KEY=…`, `--key …`, `?key=…`). A reference
/// to a variable or to a secret store is not one.
fn masked(text: &str) -> String {
    let text = redact(text);
    let bytes = text.as_bytes();
    let word = |at: usize| bytes.get(at).is_some_and(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'));
    let mut clean = String::new();
    let (mut kept, mut at) = (0, 0);
    while at < bytes.len() {
        let start = at;
        while word(at) {
            at += 1;
        }
        let flag = bytes[start] == b'-';
        let given = match bytes.get(at) {
            Some(b'=') => true,
            Some(b' ') => flag,
            _ => false,
        };
        if at == start || !given || !names_secret(&text[start..at]) {
            at = at.max(start + 1);
            continue;
        }
        let spaced = bytes[at] == b' ';
        at += 1;
        // A quote may be escaped, in a script kept as JSON.
        let mut from = at;
        while matches!(bytes.get(from), Some(b'\\')) {
            from += 1;
        }
        let end = match bytes.get(from) {
            Some(quote @ (b'"' | b'\'')) => {
                from += 1;
                text[from..].find(char::from(*quote))
            }
            _ => text[from..].find(|c: char| c.is_whitespace() || "\"'\\&;|,)#".contains(c)),
        };
        let value = text[from..end.map_or(text.len(), |end| from + end)].trim_end_matches('\\');
        if value.is_empty() || (spaced && value.starts_with('-')) || ["$", SECRET, "keychain:", "op://"].iter().any(|known| value.starts_with(known)) {
            continue;
        }
        clean.push_str(&text[kept..from]);
        clean.push_str(SECRET);
        kept = from + value.len();
        at = kept;
    }
    clean.push_str(&text[kept..]);
    clean
}

fn names_secret(name: &str) -> bool {
    const WORDS: [&str; 11] = ["key", "apikey", "token", "secret", "password", "passwd", "pwd", "credential", "credentials", "auth", "cookie"];
    name.split(['-', '_']).any(|part| WORDS.iter().any(|word| part.eq_ignore_ascii_case(word)))
}

/// Where an MCP server is, without the rest: a URL's path and query and a command's arguments often hold a key, and a
/// program's folder is this computer's own.
fn place(target: &str) -> String {
    if target.starts_with("http://") || target.starts_with("https://") {
        return crate::shell::Url::parse(target).map_or_else(|_| "…".into(), |url| url.origin().ascii_serialization());
    }
    let (program, arguments) = target.split_once(char::is_whitespace).unwrap_or((target, ""));
    let name = program.rsplit(['/', '\\']).next().unwrap_or_default();
    if arguments.is_empty() { name.into() } else { format!("{name} …") }
}

/// The same text in every string of `value`, changed by `change`.
fn each_text(value: &mut Value, change: &impl Fn(&str) -> String) {
    match value {
        Value::String(text) => *text = change(text),
        Value::Array(items) => items.iter_mut().for_each(|item| each_text(item, change)),
        Value::Object(entries) => entries.values_mut().for_each(|entry| each_text(entry, change)),
        _ => {}
    }
}

/// Before a change leaves this computer: a secret is not sent at all, so the other one never has to refuse it.
pub fn sendable(change: &Change) -> Result<(), String> {
    match allowed(Access::Full, change) {
        Err(refused) if refused.code == "settings_secret" => Err(refused.message),
        _ => Ok(()),
    }
}

/// The keys of the closed list with their values in `project`, or on this computer, as a link with full access sees
/// them: what looks like a secret in a text is masked, and an MCP server is named by its `place`.
pub fn read(store: &Store, project: Option<&str>) -> Result<HostSettings, String> {
    known(store, project)?;
    let mut view = page::view(store, project);
    for server in &mut view.mcp_servers {
        server.target = place(&server.target);
    }
    let mut pages = view.pages;
    for page in &mut pages {
        page.fields.retain(|field| needs(&field.path.iter().map(String::as_str).collect::<Vec<_>>()).is_some());
        for field in page.fields.iter_mut().filter(|field| matches!(field.kind, FieldKind::Text)) {
            each_text(&mut field.value, &masked);
            field.own = masked(&field.own);
            field.marker = masked(&field.marker);
        }
    }
    pages.retain(|page| !page.fields.is_empty());
    if project.is_none() {
        let fields = modes(store);
        if !fields.is_empty() {
            pages.push(SettingsGroup { title: "Agents".into(), note: Some("The permission mode a new session of each agent starts in.".into()), fields });
        }
    }
    Ok(HostSettings {
        pages,
        mcp_servers: view.mcp_servers,
        mcp_locked: if store.locked(&["mcp_servers"]) { format!("Locked by {}", store.policy.owner()) } else { String::new() },
        projects: if project.is_none() { projects(store) } else { Vec::new() },
    })
}

/// A project named by its path here must be one the link may see: a change never makes a record for another path.
fn known(store: &Store, project: Option<&str>) -> Result<(), String> {
    match project {
        Some(project) if !crate::client_access::backend::shared_projects(store).iter().any(|(_, path)| path == project) => Err("That project is no longer on this computer.".into()),
        _ => Ok(()),
    }
}

fn projects(store: &Store) -> Vec<HostProject> {
    let listed = crate::client_access::backend::shared_projects(store);
    let folders: Vec<&str> = listed.iter().map(|(_, path)| path.as_str()).collect();
    let keys = crate::sidebar::views::repositories(&store.root, &folders);
    let key = |path: &str| keys.get(path).map(|(key, relative)| redact(&format!("{key}/{relative}"))).unwrap_or_default();
    listed.iter().map(|(name, path)| HostProject { path: path.clone(), name: name.clone(), key: key(path) }).collect()
}

/// The starting mode of each agent on this computer, as the Providers page sets it.
fn modes(store: &Store) -> Vec<SettingField> {
    let configured = store.settings(None).agents;
    let own = &store.layers("").user["agents"];
    let locked = store.locked(&["agents"]) || store.locked(&["providers"]);
    let here = agents::on_path();
    let of = |known: &agents::Known| {
        let mode = configured.get(known.name).map(|agent| agent.mode.clone()).unwrap_or_default();
        let set_here = own[known.name]["mode"].as_str().is_some_and(|mode| !mode.is_empty());
        let limit = &store.policy.max_mode;
        SettingField {
            path: vec!["agents".into(), known.name.into(), "mode".into()],
            label: known.name.into(),
            kind: FieldKind::Choice,
            choices: defaults::MODES.iter().filter(|mode| limit.is_empty() || mode_within(mode, limit)).map(|mode| mode.to_string()).collect(),
            marker: match (locked, set_here, mode.is_empty()) {
                (true, ..) => format!("Locked by {}", store.policy.owner()),
                (_, true, _) => "Set in settings.json".into(),
                (_, _, true) => "Not set".into(),
                _ => format!("{mode}, from organization"),
            },
            own: String::new(),
            value: Value::String(mode),
            set_here,
            locked,
        }
    };
    agents::KNOWN.iter().filter(|known| configured.contains_key(known.name) || here.iter().any(|found| found.name == known.name)).map(of).collect()
}

/// `settings` for a link of `access`: what it may not change is locked and says why, and a mode looser than the
/// link's is not offered. A lock of the policy keeps its own reason. Below full access an MCP server has only its name,
/// and of a script only that it is set.
pub fn limited(mut settings: HostSettings, access: Access) -> HostSettings {
    if access != Access::Full {
        settings.mcp_servers.iter_mut().for_each(|server| server.target.clear());
        let hidden = |text: &str| if text.is_empty() { String::new() } else { SECRET.to_string() };
        for field in settings.pages.iter_mut().flat_map(|page| &mut page.fields) {
            if matches!(field.path.iter().map(String::as_str).collect::<Vec<_>>()[..], ["scripts", _] | ["defaultProjectScripts"]) {
                each_text(&mut field.value, &hidden);
                field.own = hidden(&field.own);
            }
        }
    }
    for field in settings.pages.iter_mut().flat_map(|page| &mut page.fields).filter(|field| !field.locked) {
        let path: Vec<&str> = field.path.iter().map(String::as_str).collect();
        let reason = match needs(&path) {
            _ if !access.operates() => READ_ONLY,
            _ if access == Access::Full => continue,
            Some(Needs::Any) => continue,
            Some(Needs::FullToTurnOn) if field.value == Value::Bool(true) => continue,
            Some(Needs::Mode) => {
                field.choices.retain(|mode| access.mode().is_some_and(|limit| mode_within(mode, limit)));
                continue;
            }
            _ => FULL,
        };
        field.locked = true;
        field.marker = reason.into();
    }
    if settings.mcp_locked.is_empty() && access != Access::Full {
        settings.mcp_locked = if access.operates() { FULL } else { READ_ONLY }.into();
    }
    settings
}

/// Makes a change `allowed` let through, as a change in this window is made: the same checks, the same files.
pub fn apply(store: &mut Store, change: &Change) -> Result<(), String> {
    let project = change.project.as_deref();
    known(store, project)?;
    match &change.edit {
        Edit::Set { path, value } => {
            let value = Some(value.clone()).filter(|value| !value.is_null());
            match path.iter().map(String::as_str).collect::<Vec<_>>()[..] {
                ["agents", name, "mode"] => defaults::save_mode(store, name, value),
                _ => page::write_value(store, project, path, value),
            }
        }
        Edit::Type { path, typed } => page::write_text(store, project, path, typed),
        Edit::AddServer { name, target } => page::add_server(store, project, name, target),
        Edit::RemoveServer { name } => {
            // By name: the list may have changed since the other computer read it, and a place in it says nothing.
            let at = page::view(store, project).mcp_servers.iter().position(|server| &server.name == name).ok_or("This MCP server is no longer listed. Refresh the settings and try again.")?;
            page::remove_server(store, project, at)
        }
    }
}

/// What a linked computer answered, for this window: a key of a kind this version does not know is left out.
pub fn answered(mut answer: Value) -> HostSettings {
    fn list<T: serde::de::DeserializeOwned>(value: Value) -> Vec<T> {
        let Value::Array(items) = value else { return Vec::new() };
        items.into_iter().filter_map(|item| serde_json::from_value(item).ok()).collect()
    }
    let Value::Array(pages) = answer["pages"].take() else { return HostSettings::default() };
    HostSettings {
        pages: pages
            .into_iter()
            .map(|mut page| SettingsGroup { title: page["title"].as_str().unwrap_or_default().into(), note: page["note"].as_str().map(str::to_string), fields: list(page["fields"].take()) })
            .collect(),
        mcp_servers: list(answer["mcp_servers"].take()),
        mcp_locked: answer["mcp_locked"].as_str().unwrap_or_default().into(),
        projects: list(answer["projects"].take()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ade_core::settings_page::schema;
    use ade_core::store::Settings;
    use serde_json::json;

    fn set(path: &[&str], value: Value) -> Change {
        Change { project: None, edit: Edit::Set { path: path.iter().map(|key| key.to_string()).collect(), value } }
    }

    fn typed(path: &[&str], typed: &str) -> Change {
        Change { project: None, edit: Edit::Type { path: path.iter().map(|key| key.to_string()).collect(), typed: typed.into() } }
    }

    fn code(access: Access, change: &Change) -> &'static str {
        allowed(access, change).err().map_or("", |refused| refused.code)
    }

    #[test]
    fn the_list_is_closed_and_names_only_settings_that_are_there() {
        let defaults = serde_json::to_value(Settings::default()).unwrap();
        let all: Vec<Vec<String>> = schema(&defaults).into_iter().flat_map(|(_, keys)| keys).map(|key| key.path).collect();
        let listed: Vec<String> = all.iter().filter(|path| needs(&path.iter().map(String::as_str).collect::<Vec<_>>()).is_some()).map(|path| path.join(".")).collect();
        assert_eq!(listed.len(), 30, "every generated key of the list is a key of Settings: {listed:?}");
        for path in [
            &["agents", "Codex", "command"][..],
            &["agents", "Codex", "args"],
            &["agents", "Codex", "env"],
            &["agents", "Nobody", "mode"],
            &["agents"],
            &["worktreesDirectory"],
            &["previousWorktreesDirectories"],
            &["language"],
            &["enter_sends"],
            &["thread_details"],
            &["muted_projects"],
            &["notifications", "finishedSound"],
            &["notifications"],
            &["providers", "custom"],
            &["cloudSpeechCredentials"],
            &["linked_environments"],
            &["worktree"],
            &["mcp_servers"],
            &[],
        ] {
            assert_eq!(code(Access::Full, &set(path, json!(false))), "settings_key", "{path:?}");
        }
    }

    #[test]
    fn a_change_that_loosens_more_than_the_link_allows_is_refused() {
        let below = [Access::Ask, Access::AcceptEdits, Access::Auto];
        let server = Change { project: None, edit: Edit::AddServer { name: "docs".into(), target: "npx docs".into() } };
        let gone = Change { project: None, edit: Edit::RemoveServer { name: "docs".into() } };
        for change in [
            typed(&["env"], "MODE=x"),
            typed(&["scripts", "setup"], "make"),
            set(&["scripts", "cleanup"], Value::Null),
            typed(&["defaultProjectScripts"], "[]"),
            typed(&["worktree", "shared"], "node_modules"),
            set(&["enableAgentBrowserAccess"], json!(true)),
            set(&["enableAgentBrowserAccess"], Value::Null),
            set(&["enablePreviewTunnel"], json!(true)),
            server,
            gone,
        ] {
            for access in below {
                assert_eq!(code(access, &change), "settings_level", "{access:?} {change:?}");
            }
            assert_eq!(code(Access::Full, &change), "", "{change:?}");
        }
        let plain = set(&["keep_awake"], json!(false));
        for access in below {
            assert_eq!(code(access, &plain), "");
            assert_eq!(code(access, &set(&["enablePreviewTunnel"], json!(false))), "", "less is any link's to choose");
        }
        assert_eq!(code(Access::ReadOnly, &plain), "settings_level");
        assert_eq!(code(Access::ReadOnly, &set(&["enablePreviewTunnel"], json!(false))), "settings_level");
    }

    #[test]
    fn a_starting_mode_is_no_looser_than_the_link() {
        let mode = |mode: Value| set(&["agents", "Codex", "mode"], mode);
        assert_eq!(code(Access::Ask, &mode(json!("ask"))), "");
        assert_eq!(code(Access::Ask, &mode(json!("accept-edits"))), "settings_level");
        assert_eq!(code(Access::AcceptEdits, &mode(json!("acceptEdits"))), "");
        assert_eq!(code(Access::AcceptEdits, &mode(json!("auto"))), "settings_level");
        assert_eq!(code(Access::Auto, &mode(json!("code"))), "settings_level", "a mode nobody ranks is not known to be within");
        assert_eq!(code(Access::Auto, &mode(Value::Null)), "settings_level");
        assert_eq!(code(Access::Full, &mode(Value::Null)), "");
        assert_eq!(code(Access::Ask, &typed(&["agents", "Codex", "mode"], "ask")), "settings_level");
        let project = Change { project: Some("/work/app".into()), ..mode(json!("ask")) };
        assert_eq!(code(Access::Full, &project), "settings_key");
    }

    #[test]
    fn a_secret_is_neither_sent_nor_taken() {
        for change in [typed(&["env"], "MODE=x, API_TOKEN=clear-text"), Change { project: None, edit: Edit::AddServer { name: "docs".into(), target: "npx docs --token clear-text-value".into() } }] {
            assert_eq!(code(Access::Full, &change), "settings_secret", "{change:?}");
            let refused = sendable(&change).unwrap_err();
            assert!(!refused.contains("clear-text") && refused.contains("not sent"), "{refused}");
        }
        for text in ["API_TOKEN=[secret], MODE=y", "API_TOKEN=keychain:docs", "API_TOKEN=op://vault/item/field", "API_TOKEN="] {
            assert_eq!(sendable(&typed(&["env"], text)), Ok(()), "{text}");
        }
        assert_eq!(sendable(&typed(&["env"], "MODE=x")), Ok(()), "what the level says is the other computer's to say");
    }

    #[test]
    fn a_secret_is_refused_however_the_change_is_spelled() {
        for (path, value) in [
            (&["env"][..], json!({"DB_AUTH": "hunter2"})),
            (&["env"], json!({"API_TOKEN": "[secret]"})),
            (&["env"], json!({"BAD NAME": "x"})),
            (&["defaultProjectScripts"], json!([{"name": "Build", "command": "make"}])),
        ] {
            assert_eq!(code(Access::Full, &set(path, value.clone())), "settings_key", "{path:?} {value}");
            assert_eq!(code(Access::Full, &set(path, Value::Null)), "", "{path:?} can go back");
        }
        for text in ["STRIPE_KEY=9f8e7d make", "deploy --key 3f9c1e7a55aa", "deploy --api-key='two words'", "curl https://example.invalid/?key=3f9c1e7a55aa"] {
            assert_eq!(code(Access::Full, &typed(&["scripts", "setup"], text)), "settings_secret", "{text}");
        }
        for text in ["git log --author me", "STRIPE_KEY=$STRIPE_KEY make", "make KEYBOARD=us", "deploy --key"] {
            assert_eq!(code(Access::Full, &typed(&["scripts", "setup"], text)), "", "{text}");
        }
    }

    #[test]
    fn a_program_and_its_arguments_do_not_show_and_a_script_shows_only_to_full_access() {
        let (home, mut store) = store();
        store
            .set_key(
                None,
                &["mcp_servers"],
                Some(json!([
                    {"type": "http", "name": "docs", "url": "https://mcp.example.com:8443/api/mcp/s/N2Y4ZjQ0YTktMWI3/mcp?key=3f9c1e7a55aa", "headers": []},
                    {"name": "pg", "command": "/opt/tools/pg-mcp", "args": ["--key", "3f9c1e7a55aa", "--conn-string", "abc123"], "env": []},
                ])),
            )
            .unwrap();
        store.set_key(None, &["scripts", "setup"], Some(json!("STRIPE_KEY=9f8e7d make"))).unwrap();
        store.set_key(None, &["defaultProjectScripts"], Some(json!([{"name": "Deploy", "command": "deploy --key 9f8e7d"}]))).unwrap();
        let full = limited(read(&store, None).unwrap(), Access::Full);
        assert_eq!(full.mcp_servers.iter().map(|server| server.target.as_str()).collect::<Vec<_>>(), ["https://mcp.example.com:8443", "pg-mcp …"]);
        assert_eq!(find(&full, &["scripts", "setup"]).unwrap().own, "STRIPE_KEY=[secret] make");
        for access in [Access::ReadOnly, Access::Ask, Access::AcceptEdits, Access::Auto] {
            let shown = limited(read(&store, None).unwrap(), access);
            assert_eq!(shown.mcp_servers.iter().map(|server| (server.name.as_str(), server.target.as_str())).collect::<Vec<_>>(), [("docs", ""), ("pg", "")]);
            for path in [&["scripts", "setup"][..], &["defaultProjectScripts"]] {
                let script = find(&shown, path).unwrap();
                assert_eq!((script.own.as_str(), &script.value), (SECRET, &json!(SECRET)), "{path:?}: that it is set, and no more");
            }
            let unset = find(&shown, &["scripts", "cleanup"]).unwrap();
            assert_eq!((unset.own.as_str(), &unset.value), ("", &json!("")));
        }
        for access in [Access::ReadOnly, Access::Auto, Access::Full] {
            let text = serde_json::to_string(&limited(read(&store, None).unwrap(), access)).unwrap();
            for secret in ["3f9c1e7a55aa", "N2Y4ZjQ0YTktMWI3", "abc123", "9f8e7d", "/opt/tools"] {
                assert!(!text.contains(secret), "{access:?} shows {secret}: {text}");
            }
        }
        // What a project takes from the computer comes with its marker, which names the value.
        let project = home.path().join("app").display().to_string();
        std::fs::create_dir_all(&project).unwrap();
        ade_core::projects::add(&mut store, &project).unwrap();
        for (access, script) in [(Access::Auto, "make"), (Access::Full, "9f8e7d")] {
            let text = serde_json::to_string(&limited(read(&store, Some(&project)).unwrap(), access)).unwrap();
            assert!(!text.contains(script), "{access:?}: {text}");
        }
        // A locked script is hidden as well.
        store.policy = ade_core::policy::parse(json!({"schemaVersion": 1, "organization": "Orchard", "settings": {"scripts": {"value": {"setup": "make orchard"}, "locked": true}}})).unwrap();
        assert!(!serde_json::to_string(&limited(read(&store, None).unwrap(), Access::Auto)).unwrap().contains("make orchard"));
        let server = Change { project: None, edit: Edit::AddServer { name: "docs".into(), target: "https://mcp.example.com/mcp?key=3f9c1e7a55aa".into() } };
        assert_eq!(code(Access::Full, &server), "settings_secret");
    }

    fn store() -> (tempfile::TempDir, Store) {
        let home = tempfile::tempdir().unwrap();
        let store = Store::open(home.path()).unwrap();
        (home, store)
    }

    fn find<'a>(settings: &'a HostSettings, path: &[&str]) -> Option<&'a SettingField> {
        settings.pages.iter().flat_map(|page| &page.fields).find(|field| field.path == path)
    }

    #[test]
    fn the_view_holds_the_list_alone_masks_secrets_and_locks_what_is_over_the_link() {
        let (home, mut store) = store();
        store.set_key(None, &["env"], Some(json!({"TEST_TOKEN": "isolated-test-value"}))).unwrap();
        store.set_key(None, &["agents", "Codex", "command"], Some(json!(["/opt/isolated/codex"]))).unwrap();
        store.set_key(None, &["agents", "Codex", "mode"], Some(json!("ask"))).unwrap();
        let full = read(&store, None).unwrap();
        let text = serde_json::to_string(&full).unwrap();
        assert!(!text.contains("isolated-test-value") && !text.contains("/opt/isolated/codex"), "{text}");
        assert!(!text.contains(&home.path().display().to_string()), "neither the log nor a folder of this computer");
        assert_eq!(find(&full, &["env"]).unwrap().own, "TEST_TOKEN=[secret]");
        assert!(find(&full, &["language"]).is_none() && find(&full, &["worktreesDirectory"]).is_none() && find(&full, &["appearance"]).is_none());
        assert_eq!(find(&full, &["agents", "Codex", "mode"]).unwrap().value, "ask");

        let edits = limited(full.clone(), Access::AcceptEdits);
        assert!(find(&edits, &["env"]).unwrap().locked && find(&edits, &["env"]).unwrap().marker.contains("full access"));
        assert!(!find(&edits, &["keep_awake"]).unwrap().locked);
        assert!(!find(&edits, &["enablePreviewTunnel"]).unwrap().locked, "it is on, and may be turned off");
        let choices = &find(&edits, &["agents", "Codex", "mode"]).unwrap().choices;
        assert!(choices.contains(&"accept-edits".to_string()) && !choices.contains(&"auto".to_string()), "{choices:?}");
        assert!(edits.mcp_locked.contains("full access"));
        assert!(limited(full.clone(), Access::ReadOnly).pages.iter().flat_map(|page| &page.fields).all(|field| field.locked));
        assert_eq!(limited(full.clone(), Access::Full), full);
        assert_eq!(answered(serde_json::to_value(&full).unwrap()), full, "and it reads as it was sent");
    }

    #[test]
    fn the_policy_of_the_computer_wins_and_a_wrong_value_is_refused_as_a_local_one_is() {
        let (_home, mut store) = store();
        store.policy = ade_core::policy::parse(json!({"schemaVersion": 1, "organization": "Orchard", "settings": {"keep_awake": {"value": false, "locked": true}}})).unwrap();
        let view = limited(read(&store, None).unwrap(), Access::ReadOnly);
        assert_eq!(find(&view, &["keep_awake"]).unwrap().marker, "Locked by Orchard");
        assert_eq!(apply(&mut store, &set(&["keep_awake"], json!(true))).unwrap_err(), "Orchard locks keep_awake.");
        let local = page::write_value(&mut store, None, &["hibernate_minutes".into()], Some(json!("soon"))).unwrap_err();
        assert_eq!(apply(&mut store, &set(&["hibernate_minutes"], json!("soon"))).unwrap_err(), local);
        assert!(apply(&mut store, &set(&["agents", "Codex", "mode"], json!("full-access"))).unwrap_err().contains("starting mode"));
        assert!(!store.root.join("settings.json").exists(), "nothing was written");
        store.policy.max_mode = "ask".into();
        assert!(apply(&mut store, &set(&["agents", "Codex", "mode"], json!("auto"))).unwrap_err().contains("limits permission modes"));
    }

    #[test]
    fn a_change_for_a_project_stays_out_of_the_global_file_and_can_be_reset() {
        let (home, mut store) = store();
        let project = home.path().join("app");
        std::fs::create_dir_all(&project).unwrap();
        let project = project.to_str().unwrap().to_string();
        let change = |value: Value| Change { project: Some(project.clone()), ..set(&["keep_awake"], value) };
        assert!(apply(&mut store, &change(json!(false))).unwrap_err().contains("no longer"), "a path that is no project here gets no record");
        assert!(store.projects().is_empty());
        ade_core::projects::add(&mut store, &project).unwrap();
        apply(&mut store, &change(json!(false))).unwrap();
        assert!(!store.root.join("settings.json").exists(), "the global file is not written");
        assert_eq!((store.settings(None).keep_awake, store.settings(Some(&project)).keep_awake), (true, false));
        let view = read(&store, Some(&project)).unwrap();
        let field = find(&view, &["keep_awake"]).unwrap();
        assert!(field.set_here && field.marker.starts_with("Overrides"), "{field:?}");
        assert!(find(&view, &["enablePreviewTunnel"]).is_none(), "a computer's own key has no project value");
        apply(&mut store, &change(Value::Null)).unwrap();
        assert!(store.settings(Some(&project)).keep_awake);
        assert_eq!(read(&store, None).unwrap().projects, [HostProject { path: project, name: "app".into(), key: String::new() }]);
    }

    #[test]
    fn a_server_is_removed_by_its_name_and_a_later_versions_field_is_left_out() {
        let (_home, mut store) = store();
        let edit = |edit| Change { project: None, edit };
        apply(&mut store, &edit(Edit::AddServer { name: "docs".into(), target: "npx docs".into() })).unwrap();
        apply(&mut store, &edit(Edit::AddServer { name: "web".into(), target: "https://example.invalid/mcp".into() })).unwrap();
        apply(&mut store, &edit(Edit::RemoveServer { name: "docs".into() })).unwrap();
        assert_eq!(read(&store, None).unwrap().mcp_servers.iter().map(|server| server.name.as_str()).collect::<Vec<_>>(), ["web"]);
        assert!(apply(&mut store, &edit(Edit::RemoveServer { name: "docs".into() })).is_err());
        let later = answered(json!({"pages": [{"title": "General", "fields": [{"path": ["a"], "kind": "slider"}]}], "later": 1}));
        assert_eq!((later.pages.len(), later.pages[0].fields.len()), (1, 0));
        assert!(serde_json::from_value::<Change>(json!({"project": null, "edit": {"kind": "set", "path": ["env"], "value": 1, "force": true}})).is_err());
    }
}
