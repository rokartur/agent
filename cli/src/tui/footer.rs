use super::*;

impl App {
    /// The rows drawn right-aligned in the screen's top-right corner: where you are (host and folder, then git and extra
    /// folders), the model, then context, plugin usage and cost. Rows with nothing to show are left out.
    pub(super) fn corner(&self) -> Vec<Line> {
        let home = std::env::var("HOME").unwrap_or_default();
        let tilde = |path: &Path| {
            let path = path.display().to_string();
            match path.strip_prefix(&home) {
                Some(rest) if !home.is_empty() => short_path(&format!("~{rest}")),
                _ => short_path(&path),
            }
        };
        let show = |item: &str| self.settings.status_items.iter().any(|i| i == item);
        let mut rows = Vec::new();
        if show("cwd") {
            let mut place = Vec::new();
            // Every remote client names the same host, the computer this session server runs on.
            if let Some(host) = self.clients.iter().map(|client| &client.place.environment).find(|environment| *environment != crate::tailnet::LOCAL) {
                place.push(span(format!("{host} "), SYSTEM.bold()));
            }
            place.push(span(tilde(&self.cwd), PLAIN.bold()));
            rows.push(place);
        }

        let mut git = Vec::new();
        if show("git") {
            match (&self.git.main, &self.git.branch) {
                (Some(main), branch) => git.push(vec![span(format!("{} → {}", branch.as_deref().unwrap_or("detached"), main.branch), Style::fg(222))]),
                (None, Some(branch)) => git.push(vec![span(branch, MUTED)]),
                (None, None) => {}
            }
            let mut changes = Vec::new();
            if self.git.changed > 0 {
                changes.push(format!("{} changed", self.git.changed));
            }
            if self.git.ahead > 0 {
                changes.push(format!("↑{}", self.git.ahead));
            }
            if self.git.behind > 0 {
                changes.push(format!("↓{}", self.git.behind));
            }
            if !changes.is_empty() {
                git.push(vec![span(changes.join(" "), WARN)]);
            }
            if self.git.others > 0 {
                git.push(vec![span(format!("+{} wt", self.git.others), MUTED)]);
            }
            for dir in &self.extra_dirs {
                let name = dir.file_name().map_or(dir.display().to_string(), |name| name.to_string_lossy().into_owned());
                git.push(vec![span(format!("+ {name}"), MUTED)]);
            }
            if !git.is_empty() {
                rows.push(joined(git, span("  ", PLAIN)));
            }
        }

        if show("model") {
            let level = self.efforts().current;
            let mut model = vec![span(self.model().as_ref().map_or(LOADING_MODELS.into(), models::short_label), MUTED), span(" ", PLAIN), span(level, thinking_style(level))];
            if self.ultracode {
                model.push(span(" Ultracode", Style::rgb(0x54aaff).bold()));
            }
            // Fast tiers bill up to 6x, so the corner names the one in use.
            if self.settings.speed != "standard" {
                model.push(span(format!(" {}", self.settings.speed), WARN));
            }
            if self.settings.footer_account
                && let Some((name, _)) = self.model().and_then(|m| self.client.account(&m.provider))
            {
                model.push(span(format!("{FOOTER_SEPARATOR}{name}"), DIM));
            }
            rows.push(model);
        }

        let mut spend = Vec::new();
        if show("context") && self.context_tokens > 0 {
            let percent = (self.context_tokens * 100).checked_div(self.context_window()).unwrap_or(0);
            spend.push(vec![span(format!("ctx {} {percent}%", tokens(self.context_tokens)), context_style(percent))]);
        }
        for status in self.plugins.statuses() {
            let mut line = Vec::new();
            for (text, tone) in status {
                let style = match tone.as_deref() {
                    Some("ok") => OK,
                    Some("warn") => WARN,
                    Some("error") => ERROR,
                    _ => MUTED,
                };
                line.push(span(text, style));
            }
            spend.push(line);
        }
        if show("cost")
            && self.settings.footer_cost
            && let Some(cost) = usage::total_cost(&self.session_usage, &self.client.catalog())
        {
            spend.push(vec![span(usage::dollars(cost), MUTED)]);
        }
        if !spend.is_empty() {
            rows.push(joined(spend, span(FOOTER_SEPARATOR, DIM)));
        }
        let modes = self.modes();
        if !modes.is_empty() {
            rows.push(modes);
        }
        rows
    }

