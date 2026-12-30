use super::*;

pub(super) struct Efforts {
    pub levels: Vec<&'static str>,
    pub current: &'static str,
    pub default: Option<&'static str>,
}

impl Efforts {
    pub fn new(model: Option<&Model>, asked: &str) -> Self {
        let levels = models::levels(model);
        let current = models::nearest(&levels, asked);
        let default = model.and_then(|m| m.default_effort.as_deref()).and_then(|effort| levels.iter().copied().find(|level| *level == effort || (*level == "off" && effort == "none")));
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

    /// What the prompt `typed` says to the agent besides the user's words.
    pub(super) fn with_note(&self, typed: &str) -> Option<&'static str> {
        if self.ultracode || mentions_ultracode(typed) {
            return Some(ULTRACODE_NOTE);
        }
        (self.efforts().current == "ultra").then_some(ULTRA_NOTE)
    }

    pub(super) fn automatic_effort(&self) -> (String, &'static str) {
        self.efforts().default.map_or_else(|| self.base_effort.clone(), |level| (level.to_string(), "model default"))
    }

    pub(super) fn effort_command(&mut self, args: &str) {
        let efforts = self.efforts();
        match args {
            "" => self.panel = Some(Panel::Effort { level: efforts.current, ultracode: self.ultracode, opened: Instant::now() }),
            "status" => self.system("effort", format!("{} ({})", efforts.current, self.effort_source)),
            "auto" => {
                let (level, source) = self.automatic_effort();
                self.apply_settings(|s| s.thinking = level);
                self.effort_source = source;
                self.effort_command("status");
            }
            level if efforts.levels.contains(&level) => {
                self.save_effort(level);
                self.effort_command("status");
            }
            _ => self.push(Item::Error(format!("Unknown thinking level {args}. Levels: {}", efforts.levels.join(", ")))),
        }
    }

    /// Also used for a window's new thread. Its source session keeps the current overrides.
    pub(super) fn after_clear(&self) -> (String, String) {
        let mut settings = self.settings.clone();
        settings.thinking = self.base_effort.0.clone();
        settings.reset_to_defaults();
        (settings.model, settings.thinking)
    }

