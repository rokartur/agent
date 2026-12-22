use super::*;

// Use the same settings operations as the terminal. Choices point to names, never row
// numbers: a skill disappearing while a window is open cannot toggle its neighbour.
impl App {
    pub(super) fn profile_panel(&mut self, args: &str) -> Result<Value, String> {
        let mut editing = None;
        if !args.is_empty() {
            let (action, name, value): (String, String, String) = serde_json::from_str(args).map_err(|_| "Choose a profile from Skill Profiles.")?;
            if action != "create" && !self.settings.skill_profiles.contains_key(&name) {
                return Err("That profile no longer exists. Reopen Skill Profiles.".into());
            }
            if action == "create" && value.is_empty() {
                return Ok(json!({"text":"Add a name between the last quotes in your draft.","draft":profile_command("create", "", "")}));
            }
            if action != "open" {
                self.ready_for_change()?;
            }
            let mut next = self.settings.clone();
            match action.as_str() {
                "open" if value.is_empty() => editing = Some(name),
                "create" | "rename" if action != "create" || name.is_empty() => {
                    let to = value.split_whitespace().collect::<Vec<_>>().join("-");
                    if to.is_empty() || to.len() > 40 || !to.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_')) {
                        return Err("Use up to 40 letters, digits, - and _ for a skill profile.".into());
                    }
                    if next.skill_profiles.contains_key(&to) && name != to {
                        return Err(format!("A profile named {to} already exists."));
                    }
                    next.rename_profile((action == "rename").then_some(name.as_str()), &to);
                }
                "toggle" if value.is_empty() => next.toggle_profile(&name),
                "delete" if value.is_empty() => next.delete_profile(&name),
                "skill" | "repo" => {
                    let skill = self.skills.iter().find(|skill| skill.name == value).ok_or("That skill is no longer installed.")?;
                    if action == "skill" {
                        next.toggle_profile_skill(&name, skill, &self.skills);
                    } else {
                        let source = skill.source.as_deref().ok_or("That skill has no repository.")?;
                        next.toggle_profile_repo(&name, source, &self.skills);
                    }
                    editing = Some(name);
                }
                _ => return Err("Choose an action from Skill Profiles.".into()),
            }
            if next != self.settings {
                settings::save_change(&self.home, &self.settings, &next)?;
                self.apply_settings(|settings| *settings = next);
            }
        }
        let mut rows = Vec::new();
        if let Some(profile) = editing {
            for skill in matching_skills(&self.skills, "") {
                let mark = if self.settings.profile_holds(&profile, skill) { "✓ " } else { "" };
                rows.push(choice(format!("{mark}{}", skill.name), profile_command("skill", &profile, &skill.name)));
                if let Some(source) = &skill.source {
                    rows.push(choice(privacy::masked(&notify::printable(source)), profile_command("repo", &profile, &skill.name)));
                }
            }
            rows.push(choice("Back to profiles", "/settings --profiles"));
            Ok(panel(format!("Skills in {profile}"), rows))
        } else {
            for name in self.settings.skill_profiles.keys() {
                let mark = if self.settings.active_profiles.contains(name) { "✓ " } else { "" };
                rows.push(choice(format!("{mark}{name} · {}", self.profile_skills(name)), profile_command("open", name, "")));
            }
            rows.push(choice("New skill profile", profile_command("create", "", "")));
            Ok(panel("Skill Profiles", rows))
        }
    }
}

fn profile_command(action: &str, profile: &str, value: &str) -> String {
    format!("/settings --profiles {}", json!([action, profile, value]))
}
