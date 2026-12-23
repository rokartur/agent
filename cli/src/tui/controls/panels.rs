use super::*;

mod profiles;

/// Every button describes the exact operation it will repeat, rather than a key in whichever
/// terminal panel happens to be open. The next request resolves names and ids against the live session.
impl App {
    pub(super) fn config_panel(&mut self, args: &str) -> Result<Value, String> {
        if let Some(args) = args.strip_prefix("--order ") {
            let (list, action) = args.split_once(' ').unwrap_or((args, ""));
            let providers = match list {
                "models" => PROVIDER_LISTS[0],
                "web" => PROVIDER_LISTS[1],
                _ => return Err("Choose a provider list.".into()),
            };
            if !action.is_empty() {
                let (direction, provider) = action.split_once(' ').filter(|(dir, _)| matches!(*dir, "up" | "down")).ok_or("Choose a move direction.")?;
                let index = self.settings.sort_providers(providers).iter().position(|name| *name == provider).ok_or("That provider is no longer available.")?;
                self.ready_for_change()?;
                let mut next = self.settings.clone();
                next.move_provider(providers, index, direction == "up");
                settings::save_change(&self.home, &self.settings, &next)?;
                self.apply_settings(|settings| *settings = next);
            }
            let rows = self.settings.sort_providers(providers).into_iter().map(|name| choice(name, format!("/settings --order {list} up {name}"))).collect();
            return Ok(panel("Provider order", rows));
        }
        if args == "--profiles" {
            return self.profile_panel("");
        }
        if let Some(action) = args.strip_prefix("--profiles ") {
            return self.profile_panel(action);
        }
        let find = |name: &str| CONFIG_ROWS.iter().copied().find(|row| row.name() == name).ok_or("Choose a setting from /settings.");
        if let Some(name) = args.strip_prefix("--cycle ") {
            use Setting::*;
            let row = find(name)?;
            // PermissionMode has its own panel, which holds the change to the window's limit.
            if matches!(row, PermissionMode | Model | FallbackModel | ReviewerModel | SubagentModel | SmallModel | ContextWindow | VoiceModel | HeadroomProxy | HeadroomToken | HeadroomUrl) {
                return Err("Choose a value in the dedicated panel.".into());
            }
            self.ready_for_change()?;
            let before = self.entries.len();
            self.change_setting(row, true);
            self.window_setting_error(before)?;
            return self.config_panel("");
        }
        let mut selected = None;
        let row = if let Some(name) = args.strip_prefix("show ") {
            find(name)?
        } else if let Some(change) = args.strip_prefix("set ") {
            self.ready_for_change()?;
            let (name, value): (String, String) = serde_json::from_str(change).map_err(|_| "Choose a value from /settings.")?;
            selected = Some(value);
            find(&name)?
        } else {
            let mut rows = Vec::new();
            for row in matching_settings(args) {
                let command = match row {
                    Setting::ProviderOrder => "/settings --order models".into(),
                    Setting::Model => "/model".into(),
                    Setting::Thinking => "/effort".into(),
                    Setting::PermissionMode => "/permissions".into(),
                    Setting::ContextWindow => "/context-window".into(),
                    Setting::VoiceModel => "/voice settings".into(),
                    Setting::HeadroomUrl | Setting::HeadroomToken | Setting::HeadroomProxy => continue,
                    _ => format!("/config show {}", row.name()),
                };
                rows.push(choice(format!("{} · {}", row.name(), self.config_label(row)), command));
            }
            if args.is_empty() {
                rows.push(choice("Status", "/settings --info status"));
                rows.push(choice("Usage", "/settings --info day"));
                rows.push(choice("Stats", "/settings --info overview 0"));
            }
            if args.is_empty() || "skill profiles".contains(&args.to_lowercase()) {
                rows.push(choice("Skill Profiles", "/settings --profiles"));
            }
            return Ok(panel("Settings · Choose a row or use /config <search>. Changes to preferences are saved on the session host.", rows));
        };
        let before = self.entries.len();
        let choices = match row {
            Setting::Model | Setting::PermissionMode | Setting::Thinking | Setting::ContextWindow => return Err("Use /model, /permissions, /effort or /context-window for this option.".into()),
            Setting::HeadroomUrl | Setting::HeadroomToken | Setting::HeadroomProxy => return Err("Manage proxy settings in the terminal.".into()),
            Setting::VoiceModel => return Err("Use /voice settings in the terminal to install a speech model.".into()),
            Setting::SmallModel | Setting::FallbackModel | Setting::ReviewerModel | Setting::SubagentModel => {
                let models = self.client.catalog();
                let ids = matching_models(&models, &self.settings, row, "", "")
                    .into_iter()
                    .filter(|model| model.is_none_or(usable))
                    .map(|model| model.map_or_else(|| "auto".to_owned(), |model| model.id.clone()))
                    .collect::<Vec<_>>();
                if let Some(id) = &selected {
                    if !ids.contains(id) {
                        return Err("That model is no longer available.".into());
                    }
                    self.update_settings(|s| *model_setting(s, row) = if id == "auto" { String::new() } else { id.clone() });
                }
                ids
            }
            _ => match self.window_setting_choices(row, selected.as_deref())? {
                Some(labels) => labels,
                None => {
                    if let Some(value) = &selected {
                        if !matches!(value.as_str(), "on" | "off") {
                            return Err("Choose on or off.".into());
                        }
                        if !self.config_label(row).starts_with(value) {
                            self.change_setting(row, true);
                        }
                    }
                    vec!["on".into(), "off".into()]
                }
            },
        };
        self.window_setting_error(before)?;
        let mut rows = choices.into_iter().map(|value| choice(&value, format!("/config set {}", json!([row.name(), value])))).collect::<Vec<_>>();
        rows.push(choice("Back to settings", "/settings"));
        Ok(panel(format!("{} · {}", row.name(), self.config_label(row)), rows))
    }

