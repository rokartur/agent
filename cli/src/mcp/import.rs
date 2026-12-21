//! One-time import. Keep variable references intact until config::load expands them.
use std::path::Path;

use serde_json::{Map, Value, json};

use super::Mcp;
use crate::api::accounts::{locked, write_private};

pub struct Import {
    pub project: bool,
    pub rows: Vec<Candidate>,
    pub notices: Vec<String>,
}

pub struct Candidate {
    pub name: String,
    pub source: &'static str,
    pub blocked: Option<&'static str>,
    pub selected: bool,
    entry: Value,
}

impl Candidate {
    pub fn label(&self) -> String {
        let mark = if self.blocked.is_some() {
            "–"
        } else if self.selected {
            "x"
        } else {
            " "
        };
        format!("[{mark}] {}", self.name)
    }
}

impl Import {
    pub fn toggle(&mut self, index: usize) {
        if let Some(row) = self.rows.get_mut(index).filter(|r| r.blocked.is_none()) {
            row.selected = !row.selected;
        }
    }

    pub fn toggle_all(&mut self) {
        let select = self.rows.iter().any(|r| r.blocked.is_none() && !r.selected);
        for row in &mut self.rows {
            row.selected = select && row.blocked.is_none();
        }
    }

    pub fn count(&self) -> usize {
        self.rows.iter().filter(|r| r.selected).count()
    }

    pub fn title(&self) -> String {
        let scope = if self.project { "project" } else { "global" };
        format!("Import MCP servers · {scope} · {} selected", self.count())
    }
}

impl Mcp {
    pub fn prepare_import(&self, args: &str) -> Result<Import, String> {
        let project = match args.split_whitespace().collect::<Vec<_>>().as_slice() {
            ["import", "global"] => false,
            ["import", "project"] if self.cwd != self.home => true,
            ["import", "project"] => return Err("Run /mcp import project inside a project directory outside the home directory itself.".into()),
            _ => return Err("Usage: /mcp import global|project".into()),
        };
        let codex = if project { self.cwd.join(".codex") } else { std::env::var_os("CODEX_HOME").filter(|dir| !dir.is_empty()).map_or_else(|| self.home.join(".codex"), Into::into) };
        self.import_from(project, &codex.join("config.toml"))
    }

    fn import_target(&self, project: bool) -> Result<std::path::PathBuf, String> {
        let base = if project { &self.cwd } else { &self.home };
        let target = base.join(".agents/mcp.json");
        // Project files must never redirect writes into the auto-started global configuration.
        if project && (base.join(".agents").is_symlink() || target.is_symlink()) {
            return Err("Cannot import through a project .agents or mcp.json symlink.".into());
        }
        Ok(target)
    }

    fn import_from(&self, project: bool, codex: &Path) -> Result<Import, String> {
        let target = self.import_target(project)?;
        let shared = if project { read(&self.cwd.join(".mcp.json"))? } else { json!({}) };
        let existing = read(&target)?;
        if !existing.is_object() || existing.get("mcpServers").is_some_and(|v| !v.is_object()) {
            return Err(format!("Invalid MCP configuration in {}", target.display()));
        }
        let mut notices = Vec::new();
        let mut rows = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for path in [&self.home.join(".claude.json"), codex] {
            let config = match read(path) {
                Ok(config) => config,
                Err(error) => {
                    notices.push(error);
                    continue;
                }
            };
            let entries = if path == codex {
                &config["mcp_servers"]
            } else if project {
                &config["projects"][self.cwd.to_string_lossy().as_ref()]["mcpServers"]
            } else {
                &config["mcpServers"]
            };
            if !entries.is_null() && !entries.is_object() {
                notices.push(format!("Invalid MCP server list in {}", path.display()));
            }
            for (name, entry) in entries.as_object().into_iter().flatten() {
                let Some(entry) = convert(entry) else {
                    notices.push(format!("Skipped invalid or unsupported server {name}"));
                    continue;
                };
                let blocked = if shared["mcpServers"].get(name).is_some() || existing["mcpServers"].get(name).is_some() {
                    Some("Already configured")
                } else if !seen.insert(name.clone()) {
                    Some("Duplicate")
                } else {
                    None
                };
                let source = if path == codex { "Codex" } else { "Claude Code" };
                rows.push(Candidate { name: name.clone(), source, blocked, selected: false, entry });
            }
        }
        rows.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(Import { project, rows, notices })
    }

    pub fn save_import(&self, import: &Import) -> Result<String, String> {
        let project = import.project;
        let target = self.import_target(project)?;
        let mut added = Vec::new();
        let mut report = import.notices.clone();
        if import.count() > 0 {
            locked(&target, || {
                let shared = if project { read(&self.cwd.join(".mcp.json"))? } else { json!({}) };
                let mut config = read(&target)?;
                let servers = config
                    .as_object_mut()
                    .and_then(|root| root.entry("mcpServers").or_insert_with(|| json!({})).as_object_mut())
                    .ok_or_else(|| format!("Invalid MCP configuration in {}", target.display()))?;
                for row in import.rows.iter().filter(|row| row.selected && row.blocked.is_none()) {
                    let name = &row.name;
                    if servers.contains_key(name) || shared["mcpServers"].get(name).is_some() {
                        report.push(format!("Kept existing {name}"));
                    } else {
                        added.push(name.clone());
                        servers.insert(name.clone(), row.entry.clone());
                    }
                }
                if !added.is_empty() {
                    write_private(&target, &format!("{config:#}\n"))?;
                }
                Ok(())
            })?;
        }
        report.insert(0, if added.is_empty() { "No new MCP servers to import.".into() } else { format!("Imported {} into {}.", added.join(", "), target.display()) });
        if project {
            report.push("Agent reads .mcp.json directly. Review project servers in /mcp and press space to approve.".into());
        }
        Ok(report.join("\n"))
    }
}

