use super::*;

pub(super) struct Efforts {
    pub levels: Vec<&'static str>,
    pub current: &'static str,
    default: Option<&'static str>,
}

impl Efforts {
    pub fn new(model: Option<&Model>, asked: &str) -> Self {
        let normalize = |value: &str| THINKING_LEVELS.into_iter().find(|level| *level == value || (*level == "off" && value == "none"));
        let mut levels: Vec<_> = THINKING_LEVELS.into_iter().filter(|level| model.is_some_and(|m| m.efforts.iter().any(|e| normalize(e) == Some(*level)))).collect();
        if levels.is_empty() {
            levels = THINKING_LEVELS.to_vec();
        }
        // Like codex::effort, prefer the nearest supported level at or below the request.
        let rank = |value: &str| THINKING_LEVELS.iter().position(|level| *level == value);
        let current = levels.iter().rev().copied().find(|level| rank(level) <= rank(asked)).unwrap_or(levels[0]);
        let default = model.and_then(|m| m.default_effort.as_deref()).and_then(normalize).filter(|level| levels.contains(level));
        Self { levels, current, default }
    }

    pub fn moved(&self, forward: bool) -> &'static str {
        let at = self.levels.iter().position(|level| *level == self.current).unwrap();
        self.levels[if forward { (at + 1).min(self.levels.len() - 1) } else { at.saturating_sub(1) }]
    }
}

impl App {
    pub(super) fn efforts(&self) -> Efforts {
        Efforts::new(self.model().as_ref(), &self.settings.thinking)
    }

    pub(super) fn effort_command(&mut self, args: &str) {
        let efforts = self.efforts();
        match args {
            "" => self.panel = Some(Panel::Effort { level: efforts.current }),
            "status" => self.system("effort", format!("{} ({})", efforts.current, self.effort_source)),
            "auto" => {
                let (level, source) = efforts.default.map_or_else(|| self.base_effort.clone(), |level| (level.to_string(), "model default"));
                self.apply_settings(|s| s.thinking = level);
                self.effort_source = source;
                self.effort_command("status");
            }
            level if efforts.levels.contains(&level) => {
                self.pick_effort(level, false, None);
                self.effort_command("status");
            }
            _ => self.push(Item::Error(format!("Unknown thinking level {args}. Levels: {}", efforts.levels.join(", ")))),
        }
    }

    pub(super) fn reset_effort(&mut self) {
        let base = self.base_effort.0.clone();
        self.apply_settings(|s| {
            s.thinking = base;
            s.reset_to_defaults();
        });
        if !self.settings.default_thinking.is_empty() {
            self.base_effort = (self.settings.thinking.clone(), "default_thinking");
        }
        self.effort_source = self.base_effort.1;
    }

    pub(super) fn pick_effort(&mut self, level: &str, session: bool, model: Option<String>) {
        let temporary = !self.settings.default_thinking.is_empty();
        let save = !session && (!temporary || model.is_some());
        let old = self.apply_settings(|s| {
            if let Some(id) = model {
                s.model = id;
            }
            s.thinking = level.into();
        });
        let mut session = session;
        if save && let Err(error) = settings::save_edit(&self.home, &old, &self.settings, true) {
            self.push(Item::Error(error));
            session = true;
        }
        self.effort_source = if temporary {
            "session only, until /clear (default_thinking)"
        } else if session {
            "session only"
        } else {
            "saved setting"
        };
        if !temporary && !session {
            self.base_effort = (level.into(), self.effort_source);
        }
        let suffix = if temporary {
            " (until /clear)"
        } else if session {
            " (session only)"
        } else {
            ""
        };
        self.hint = Some((format!("Effort: {level}{suffix}"), Instant::now()));
    }

    pub(super) fn effort_key(&mut self, key: KeyEvent) {
        if !key.modifiers.is_empty() {
            return;
        }
        let model = self.model();
        let Some(Panel::Effort { level }) = &mut self.panel else { return };
        let efforts = Efforts::new(model.as_ref(), level);
        match key.code {
            KeyCode::Esc => self.panel = None,
            KeyCode::Up | KeyCode::Left | KeyCode::Char('k' | 'h') => *level = efforts.moved(false),
            KeyCode::Down | KeyCode::Right | KeyCode::Char('j' | 'l') => *level = efforts.moved(true),
            KeyCode::Char(c @ '1'..='9') => {
                if let Some(next) = efforts.levels.get(c as usize - '1' as usize) {
                    *level = next
                }
            }
            KeyCode::Enter | KeyCode::Char('s') => {
                self.panel = None;
                self.pick_effort(efforts.current, key.code == KeyCode::Char('s'), None);
            }
            _ => {}
        }
    }

    pub(super) fn effort_panel(&self, level: &str, columns: usize) -> Vec<Line> {
        let model = self.model();
        let efforts = Efforts::new(model.as_ref(), &self.settings.thinking);
        let selected = Efforts::new(model.as_ref(), level).current;
        let at = efforts.levels.iter().position(|v| *v == selected).unwrap();
        let head = truncate(&list::header(&format!("Effort · {}", self.settings.model), &[], 0), columns.saturating_sub(2));
        let hint = "↑↓ navigate     enter select     s session only     esc cancel";
        list::frame(vec![head], efforts.levels.len(), at, hint, columns, PANEL_ROWS, |i| {
            let value = efforts.levels[i];
            let description = match value {
                "off" => "No reasoning",
                "minimal" => "Quickest reasoning",
                "low" => "Fast, light reasoning",
                "medium" => "Balanced speed and depth",
                "high" => "More thorough reasoning",
                "xhigh" => "Extra depth for hard tasks",
                _ => "Deepest reasoning, slowest",
            };
            let current = if value == efforts.current { " (current)" } else { "" };
            let default = if Some(value) == efforts.default { " (default)" } else { "" };
            let prefix = format!("{}. {value}{current}{default}  ", i + 1);
            let style = if at == i { BRIGHT.bold() } else { MUTED };
            let line = vec![span(prefix, style), span(description, MUTED)];
            (truncate(&line, columns.saturating_sub(4)), vec![])
        })
    }
}