    /// Mode and status indicators shown in the top-right corner: permission mode, sandbox, code mode, plan, goal,
    /// profiles, custom status lines, Vim/transcript/raw modes, stashed draft and parent.
    pub(super) fn modes(&self) -> Line {
        let mut modes = Vec::new();
        if self.settings.permission_mode != Mode::Ask {
            modes.push(format!("⏵⏵ {} (shift+tab to cycle)", self.settings.permission_mode.label()));
        }
        if self.settings.sandbox.enabled() {
            modes.push(format!("sandbox {}", self.settings.sandbox.mode.label()));
        }
        if self.settings.code_mode {
            modes.push("code".to_string());
        }
        match *self.plan.lock().unwrap() {
            Plan::Off => {}
            Plan::Drafting => modes.push("plan".into()),
            Plan::Ready(_) => modes.push("plan ready".into()),
        }
        if let Some(goal) = self.goal.lock().unwrap().as_ref() {
            modes.push(format!("goal {}", goal.status.as_str()));
        }
        let profiles: Vec<&str> = self.settings.active_profiles.iter().filter(|profile| self.settings.skill_profiles.contains_key(*profile)).map(String::as_str).collect();
        if !profiles.is_empty() {
            modes.push(format!("profile {}", profiles.join(", ")));
        }
        for line in &self.custom_status_lines {
            modes.push(line.clone());
        }
        if self.settings.editor_mode == "vim" {
            modes.push(if self.editor.vim_mode() == editor::VimMode::Normal { "-- NORMAL --".into() } else { "-- INSERT --".into() });
        }
        if self.transcript_nav.active {
            modes.push("transcript mode (hjkl move · V select · y copy · { } prompts · [ scrollback · v editor · q exit)".into());
        }
        if self.raw_mode {
            modes.push("raw (native select · /raw to exit)".into());
        }
        if self.stashed_draft.is_some() {
            modes.push("stashed draft (ctrl+s to restore)".into());
        }
        // StartSession's child; /back moves to the parent.
        if let Some(parent) = &self.started_by {
            modes.push(format!("parent {parent}"));
        }
        joined(modes.into_iter().map(|mode| vec![span(mode, Style::fg(183))]).collect(), span(FOOTER_SEPARATOR, DIM))
    }
}

/// `rows` in a rounded border, every row padded to the widest so the box covers the transcript under it evenly.
pub(super) fn framed(rows: Vec<Line>, width: usize) -> Vec<Line> {
    let inner = rows.iter().map(line_width).max().unwrap_or(0).min(width.saturating_sub(4));
    let mut boxed = vec![vec![span(format!("╭{}╮", "─".repeat(inner + 2)), DIM)]];
    for row in rows {
        let row = truncate(&row, inner);
        let pad = " ".repeat(inner - line_width(&row));
        boxed.push([vec![span("│ ", DIM)], row, vec![span(format!("{pad} "), PLAIN), span("│", DIM)]].concat());
    }
    boxed.push(vec![span(format!("╰{}╯", "─".repeat(inner + 2)), DIM)]);
    boxed
}

fn joined(parts: Vec<Line>, separator: Span) -> Line {
    let mut line = Vec::new();
    for (index, part) in parts.into_iter().enumerate() {
        if index > 0 {
            line.push(separator.clone());
        }
        line.extend(part);
    }
    line
}

