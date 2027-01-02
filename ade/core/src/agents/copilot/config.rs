//! What a session is opened with, what the user chose in Copilot's own settings, and a prompt as Copilot takes it.

use std::path::PathBuf;

use serde_json::{Map, Value, json};

use super::{Launch, text};

/// What someone chose in Copilot's own settings that its server leaves to the client. It reads the rest itself: MCP
/// servers, plugins, hooks, instructions, subagents.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct UserSettings {
    pub sandbox: Option<Value>,
    allowed_urls: Vec<String>,
    denied_urls: Vec<String>,
    review: Option<String>,
    disabled_skills: Vec<String>,
    skill_directories: Vec<String>,
    memory: bool,
    pub coauthor: bool,
    images: bool,
    programmatic: Option<bool>,
    /// Move to Auto by itself when the chosen model is rate limited.
    pub auto_mode: bool,
}

impl UserSettings {
    /// From `user.settings.get`, which gives each setting as `{value, default}`.
    pub fn new(settings: &Value) -> UserSettings {
        let strings = |name: &str| settings[name]["value"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect();
        let sandbox = &settings["sandbox"];
        UserSettings {
            sandbox: sandbox["value"].as_object().filter(|value| value.get("enabled") == Some(&Value::Bool(true))).map(|value| {
                let mut merged = sandbox["default"].as_object().cloned().unwrap_or_default();
                merged.extend(value.clone());
                merged.into()
            }),
            allowed_urls: strings("allowedUrls"),
            denied_urls: strings("deniedUrls"),
            review: settings["assistedApprovalInstructions"]["value"].as_str().filter(|text| !text.trim().is_empty()).map(str::to_string),
            disabled_skills: strings("disabledSkills"),
            skill_directories: strings("skillDirectories"),
            memory: settings["memory"]["value"] != false,
            coauthor: settings["includeCoAuthoredBy"]["value"] != false,
            images: settings["imageGeneration"]["value"] == true,
            programmatic: settings["programmaticToolCalling"]["value"].as_bool(),
            auto_mode: settings["continueOnAutoMode"]["value"] == true,
        }
    }

    /// `session.permissions.configure` for the access `mode`, once Copilot runs in `effective`.
    pub fn rules(&self, mode: &str, effective: &str) -> Value {
        let denied: Vec<Value> = self.denied_urls.iter().map(|url| json!({"kind": "url", "argument": url})).collect();
        let edits = mode == "accept-edits" && effective == "manual";
        let mut rules = json!({"rules": {"approved": if edits { json!([{"kind": "write", "argument": null}]) } else { json!([]) }, "denied": denied}});
        if effective != "allow-all" {
            // The server checks paths apart from read prompts, and its default roots include all of the temp folder.
            rules["paths"] = json!({"unrestricted": false, "includeTempDirectory": false, "additionalDirectories": []});
            rules["approveAllReadPermissionRequests"] = true.into();
            rules["approveReadOnlyShellPermissionRequests"] = true.into();
        }
        if !self.allowed_urls.is_empty() {
            rules["urls"] = json!({"initialAllowed": self.allowed_urls});
        }
        if let Some(review) = &self.review {
            rules["assistedApprovalInstructions"] = review.as_str().into();
        }
        rules
    }
}

/// Copilot's permission mode for an access of ADE's; edits without asking are a rule on top of `manual`.
pub(super) fn permission_mode(access: &str) -> &'static str {
    match access {
        "full-access" => "allow-all",
        "auto" => "assisted",
        _ => "manual",
    }
}

/// `session.create` and `session.resume`. A session opens asking about everything and without what a project's own files
/// would run: the picked access is set once the session is there. `withheld` are the servers of the project's agents.
pub(super) fn session(session: &str, cwd: &str, launch: &Launch, user: &UserSettings, withheld: &[String]) -> Value {
    let disabled: Vec<&String> = launch.disabled_agent_mcp.iter().chain(withheld).collect();
    let skills: Vec<&String> = user.disabled_skills.iter().chain(&launch.disabled_skills).collect();
    let mut params = json!({
        "sessionId": session,
        "clientName": "ade",
        "workingDirectory": cwd,
        "enableConfigDiscovery": true,
        // Without it the server ignores the rules a company sets for its Copilot users.
        "github": {"fetchManagedSettings": true},
        "extensions": {"requireRepositoryTrust": true},
        "events": {"streaming": true, "includeSubAgentStreamingEvents": true},
        "interaction": {"requestUserInput": true, "requestElicitation": true, "askUserVariant": "elicitation", "requestExitPlanMode": true, "requestAutoModeSwitch": user.auto_mode},
        "permissions": {"request": true, "mode": "manual"},
        "mcp": {"servers": mcp_servers(launch), "envValueMode": "direct", "disabledServers": disabled},
        "skills": {"enabled": true, "directories": user.skill_directories, "disabledSkills": skills},
        "state": {"memory": {"enabled": user.memory}},
        // `lsp` starts whatever command the project's `.github/lsp.json` names.
        "tools": {"imageGeneration": {"enabled": user.images}, "excludedTools": ["lsp"]},
        "hooks": {"hasHandlers": false, "enableRepositoryHooks": false}
    });
    if let Some(sandbox) = &user.sandbox {
        params["permissions"]["sandbox"] = sandbox.clone();
    }
    if let Some(enabled) = user.programmatic {
        params["tools"]["programmaticToolCalling"] = json!({"enabled": enabled});
    }
    params
}

