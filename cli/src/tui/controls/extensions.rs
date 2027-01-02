use super::panels::set_disabled;
use super::sessions::Pending;
use super::*;

impl App {
    /// Trusting code on the host can start processes outside the tool permission prompt.
    pub(super) fn can_trust_extensions(&self, client: u64) -> bool {
        self.stream.mode_limit(client).is_none_or(|limit| limit.allows("full-access"))
    }

    pub(super) fn plugin_list(&mut self, request: Request, args: &str) -> Result<Action, String> {
        let client = request.client;
        let trusted = self.can_trust_extensions(client);
        if !args.is_empty() {
            self.ready_for_change()?;
            let (action, name) = args.split_once(' ').ok_or("Choose a plugin action.")?;
            match action {
                "select" => return self.select_plugin_panel(request, name),
                "settings" => return self.plugin_preferences(name, None).map(Reply),
                "edit" => {
                    let (plugin, key): (String, String) = serde_json::from_str(name).map_err(|_| "Select a plugin setting.")?;
                    let preference = self.plugin_setting(&plugin, &key)?;
                    let value = crate::plugins::setting(&preference, &self.settings.plugin_settings[&plugin]);
                    if !value.is_string() {
                        return Err("Select a text preference.".into());
                    }
                    return Ok(Reply(json!({"text":"Edit the value in your draft. Use the terminal for private settings.","draft":format!("/plugins set {}",json!([plugin,key,value]))})));
                }
                "set" => {
                    let (plugin, key, value): (String, String, Value) = serde_json::from_str(name).map_err(|_| "Choose a plugin setting.")?;
                    return self.plugin_preferences(&plugin, Some((&key, value))).map(Reply);
                }
                "enable" | "disable" => {
                    if !self.plugins.list().iter().any(|plugin| plugin.installed && plugin.name == name) {
                        return Err("That plugin is not installed.".into());
                    }
                    let before = self.entries.len();
                    self.update_settings(|s| set_disabled(&mut s.disabled_plugins, name, action == "disable"));
                    self.window_setting_error(before)?;
                }
                "install" | "remove" | "update" if trusted => {
                    let item = self.plugins.list().into_iter().find(|view| view.name == name && view.installed != (action == "install")).ok_or("Select an available action from /plugins.")?;
                    let (text, label) = match action {
                        "install" => (format!("Install the bundled plugin {name} and run it on this host if enabled?"), "Install plugin"),
                        "remove" => (format!("Remove {name} and all data the plugin keeps in its directory?"), "Remove plugin and its data"),
                        _ => (format!("Update {name} from its original source and restart the plugin on this host?"), "Update plugin"),
                    };
                    let pending = Pending::Plugin { name: item.name, version: item.version, action: action.into() };
                    return Ok(Reply(self.confirmation(client, "plugins", text, label, pending)));
                }
                "confirm" if trusted => {
                    let Pending::Plugin { name, version, action } = self.confirmed(client, "plugins", name)? else { return Err("Select a plugin again.".into()) };
                    if !self.plugins.list().iter().any(|view| view.name == name && view.version == version && view.installed != (action == "install")) {
                        return Err("The plugin changed. Review it again.".into());
                    }
                    match action.as_str() {
                        "install" => {
                            crate::plugins::install(&self.home, &name)?;
                        }
                        "remove" => self.remove_plugin(&name)?,
                        "update" => return Ok(Worker(Work::UpdatePlugin(name))),
                        _ => return Err("Invalid plugin operation.".into()),
                    }
                }
                _ => return Err("Choose an available action from /plugins.".into()),
            }
            self.plugins.sync(&self.settings.disabled_plugins, &self.settings.plugin_settings);
            self.refresh_controls(None);
        }
        let mut lines = vec!["Plugins".to_string()];
        let mut choices = Vec::new();
        for plugin in self.plugins.list() {
            let name = &plugin.name;
            let disabled = self.settings.disabled_plugins.contains(name);
            let status = match (plugin.installed, disabled, plugin.running, plugin.error.is_some()) {
                (false, _, _, _) => "available",
                (_, true, _, _) => "disabled",
                (_, _, _, true) => "failed",
                (_, _, true, _) => "running",
                _ => "stopped",
            };
            let author = plugin.author.as_deref().map_or_else(String::new, |value| format!(" · @{value}"));
            let description = format!("{name} {} · {status} · {}{author}", plugin.version, plugin.description);
            lines.push(privacy::masked(&notify::printable(&description)));
            if let Some(error) = &plugin.error {
                lines.push(privacy::masked(&notify::printable(error)));
            }
            if plugin.installed {
                let action = if disabled { "enable" } else { "disable" };
                choices.push(choice(format!("{action} {name}"), format!("/plugins {action} {name}")));
                if !plugin.settings.is_empty() {
                    choices.push(choice(format!("Settings for {name}"), format!("/plugins settings {name}")));
                }
                if trusted {
                    choices.push(choice(format!("Update {name}"), format!("/plugins update {name}")));
                    choices.push(choice(format!("Remove {name}"), format!("/plugins remove {name}")));
                }
            } else if trusted {
                choices.push(choice(format!("Install {name}"), format!("/plugins install {name}")));
            }
        }
        if lines.len() == 1 {
            lines.push("No plugins found.".into());
        }
        Ok(Reply(panel(lines.join("\n"), choices)))
    }

