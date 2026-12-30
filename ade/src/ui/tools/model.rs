//! What Settings → Tools derives from the view the host sends (`tool-settings-model.ts`). The form never holds a
//! secret it did not get typed: a hidden value stays a marker until the user replaces it, and the save asks to keep it,
//! so the host copies the stored value without it passing through the page.

use std::collections::HashSet;

use ade_host::tool_settings::{FoundServer, McpArgInput, McpOrigin, McpSaveInput, McpScope, McpServerRow, McpSpecView, McpTransport, PairInput, PluginSettingValue, SkillRow};

use crate::ui::kit::badge::Tone;

/// What an argument line holding a hidden value shows; keeping the line keeps the value.
pub const HIDDEN: &str = "••••";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pair {
    pub name: String,
    pub value: String,
    /// The stored value is hidden: an empty `value` keeps it, typing replaces it.
    pub saved: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ServerDraft {
    pub name: String,
    pub scope: McpScope,
    /// Reached at a URL rather than by a command.
    pub http: bool,
    pub command: String,
    /// One argument per line; a line of `HIDDEN` keeps the hidden argument in that order.
    pub args: String,
    pub cwd: String,
    pub url: String,
    /// The stored URL is masked: unchanged, it is kept.
    pub url_hidden: bool,
    pub env: Vec<Pair>,
    pub headers: Vec<Pair>,
    pub enabled: bool,
    /// Keys the form does not edit, kept on save.
    pub extra_keys: Vec<String>,
}

/// The entry a form edits.
#[derive(Clone)]
pub struct Original {
    pub scope: McpScope,
    pub name: String,
    pub spec: McpSpecView,
}

impl ServerDraft {
    pub fn empty(scope: McpScope) -> ServerDraft {
        ServerDraft {
            name: String::new(),
            scope,
            http: false,
            command: String::new(),
            args: String::new(),
            cwd: String::new(),
            url: String::new(),
            url_hidden: false,
            env: Vec::new(),
            headers: Vec::new(),
            enabled: true,
            extra_keys: Vec::new(),
        }
    }

    /// The form for an existing entry, or for a server found in another agent's config.
    pub fn from_spec(name: &str, scope: McpScope, spec: &McpSpecView) -> ServerDraft {
        let pairs = |list: &[ade_host::tool_settings::McpPair]| list.iter().map(|pair| Pair { name: pair.name.clone(), value: pair.value.clone(), saved: pair.hidden }).collect();
        ServerDraft {
            name: name.into(),
            scope,
            http: spec.transport == McpTransport::Http,
            command: spec.command.clone(),
            args: spec.args.iter().map(|arg| if arg.hidden { HIDDEN } else { arg.value.as_str() }).collect::<Vec<_>>().join("\n"),
            cwd: spec.cwd.clone(),
            url: spec.url.clone(),
            url_hidden: spec.url_hidden,
            env: pairs(&spec.env),
            headers: pairs(&spec.headers),
            enabled: spec.enabled,
            extra_keys: spec.extra_keys.clone(),
        }
    }

    /// A found server starts as a new entry: nothing it hid is kept, so hidden values must be typed.
    pub fn from_found(found: &FoundServer, scope: McpScope) -> ServerDraft {
        let mut draft = ServerDraft::from_spec(&found.name, scope, &found.draft);
        if draft.url_hidden {
            draft.url.clear();
        }
        draft.url_hidden = false;
        draft.env.iter_mut().chain(&mut draft.headers).for_each(|pair| pair.saved = false);
        draft.extra_keys.clear();
        draft
    }

    pub fn pairs(&self) -> &[Pair] {
        if self.http { &self.headers } else { &self.env }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Field {
    Name,
    Command,
    Url,
    Pairs,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Problem {
    pub field: Field,
    pub message: &'static str,
}

/// Letters, digits, - and _, up to `most` of them.
pub fn plain_name(name: &str, most: usize) -> bool {
    (1..=most).contains(&name.len()) && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

/// The first thing the host would refuse, said where the field is. `taken` are names already in the file.
pub fn draft_problem(draft: &ServerDraft, taken: &[String], editing: bool) -> Option<Problem> {
    let problem = |field, message| Some(Problem { field, message });
    let name = draft.name.trim();
    if !plain_name(name, 48) || name.contains("__") {
        return problem(Field::Name, "Use up to 48 letters, digits, - and _, without __.");
    }
    if taken.iter().any(|taken| taken == name) {
        return problem(Field::Name, "This file already has a server with this name.");
    }
    if !draft.http && draft.command.trim().is_empty() {
        return problem(Field::Command, "Enter the command that starts the server.");
    }
    if draft.http {
        let url = draft.url.trim();
        let kept = editing && draft.url_hidden && url == draft.url;
        if !kept && !["https://", "http://", "${"].iter().any(|start| url.starts_with(start)) {
            return problem(Field::Url, if url.is_empty() { "Enter the server's URL." } else { "Enter an http:// or https:// URL." });
        }
    }
    let names: Vec<&str> = draft.pairs().iter().map(|pair| pair.name.trim()).collect();
    if names.contains(&"") {
        return problem(Field::Pairs, "Give each one a name, or remove it.");
    }
    if names.iter().collect::<HashSet<_>>().len() != names.len() {
        return problem(Field::Pairs, "A name is listed twice.");
    }
    if !editing && draft.pairs().iter().any(|pair| !pair.saved && pair.value.is_empty()) {
        return problem(Field::Pairs, "Enter a value, or remove it.");
    }
    None
}

/// The argument lines as the save sends them: a `HIDDEN` line keeps the next hidden argument of the entry.
pub fn arg_inputs(lines: &str, spec: Option<&McpSpecView>) -> Vec<McpArgInput> {
    let args = spec.map(|spec| spec.args.as_slice()).unwrap_or_default();
    let mut hidden = args.iter().enumerate().filter(|(_, arg)| arg.hidden).map(|(at, _)| at as u32);
    let lines = lines.split('\n').map(|line| line.strip_suffix('\r').unwrap_or(line)).filter(|line| !line.trim().is_empty());
    lines
        .map(|line| match if line == HIDDEN { hidden.next() } else { None } {
            Some(index) => McpArgInput::Keep { index },
            None => McpArgInput::Set { value: line.into() },
        })
        .collect()
}

pub fn save_input(draft: &ServerDraft, project: Option<String>, original: Option<&Original>) -> McpSaveInput {
    let pairs = |list: &[Pair]| list.iter().map(|pair| PairInput { name: pair.name.trim().into(), value: (!pair.saved || !pair.value.is_empty()).then(|| pair.value.clone()) }).collect();
    let url_kept = original.is_some_and(|original| draft.url_hidden && draft.url == original.spec.url);
    let http = draft.http;
    McpSaveInput {
        project,
        scope: draft.scope,
        original: original.map(|original| McpOrigin { scope: original.scope, name: original.name.clone() }),
        name: draft.name.trim().into(),
        transport: if http { McpTransport::Http } else { McpTransport::Stdio },
        command: draft.command.trim().into(),
        args: if http { Vec::new() } else { arg_inputs(&draft.args, original.map(|original| &original.spec)) },
        cwd: if http { String::new() } else { draft.cwd.trim().into() },
        env: if http { Vec::new() } else { pairs(&draft.env) },
        url: (http && !url_kept).then(|| draft.url.trim().into()),
        headers: if http { pairs(&draft.headers) } else { Vec::new() },
        enabled: draft.enabled,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct State {
    pub label: &'static str,
    pub tone: Tone,
    pub detail: String,
}

/// The row's state in words, most pressing first.
pub fn server_state(row: &McpServerRow) -> State {
    let state = |label, tone, detail: &str| State { label, tone, detail: detail.into() };
    if let Some(error) = &row.error {
        return state("Not supported", Tone::Danger, error);
    }
    if waits(row) {
        return state("Needs approval", Tone::Warning, "The project's files choose what this server runs. It stays off until you approve this entry.");
    }
    if !row.file_enabled {
        return state("Off in mcp.json", Tone::Neutral, "Its file sets \"enabled\": false.");
    }
    if row.project_off {
        return state("Off in this project", Tone::Neutral, "The project's .agents/mcp.json turns it off.");
    }
    if row.disabled {
        return state("Off", Tone::Neutral, "Turned off in disabled_mcp.");
    }
    if !row.missing_env.is_empty() {
        let detail = format!("Not set in this app's environment: {}. The CLI sends them as empty text.", row.missing_env.join(", "));
        return state("Missing variables", Tone::Warning, &detail);
    }
    if row.signed_in {
        return state("Signed in", Tone::Success, "A login is stored in ~/.agents/mcp-auth.json.");
    }
    state("On", Tone::Success, "Sessions get it when they start.")
}

/// The user has not approved the entry yet.
pub fn waits(row: &McpServerRow) -> bool {
    row.approval.as_ref().is_some_and(|approval| !approval.approved)
}

/// Whether this device can sign in to the server itself: its own entry, on, at an address without anything hidden.
pub fn signs_in(row: &McpServerRow) -> bool {
    let on = row.file_enabled && !row.disabled && row.error.is_none() && !row.project_off;
    row.transport == McpTransport::Http && row.scope == McpScope::Global && on && !row.spec.url_hidden && !row.target.contains(['#', '?', '@', '$'])
}

pub fn scope_label(scope: McpScope) -> &'static str {
    match scope {
        McpScope::Global => "~/.agents/mcp.json",
        McpScope::Project => ".mcp.json",
        McpScope::ProjectAgents => ".agents/mcp.json",
    }
}

/// Rows of one search, by name, description or repo.
pub fn matches_skill(skill: &SkillRow, query: &str) -> bool {
    let text = format!("{} {} {}", skill.name, skill.description, skill.source.as_deref().unwrap_or_default()).to_lowercase();
    query.to_lowercase().split_whitespace().all(|word| text.contains(word))
}

pub fn skill_state(skill: &SkillRow) -> (&'static str, Tone) {
    match (skill.profiles.is_empty(), skill.enabled, skill.disabled) {
        (false, false, _) => ("Profile off", Tone::Neutral),
        (false, true, _) => ("Profile on", Tone::Info),
        (true, _, true) => ("Hidden", Tone::Neutral),
        (true, _, false) => ("On", Tone::Success),
    }
}

/// The text of a plugin's setting; a hidden one stays with the host.
pub fn plugin_text(value: &PluginSettingValue) -> String {
    match value {
        PluginSettingValue::Hidden => String::new(),
        PluginSettingValue::Bool(on) => on.to_string(),
        PluginSettingValue::String(text) => text.clone(),
    }
}

/// Splits a comma or space list, as the extension and root fields of a language take it.
pub fn list_of(text: &str) -> Vec<String> {
    text.split(|char: char| char.is_whitespace() || char == ',').filter(|item| !item.is_empty()).map(str::to_string).collect()
}

/// "3 skills".
pub fn counted(count: usize, one: &str) -> String {
    format!("{count} {one}{}", if count == 1 { "" } else { "s" })
}

#[cfg(test)]
mod tests {
    use ade_host::tool_settings::{McpPair, McpValue};

    use super::*;
    fn value(value: &str, hidden: bool) -> McpValue {
        McpValue { value: value.into(), hidden }
    }

    fn hidden(name: &str) -> McpPair {
        McpPair { name: name.into(), value: String::new(), hidden: true }
    }

    fn spec() -> McpSpecView {
        McpSpecView {
            transport: McpTransport::Stdio,
            command: "npx".into(),
            args: vec![value("-y", false), value("", true), value("server", false)],
            cwd: String::new(),
            env: vec![hidden("API_TOKEN")],
            url: String::new(),
            url_hidden: false,
            headers: Vec::new(),
            enabled: true,
            extra_keys: vec!["oauth".into()],
        }
    }

    fn row() -> McpServerRow {
        McpServerRow {
            name: "docs".into(),
            transport: McpTransport::Stdio,
            target: "npx -y ••••".into(),
            scope: McpScope::Global,
            origins: vec!["/home/u/.agents/mcp.json".into()],
            file_enabled: true,
            disabled: false,
            project_off: false,
            approval: None,
            signed_in: false,
            error: None,
            spec: spec(),
            missing_env: Vec::new(),
        }
    }

    fn sent(args: Vec<McpArgInput>) -> Vec<Result<String, u32>> {
        args.into_iter()
            .map(|arg| match arg {
                McpArgInput::Set { value } => Ok(value),
                McpArgInput::Keep { index } => Err(index),
            })
            .collect()
    }

    fn typed(pairs: Vec<PairInput>) -> Vec<(String, Option<String>)> {
        pairs.into_iter().map(|pair| (pair.name, pair.value)).collect()
    }

    #[test]
    fn an_edited_entry_keeps_every_hidden_value_without_the_page_holding_it() {
        let original = Original { scope: McpScope::Global, name: "docs".into(), spec: spec() };
        let draft = ServerDraft::from_spec("docs", McpScope::Global, &original.spec);
        assert_eq!(draft.args, format!("-y\n{HIDDEN}\nserver"));
        assert_eq!(draft.env, [Pair { name: "API_TOKEN".into(), value: String::new(), saved: true }]);
        let input = save_input(&draft, None, Some(&original));
        assert_eq!(sent(input.args), [Ok("-y".into()), Err(1), Ok("server".into())]);
        assert_eq!(typed(input.env), [("API_TOKEN".into(), None)]);
        let from = input.original.unwrap();
        assert_eq!((from.scope, from.name.as_str()), (McpScope::Global, "docs"));
    }

    #[test]
    fn only_a_device_server_at_a_plain_address_signs_in_here() {
        let web = McpServerRow { transport: McpTransport::Http, target: "https://mcp.example/".into(), ..row() };
        assert!(signs_in(&web));
        assert!(!signs_in(&McpServerRow { scope: McpScope::Project, ..web.clone() }));
        assert!(!signs_in(&McpServerRow { target: "https://mcp.example/?key=1".into(), ..web.clone() }));
        assert!(!signs_in(&McpServerRow { disabled: true, ..web }));
    }
}
