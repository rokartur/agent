//! agy reads project skills from its working directory. Supply the global skill
//! roots without sharing the user's sign-in, session data or hooks.
use super::{accounts, directory, profile};
use ade_core::{
    agents::{Launch, mcp},
    store::{SessionMeta, Store},
};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::path::Path;

const CONFIG: &str = "Check the Antigravity account’s config directory. Existing files are kept.";
const MCP: &str = "Check the global Gemini MCP configuration or disable it for this account.";

fn globals(home: &Path, root: &Path) -> Result<(), String> {
    let source = home.join(".gemini");
    if !source.is_dir() {
        return Ok(());
    }
    let config = root.join("config");
    accounts::ensure_dir(root)?;
    if config.symlink_metadata().is_ok_and(|m| !m.is_dir()) {
        return Err(CONFIG.into());
    }
    accounts::ensure_dir(&config)?;
    for rel in ["AGENTS.md", "GEMINI.md", "config/rules"] {
        let link = root.join(rel);
        let from = source.join(rel);
        if link.symlink_metadata().is_ok() || !from.exists() {
            continue;
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(&from, &link).map_err(|_| CONFIG)?;
        #[cfg(windows)]
        if from.is_dir() {
            std::os::windows::fs::symlink_dir(&from, &link).map_err(|_| CONFIG)?;
        } else {
            let mut tmp = tempfile::NamedTempFile::new_in(root).map_err(|_| CONFIG)?;
            let mut input = std::fs::File::open(&from).map_err(|_| CONFIG)?;
            std::io::copy(&mut input, &mut tmp).map_err(|_| CONFIG)?;
            tmp.persist_noclobber(&link).map_err(|_| CONFIG)?;
        }
    }
    let file = config.join("skills.json");
    if file.symlink_metadata().is_ok() {
        return Ok(());
    }
    let entries: Vec<_> = ["config/skills", "antigravity-cli/skills"].iter().map(|rel| source.join(rel)).filter(|dir| dir.is_dir()).map(|path| json!({"path":path})).collect();
    let inherits: Vec<_> = [source.join("config/skills.json")].into_iter().filter(|file| file.is_file()).map(|path| json!({"path":path})).collect();
    if !entries.is_empty() || !inherits.is_empty() {
        let mut temp = tempfile::NamedTempFile::new_in(&config).map_err(|_| CONFIG)?;
        temp.write_all(json!({"entries":entries,"inherits":inherits}).to_string().as_bytes()).map_err(|_| CONFIG)?;
        temp.persist_noclobber(file).map_err(|_| CONFIG)?;
    }
    Ok(())
}

fn read(home: &Path) -> Result<Value, String> {
    let path = home.join(".gemini/config/mcp_config.json");
    let file = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(json!({})),
        _ => return Err(MCP.into()),
    };
    if !file.metadata().is_ok_and(|m| m.is_file() && m.len() <= 1024 * 1024) {
        return Err(MCP.into());
    }
    let mut bytes = Vec::new();
    file.take(1024 * 1024 + 1).read_to_end(&mut bytes).map_err(|_| MCP)?;
    if bytes.is_empty() {
        return Ok(json!({}));
    }
    serde_json::from_slice(&bytes).map_err(|_| MCP.into())
}

pub(crate) fn configured() -> bool {
    std::env::home_dir().is_some_and(|home| read(&home).ok().is_none_or(|data| data["mcpServers"].as_object().is_some_and(|v| !v.is_empty())))
}

fn pairs(value: &Value) -> Result<Vec<Value>, String> {
    if value.is_null() {
        return Ok(vec![]);
    }
    value
        .as_object()
        .ok_or(MCP)?
        .iter()
        .map(|(key, value)| {
            let value = value.as_str().ok_or(MCP)?;
            Ok(json!({"name":key,"value":value}))
        })
        .collect()
}

fn servers(data: &Value) -> Result<Vec<Value>, String> {
    let mut out = Vec::new();
    for (name, item) in data["mcpServers"].as_object().into_iter().flatten() {
        if item["disabled"] == true || item["enabled"] == false {
            continue;
        }
        mcp::check_reserved(name)?;
        if name.trim().is_empty() {
            return Err(MCP.into());
        }
        if let Some(command) = item["command"].as_str() {
            let args = if item["args"].is_null() { vec![] } else { serde_json::from_value::<Vec<String>>(item["args"].clone()).map_err(|_| MCP)? };
            out.push(json!({"name":name,"command":command,"args":args,"env":pairs(&item["env"])?}));
        } else if let Some(url) = item["httpUrl"].as_str().or_else(|| item["serverUrl"].as_str()).or_else(|| item["url"].as_str()) {
            let kind = if item["serverUrl"].is_string() || item["type"] == "sse" { "sse" } else { "http" };
            out.push(json!({"name":name,"type":kind,"url":url,"headers":pairs(&item["headers"])?}));
        } else {
            return Err(MCP.into());
        }
    }
    Ok(out)
}

pub(crate) fn configure(store: &Store, meta: &SessionMeta, launch: &mut Launch) -> Result<(), String> {
    let Some(home) = std::env::home_dir() else { return Ok(()) };
    globals(&home, &directory(store, &meta.account)?)?;
    if !profile(store, &meta.account)?.global_mcp || store.locked(&["mcp_servers"]) || !crate::tool_settings::trusted(&home, Path::new(meta.project())) {
        return Ok(());
    }
    for server in servers(&read(&home)?)? {
        if !launch.mcp_servers.iter().chain(&launch.mcp_templates).any(|other| other["name"] == server["name"]) {
            launch.mcp_templates.push(server);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn agy_global_files_keep_owned_configuration_and_omit_hooks() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        let user = home.join(".gemini");
        let root = home.join("profile");
        std::fs::create_dir_all(user.join("config/skills")).unwrap();
        std::fs::write(user.join("AGENTS.md"), "global").unwrap();
        std::fs::write(user.join("GEMINI.md"), "rules").unwrap();
        std::fs::write(user.join("hooks.json"), "ignored").unwrap();
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("AGENTS.md"), "kept").unwrap();
        globals(home, &root).unwrap();
        globals(home, &root).unwrap();
        assert_eq!(std::fs::read_to_string(root.join("AGENTS.md")).unwrap(), "kept");
        assert_eq!(std::fs::read_to_string(root.join("GEMINI.md")).unwrap(), "rules");
        assert!(!root.join("hooks.json").exists());
        let settings: Value = serde_json::from_slice(&std::fs::read(root.join("config/skills.json")).unwrap()).unwrap();
        assert_eq!(settings["entries"][0]["path"], json!(user.join("config/skills")));
    }
    #[test]
    fn agy_global_mcp_rejects_reserved_names_and_omits_disabled_servers() {
        assert!(servers(&json!({"mcpServers":{"T3-Code":{"command":"fixture"}}})).is_err());
        let list = servers(&json!({"mcpServers":{"off":{"disabled":true},"chosen":{"command":"fixture","args":["one"],"env":{"MODE":"test"}}}})).unwrap();
        assert_eq!(list, vec![json!({"name":"chosen","command":"fixture","args":["one"],"env":[{"name":"MODE","value":"test"}]})]);
    }
}