/// Editor `rows`, then `modes` wrapped beside `hint`, which sits at the right of their first row. The modes row is
/// always drawn, so typing the first character, which hides the hint, does not move the editor.
pub(super) fn prompt_box(rows: Vec<Line>, modes: Line, hint: Line, width: usize) -> Vec<Line> {
    let room = if hint.is_empty() { width } else { width.saturating_sub(line_width(&hint) + 1) };
    let mut below = wrap(&modes, room, &Vec::new());
    if below.is_empty() {
        below.push(Vec::new());
    }
    if !hint.is_empty() {
        below[0] = overlay_right(&below[0], hint, width);
    }
    [rows, below].concat()
}
/// Running subagents counted in the footer pill; workflow agents show on their workflow's line instead.
pub(super) fn footer_agents(runs: &Runs) -> usize {
    runs.list.iter().filter(|run| run.is_running() && run.workflow.is_none()).count()
}

pub(super) fn context_style(percent: u64) -> Style {
    match percent {
        90.. => ERROR,
        70.. => WARN,
        _ => MUTED,
    }
}

/// Grey for "off" brightening linearly to pure white for "max".
pub(super) fn thinking_style(level: &str) -> Style {
    let index = THINKING_LEVELS.iter().position(|l| *l == level).unwrap_or(0) as u32;
    let (darkest, last) = (0x76, THINKING_LEVELS.len() as u32 - 1);
    let gray = darkest + index * (0xff - darkest) / last;
    Style::rgb(gray * 0x010101)
}

/// The rows under the footer, as in Claude Code: a shells, an agents, a sessions and a scheduled pill, each opening its /tasks tab,
/// then the subagent viewed in place of the transcript. `focus` indexes the pills shown, walked to with ↓.
pub(super) fn background_rows(shells: usize, agents: usize, sessions: usize, scheduled: usize, viewed: Option<&str>, focus: Option<usize>, columns: usize) -> Vec<Line> {
    let mut rows = Vec::new();
    let mut counts = Vec::new();
    if shells > 0 {
        counts.push(format!("{shells} {}", if shells == 1 { "shell" } else { "shells" }));
    }
    if agents > 0 {
        counts.push(format!("{agents} {}", if agents == 1 { "agent" } else { "agents" }));
    }
    if sessions > 0 {
        counts.push(format!("{sessions} {}", if sessions == 1 { "session" } else { "sessions" }));
    }
    if scheduled > 0 {
        counts.push(format!("{scheduled} scheduled"));
    }
    if !counts.is_empty() {
        let mut row = Vec::new();
        for (index, count) in counts.into_iter().enumerate() {
            if index > 0 {
                row.push(span(" · ", DIM));
            }
            row.push(span(count, if focus == Some(index) { Style::fg(16).on(45) } else { Style::fg(45) }));
        }
        row.push(span(if focus.is_some() { " · Enter to view" } else { " · ↓ to view" }, DIM));
        rows.push(row);
    }
    if let Some(label) = viewed {
        rows.push(truncate(&vec![span("viewing ", MUTED), span(label, BRIGHT.bold()), span(" · Esc back", DIM)], columns));
    }
    rows
}

/// Workflows with a progress line under the footer: running ones, and stopped ones until their agents exit.
pub(super) fn footer_workflows(workflows: &Mutex<Vec<Arc<Workflow>>>) -> Vec<Arc<Workflow>> {
    workflows.lock().unwrap().iter().filter(|run| run.is_running() || run.live_agents() > 0).cloned().collect()
}

/// One progress line per workflow under the agent rows; ↓ walks to them, `focus` indexes `workflows`.
pub(super) fn workflow_rows(workflows: &[Arc<Workflow>], focus: Option<usize>, columns: usize) -> Vec<Line> {
    let mut rows = Vec::new();
    for (index, run) in workflows.iter().enumerate() {
        let focused = focus == Some(index);
        let (glyph, style, hint) = if focused { ("● ", BRIGHT.bold(), " · Enter to open · x to stop") } else { ("○ ", PLAIN, "") };
        rows.push(truncate(&vec![span(glyph, style), span(&run.name, style), span(format!("  {}{hint}", run.summary()), MUTED)], columns));
    }
    rows
}