fn read(path: &Path) -> Result<Value, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(json!({})),
        Err(e) => return Err(format!("Cannot read {}: {e}", path.display())),
    };
    // TOML diagnostics can include the source line and its secrets.
    if path.extension().is_some_and(|ext| ext == "toml") {
        toml::from_str(&text).map_err(|_| format!("Invalid TOML in {}", path.display()))
    } else {
        serde_json::from_str(&text).map_err(|_| format!("Invalid JSON in {}", path.display()))
    }
}

fn convert(entry: &Value) -> Option<Value> {
    let mut server = json!({});
    if let Some(enabled) = entry.get("enabled") {
        server["enabled"] = enabled.as_bool()?.into();
    }
    // Never silently broaden a server's tool allowlist or drop an authentication helper.
    if ["enabled_tools", "disabled_tools", "http_headers_helper"].iter().any(|key| entry.get(key).is_some()) {
        return None;
    }
    match (entry.get("command"), entry.get("url")) {
        (Some(command), None) if entry["type"].is_null() || entry["type"] == "stdio" => {
            server["command"] = command.as_str().filter(|s| !s.trim().is_empty())?.into();
            if let Some(args) = entry.get("args") {
                args.as_array()?.iter().all(Value::is_string).then_some(())?;
                server["args"] = args.clone();
            }
            if let Some(cwd) = entry.get("cwd") {
                server["cwd"] = cwd.as_str()?.into();
            }
            if let Some(env) = entry.get("env") {
                server["env"] = env.as_object()?.clone().into();
            }
        }
        (None, Some(url)) if entry["type"].is_null() || entry["type"] == "http" => {
            server["url"] = url.as_str().filter(|s| !s.trim().is_empty())?.into();
            let mut headers = Map::new();
            for key in ["headers", "http_headers"] {
                if let Some(values) = entry.get(key) {
                    headers.extend(values.as_object()?.clone());
                }
            }
            if let Some(values) = entry.get("env_http_headers") {
                for (name, var) in values.as_object()? {
                    headers.insert(name.clone(), format!("${{{}}}", var.as_str()?).into());
                }
            }
            if let Some(var) = entry.get("bearer_token_env_var") {
                headers.retain(|name, _| !name.eq_ignore_ascii_case("authorization"));
                headers.insert("Authorization".into(), format!("Bearer ${{{}}}", var.as_str()?).into());
            }
            if !headers.is_empty() {
                server["headers"] = headers.into();
            }
        }
        _ => return None,
    }
    Some(server)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn global_import_preserves_existing_entries_and_variable_references() {
        let home = std::env::temp_dir().join(format!("agent-mcp-import-global-{}", std::process::id()));
        fs::create_dir_all(home.join(".agents")).unwrap();
        let mcp = Mcp::new(&home, &home.join("project"));
        let target = home.join(".agents/mcp.json");
        fs::write(&target, r#"{"note":"keep","mcpServers":{"existing":{"command":"keep"}}}"#).unwrap();
        fs::write(
            home.join(".claude.json"),
            r#"{"mcpServers":{"existing":{"command":"replace"},"local":{"type":"stdio","command":"node","args":["server.js"],"env":{"X":"${TOKEN}"}},"old":{"type":"sse","url":"https://old"}}}"#,
        )
        .unwrap();
        let codex = home.join("config.toml");
        fs::write(
            &codex,
            r#"
[mcp_servers.local]
command = "ignored"
[mcp_servers.web]
url = "https://example.org"
enabled = false
bearer_token_env_var = "TOKEN"
http_headers = { X = "private" }
env_http_headers = { Y = "SECRET" }
"#,
        )
        .unwrap();
        let mut import = mcp.import_from(false, &codex).unwrap();
        assert_eq!(import.count(), 0);
        import.toggle_all();
        assert_eq!(import.count(), 2);
        let report = mcp.save_import(&import).unwrap();
        assert!(!report.contains("private"));
        assert!(report.contains("old"));
        let saved = read(&target).unwrap();
        assert_eq!(
            saved,
            json!({"note":"keep","mcpServers":{
                "existing":{"command":"keep"},
                "local":{"command":"node","args":["server.js"],"env":{"X":"${TOKEN}"}},
                "web":{"enabled":false,"url":"https://example.org","headers":{"Authorization":"Bearer ${TOKEN}","X":"private","Y":"${SECRET}"}}
            }})
        );
        assert!(mcp.save_import(&import).unwrap().contains("No new"));
        assert_eq!(read(&target).unwrap(), saved);
        fs::write(&target, "broken").unwrap();
        assert!(mcp.import_from(false, &codex).is_err());
        assert_eq!(fs::read_to_string(&target).unwrap(), "broken");
        fs::remove_dir_all(home).unwrap();
    }
}
