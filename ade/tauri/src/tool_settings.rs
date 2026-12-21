//! Settings → Tools (T3 Code's `ToolsSettingsPanel`), on the Agent CLI's own files: MCP servers with their approvals
//! and logins, the servers other agents configure, skills and skill profiles, plugins, hooks, language servers and Code
//! mode. The CLI's files and rules are the source of truth: each write changes only its keys under the CLI's lock and
//! keeps every other key, so the terminal and the window see one configuration. Contract:
//! `plans/ade-t3-evidence/tool-settings.md`.

mod files;
mod found;
mod hooks;
mod mcp;
mod plugins;
mod sha256;
mod skills;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::{Map, Value};

pub use found::FoundServer;
pub use hooks::{HooksView, LspInput, LspRow, ToolHookInput};
pub use mcp::{McpFile, McpSaveInput, McpScope, McpServerRow};
pub use plugins::{PluginAction, PluginValue, PluginsView};
pub use skills::{SkillChange, SkillsView};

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
}

#[derive(Debug, Serialize, specta::Type)]
pub struct ProjectInfo {
    pub path: String,
    /// The folder `/trust` records for this project.
    pub trust_root: String,
    pub trusted: bool,
    /// What trusting the project would load: its settings, skills, prompts and edit hooks.
    pub untrusted_files: Vec<String>,
}

#[derive(Debug, Serialize, specta::Type)]
pub struct McpView {
    pub servers: Vec<McpServerRow>,
    pub found: Vec<FoundServer>,
    pub files: Vec<McpFile>,
    /// Files that could not be read; the servers they hold are not listed.
    pub errors: Vec<String>,
}

fn home() -> Result<PathBuf, String> {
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
fn project_dir(project: Option<&str>) -> Result<Option<PathBuf>, String> {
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

/// Everything the page shows, read from the files as they are now.
pub(crate) fn build_view(home: &Path, project: Option<&Path>, env: &dyn Fn(&str) -> Option<String>, on_path: &dyn Fn(&str) -> bool, plugin_list: Result<String, String>) -> ToolSettingsView {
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
        hooks: hooks::view(&settings, project, trusted),
        lsp: hooks::lsp_rows(&settings, on_path),
        code_mode: settings["code_mode"].as_bool().unwrap_or(false),
    }
}

async fn blocking<T: Send + 'static>(what: &'static str, work: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work).await.map_err(|error| format!("{what} stopped early ({error}). Nothing was changed; try again."))?
}

#[tauri::command]
pub async fn tool_settings_view(project: Option<String>) -> Result<ToolSettingsView, String> {
    blocking("Reading tool settings", move || {
        let home = home()?;
        let project = project_dir(project.as_deref())?;
        Ok(build_view(&home, project.as_deref(), &env_var, &on_path, plugins::list()))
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
