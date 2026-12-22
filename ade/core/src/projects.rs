//! The projects page's model: every project, the ones added from a folder without a session among them, and each
//! project's setting overrides, the first layer of the settings lookup. An empty field inherits; its placeholder says
//! what and from where.

use std::path::Path;

use serde_json::Value;

use crate::store::{Project, Settings, Store, set_at};

/// A setting a project can override on the page: its label, its key path in the settings, and whether it holds a number.
pub struct Field {
    pub label: &'static str,
    pub path: &'static [&'static str],
    pub number: bool,
}

const REPOSITORIES: &[&str] = &["worktree", "repositories"];

pub const FIELDS: [Field; 6] = [
    Field { label: "Branch prefix", path: &["worktree", "branchPrefix"], number: false },
    Field { label: "Start from", path: &["worktree", "startFrom"], number: false },
    Field { label: "Setup script", path: &["scripts", "setup"], number: false },
    Field { label: "Cleanup script", path: &["scripts", "cleanup"], number: false },
    Field { label: "Release an idle agent after, in minutes", path: &["hibernate_minutes"], number: true },
    Field { label: "Default repositories (relative paths, comma-separated)", path: REPOSITORIES, number: false },
];

pub const NO_PROJECT: &str = "No project";

/// Every project as (name, path): the added ones and those with sessions, the scratch folder left out, by folder name.
pub fn named(store: &Store) -> Vec<(String, String)> {
    let scratch = crate::workspace::scratch_root(&store.root).to_string_lossy().into_owned();
    let mut paths: Vec<String> = store.projects().into_iter().map(|project| project.path).collect();
    paths.extend(store.sessions().into_iter().map(|meta| meta.project().to_string()));
    paths.retain(|path| *path != scratch && !path.is_empty());
    paths.sort_by_key(|path| (name_of(path).to_lowercase(), path.clone()));
    paths.dedup();
    paths.into_iter().map(|path| (store.project(&path).map(|project| project.name).filter(|name| !name.is_empty()).unwrap_or_else(|| name_of(&path)), path)).collect()
}

/// The last part of a project's path.
pub fn name_of(path: &str) -> String {
    path.rsplit(['/', '\\']).find(|part| !part.is_empty()).unwrap_or("/").to_string()
}

/// What the title bar and the sidebar call a project: scratch sessions belong to none.
pub fn label_of(path: &str, store_root: &Path) -> String {
    if Path::new(path) == crate::workspace::scratch_root(store_root) { NO_PROJECT.to_string() } else { name_of(path) }
}

/// What the page shows of `project`: its name, and each field's override with the value it inherits as placeholder.
#[derive(Debug, PartialEq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Form {
    pub name: String,
    /// The folder's name, which the project goes by while `name` is empty.
    pub name_placeholder: String,
    /// One per entry of `FIELDS`, in order.
    pub fields: Vec<FormField>,
    /// The project's `agent.json` when it does not parse.
    pub error: Option<String>,
}

#[derive(Debug, PartialEq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct FormField {
    pub label: String,
    pub value: String,
    /// "repo/, from agent.json": the value an empty field inherits, and from where.
    pub placeholder: String,
}

pub fn form(store: &Store, project: &str) -> Form {
    let record = store.project(project).unwrap_or_default();
    let user = store.layers(project).user;
    let file = crate::workspace::settings_layer(Path::new(project));
    let error = file.as_ref().err().cloned();
    let file = file.unwrap_or_default();
    let defaults = serde_json::to_value(Settings::default()).expect("Settings serialize");
    let fields = FIELDS
        .iter()
        .map(|field| {
            let below =
                [("settings.json", &user), ("agent.json", &file), ("default", &defaults)].into_iter().map(|(source, layer)| (source, text_at(layer, field.path))).find(|(_, text)| !text.is_empty());
            let placeholder = match below {
                Some((source, text)) => format!("{text}, from {source}"),
                None => "Not set".to_string(),
            };
            FormField { label: field.label.to_string(), value: text_at(&record.settings, field.path), placeholder }
        })
        .collect();
    Form { name: record.name, name_placeholder: name_of(project), fields, error }
}

/// Adds the folder as a project, listed in the sidebar with no session; whether it was new.
pub fn add(store: &mut Store, path: &str) -> Result<bool, String> {
    if store.project(path).is_some() {
        return set_archived(store, path, false);
    }
    store.save_project(Project { path: path.to_string(), ..Project::default() })?;
    Ok(true)
}

/// Archiving changes picker membership only. Session histories and their own archive flags
/// belong to the session, including for a project inferred solely from its sessions.
pub fn is_archived(project: &Project) -> bool {
    project.extra.get("archived").and_then(Value::as_bool).unwrap_or(false)
}

pub fn set_archived(store: &mut Store, path: &str, archived: bool) -> Result<bool, String> {
    let mut record = match store.project(path) {
        Some(record) => record,
        None if named(store).iter().any(|(_, known)| known == path) => Project { path: path.into(), ..Project::default() },
        None => return Err("Project no longer exists.".into()),
    };
    if is_archived(&record) == archived {
        return Ok(false);
    }
    record.extra.insert("archived".into(), Value::Bool(archived));
    store.save_project(record)?;
    Ok(true)
}

/// Writes the name (`field` None) or the override of `FIELDS[field]` of `project`; empty text removes it. Whether the
/// record changed: a field left as it was writes no project record.
pub fn save(store: &mut Store, project: &str, field: Option<usize>, text: &str) -> Result<bool, String> {
    let mut record = store.project(project).unwrap_or(Project { path: project.to_string(), ..Project::default() });
    let text = text.trim();
    let shown = match field {
        None => record.name.clone(),
        Some(ix) => text_at(&record.settings, FIELDS[ix].path),
    };
    if text == shown {
        return Ok(false);
    }
    match field {
        None => record.name = text.to_string(),
        Some(ix) => {
            let field = &FIELDS[ix];
            let value = match (text.is_empty(), field.number) {
                (true, _) => None,
                (false, true) => Some(Value::from(text.parse::<u64>().map_err(|_| format!("{} takes a whole number.", field.label))?)),
                (false, false) if field.path == REPOSITORIES => {
                    let mut paths = Vec::new();
                    for entry in text.split(',').map(str::trim) {
                        if entry.is_empty() || entry.contains('\\') || entry.split('/').any(|part| matches!(part, "" | "." | "..")) || Path::new(entry).is_absolute() {
                            return Err("Use project-relative repository paths, such as api, packages/web.".into());
                        }
                        if !paths.contains(&entry) {
                            paths.push(entry);
                        }
                    }
                    Some(serde_json::json!(paths))
                }
                (false, false) => Some(Value::String(text.to_string())),
            };
            set_at(&mut record.settings, field.path, value);
        }
    }
    if store.project(&record.path).as_ref() == Some(&record) {
        return Ok(false);
    }
    store.save_project(record)?;
    Ok(true)
}

/// The value at `path` in `settings` as the field shows it; empty when it is not set.
fn text_at(settings: &Value, path: &[&str]) -> String {
    let pointer: String = path.iter().map(|key| format!("/{key}")).collect();
    match settings.pointer(&pointer) {
        Some(Value::Array(entries)) if path == REPOSITORIES => entries.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "),
        Some(Value::String(text)) => text.clone(),
        Some(Value::Null) | None => String::new(),
        Some(value) => value.to_string(),
    }
}