    fn config_label(&self, row: Setting) -> String {
        lines_text(&[self.setting_value(row)]).trim_end_matches(" ›").to_string()
    }

    pub(super) fn window_setting_error(&self, before: usize) -> Result<(), String> {
        if let Some(error) = self.entries.iter().skip(before).find_map(|entry| match &entry.item {
            Item::Error(error) => Some(error),
            _ => None,
        }) {
            return Err(error.clone());
        }
        Ok(())
    }

    pub(super) fn skills_list(&mut self, args: &str) -> Result<Value, String> {
        let mut query = args;
        if let Some((action, name)) = args.split_once(' ')
            && matches!(action, "disable" | "enable" | "repo")
        {
            self.ready_for_change()?;
            if !self.skills.iter().any(|skill| skill.name == name) {
                return Err("That skill is no longer installed.".into());
            }
            let before = self.entries.len();
            if action == "repo" {
                let source = self.skills.iter().find(|skill| skill.name == name).and_then(|skill| skill.source.as_deref()).ok_or("That skill has no repository.")?;
                let mut settings = self.settings.clone();
                settings.toggle_disabled_repo(source, &self.skills);
                self.update_settings(|s| *s = settings);
            } else {
                self.update_settings(|s| set_disabled(&mut s.disabled_skills, name, action == "disable"));
            }
            self.window_setting_error(before)?;
            query = "";
        }
        let mut rows = Vec::new();
        for skill in matching_skills(&self.skills, query) {
            let action = if self.settings.disabled_skills.contains(&skill.name) { "enable" } else { "disable" };
            let state = if self.settings.skill_enabled(skill) {
                "enabled"
            } else if action == "enable" {
                "disabled"
            } else {
                "profile off"
            };
            rows.push(choice(format!("{} · {state} · {action}", skill.name), format!("/skills {action} {}", skill.name)));
            if let Some(source) = &skill.source {
                rows.push(choice(format!("Toggle repository {}", privacy::masked(&notify::printable(source))), format!("/skills repo {}", skill.name)));
            }
        }
        for name in self.settings.skill_profiles.keys() {
            rows.push(choice(format!("Toggle profile {name} · {}", self.profile_skills(name)), format!("/profile:{name}")));
        }
        Ok(panel(format!("{} skills enabled. Use /skills <search> to filter, /skill:<name> to run.", self.enabled_skills().count()), rows))
    }

