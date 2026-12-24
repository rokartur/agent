//! Commands the Agent CLI runs on its own: `before_tool` hooks and `on_start` commands from `~/.agents/settings.json`,
//! the project's `.agents/edit-hooks.json` (run after edits, only in a trusted project), and the language servers in
//! `lsp`. All of them are global-only keys in the CLI, since they run commands; a project file cannot set them.

use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::files;

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct ToolHookRow {
    #[serde(rename = "match")]
    pub matches: String,
    pub command: String,
    /// What the CLI would refuse about it; the CLI refuses the whole settings file then.
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct EditHooksFile {
    pub path: String,
    pub exists: bool,
    /// The file as written, for the editor.
    pub text: String,
    /// Glob to commands, as the CLI reads `onStop`.
    pub rules: Vec<EditHookRule>,
    pub error: Option<String>,
    /// The CLI runs this file's commands: the project is trusted.
    pub runs: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct EditHookRule {
    pub glob: String,
    pub commands: Vec<String>,
}

/// One lifecycle hook, in Claude Code's `hooks` format.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct LifecycleHook {
    pub event: String,
    /// The tools it runs for; empty runs for each.
    pub matcher: String,
    pub command: String,
    /// The file it comes from.
    pub path: String,
    /// False for a project's hook until the project is trusted.
    pub runs: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct HooksView {
    pub lifecycle: Vec<LifecycleHook>,
    pub before_tool: Vec<ToolHookRow>,
    pub on_start: Vec<String>,
    /// The project's own config first, then those above it up to the git root.
    pub edit_hooks: Vec<EditHooksFile>,
    /// The tools a `Tool(pattern)` rule may name.
    pub pattern_tools: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, specta::Type)]
pub struct ToolHookInput {
    #[serde(rename = "match")]
    pub matches: String,
    pub command: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct LspRow {
    pub language: String,
    pub command: String,
    pub extensions: Vec<String>,
    pub roots: Vec<String>,
    /// One of the CLI's built-in languages.
    pub builtin: bool,
    /// `settings.json` changes it.
    pub customized: bool,
    /// An empty command turns the language off.
    pub off: bool,
    /// The program is on this app's PATH.
    pub found: bool,
}

#[derive(Clone, Debug, Deserialize, specta::Type)]
pub struct LspInput {
    pub command: String,
    pub extensions: Vec<String>,
    pub roots: Vec<String>,
}

/// The CLI's `SUBJECT_TOOLS`: a pattern on any other tool has nothing to match.
pub const SUBJECT_TOOLS: [&str; 12] = ["Bash", "PowerShell", "Cmd", "Write", "ReplaceLines", "Edit", "InsertLines", "ImageGenerate", "Read", "Grep", "WebFetch", "Video"];

/// The CLI's `parse_rule`: `Tool` or `Tool(pattern)`.
fn parse_rule(rule: &str) -> Option<(&str, Option<&str>)> {
    let (tool, pattern) = match rule.split_once('(') {
        Some((tool, rest)) => (tool, Some(rest.strip_suffix(')')?)),
        None => (rule, None),
    };
    (!tool.is_empty() && !tool.contains(')') && pattern != Some("")).then_some((tool, pattern))
}

fn wildcard(pattern: &str, text: &str) -> bool {
    let Some((first, rest)) = pattern.split_once('*') else { return pattern == text };
    let Some(mut text) = text.strip_prefix(first) else { return false };
    let (middle, last) = rest.rsplit_once('*').map_or(("", rest), |(middle, last)| (middle, last));
    for piece in middle.split('*') {
        let Some(at) = text.find(piece) else { return false };
        text = &text[at + piece.len()..];
    }
    text.ends_with(last)
}

/// The CLI's `checked` rules for one `before_tool` entry.
pub fn hook_error(matches: &str, command: &str) -> Option<String> {
    rule_error(matches).or_else(|| command.trim().is_empty().then(|| "Enter the command to run.".into()))
}

pub(super) fn rule_error(matches: &str) -> Option<String> {
    let Some((tool, pattern)) = parse_rule(matches) else {
        return Some(format!("\"{matches}\" is not Tool or Tool(pattern)."));
    };
    if pattern.is_some() && !SUBJECT_TOOLS.iter().any(|name| wildcard(tool, name)) {
        return Some(format!("\"{matches}\" has a pattern, which only {} take; name the tool alone.", SUBJECT_TOOLS.join(", ")));
    }
    None
}

/// The CLI's `hooks::EVENTS`; it ignores any other name.
const EVENTS: [&str; 9] = ["PreToolUse", "PostToolUse", "UserPromptSubmit", "Stop", "SubagentStop", "SessionStart", "SessionEnd", "PreCompact", "Notification"];

/// The CLI's `HookConfig::load`: the device's hooks, then the project's, which run only with its trust.
fn lifecycle(home: &Path, settings: &Value, project: Option<&Path>, trusted: bool) -> Vec<LifecycleHook> {
    let mut sources = vec![(super::settings_path(home), true), (home.join(".claude/settings.json"), true)];
    if let Some(dir) = project {
        let root = super::skills::project_root(dir);
        sources.extend([(root.join(".agents/settings.json"), trusted), (root.join(".claude/settings.json"), trusted)]);
    }
    let mut out = Vec::new();
    for (index, (path, runs)) in sources.into_iter().enumerate() {
        let file = if index == 0 { settings.clone() } else { files::read(&path).unwrap_or_default() };
        for (event, groups) in file["hooks"].as_object().into_iter().flatten().filter(|(event, _)| EVENTS.contains(&event.as_str())) {
            for group in groups.as_array().into_iter().flatten() {
                for hook in group["hooks"].as_array().into_iter().flatten() {
                    let command = hook["command"].as_str().unwrap_or_default().trim();
                    if command.is_empty() || hook["type"].as_str().is_some_and(|kind| kind != "command") {
                        continue;
                    }
                    let matcher = group["matcher"].as_str().unwrap_or_default().to_owned();
                    out.push(LifecycleHook { event: event.clone(), matcher, command: ade_core::log::redact(command), path: path.display().to_string(), runs });
                }
            }
        }
    }
    out
}

pub fn view(home: &Path, settings: &Value, project: Option<&Path>, trusted: bool) -> HooksView {
    let before_tool = settings["before_tool"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|hook| {
            let matches = hook["match"].as_str().unwrap_or_default().to_string();
            let command = hook["command"].as_str().unwrap_or_default().to_string();
            ToolHookRow { error: hook_error(&matches, &command), matches, command }
        })
        .collect();
    let edit_hooks = project.map(|dir| edit_hook_files(dir, trusted)).unwrap_or_default();
    HooksView {
        lifecycle: lifecycle(home, settings, project, trusted),
        before_tool,
        on_start: files::strings(&settings["on_start"]),
        edit_hooks,
        pattern_tools: SUBJECT_TOOLS.iter().map(|tool| tool.to_string()).collect(),
    }
}

/// The project's `.agents/edit-hooks.json`, then each one above it up to the git root, where the CLI looks.
fn edit_hook_files(dir: &Path, trusted: bool) -> Vec<EditHooksFile> {
    let mut out = Vec::new();
    for agents in super::skills::project_agents_dirs(dir) {
        let path = agents.join("edit-hooks.json");
        let own = out.is_empty();
        if !own && !path.is_file() {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let (rules, error) = if path.is_file() {
            match rules_of(&text) {
                Ok(rules) => (rules, None),
                Err(error) => (Vec::new(), Some(error)),
            }
        } else {
            (Vec::new(), None)
        };
        out.push(EditHooksFile { exists: path.is_file(), path: path.display().to_string(), text, rules, error, runs: trusted });
    }
    out
}

/// `onStop` as the CLI reads it: a glob to a command or a list of commands, each with `{files}` or `{file}`, not both.
pub fn rules_of(text: &str) -> Result<Vec<EditHookRule>, String> {
    let config: Value = serde_json::from_str(text).map_err(|e| format!("not valid JSON: {e}"))?;
    let on_stop = config["onStop"].as_object().ok_or("\"onStop\" must map globs to commands")?;
    let mut rules = Vec::new();
    for (glob, value) in on_stop {
        let commands: Vec<String> = match value {
            Value::String(command) => vec![command.clone()],
            _ => value.as_array().and_then(|items| items.iter().map(|item| item.as_str().map(String::from)).collect()).ok_or(format!("\"{glob}\" must be a command or a list of commands"))?,
        };
        if commands.iter().any(|command| command.contains("{files}") && command.contains("{file}")) {
            return Err(format!("\"{glob}\": a command takes {{files}} or {{file}}, not both"));
        }
        rules.push(EditHookRule { glob: glob.clone(), commands });
    }
    Ok(rules)
}

pub fn save_hooks(settings: &mut Map<String, Value>, before_tool: &[ToolHookInput], on_start: &[String]) -> Result<(), String> {
    for hook in before_tool {
        if let Some(error) = hook_error(hook.matches.trim(), &hook.command) {
            return Err(format!("before_tool: {error} Nothing was saved."));
        }
    }
    if on_start.iter().any(|command| command.trim().is_empty()) {
        return Err("on_start: remove the empty command. Nothing was saved.".into());
    }
    let hooks: Vec<Value> = before_tool.iter().map(|hook| serde_json::json!({"match": hook.matches.trim(), "command": hook.command})).collect();
    settings.insert("before_tool".into(), Value::Array(hooks));
    settings.insert("on_start".into(), Value::Array(on_start.iter().map(|command| Value::from(command.as_str())).collect()));
    Ok(())
}

/// The CLI's built-in language servers.
pub const BUILTIN_LSP: [(&str, &str, &[&str], &[&str]); 7] = [
    ("typescript", "tsc-rs --lsp --stdio", &["ts", "tsx", "mts", "cts", "js", "jsx", "mjs", "cjs"], &["tsconfig.json", "jsconfig.json", "package.json"]),
    ("rust", "rust-analyzer", &["rs"], &["Cargo.toml"]),
    ("swift", "sourcekit-lsp", &["swift"], &["buildServer.json", "Package.swift"]),
    ("go", "gopls serve", &["go"], &["go.work", "go.mod"]),
    ("python", "pyright-langserver --stdio", &["py"], &["pyrightconfig.json", "pyproject.toml", "setup.py", "requirements.txt"]),
    ("cpp", "clangd --log=error", &["c", "h", "cc", "cpp", "cxx", "hpp", "hxx"], &["compile_commands.json", "CMakeLists.txt", ".clangd"]),
    ("php", "intelephense --stdio", &["php"], &["composer.json"]),
];

/// The CLI's `lsp_servers`: the built-in servers, each field replaced where the user set one; a new name adds a language.
pub fn lsp_rows(settings: &Value, on_path: &dyn Fn(&str) -> bool) -> Vec<LspRow> {
    let strings = |value: &Value| -> Option<Vec<String>> { value.as_array()?.iter().map(|item| Some(item.as_str()?.to_string())).collect() };
    let owned = |items: &[&str]| items.iter().map(|item| item.to_string()).collect::<Vec<_>>();
    let mut rows: Vec<LspRow> = BUILTIN_LSP
        .iter()
        .map(|(language, command, extensions, roots)| LspRow {
            language: language.to_string(),
            command: command.to_string(),
            extensions: owned(extensions),
            roots: owned(roots),
            builtin: true,
            customized: false,
            off: false,
            found: false,
        })
        .collect();
    for (language, value) in settings["lsp"].as_object().into_iter().flatten() {
        let at = match rows.iter().position(|row| row.language == *language) {
            Some(at) => at,
            None => {
                rows.push(LspRow { language: language.clone(), command: String::new(), extensions: Vec::new(), roots: Vec::new(), builtin: false, customized: true, off: false, found: false });
                rows.len() - 1
            }
        };
        let row = &mut rows[at];
        let before = (row.command.clone(), row.extensions.clone(), row.roots.clone());
        if let Some(command) = value["command"].as_str() {
            row.command = command.to_string();
        }
        if let Some(extensions) = strings(&value["extensions"]) {
            row.extensions = extensions;
        }
        if let Some(roots) = strings(&value["roots"]) {
            row.roots = roots;
        }
        row.customized |= before != (row.command.clone(), row.extensions.clone(), row.roots.clone());
    }
    for row in &mut rows {
        row.off = row.command.trim().is_empty();
        row.found = row.command.split_whitespace().next().is_some_and(on_path);
    }
    rows
}

/// Writes one language; `None` goes back to the built-in values (or removes an added language).
pub fn save_lsp(settings: &mut Map<String, Value>, language: &str, server: Option<&LspInput>) -> Result<(), String> {
    let valid = !language.is_empty() && language.len() <= 40 && language.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if !valid {
        return Err(format!("\"{language}\" is not a language name: use letters, digits, - and _."));
    }
    let lsp = settings.entry("lsp").or_insert_with(|| Value::Object(Map::new()));
    if !lsp.is_object() {
        *lsp = Value::Object(Map::new());
    }
    let lsp = lsp.as_object_mut().expect("made an object");
    let Some(server) = server else {
        lsp.remove(language);
        return Ok(());
    };
    let clean = |items: &[String]| -> Vec<String> { items.iter().map(|item| item.trim().trim_start_matches('.').to_string()).filter(|item| !item.is_empty()).collect() };
    let extensions = clean(&server.extensions);
    if !server.command.trim().is_empty() && extensions.is_empty() {
        return Err("List at least one file extension the server checks, such as rs.".into());
    }
    let roots: Vec<String> = server.roots.iter().map(|root| root.trim().to_string()).filter(|root| !root.is_empty()).collect();
    lsp.insert(language.to_string(), serde_json::json!({"command": server.command.trim(), "extensions": extensions, "roots": roots}));
    Ok(())
}

/// Writes `<project>/.agents/edit-hooks.json` as typed, after the CLI's checks.
pub fn save_edit_hooks(project: &Path, text: &str) -> Result<(), String> {
    rules_of(text).map_err(|error| format!("edit-hooks.json: {error}. Nothing was saved."))?;
    let path = project.join(".agents/edit-hooks.json");
    files::write(&path, files::Kind::Project, text)
}