    fn plugin_setting(&self, plugin: &str, key: &str) -> Result<Value, String> {
        let setting = self
            .plugins
            .list()
            .into_iter()
            .find(|view| view.installed && view.name == plugin)
            .and_then(|view| view.settings.into_iter().find(|entry| entry["key"] == key))
            .ok_or("Select an installed plugin setting.")?;
        let current = crate::plugins::setting(&setting, &self.settings.plugin_settings[plugin]);
        if !visible_setting(&setting, &current) {
            return Err("Edit private plugin settings in a terminal.".into());
        }
        Ok(setting)
    }

    fn plugin_preferences(&mut self, name: &str, change: Option<(&str, Value)>) -> Result<Value, String> {
        if let Some((key, value)) = change {
            let entry = self.plugin_setting(name, key)?;
            if value.is_boolean() != entry["default"].is_boolean() || value.is_string() != entry["default"].is_string() || !visible_setting(&entry, &value) {
                return Err("Choose a non-secret value matching the plugin's setting type.".into());
            }
            let before = self.entries.len();
            self.set_plugin_setting(name, key, value);
            self.window_setting_error(before)?;
        }
        let view = self.plugins.list().into_iter().find(|view| view.installed && view.name == name).ok_or("That plugin is not installed.")?;
        let mut rows = Vec::new();
        let mut lines = vec![format!("{name} · plugin settings")];
        for entry in view.settings {
            let key = entry["key"].as_str().unwrap_or_default();
            let current = crate::plugins::setting(&entry, &self.settings.plugin_settings[name]);
            if !visible_setting(&entry, &current) {
                lines.push("A private value is editable only in a terminal.".into());
                continue;
            }
            let about = entry["description"].as_str().unwrap_or_default();
            lines.push(format!("{key} · {current} · {about}"));
            if let Some(value) = current.as_bool() {
                rows.push(choice(format!("Set {key} to {}", !value), format!("/plugins set {}", json!([name, key, !value]))));
            } else {
                rows.push(choice(format!("Edit {key}"), format!("/plugins edit {}", json!([name, key]))));
            }
        }
        rows.push(choice("Back to plugins", "/plugins"));
        Ok(panel(lines.join("\n"), rows))
    }
}

fn visible_setting(entry: &Value, value: &Value) -> bool {
    let key = entry["key"].as_str().unwrap_or_default();
    let description = entry["description"].as_str().unwrap_or_default();
    !privacy::credential_field(key) && !privacy::mentions_credential(description) && !privacy::sensitive(description) && !value.as_str().is_some_and(privacy::sensitive)
}

impl App {
    fn window_mcp_import(&mut self, client: u64, args: &str) -> Result<Value, String> {
        let import = if let Some((token, action)) = args.strip_prefix("import ").and_then(|s| s.split_once(' ')) {
            let Pending::McpImport(mut import) = self.confirmed(client, "mcp import", token)? else { return Err("Open the import list again.".into()) };
            match action {
                "cancel" => return Ok(panel("Import cancelled.", vec![])),
                "save" if import.count() > 0 => return Ok(panel(self.import_mcp(&import)?, vec![choice("View servers", "/mcp")])),
                "all" => import.toggle_all(),
                _ => import.toggle(action.parse().map_err(|_| "Invalid selection.")?),
            }
            import
        } else {
            self.mcp.prepare_import(args)?
        };
        let id = sessions::new_ticket();
        let command = |action: &str| format!("/mcp import {id} {action}");
        let mut lines = vec![import.title()];
        lines.extend(import.notices.iter().cloned());
        let mut choices = Vec::new();
        for (index, row) in import.rows.iter().enumerate() {
            if let Some(reason) = row.blocked {
                lines.push(format!("{} · {reason}", row.label()));
            } else {
                choices.push(choice(format!("{} · {}", row.label(), row.source), command(&index.to_string())));
            }
        }
        if choices.is_empty() {
            lines.push("No new MCP servers to import.".into());
            return Ok(panel(lines.join("\n"), vec![choice("View servers", "/mcp")]));
        }
        choices.push(choice("Toggle all", command("all")));
        if import.count() > 0 {
            choices.push(choice(format!("Import selected ({})", import.count()), command("save")));
        }
        choices.push(choice("Cancel", command("cancel")));
        self.remember_import(client, id, import);
        Ok(panel(lines.join("\n"), choices))
    }