    // Keep log scans off the UI thread, as in /usage. Each tab uses the terminal's
    // renderer with a fixed width so clipboard and on-screen values match.
    pub(super) fn window_info(&self, args: &str) -> Result<Action, String> {
        let now = crate::process::now_ms();
        let width = 96;
        let (dir, session) = (self.sessions_dir.clone(), self.session_id.clone());
        let reply = |lines: Vec<Line>| panel(lines_text(&lines), vec![choice("Back to settings", "/settings")]);
        match args {
            "status" => Ok(Reply(reply(self.status_rows()))),
            "day" | "week" => {
                let period = usize::from(args == "week");
                let mut lines = self.usage_limits(width, now);
                let summary = self.session_summary();
                Ok(Action::Background(Box::new(move || {
                    let report = usage::totals(&dir, &session, now);
                    lines.extend(settings_info::usage_breakdown(Some(&report), period, width));
                    lines.extend(summary);
                    Ok(reply(lines))
                })))
            }
            _ => {
                let (view, range) = args.split_once(' ').ok_or("Choose a Stats view.")?;
                let period = range.parse::<usize>().ok().filter(|n| *n < 3).ok_or("Choose a Stats period.")?;
                if !matches!(view, "overview" | "models") {
                    return Err("Choose a Stats view.".into());
                }
                let models = view == "models";
                Ok(Action::Background(Box::new(move || {
                    let report = usage::totals(&dir, &session, now);
                    let info = settings_info::Info { models, period, ..Default::default() };
                    Ok(reply(settings_info::stats(&report, &info, width, now)))
                })))
            }
        }
    }

    pub(super) fn window_usage(&self) -> Action {
        let (dir, session, catalog) = (self.sessions_dir.clone(), self.session_id.clone(), self.client.catalog());
        let accounts = self.client.accounts().into_iter().filter(|a| a.oauth && crate::api::accounts::reports_usage(&a.provider)).collect::<Vec<_>>();
        let searches = self.searches.status();
        Action::Background(Box::new(move || {
            let now = crate::process::now_ms();
            let report = usage::totals(&dir, &session, now);
            let mut lines = Vec::new();
            for ((scope, models), timing) in usage::SCOPES.into_iter().zip(&report.scopes).zip(report.timing) {
                let cost = usage::total_cost(models, &catalog).map_or_else(|| "cost unavailable".into(), usage::dollars);
                let count = models.iter().map(|m| m.usage().context_tokens()).sum::<u64>();
                lines.push(format!("{scope} · {} tokens · {cost}", tokens(count)));
                if let Some(summary) = timing.summary() {
                    lines.push(format!("  {summary}"));
                }
                for model in models {
                    lines.push(format!("  {} · {}", model.model, usage::brief(model.usage())));
                }
            }
            lines.push(format!("WebSearch · {searches}"));
            if !accounts.is_empty() {
                lines.push(lines_text(&limits_body(&accounts, 120, now)));
            }
            Ok(panel(lines.join("\n"), vec![choice("Show accounts", "/account")]))
        }))
    }

    pub(super) fn account_panel(&mut self, args: &str) -> Result<Value, String> {
        let accounts = self.client.accounts();
        if !args.is_empty() {
            self.ready_for_change()?;
            let (provider, name): (String, String) = serde_json::from_str(args).map_err(|_| "Select an account from /account.")?;
            if !accounts.iter().any(|a| a.provider == provider && a.name == name) {
                return Err("The selected account is no longer available.".into());
            }
            self.commands.send(Command::AccountPicked(Some((provider.clone(), name.clone())))).map_err(|_| "The agent thread stopped.")?;
            self.settings.default_accounts.insert(provider.clone(), name.clone());
            self.client.configure(&self.settings);
            return Ok(json!({"text":format!("This session uses {provider} account {name}.")}));
        }
        if accounts.is_empty() {
            return Ok(panel("No accounts. Add one with /login.", Vec::new()));
        }
        let choices = accounts
            .iter()
            .map(|account| {
                let mark = if account.current { "✓ " } else { "" };
                let status = match account.status {
                    AccountStatus::Unchecked => "unchecked",
                    AccountStatus::Checking => "checking",
                    AccountStatus::Working => "working",
                    AccountStatus::Limited => "limited",
                    AccountStatus::Failed(_) => "failed",
                };
                let usage = account.usage.as_ref().map(|u| format!(" · 5h {} · 7d {}", u.five_hour.map_or_else(|| "–".into(), |x| u.percent(x)), u.percent(u.seven_day))).unwrap_or_default();
                choice(format!("{mark}{} · {}{usage} · {status}", account.provider, account.name), format!("/account {}", json!([account.provider, account.name])))
            })
            .collect();
        Ok(panel("Accounts · Select an account for this session. Use /login to add one.", choices))
    }
}

pub(super) fn set_disabled(list: &mut Vec<String>, name: &str, disabled: bool) {
    list.retain(|entry| entry != name);
    if disabled {
        list.push(name.to_owned());
    }
}
