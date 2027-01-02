//! Settings → Tools (T3 Code's `ToolsSettingsPanel`), on the Agent CLI's own files: MCP servers with their approvals
//! and logins, the servers other agents configure, skills and skill profiles, plugins, hooks, language servers and Code
//! mode. The CLI's files and rules are the source of truth: each write changes only its keys under the CLI's lock and
//! keeps every other key, so the terminal and the window see one configuration. Contract:
//! `plans/ade-t3-evidence/tool-settings.md`.

pub mod account_login;
pub(crate) mod agent_servers;
mod device_accounts;
pub mod documents;
mod files;
mod found;
pub mod gateway;
mod hooks;
mod mcp;
pub mod mcp_login;
mod mcp_secrets;
pub mod mcp_switches;
mod plugins;
pub mod provider_skills;
mod routing;
mod sha256;
pub(crate) mod skills;
#[cfg(test)]
mod tests;
pub mod thread_defaults;

use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::{Map, Value};

pub use device_accounts::{AccountUsage, DeviceAccountEdit, DeviceAccounts};
pub(crate) use files::canonical;
pub use found::FoundServer;
pub use hooks::{EditHooksFile, HooksView, LspInput, LspRow, ToolHookInput, ToolHookRow};
pub use mcp::{McpApproval, McpArgInput, McpFile, McpOrigin, McpPair, McpSaveInput, McpScope, McpServerRow, McpSpecView, McpTransport, McpValue, PairInput};
pub use plugins::{PluginAction, PluginRow, PluginSettingRow, PluginSettingValue, PluginValue, PluginsView};
pub use routing::{ProviderRouting, RoutingEdit};
pub use skills::{ProfileRow, SkillChange, SkillRow, SkillsView};

#[derive(Debug, Serialize, specta::Type)]
pub struct ToolSettingsView {
    /// `~/.agents`, where the device's files are.
    pub agents_dir: String,
    /// `~/.agents/settings.json` cannot be read: the page shows why and writes nothing until it is fixed.
    pub settings_error: Option<String>,
    pub project: Option<ProjectInfo>,
    pub mcp: McpView,
    pub skills: SkillsView,
    pub plugins: PluginsView,
    pub hooks: HooksView,
    pub lsp: Vec<LspRow>,
    /// The CLI's experimental Code tool.
    pub code_mode: bool,
    pub native_web_search: bool,
}

#[derive(Debug, Serialize, specta::Type)]
pub struct ProjectInfo {
    pub path: String,
    /// The folder `/trust` records for this project.
    pub trust_root: String,
    pub trusted: bool,
    /// What trusting the project would load: its settings, skills, prompts and edit hooks.
    pub untrusted_files: Vec<String>,
    pub external_imports: ExternalImports,
}

/// The CLI's question about files outside the project that its AGENTS.md or CLAUDE.md imports.
#[derive(Debug, Default, Serialize, specta::Type)]
pub struct ExternalImports {
    pub files: Vec<String>,
    /// The answer in `external_imports`; without one the files stay unloaded.
    pub allowed: Option<bool>,
    /// Why the CLI could not list the files.
    pub error: Option<String>,
}

#[derive(Debug, Serialize, specta::Type)]
pub struct McpView {
    pub servers: Vec<McpServerRow>,
    pub found: Vec<FoundServer>,
    pub files: Vec<McpFile>,
    /// Files that could not be read; the servers they hold are not listed.
    pub errors: Vec<String>,
}

pub(crate) fn home() -> Result<PathBuf, String> {
    std::env::home_dir().filter(|home| home.is_absolute()).ok_or_else(|| "Agent cannot find your home folder, where ~/.agents is.".to_string())
}

pub(crate) fn settings_path(home: &Path) -> PathBuf {
    home.join(".agents/settings.json")
}

/// Use only the device's explicit approvals. Project settings cannot approve themselves.
pub(crate) fn trusted(home: &Path, project: &Path) -> bool {
    files::read(&settings_path(home)).is_ok_and(|settings| skills::is_trusted(&files::strings(&settings["trusted_projects"]), project))
}

/// Changes `~/.agents/settings.json` under the CLI's lock, keeping every key the change does not touch.
pub(crate) fn update_settings(home: &Path, change: impl FnOnce(&mut Map<String, Value>) -> Result<(), String>) -> Result<(), String> {
    files::update(&settings_path(home), files::Kind::Private, change)
}