    pub(super) fn reset_effort(&mut self) {
        self.ultracode = false;
        let (model, effort) = self.after_clear();
        self.apply_settings(|s| {
            s.model = model;
            s.thinking = effort;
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

    /// An /effort pick moves `default_thinking` too. Option+T, /model and /settings stay temporary under it.
    fn save_effort(&mut self, level: &str) {
        if self.settings.default_thinking.is_empty() {
            return self.pick_effort(level, false, None);
        }
        let old = self.apply_settings(|s| {
            s.thinking = level.into();
            s.default_thinking = level.into();
        });
        if let Err(error) = settings::save_change(&self.home, &old, &self.settings) {
            self.settings.default_thinking = old.default_thinking;
            self.push(Item::Error(error));
            return self.pick_effort(level, true, None);
        }
        self.effort_source = "saved setting";
        self.base_effort = (level.into(), self.effort_source);
        self.hint = Some((format!("Effort: {level}"), Instant::now()));
    }

    pub(super) fn effort_key(&mut self, key: KeyEvent) {
        if !key.modifiers.is_empty() {
            return;
        }
        let model = self.model();
        let Some(Panel::Effort { level, ultracode, .. }) = &mut self.panel else { return };
        let efforts = Efforts::new(model.as_ref(), level);
        match key.code {
            KeyCode::Tab => *ultracode = !*ultracode,
            KeyCode::Esc => self.panel = None,
            KeyCode::Up | KeyCode::Left | KeyCode::Char('k' | 'h') => *level = efforts.moved(false),
            KeyCode::Down | KeyCode::Right | KeyCode::Char('j' | 'l') => *level = efforts.moved(true),
            KeyCode::Char(c @ '1'..='9') => {
                if let Some(next) = efforts.levels.get(c as usize - '1' as usize) {
                    *level = next
                }
            }
            KeyCode::Enter | KeyCode::Char('s') => {
                self.ultracode = *ultracode;
                self.panel = None;
                if key.code == KeyCode::Enter {
                    self.save_effort(efforts.current);
                } else {
                    self.pick_effort(efforts.current, true, None);
                }
            }
            _ => {}
        }
    }

    pub(super) fn effort_panel(&self, level: &str, ultracode: bool, opened: Instant, columns: usize) -> Vec<Line> {
        let model = self.model();
        let efforts = Efforts::new(model.as_ref(), &self.settings.thinking);
        let selected = Efforts::new(model.as_ref(), level).current;
        let tick = if self.reduced_motion() { 0 } else { (opened.elapsed().as_millis() / 80) as usize };
        let color = std::env::var_os("NO_COLOR").is_none();
        let accent = match selected {
            "off" => BRIGHT,
            "minimal" => Style::rgb(0xff9966),
            "low" => Style::rgb(0xffbc36),
            "medium" => Style::rgb(0x34d77b),
            "high" => BRIGHT,
            _ => Style::rgb(0x45aaff),
        };
        let highlight = |label: &str, style: Style, animated: bool| -> Line {
            if !color {
                return vec![span(label, PLAIN.bold())];
            }
            if !animated {
                return vec![span(label, style.bold())];
            }
            label.chars().enumerate().map(|(i, c)| span(c.to_string(), Style::rgb(view::pastel(tick * 12 + i * 38)).bold())).collect()
        };
        let inner = columns.saturating_sub(2);
        let center = |line: Line| overlay_center(&vec![], truncate(&line, inner), columns);
        let mut context = format!("{} (current)", efforts.current);
        if let Some(default) = efforts.default {
            context.push_str(&format!(" · {default} (default)"));
        }

        let title = vec![span("  Effort", BRIGHT.bold())];
        let context = vec![span(format!("{context}  "), DIM)];
        let mut lines = vec![vec![span("─".repeat(columns), PROMPT_BORDER)]];
        if line_width(&title) + line_width(&context) < columns {
            lines.extend([view::spread(title, context, columns), vec![]]);
        } else {
            lines.extend([title, center(context)]);
        }
        let mut toggle = if ultracode { highlight("Ultracode", BRIGHT, true) } else { vec![span("Ultracode", BRIGHT.bold())] };
        toggle.push(if ultracode { span("  on", Style::rgb(0x45aaff).bold()) } else { span("  off", MUTED) });
        let mut labels = Line::new();
        let mut pointer = 0;
        // Keep full level names at 40 columns. On smaller screens scroll the scale around the selection.
        let mut visible = &efforts.levels[..];
        let minimum = |levels: &[&str]| levels.iter().map(|v| v.len()).sum::<usize>() + levels.len() - 1;
        while visible.len() > 1 && minimum(visible) > inner {
            let at = visible.iter().position(|v| *v == selected).unwrap();
            visible = if at >= visible.len() / 2 { &visible[1..] } else { &visible[..visible.len() - 1] };
        }
        let gap = 1 + (inner.saturating_sub(minimum(visible)) / visible.len().saturating_sub(1).max(1)).min(4);
        for (i, &value) in visible.iter().enumerate() {
            if i > 0 {
                labels.push(span(" ".repeat(gap), PLAIN));
            }
            if value == selected {
                pointer = line_width(&labels) + (value.len() - 1) / 2;
                labels.extend(highlight(value, accent, matches!(value, "max" | "ultra")));
            } else {
                labels.push(span(value, MUTED));
            }
        }
        let scale = line_width(&labels).max(15);
        let inset = (scale - line_width(&labels)) / 2;
        labels.insert(0, span(" ".repeat(inset), PLAIN));
        pointer += inset;
        let mut track = vec![span("─".repeat(pointer), DIM), span("▲", BRIGHT.bold()), span("─".repeat(scale - pointer - 1), DIM)];
        let side = scale + 6 + line_width(&toggle).max(14);
        let beside = side <= inner;
        let left = " ".repeat(columns.saturating_sub(if beside { side } else { scale }) / 2);
        let ends = view::spread(vec![span("Faster", BRIGHT)], vec![span("Smarter", BRIGHT)], scale);
        let align = |mut row: Line| {
            row.insert(0, span(&left, PLAIN));
            truncate(&row, columns)
        };
        lines.push(align(ends));
        if beside {
            track.push(span("      ", PLAIN));
            track.extend(toggle);
            labels.push(span(" ".repeat(scale - line_width(&labels) + 6), PLAIN));
            labels.push(span("tab to toggle", MUTED));
            lines.extend([align(track), align(labels)]);
        } else {
            lines.extend([align(track), align(labels)]);
            toggle.push(span(" · tab to toggle", MUTED));
            lines.push(center(toggle));
        }
        lines.push(if ultracode { center(vec![span(if inner >= 42 { "Ultracode: dynamic workflows on every task" } else { "Run a workflow for every task" }, MUTED)]) } else { vec![] });
        let detail = match selected {
            "ultra" => "The most reasoning, with work given to subagents without being asked. Uses many more tokens.",
            "persistent" => "Keeps at the task for as long as it takes. Reserve for the hardest tasks.",
            "max" => "May use many more tokens and take longer. Reserve for the hardest tasks.",
            _ if efforts.default == Some(selected) => "The default effort for this model.",
            "off" => "Respond without extra reasoning.",
            "minimal" => "Quick answers for simple tasks.",
            "low" => "Light reasoning for fast replies.",
            "medium" => "Balance speed and reasoning depth.",
            "high" => "Think through complex tasks in detail.",
            _ => "Spend more tokens on difficult, multi-step problems.",
        };
        let detail_rows = wrap(&[span(detail, MUTED)], inner.max(2), &vec![]);
        let extra = usize::from(inner < 72 && detail_rows.len() == 1);
        lines.extend(detail_rows.into_iter().map(center));
        lines.extend(std::iter::repeat_n(vec![], extra));
        lines.extend([vec![], vec![]]);
        let hints = "←/→ to adjust · enter to set as default · s to use this session only · esc to cancel";
        if width(hints) <= inner {
            lines.push(vec![span(format!("  {hints}"), MUTED.italic())]);
        } else {
            lines.push(center(vec![span("←/→ adjust · esc cancel", MUTED.italic())]));
            lines.push(center(vec![span("enter default · s session only", MUTED.italic())]));
        }
        if !color {
            for part in lines.iter_mut().flatten() {
                part.style.fg = render::Color::Default;
            }
        }
        lines
    }
}
