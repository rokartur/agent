//! Settings → Source control & issues (T3-123, T3-124, T3-129, T3-131), in `forge.json` beside the session index:
//! this device's. A token is kept as a `keychain:<service>` or `op://` reference, never as its value.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::host::Provider;
use super::run::{Cli, Program, READ};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum WritingStyle {
    /// As the repository's own history and templates write.
    #[default]
    RepoConventions,
    ConventionalCommits,
    /// As `writing_instructions` say.
    Custom,
}

/// A host the user named: a GitHub Enterprise Server, a self-hosted GitLab or Forgejo, or one of the known hosts with
/// a token or an account of its own.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(default)]
pub struct ForgeHostSetting {
    pub host: String,
    pub provider: Provider,
    /// Agent leaves the host alone: nothing is listed from it.
    pub disabled: bool,
    /// The `gh` login used on this host when a repository and its owner name none.
    pub account: String,
    /// A token reference. For Bitbucket, the repository, project or workspace Access token.
    pub token: String,
    /// Bitbucket: the Atlassian account's email, used with `api_token`.
    pub email: String,
    /// Bitbucket: an Atlassian API token reference.
    pub api_token: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(default)]
pub struct ForgeLinear {
    /// What the user calls the workspace.
    pub name: String,
    /// The API key's reference.
    pub key: String,
    /// The team keys bound to each project folder; a full issue URL needs no binding.
    pub teams: BTreeMap<String, Vec<String>>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(default)]
pub struct ForgeJira {
    /// `yourteam.atlassian.net`.
    pub site: String,
    pub email: String,
    /// The API token's reference.
    pub token: String,
    /// The Jira project keys bound to each project folder.
    pub projects: BTreeMap<String, Vec<String>>,
}

/// A saved filter and sort of the pull requests or issues list.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(default)]
pub struct ForgeView {
    pub name: String,
    /// `pull_requests` or `issues`.
    pub kind: String,
    pub state: String,
    pub search: String,
    pub author: String,
    /// Of an issue.
    pub assignee: String,
    pub label: String,
    pub group: String,
    /// Grouping is independent of the review status filter. Older views used `group` for both.
    pub grouping: String,
    pub sort: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(default)]
pub struct ForgeSettings {
    pub hosts: Vec<ForgeHostSetting>,
    /// The hosts the clone and publish dialogs offer.
    pub offered: Vec<Provider>,
    /// `host/owner` to the `gh` login used for that owner's repositories.
    pub owner_accounts: BTreeMap<String, String>,
    /// `host/owner/repo` to the `gh` login used for it; wins over its owner's.
    pub repo_accounts: BTreeMap<String, String>,
    pub writing_style: WritingStyle,
    pub writing_instructions: String,
    /// A new pull request's text follows the repository's template when it has one.
    pub follow_templates: bool,
    /// The model that writes commit and pull request text; empty for the session's own.
    pub writer_model: String,
    /// Fast-forwards a clean checkout of the default branch when its remote moved.
    pub auto_pull: bool,
    /// A project folder's own choice, over `auto_pull`.
    pub auto_pull_projects: BTreeMap<String, bool>,
    /// `squash`, `merge` or `rebase`; empty for the method last used in the repository.
    pub merge_method: String,
    /// `host/owner/repo` to the method last used there.
    pub merge_methods: BTreeMap<String, String>,
    /// A GitHub merge or squash commit loses the co-author and generated-by lines of agents; people stay.
    pub remove_agent_credits: bool,
    /// A click on a pull request link opens it in Agent; with Cmd or Ctrl, always in the browser.
    pub pr_links_open_in_app: bool,
    pub review_guides: bool,
    pub review_guide_model: String,
    pub review_guide_instructions: String,
    /// The Git actions row in the session's details.
    pub git_actions_shown: bool,
    pub views: Vec<ForgeView>,
    pub linear: Vec<ForgeLinear>,
    pub jira: Vec<ForgeJira>,
}

impl Default for ForgeSettings {
    fn default() -> ForgeSettings {
        ForgeSettings {
            hosts: Vec::new(),
            offered: vec![Provider::Github],
            owner_accounts: BTreeMap::new(),
            repo_accounts: BTreeMap::new(),
            writing_style: WritingStyle::default(),
            writing_instructions: String::new(),
            follow_templates: true,
            writer_model: String::new(),
            auto_pull: false,
            auto_pull_projects: BTreeMap::new(),
            merge_method: String::new(),
            merge_methods: BTreeMap::new(),
            remove_agent_credits: false,
            pr_links_open_in_app: true,
            review_guides: false,
            review_guide_model: String::new(),
            review_guide_instructions: String::new(),
            git_actions_shown: false,
            views: Vec::new(),
            linear: Vec::new(),
            jira: Vec::new(),
        }
    }
}