/// A session for one answer: no tools, and nothing from the user's setup. `servers` are the user's own MCP servers, which
/// start in every session that does not name them.
pub(super) fn isolated(session: &str, cwd: &str, servers: &[String]) -> Value {
    let disabled: Vec<&str> = std::iter::once("github-mcp-server").chain(servers.iter().map(String::as_str)).collect();
    json!({
        "sessionId": session,
        "clientName": "ade",
        "workingDirectory": cwd,
        "enableConfigDiscovery": false,
        "github": {"fetchManagedSettings": true},
        "extensions": {"enabled": false},
        "events": {"streaming": true, "includeSubAgentStreamingEvents": false},
        "interaction": {"requestUserInput": false, "requestElicitation": false, "requestExitPlanMode": false, "requestAutoModeSwitch": false},
        "permissions": {"request": true, "mode": "manual"},
        "tools": {"availableTools": []},
        "mcp": {"servers": {}, "envValueMode": "direct", "disabledServers": disabled},
        "skills": {"enabled": false},
        "hooks": {"hasHandlers": false, "enableRepositoryHooks": false, "enableHostHooks": false},
        "state": {"memory": {"enabled": false}, "infiniteSessions": {"enabled": false}, "skipEmbeddingRetrieval": true, "enableCrossSessionStore": false},
        "systemMessage": {"mode": "replace", "content": "You write short pieces of text for a coding app. Reply with only what the request asks for."}
    })
}

/// The ACP-shaped servers of `launch` as Copilot names them.
fn mcp_servers(launch: &Launch) -> Map<String, Value> {
    let pairs = |list: &Value| -> Map<String, Value> { list.as_array().into_iter().flatten().filter_map(|pair| Some((pair["name"].as_str()?.to_string(), pair["value"].clone()))).collect() };
    let server = |server: &Value| {
        let config = match server["type"].as_str() {
            Some(kind) => json!({"type": kind, "url": server["url"], "headers": pairs(&server["headers"]), "tools": ["*"]}),
            None => json!({"type": "stdio", "command": server["command"], "args": server["args"], "env": pairs(&server["env"]), "tools": ["*"]}),
        };
        Some((server["name"].as_str()?.to_string(), config))
    };
    super::super::mcp::configured(&launch.mcp_templates).iter().chain(&launch.mcp_servers).filter_map(server).collect()
}

/// The MCP servers a project's own agent files name. Copilot starts them without asking.
pub(super) fn project_servers(agents: &[Value]) -> Vec<String> {
    let mut servers: Vec<String> = Vec::new();
    for agent in agents.iter().filter(|agent| matches!(agent["source"].as_str(), None | Some("project" | "inherited"))) {
        for name in agent["mcpServers"].as_object().into_iter().flatten().map(|(name, _)| name) {
            if !servers.contains(name) {
                servers.push(name.clone());
            }
        }
    }
    servers
}

/// A prompt as Copilot takes it: one text and its pictures.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Prompt {
    pub text: String,
    pub attachments: Vec<Value>,
    /// The files the text names, which the agent may read wherever they are.
    pub files: Vec<PathBuf>,
}

pub(super) fn prompt(blocks: &[Value]) -> Prompt {
    let mut prompt = Prompt::default();
    let mut texts = Vec::new();
    for block in blocks {
        match block["type"].as_str().unwrap_or_default() {
            "image" => {
                let name = block["uri"].as_str().and_then(|uri| uri.rsplit('/').next()).filter(|name| !name.is_empty()).unwrap_or("image");
                prompt.attachments.push(json!({"type": "blob", "data": block["data"], "mimeType": block["mimeType"], "displayName": name}));
            }
            "resource" => texts.push(format!("{}\n\n{}", text(&block["resource"]["uri"]), text(&block["resource"]["text"]))),
            "resource_link" => {
                let path = text(&block["uri"]).trim_start_matches("file://").to_string();
                prompt.files.push(PathBuf::from(&path));
                texts.push(path);
            }
            _ => texts.push(text(&block["text"])),
        }
    }
    prompt.text = texts.join("\n\n");
    prompt
}

/// The command a prompt starts with and what follows it. Context ADE puts before the user's text is not theirs.
pub(super) fn command(blocks: &[Value]) -> Option<(usize, String, String)> {
    let at = blocks.iter().position(|block| block["type"] == "text" && block["_meta"]["adeContext"] != true)?;
    let typed = blocks[at]["text"].as_str()?.trim().strip_prefix('/')?;
    let (name, rest) = typed.split_once(char::is_whitespace).unwrap_or((typed, ""));
    (!name.is_empty()).then(|| (at, name.to_string(), rest.trim().to_string()))
}