/// The project folder the page was opened for: absolute and existing.
pub(crate) fn project_dir(project: Option<&str>) -> Result<Option<PathBuf>, String> {
    let Some(project) = project.map(str::trim).filter(|project| !project.is_empty()) else { return Ok(None) };
    let path = PathBuf::from(project);
    if !path.is_absolute() {
        return Err(format!("{project} is not a full path."));
    }
    if !path.is_dir() {
        return Err(format!("The project folder {project} does not exist any more."));
    }
    Ok(Some(path))
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |elapsed| elapsed.as_millis() as u64)
}

fn env_var(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

fn on_path(program: &str) -> bool {
    if Path::new(program).is_absolute() {
        return Path::new(program).is_file();
    }
    let path = ade_core::agents::path();
    std::env::split_paths(&path).any(|dir| {
        let candidate = dir.join(program);
        candidate.is_file() || cfg!(windows) && ["exe", "cmd", "bat"].iter().any(|extension| candidate.with_extension(extension).is_file())
    })
}

/// Which files the CLI would ask about is its own knowledge: import syntax, exclusions and the context source.
fn list_external_imports(project: &Path) -> Result<String, String> {
    plugins::run_cli(&["--external-imports", &project.display().to_string()], std::time::Duration::from_secs(10))
}

impl ExternalImports {
    fn read(settings: &Value, project: &Path, list: Result<String, String>) -> Self {
        let allowed = settings["external_imports"][skills::trust_root(project).display().to_string()].as_bool();
        let files = list.and_then(|text| serde_json::from_str(&text).map_err(|_| "The installed Agent CLI does not know this question yet. Update it.".into()));
        match files {
            Ok(files) => Self { files, allowed, error: None },
            Err(error) => Self { files: Vec::new(), allowed, error: Some(format!("The files this project imports could not be listed. {error}")) },
        }
    }
}

/// Everything the page shows, read from the files as they are now.
pub(crate) fn build_view(
    home: &Path,
    project: Option<&Path>,
    env: &dyn Fn(&str) -> Option<String>,
    on_path: &dyn Fn(&str) -> bool,
    plugin_list: Result<String, String>,
    imports: Result<String, String>,
) -> ToolSettingsView {
    let (settings, settings_error) = match files::read(&settings_path(home)) {
        Ok(settings) => (settings, None),
        Err(error) => (Value::Null, Some(error)),
    };
    let trusted_projects = files::strings(&settings["trusted_projects"]);
    let rules = skills::Rules::of(&settings);
    let trusted = project.is_some_and(|dir| skills::is_trusted(&trusted_projects, dir));
    let project_info = project.map(|dir| ProjectInfo {
        path: dir.display().to_string(),
        trust_root: skills::trust_root(dir).display().to_string(),
        trusted,
        untrusted_files: if trusted { Vec::new() } else { skills::untrusted_files(home, dir, &rules) },
        external_imports: ExternalImports::read(&settings, dir, imports),
    });

    let (servers, mut errors) = mcp::load(home, project);
    let auth = match mcp::auth_store(home) {
        Ok(auth) => auth,
        Err(error) => {
            errors.push(error);
            Map::new()
        }
    };
    let rows = mcp::rows(&servers, &files::strings(&settings["disabled_mcp"]), &files::strings(&settings["approved_mcp"]), &auth, now_ms(), env);
    let known: Vec<String> = servers.iter().map(|server| server.name.clone()).collect();
    let (found, found_errors) = found::found(home, &known, env);
    errors.extend(found_errors);

    let loaded = skills::load(home, project, trusted, &rules);
    ToolSettingsView {
        agents_dir: home.join(".agents").display().to_string(),
        settings_error,
        project: project_info,
        mcp: McpView { servers: rows, found, files: mcp::files(home, project), errors },
        skills: skills::view(&loaded, &rules, trusted),
        plugins: plugins::view(home, &settings, plugin_list),
        hooks: hooks::view(home, &settings, project, trusted),
        lsp: hooks::lsp_rows(&settings, on_path),
        code_mode: settings["code_mode"].as_bool().unwrap_or(false),
        native_web_search: settings["native_web_search"].as_bool().unwrap_or(true),
    }
}

async fn blocking<T: Send + 'static>(what: &'static str, work: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    crate::shell::task::spawn_blocking(work).await.map_err(|error| format!("{what} stopped early ({error}). Nothing was changed; try again."))?
}

