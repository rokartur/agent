use super::*;

pub(super) const PERMISSION_TABS: [&str; 5] = ["Mode", "Allow", "Ask", "Deny", "Session"];

/// /permissions: the mode, the rules of each list with where they come from, and this session's "don't ask again" grants.
pub(super) struct PermissionsPanel {
    pub tab: usize,
    pub index: usize,
    /// The rule being typed after `a`.
    pub adding: Option<Editor>,
    /// The global settings file's rules; any other rule in the merged settings comes from a project file.
    pub global: Rules,
}

fn list_mut(rules: &mut Rules, tab: usize) -> &mut Vec<String> {
    match tab {
        1 => &mut rules.allow,
        2 => &mut rules.ask,
        _ => &mut rules.deny,
    }
}

fn list(rules: &Rules, tab: usize) -> &[String] {
    match tab {
        1 => &rules.allow,
        2 => &rules.ask,
        _ => &rules.deny,
    }
}

impl App {
    pub(super) fn open_permissions(&mut self) {
        match settings::load(&self.home) {
            Ok(global) => self.panel = Some(Panel::Permissions(PermissionsPanel { tab: 0, index: 0, adding: None, global: global.permissions })),
            Err(error) => self.push(Item::Error(error)),
        }
    }

    fn permission_rows(&self, panel: &PermissionsPanel) -> Vec<list::Row> {
        match panel.tab {
            0 => MODES
                .iter()
                .map(|mode| {
                    let current = *mode == self.settings.permission_mode;
                    list::Row { left: format!("{} {}", if current { "✓" } else { " " }, mode.label()), right: vec![span(mode.description(), MUTED)] }
                })
                .collect(),
            4 => self.grants.lock().unwrap().list().into_iter().map(|grant| list::Row { left: grant, right: vec![span("this session", MUTED)] }).collect(),
            tab => list(&self.settings.permissions, tab)
                .iter()
                .map(|rule| {
                    let source = if list(&panel.global, tab).contains(rule) { span("global", MUTED) } else { span("project, read-only", WARN) };
                    list::Row { left: rule.clone(), right: vec![source] }
                })
                .collect(),
        }
    }

    pub(super) fn permissions_panel(&self, panel: &PermissionsPanel, width: usize) -> Vec<Line> {
        let rows = self.permission_rows(panel);
        let (empty, hint) = match panel.tab {
            _ if panel.adding.is_some() => ("", "enter add     esc cancel"),
            0 => ("", "←→ tabs     ↑↓ move     enter use this mode     esc close"),
            4 => ("No \"don't ask again\" grants in this session.", "←→ tabs     ↑↓ move     d remove     esc close"),
            _ => ("No rules. Press a to add one, such as Bash(npm test*).", "←→ tabs     ↑↓ move     a add     d delete     esc close"),
        };
        let view = list::List {
            title: "Permissions".into(),
            tabs: &PERMISSION_TABS,
            tab: panel.tab,
            search: panel.adding.as_ref().map(|input| input.field(None)),
            rows: &rows,
            selected: panel.index,
            empty,
            hint,
        };
        view.render(width, PANEL_ROWS)
    }

    pub(super) fn permissions_key(&mut self, key: KeyEvent) {
        let Some(Panel::Permissions(panel)) = &self.panel else { return };
        let count = self.permission_rows(panel).len();
        let Some(Panel::Permissions(panel)) = self.panel.as_mut() else { return };
        if let Some(input) = &mut panel.adding {
            match key.code {
                KeyCode::Esc => panel.adding = None,
                KeyCode::Enter => {
                    let rule = input.text().trim().to_string();
                    self.add_permission_rule(rule);
                }
                _ => _ = input.edit_key(key),
            }
            return;
        }
        match key.code {
            KeyCode::Esc => self.panel = None,
            KeyCode::Left | KeyCode::BackTab => (panel.tab, panel.index) = ((panel.tab + PERMISSION_TABS.len() - 1) % PERMISSION_TABS.len(), 0),
            KeyCode::Right | KeyCode::Tab => (panel.tab, panel.index) = ((panel.tab + 1) % PERMISSION_TABS.len(), 0),
            KeyCode::Up => panel.index = panel.index.saturating_sub(1),
            KeyCode::Down => panel.index = (panel.index + 1).min(count.saturating_sub(1)),
            KeyCode::Enter if panel.tab == 0 => {
                let mode = MODES[panel.index];
                self.update_settings(|s| s.permission_mode = mode);
            }
            KeyCode::Char('a') if (1..=3).contains(&panel.tab) => panel.adding = Some(Editor::new()),
            KeyCode::Char('d') if panel.tab == 4 && panel.index < count => {
                let grant = self.grants.lock().unwrap().list().remove(panel.index);
                self.grants.lock().unwrap().remove(&grant);
            }
            KeyCode::Char('d') if (1..=3).contains(&panel.tab) && panel.index < count => self.delete_permission_rule(),
            _ => {}
        }
    }

    /// Adds `rule` to the global settings file's list for the open tab once `check_rules` accepts it.
    fn add_permission_rule(&mut self, rule: String) {
        let Some(Panel::Permissions(panel)) = self.panel.as_mut() else { return };
        let mut candidate = Rules::default();
        list_mut(&mut candidate, panel.tab).push(rule.clone());
        if let Err(error) = crate::agent::permissions::check_rules(&candidate) {
            return self.warn("permissions", error);
        }
        let tab = panel.tab;
        panel.adding = None;
        list_mut(&mut panel.global, tab).push(rule.clone());
        panel.index = list(&self.settings.permissions, tab).len();
        self.update_settings(|s| list_mut(&mut s.permissions, tab).push(rule));
    }

    /// Deletes the selected rule from the global settings file; a project file's rule is read-only here.
    fn delete_permission_rule(&mut self) {
        let Some(Panel::Permissions(panel)) = self.panel.as_mut() else { return };
        let tab = panel.tab;
        let rule = list(&self.settings.permissions, tab)[panel.index].clone();
        if !list(&panel.global, tab).contains(&rule) {
            return self.warn("permissions", format!("{rule} comes from a project's .agents/settings.json; edit that file to change it."));
        }
        list_mut(&mut panel.global, tab).retain(|kept| *kept != rule);
        self.update_settings(|s| list_mut(&mut s.permissions, tab).retain(|kept| *kept != rule));
    }
}