pub fn path(root: &Path) -> PathBuf {
    root.join("forge.json")
}

/// The saved settings; the defaults when nothing is saved. A file Agent cannot read is an error, so a save does not
/// write over it.
pub fn load(root: &Path) -> Result<ForgeSettings, String> {
    let path = path(root);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(ForgeSettings::default()),
        Err(error) => return Err(format!("Agent cannot read {}: {error}. Nothing was changed.", path.display())),
    };
    serde_json::from_str(&text).map_err(|error| format!("{} is not valid: {error}. Fix or remove the file; nothing was changed.", path.display()))
}

static EDIT: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Serialize with host edits and retain unknown nested settings. If the device edit
/// fails, restore the original document unless a newer edit has superseded it.
pub(crate) fn remove_onepassword(root: &Path, update: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    let _guard = EDIT.lock().unwrap();
    let file = path(root);
    let failed = "Could not safely update forge.json. Check the file and retry.";
    match file.symlink_metadata() {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return update(),
        Ok(m) if m.is_file() => {}
        _ => return Err(failed.into()),
    }
    let before = std::fs::read(&file).map_err(|_| failed)?;
    let mut document: Map<String, Value> = serde_json::from_slice(&before).map_err(|_| failed)?;
    let mut changed = false;
    for (group, key) in [("hosts", "token"), ("hosts", "api_token"), ("linear", "key"), ("jira", "token")] {
        if let Some(items) = document.get_mut(group).and_then(Value::as_array_mut) {
            for item in items {
                if item[key].as_str().is_some_and(|v| v.starts_with("op://")) {
                    item[key] = Value::from("");
                    changed = true;
                }
            }
        }
    }
    if !changed {
        return update();
    }
    let replace = |previous: &[u8], next: &[u8]| -> Result<(), String> {
        use std::io::Write;
        let mut temp = tempfile::NamedTempFile::new_in(root).map_err(|_| failed)?;
        temp.write_all(next).map_err(|_| failed)?;
        temp.as_file().sync_all().map_err(|_| failed)?;
        if std::fs::read(&file).map_err(|_| failed)? != previous {
            return Err("Source control settings changed. Reload them before removing 1Password.".into());
        }
        temp.persist(&file).map_err(|_| failed)?;
        Ok(())
    };
    let after = serde_json::to_vec_pretty(&document).map_err(|_| failed)?;
    replace(&before, &after)?;
    if let Err(error) = update() {
        replace(&after, &before).map_err(|_| "Could not remove 1Password. Check the source control references before retrying.")?;
        return Err(error);
    }
    Ok(())
}

#[test]
fn forge_reference_cleanup_preserves_unknown_fields_and_rolls_back() {
    let dir = tempfile::tempdir().unwrap();
    let file = path(dir.path());
    let data = serde_json::json!({"hosts":[{"token":"op://work/app/token","api_token":"keychain:kept","other":"op://unchanged"}],"linear":[{"key":"op://work/app/key"}],"jira":[{"token":"op://work/jira/token"}]});
    std::fs::write(&file, data.to_string()).unwrap();
    assert!(remove_onepassword(dir.path(), || Err("settings conflict".into())).is_err());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), data.to_string());
    remove_onepassword(dir.path(), || Ok(())).unwrap();
    let saved: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(saved, serde_json::json!({"hosts":[{"token":"","api_token":"keychain:kept","other":"op://unchanged"}],"linear":[{"key":""}],"jira":[{"token":""}]}));
}

/// Saves `settings` after `check`, keeping the keys of a newer Agent this one does not know.
pub fn save(root: &Path, settings: &ForgeSettings) -> Result<(), String> {
    let _guard = EDIT.lock().unwrap();
    check(settings)?;
    let path = path(root);
    let mut kept: Map<String, Value> = match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str(&text).map_err(|error| format!("{} is not valid: {error}. Fix or remove the file; nothing was saved.", path.display()))?,
        Err(_) => Map::new(),
    };
    let Value::Object(new) = serde_json::to_value(settings).map_err(|error| error.to_string())? else { unreachable!("settings are an object") };
    kept.extend(new);
    let text = serde_json::to_string_pretty(&kept).map_err(|error| error.to_string())?;
    std::fs::create_dir_all(root).map_err(|error| format!("Agent cannot create {}: {error}", root.display()))?;
    let temp = path.with_extension(format!("json.{}.tmp", std::process::id()));
    let written = write_private(&temp, &text).and_then(|()| std::fs::rename(&temp, &path));
    written.map_err(|error| {
        _ = std::fs::remove_file(&temp);
        format!("Agent cannot save {}: {error}. The earlier settings are kept.", path.display())
    })
}

fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    std::io::Write::write_all(&mut options.open(path)?, text.as_bytes())
}

pub fn is_reference(value: &str) -> bool {
    (value.starts_with("keychain:") && value.len() > "keychain:".len()) || (value.starts_with("op://") && value.len() > "op://".len())
}

/// Refuses a token typed as its value, an unknown merge method and a host without a name.
pub fn check(settings: &ForgeSettings) -> Result<(), String> {
    let reference = |field: &str, value: &str| {
        if value.is_empty() || is_reference(value) {
            return Ok(());
        }
        Err(format!("{field} holds a token. Keep it in the Keychain or 1Password and give its keychain:<service> or op://vault/item/field reference. Nothing was saved."))
    };
    for host in &settings.hosts {
        if host.host.trim().is_empty() || host.host.contains(['/', ' ', '@']) {
            return Err(format!("\"{}\" is not a host name. Give it as github.example.com, without https:// or a path. Nothing was saved.", host.host));
        }
        reference(&format!("The token of {}", host.host), &host.token)?;
        reference(&format!("The API token of {}", host.host), &host.api_token)?;
    }
    for linear in &settings.linear {
        reference(&format!("The Linear API key of {}", linear.name), &linear.key)?;
    }
    for jira in &settings.jira {
        if jira.site.contains("://") || jira.site.contains('/') || jira.site.trim().is_empty() {
            return Err(format!("\"{}\" is not a Jira site. Give it as yourteam.atlassian.net. Nothing was saved.", jira.site));
        }
        reference(&format!("The Jira API token of {}", jira.site), &jira.token)?;
    }
    let method = |method: &str| method.is_empty() || ["squash", "merge", "rebase"].contains(&method);
    if !method(&settings.merge_method) || !settings.merge_methods.values().all(|each| method(each)) {
        return Err("The merge method is squash, merge or rebase. Nothing was saved.".to_string());
    }
    Ok(())
}

/// The value a reference names, read by the Keychain's or 1Password's own tool. It goes to a child process's
/// environment or stdin, never to the page.
pub fn secret(cli: &Cli, reference: &str) -> Result<String, String> {
    let dir = std::env::temp_dir();
    let read = if let Some(service) = reference.strip_prefix("keychain:") {
        if !cfg!(target_os = "macos") && cli.bin.is_none() {
            return Err(format!("{reference} names the macOS Keychain. On this system give an op:// reference instead."));
        }
        cli.text(Program::Security, &dir, &["find-generic-password", "-s", service, "-w"], READ)
    } else if reference.starts_with("op://") {
        if cli.bin.is_none() {
            return ade_core::agents::onepassword::read(cli.command(Program::Op, &dir), reference);
        }
        cli.text(Program::Op, &dir, &["read", "--no-newline", "--", reference], READ)
    } else {
        return Err("A token is given as a keychain:<service> or op://vault/item/field reference.".to_string());
    };
    let value = read.map_err(|_| format!("Agent could not read {reference}. Check that the item exists and that Agent may read it; nothing was sent."))?;
    Some(value.trim().to_string()).filter(|value| !value.is_empty()).ok_or_else(|| format!("{reference} is empty. Nothing was sent."))
}

/// The merge method the menu starts on in `repo` (`host/owner/repo`): the setting, else the one last used there, else
/// squash.
pub fn merge_method(settings: &ForgeSettings, repo: &str) -> String {
    let last = settings.merge_methods.get(&repo.to_lowercase()).map(String::as_str).unwrap_or("");
    [settings.merge_method.as_str(), last, "squash"].into_iter().find(|method| !method.is_empty()).unwrap_or("squash").to_string()
}

/// Whether auto-pull is on for `project`: its own choice, else the device's.
pub fn auto_pull(settings: &ForgeSettings, project: &str) -> bool {
    settings.auto_pull_projects.get(project).copied().unwrap_or(settings.auto_pull)
}