    pub(super) fn mcp_list(&mut self, client: u64, args: &str) -> Result<Value, String> {
        use crate::mcp::Status;
        let trusted = self.can_trust_extensions(client);
        if !args.is_empty() {
            self.ready_for_change()?;
            if args.split_whitespace().next() == Some("import") {
                if !trusted {
                    return Err("Importing MCP servers requires full access.".into());
                }
                return self.window_mcp_import(client, args);
            }
            let (action, value) = args.split_once(' ').ok_or("Choose an MCP server.")?;
            let confirmed = if action == "confirm" && trusted {
                let Pending::Server { name, approval } = self.confirmed(client, "mcp", value)? else { return Err("Select an MCP server again.".into()) };
                Some((name, approval))
            } else {
                None
            };
            // Re-read the same merged configuration the CLI runs. A changed entry needs its own approval.
            self.mcp.sync(&self.settings.disabled_mcp, &self.settings.approved_mcp);
            let name = confirmed.as_ref().map_or(value, |(name, _)| name.as_str());
            let (views, _) = self.mcp.list();
            let view = views.iter().find(|view| view.name == name && view.enabled).ok_or("That MCP server is no longer available.")?;
            match action {
                "review" if trusted && reviewable(view) => {
                    let approval = view.approval.clone().ok_or("That server does not need approval.")?;
                    let title = format!("Approve MCP server {name} and run it on this host?\n{}\n{}", view.origins.join(" → "), view.entry);
                    let pending = Pending::Server { name: view.name.clone(), approval };
                    return Ok(self.confirmation(client, "mcp", title, "Approve this configuration", pending));
                }
                "confirm" if confirmed.is_some() => {
                    let key = confirmed.as_ref().map(|(_, key)| key).unwrap();
                    if view.approval.as_ref() != Some(key) || !reviewable(view) {
                        return Err("The configuration changed. Review it again before approving.".into());
                    }
                    let before = self.entries.len();
                    self.change_mcp(name, Some(key.clone()), false);
                    self.window_setting_error(before)?;
                }
                _ if view.approval.is_some() => return Err("Review the full configuration in the terminal before approving this server.".into()),
                "reconnect" if !self.settings.disabled_mcp.contains(&view.name) => self.mcp.reconnect(name),
                "login" if view.http && !self.settings.disabled_mcp.contains(&view.name) => self.mcp.login(name),
                "enable" | "disable" => {
                    let before = self.entries.len();
                    self.change_mcp(name, None, action == "disable");
                    self.window_setting_error(before)?;
                }
                _ => return Err("Choose an available server action.".into()),
            }
        }
        let (servers, error) = self.mcp.list();
        let mut lines = vec!["MCP servers".to_string()];
        if error.is_some() {
            lines.push("Unable to load part of the configuration. Review /mcp in a terminal.".into());
        }
        let mut choices = Vec::new();
        for view in servers {
            let name = &view.name;
            let can_review = trusted && view.approval.is_some() && reviewable(&view);
            let state = match view.status {
                Status::Off if !view.enabled => "off in the configuration file".to_string(),
                Status::Off if can_review => "pending approval".into(),
                Status::Off if view.approval.is_some() => "pending approval in a terminal".into(),
                Status::Off => "disabled".into(),
                Status::Connecting => "connecting".into(),
                Status::LoggingIn => "logging in".into(),
                Status::Idle { tools } => format!("{tools} tools, starts on first use"),
                Status::Ready { tools } => format!("{tools} tools"),
                Status::Failed(_) => "failed".into(),
            };
            let target = privacy::masked(&view.target);
            lines.push(format!("{name} · {state} · {target} · {}", view.origins.join(" → ")));
            if view.enabled && can_review {
                choices.push(choice(format!("Review {name}"), format!("/mcp review {name}")));
            } else if view.enabled && view.approval.is_none() {
                let action = if self.settings.disabled_mcp.contains(name) { "enable" } else { "disable" };
                choices.push(choice(format!("{action} {name}"), format!("/mcp {action} {name}")));
                if action == "disable" {
                    choices.push(choice(format!("Reconnect {name}"), format!("/mcp reconnect {name}")));
                    if view.http {
                        let label = if view.logged_in { "Sign in again" } else { "Sign in" };
                        choices.push(choice(format!("{label} to {name} on the session host"), format!("/mcp login {name}")));
                    }
                }
            }
        }
        if lines.len() == 1 {
            lines.push("No servers configured.".into());
        }
        Ok(panel(lines.join("\n"), choices))
    }
}

/// Never ask for approval of a redacted or partial command. Keep sensitive configurations in the terminal.
/// The CLI provides the merged entry before variable expansion, not the environment's values.
fn reviewable(view: &crate::mcp::View) -> bool {
    let Ok(value) = serde_json::from_str::<Value>(&view.entry) else { return false };
    for key in ["headers", "env"] {
        if value[key].as_object().is_some_and(|fields| !fields.is_empty()) {
            return false;
        }
    }
    if value["url"].as_str().is_some_and(|url| url.contains(['@', '?', '#'])) {
        return false;
    }
    let arguments = value["args"].as_array().into_iter().flatten().filter_map(Value::as_str).collect::<Vec<_>>().join(" ");
    !privacy::sensitive(&arguments) && !privacy::sensitive(&view.entry)
}