#[tauri::command]
pub async fn tool_settings_view(project: Option<String>) -> Result<ToolSettingsView, String> {
    blocking("Reading tool settings", move || {
        let home = home()?;
        let project = project_dir(project.as_deref())?;
        let imports = project.as_deref().map_or_else(|| Ok("[]".into()), list_external_imports);
        Ok(build_view(&home, project.as_deref(), &env_var, &on_path, plugins::list(), imports))
    })
    .await
}

#[tauri::command]
pub async fn tool_settings_mcp_save(input: McpSaveInput) -> Result<(), String> {
    blocking("Saving the server", move || {
        let home = home()?;
        let project = project_dir(input.project.as_deref())?;
        let approval = mcp::save(&home, project.as_deref(), &input)?;
        // The user typed this entry in the window: what it runs is theirs, as an approval in /mcp would make it.
        if let Some(key) = approval {
            update_settings(&home, |settings| {
                mcp::add_to_list(settings, "approved_mcp", &key);
                Ok(())
            })?;
        }
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn tool_settings_mcp_remove(project: Option<String>, scope: McpScope, name: String) -> Result<(), String> {
    blocking("Removing the server", move || {
        let home = home()?;
        let project = project_dir(project.as_deref())?;
        mcp::remove(&home, project.as_deref(), scope, &name)
    })
    .await
}

#[tauri::command]
pub async fn tool_settings_mcp_set_enabled(project: Option<String>, name: String, enabled: bool, here: bool) -> Result<(), String> {
    blocking("Switching the server", move || {
        let home = home()?;
        let project = project_dir(project.as_deref())?;
        mcp::set_enabled(&home, project.as_deref(), &name, enabled, here)
    })
    .await
}

#[tauri::command]
pub async fn tool_settings_mcp_approve(project: String, name: String, key: String) -> Result<(), String> {
    blocking("Approving the server", move || {
        let home = home()?;
        let project = project_dir(Some(&project))?.ok_or("Choose the project whose server to approve.")?;
        mcp::approve(&home, &project, &name, &key)
    })
    .await
}

#[tauri::command]
pub async fn tool_settings_mcp_sign_out(project: Option<String>, name: String) -> Result<(), String> {
    blocking("Signing out", move || {
        let home = home()?;
        let project = project_dir(project.as_deref())?;
        mcp::sign_out(&home, project.as_deref(), &name, &env_var)
    })
    .await
}

#[tauri::command]
pub async fn tool_settings_skills_change(project: Option<String>, change: SkillChange) -> Result<(), String> {
    blocking("Changing skills", move || {
        let home = home()?;
        let project = project_dir(project.as_deref())?;
        update_settings(&home, |settings| {
            let current = Value::Object(settings.clone());
            let rules = skills::Rules::of(&current);
            let trusted = project.as_deref().is_some_and(|dir| skills::is_trusted(&files::strings(&current["trusted_projects"]), dir));
            let loaded = skills::load(&home, project.as_deref(), trusted, &rules);
            skills::apply(settings, &change, &loaded)
        })
    })
    .await
}

#[tauri::command]
pub async fn tool_settings_plugin_set_enabled(name: String, enabled: bool) -> Result<(), String> {
    blocking("Switching the plugin", move || {
        let home = home()?;
        update_settings(&home, |settings| plugins::set_enabled(settings, &name, enabled))
    })
    .await
}

#[tauri::command]
pub async fn tool_settings_plugin_setting(name: String, key: String, value: PluginValue) -> Result<(), String> {
    blocking("Saving the plugin setting", move || {
        let home = home()?;
        update_settings(&home, |settings| plugins::set_value(&home, settings, &name, &key, &value))
    })
    .await
}

#[tauri::command]
pub async fn tool_settings_plugin_run(action: PluginAction, target: String) -> Result<String, String> {
    blocking("Running agent plugin", move || plugins::run(action, &target)).await
}

#[tauri::command]
pub async fn tool_settings_hooks_save(before_tool: Vec<ToolHookInput>, on_start: Vec<String>) -> Result<(), String> {
    blocking("Saving hooks", move || {
        let home = home()?;
        update_settings(&home, |settings| hooks::save_hooks(settings, &before_tool, &on_start))
    })
    .await
}

#[tauri::command]
pub async fn tool_settings_edit_hooks_save(project: String, text: String) -> Result<(), String> {
    blocking("Saving edit hooks", move || {
        let project = project_dir(Some(&project))?.ok_or("Choose the project whose edit hooks to save.")?;
        hooks::save_edit_hooks(&project, &text)
    })
    .await
}

#[tauri::command]
pub async fn tool_settings_lsp_save(language: String, server: Option<LspInput>) -> Result<(), String> {
    blocking("Saving the language server", move || {
        let home = home()?;
        update_settings(&home, |settings| hooks::save_lsp(settings, &language, server.as_ref()))
    })
    .await
}

#[tauri::command]
pub async fn tool_settings_set_code_mode(on: bool) -> Result<(), String> {
    blocking("Saving Code mode", move || {
        let home = home()?;
        update_settings(&home, |settings| {
            settings.insert("code_mode".into(), Value::Bool(on));
            Ok(())
        })
    })
    .await
}

fn set_native_web_search(home: &Path, on: bool) -> Result<(), String> {
    update_settings(home, |settings| {
        settings.insert("native_web_search".into(), Value::Bool(on));
        Ok(())
    })
}

#[tauri::command]
pub async fn tool_settings_set_native_web_search(on: bool) -> Result<(), String> {
    blocking("Saving web search", move || set_native_web_search(&home()?, on)).await
}

#[tauri::command]
pub async fn tool_settings_set_trust(project: String, trusted: bool) -> Result<(), String> {
    blocking("Saving trust", move || {
        let home = home()?;
        let project = project_dir(Some(&project))?.ok_or("Choose the project to trust.")?;
        set_trust(&home, &project, trusted)
    })
    .await
}

/// `/trust` and its undo: the project's trust root in `trusted_projects`.
pub(crate) fn set_trust(home: &Path, project: &Path, trusted: bool) -> Result<(), String> {
    let root = skills::trust_root(project).display().to_string();
    update_settings(home, |settings| {
        if trusted {
            mcp::add_to_list(settings, "trusted_projects", &root);
        } else {
            mcp::remove_from_list(settings, "trusted_projects", &root);
        }
        Ok(())
    })
}

#[tauri::command]
pub async fn tool_settings_set_external_imports(project: String, allowed: bool) -> Result<(), String> {
    blocking("Saving the answer", move || {
        let project = project_dir(Some(&project))?.ok_or("Choose the project that imports the files.")?;
        set_external_imports(&home()?, &project, allowed)
    })
    .await
}

/// The CLI's answer to its question about imported files, once per trust root.
fn set_external_imports(home: &Path, project: &Path, allowed: bool) -> Result<(), String> {
    let root = skills::trust_root(project).display().to_string();
    update_settings(home, |settings| {
        let answers = settings.entry("external_imports").or_insert_with(|| Value::Object(Map::new()));
        answers.as_object_mut().ok_or("The external_imports setting must be an object. Fix it in settings.json.")?.insert(root, Value::Bool(allowed));
        Ok(())
    })
}

/// Resolve a name from the current session, never a path supplied by the renderer.
#[tauri::command]
pub async fn composer_skill(store: crate::shell::State<'_, std::sync::Mutex<ade_core::store::Store>>, id: String, name: String) -> Result<String, String> {
    let cwd = {
        let store = store.lock().unwrap();
        let session = store.session(&id).ok_or("The thread is no longer available.")?;
        if session.remote_host().is_some() || store.settings(Some(session.project())).hidden_skills.contains(&name) {
            return Err("The skill is unavailable in this thread.".into());
        }
        PathBuf::from(session.cwd)
    };
    blocking("Reading the skill", move || {
        let home = home()?;
        let settings = files::read(&settings_path(&home))?;
        let rules = skills::Rules::of(&settings);
        let loaded = skills::load(&home, Some(&cwd), trusted(&home, &cwd), &rules);
        let skill = loaded.iter().find(|item| item.name == name && rules.enabled(item)).ok_or("The skill could not be read. Your draft is unchanged.")?;
        let raw = std::fs::read_to_string(&skill.path).map_err(|_| "The skill could not be read. Your draft is unchanged.")?;
        Ok(raw.strip_prefix('\u{feff}').unwrap_or(&raw).to_owned())
    })
    .await
}

/// The organization decides what Agent threads start with.
fn managed(store: &ade_core::store::Store) -> bool {
    ["providers", "agents", "permissions", "permission_mode"].iter().any(|key| store.locked(&[key]))
}

/// The model new Agent threads start with, as a linked computer reads it: only the models this one has are offered.
pub(crate) fn model_field(store: &ade_core::store::Store) -> Option<crate::settings::SettingField> {
    routing::model_field(&home().ok()?, managed(store).then(|| store.policy.owner()))
}

/// `model` from `model_field`'s choices, or this computer's built-in one when empty.
pub(crate) fn set_model(store: &ade_core::store::Store, model: &str) -> Result<(), String> {
    if managed(store) {
        return Err(store.policy.manages("provider settings"));
    }
    routing::set_model(&home()?, model)
}

#[tauri::command]
pub async fn provider_routing(store: crate::shell::State<'_, std::sync::Mutex<ade_core::store::Store>>, change: Option<RoutingEdit>) -> Result<ProviderRouting, String> {
    let (managed, locked, owner) = {
        let state = store.lock().unwrap();
        let locked = routing::BEHAVIOR_KEYS.iter().copied().filter(|key| state.locked(&[key])).map(String::from).collect::<Vec<_>>();
        (managed(&state), locked, state.policy.clone())
    };
    if let Some(RoutingEdit::Behavior { key, .. } | RoutingEdit::Exclusion { key, .. } | RoutingEdit::Limit { key, .. }) = &change
        && locked.contains(key)
    {
        return Err(owner.manages("this setting"));
    }
    if matches!(&change, Some(RoutingEdit::OpenCustomProviders)) && locked.iter().any(|key| key == "custom_providers") {
        return Err(owner.manages("this setting"));
    }
    if managed && change.is_some() {
        return Err(owner.manages("provider settings"));
    }
    let mut view = blocking("Agent preferences", move || routing::preferences(&home()?, change)).await?;
    view.locked = locked;
    view.managed = managed;
    Ok(view)
}

/// Whether the app shares Antigravity accounts with Agent CLI; turned off, its file still lists them.
fn antigravity_shared(home: &std::path::Path) -> bool {
    files::read(&home.join(".agents/antigravity.json")).is_ok_and(|file| file["enabled"] == true && file["accounts"].as_array().is_some_and(|list| !list.is_empty()))
}

/// Whether Agent CLI has an account to run on: a saved one, or, when it has none, a provider that takes its key from
/// the environment, which only the CLI can check.
pub(crate) fn saved_sign_in() -> crate::providers::Auth {
    use crate::providers::{Auth, AuthState};
    let Ok(home) = home() else { return Auth::default() };
    // Unreadable is not empty: the account may well be there.
    let Ok(view) = device_accounts::edit(&home, None) else { return Auth::default() };
    let accounts = view.accounts.len();
    let elsewhere = || {
        let custom = files::read(&settings_path(&home)).is_ok_and(|settings| settings["custom_providers"].as_array().is_some_and(|list| !list.is_empty()));
        custom || std::env::var_os("OPENROUTER_API_KEY").is_some_and(|key| !key.is_empty()) || antigravity_shared(&home)
    };
    match accounts {
        0 if elsewhere() => Auth::default(),
        0 => Auth { state: AuthState::SignedOut, ..Auth::default() },
        count => Auth { state: AuthState::SignedIn, method: format!("{count} saved {}", if count == 1 { "account" } else { "accounts" }), ..Auth::default() },
    }
}

fn accounts_unlocked(store: &std::sync::Mutex<ade_core::store::Store>) -> Result<(), String> {
    let state = store.lock().unwrap();
    if state.locked(&["providers"]) || state.locked(&["agents"]) { Err(state.policy.manages("provider accounts")) } else { Ok(()) }
}

/// Reads each account's limits. Agent CLI asks the providers itself and spaces those requests out.
#[tauri::command]
pub async fn account_usage(store: crate::shell::State<'_, std::sync::Mutex<ade_core::store::Store>>) -> Result<Vec<AccountUsage>, String> {
    accounts_unlocked(&store)?;
    blocking("Reading account limits", || device_accounts::usage(plugins::run_cli(&[device_accounts::USAGE_FLAG], std::time::Duration::from_secs(30)))).await
}

#[tauri::command]
pub async fn device_accounts(store: crate::shell::State<'_, std::sync::Mutex<ade_core::store::Store>>, change: Option<DeviceAccountEdit>) -> Result<DeviceAccounts, String> {
    accounts_unlocked(&store)?;
    blocking("Agent accounts", move || device_accounts::edit(&home()?, change)).await
}