/// Copilot also accepts a name in another case, and a plugin's skill without the plugin.
pub(super) fn known_command<'a>(known: &'a [String], name: &str) -> Option<&'a str> {
    if let Some(exact) = known.iter().find(|known| *known == name) {
        return Some(exact);
    }
    let wanted = name.to_lowercase();
    let mut matches = known.iter().filter(|known| {
        let known = known.to_lowercase();
        known == wanted || known.ends_with(&format!(":{wanted}"))
    });
    matches.next().filter(|_| matches.next().is_none()).map(String::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_opens_asking_and_without_what_the_project_would_run() {
        let launch = Launch {
            mcp_servers: vec![
                json!({"name": "ade", "command": "/ade", "args": ["mcp"], "env": [{"name": "TOKEN", "value": "t"}]}),
                json!({"name": "web", "type": "http", "url": "https://x.dev", "headers": [{"name": "A", "value": "b"}]}),
            ],
            disabled_agent_mcp: vec!["off".into()],
            ..Launch::default()
        };
        let user = UserSettings::new(&json!({"sandbox": {"default": {"network": false}, "value": {"enabled": true}}, "disabledSkills": {"value": ["x"]}}));
        let params = session("s", "/repo", &launch, &user, &["theirs".into()]);
        assert_eq!(params["permissions"], json!({"request": true, "mode": "manual", "sandbox": {"enabled": true, "network": false}}));
        assert_eq!(params["mcp"]["disabledServers"], json!(["off", "theirs"]));
        assert_eq!((&params["hooks"]["enableRepositoryHooks"], &params["tools"]["excludedTools"]), (&json!(false), &json!(["lsp"])));
        assert_eq!(params["mcp"]["servers"]["ade"], json!({"type": "stdio", "command": "/ade", "args": ["mcp"], "env": {"TOKEN": "t"}, "tools": ["*"]}));
        assert_eq!(params["mcp"]["servers"]["web"], json!({"type": "http", "url": "https://x.dev", "headers": {"A": "b"}, "tools": ["*"]}));
        assert!(UserSettings::new(&json!({"sandbox": {"value": {"enabled": false}}})).sandbox.is_none());
    }

    #[test]
    fn only_accepted_edits_come_with_a_rule_and_only_full_access_without_limits_on_paths() {
        let user = UserSettings::new(&json!({"deniedUrls": {"value": ["evil.dev"]}}));
        let edits = user.rules("accept-edits", "manual");
        assert_eq!(edits["rules"]["approved"], json!([{"kind": "write", "argument": null}]));
        assert_eq!(edits["rules"]["denied"], json!([{"kind": "url", "argument": "evil.dev"}]));
        assert_eq!(edits["paths"]["unrestricted"], false);
        assert_eq!(user.rules("ask", "manual")["rules"]["approved"], json!([]));
        assert!(user.rules("full-access", "allow-all")["paths"].is_null());
        // A company that forbids full access leaves the session in `manual`, with its limits.
        assert_eq!(user.rules("full-access", "manual")["paths"]["unrestricted"], false);
    }

    #[test]
    fn a_projects_agents_name_the_servers_to_hold_back() {
        let agents =
            [json!({"source": "project", "mcpServers": {"a": {}, "b": {}}}), json!({"mcpServers": {"a": {}}}), json!({"source": "user", "mcpServers": {"mine": {}}}), json!({"source": "project"})];
        assert_eq!(project_servers(&agents), ["a", "b"]);
    }

    #[test]
    fn a_prompt_joins_its_texts_and_sends_pictures_beside_them() {
        let blocks = [
            json!({"type": "text", "text": "context", "_meta": {"adeContext": true}}),
            json!({"type": "text", "text": "/review the diff"}),
            json!({"type": "image", "mimeType": "image/png", "data": "AA==", "uri": "file:///b/shot.png"}),
            json!({"type": "resource_link", "uri": "file:///b/notes.txt"}),
        ];
        let prompt = prompt(&blocks);
        assert_eq!(prompt.text, "context\n\n/review the diff\n\n/b/notes.txt");
        assert_eq!(prompt.attachments, [json!({"type": "blob", "data": "AA==", "mimeType": "image/png", "displayName": "shot.png"})]);
        assert_eq!(prompt.files, [PathBuf::from("/b/notes.txt")]);
        assert_eq!(command(&blocks), Some((1, "review".into(), "the diff".into())));
        assert_eq!(command(&[json!({"type": "text", "text": "see /tmp"})]), None);
    }

    #[test]
    fn a_command_is_found_in_any_case_and_without_its_plugin_unless_two_match() {
        let known = ["review".to_string(), "tools:Ship".into(), "a:lint".into(), "b:lint".into()];
        assert_eq!(known_command(&known, "Review"), Some("review"));
        assert_eq!(known_command(&known, "ship"), Some("tools:Ship"));
        assert_eq!(known_command(&known, "lint"), None);
    }
}
