use super::*;

impl App {
    /// Top-left welcome header: agent's 12×3 Braille logo on the left, product/version,
    /// model/provider, and workspace on the right.
    pub(super) fn welcome_header(&self, width: usize) -> Vec<Line> {
        let home = std::env::var("HOME").unwrap_or_default();
        let cwd_text = {
            let path = self.cwd.display().to_string();
            match path.strip_prefix(&home) {
                Some(rest) if !home.is_empty() => format!("~{rest}"),
                _ => path,
            }
        };

        let mut row1 = Vec::new();
        if let Some(host) = self.clients.iter().map(|client| &client.place.environment).find(|environment| *environment != crate::tailnet::LOCAL) {
            row1.push(span(format!("{host} "), PERMISSION.bold()));
        }
        row1.push(span("agent", BRIGHT.bold()));
        row1.push(span(format!(" v{}", env!("CARGO_PKG_VERSION")), MUTED));

        let mut row2 = vec![span(self.model().as_ref().map_or(LOADING_MODELS.into(), models::short_label), MUTED)];
        if let Some(model) = self.model() {
            row2.push(span(format!("{FOOTER_SEPARATOR}{}", model.provider), DIM));
        }

        let display_cwd = short_path(&cwd_text);
        let row3 = vec![span(display_cwd, MUTED)];

        // Agent's logo from site/favicon.svg in 12×3 Braille (24×12 dot grid): three stepped bars and a 45° forward arrow.
        let (bar1, bar2, bar3, tip) = (Style::rgb(0x484848), Style::rgb(0x828282), Style::rgb(0xbdbdbd), BRIGHT);
        let logo = [
            vec![span(" ", PLAIN), span("⣿⣿", bar1), span("⣿⣿", bar2), span("⣿⣿", bar3), span("⣿⣿⣿⣷⣄ ", tip), span("  ", PLAIN)],
            vec![span(" ", PLAIN), span("⣿⣿", bar1), span("⣿⣿", bar2), span("⣿⣿", bar3), span("⣿⣿⣿⣿⣿⡷", tip), span("  ", PLAIN)],
            vec![span(" ", PLAIN), span("⣿⣿", bar1), span("⣿⣿", bar2), span("⣿⣿", bar3), span("⣿⣿⣿⡿⠋ ", tip), span("  ", PLAIN)],
        ];
        let info = [row1, row2, row3];
        logo.into_iter()
            .zip(info)
            .map(|(mut left, right)| {
                left.extend(right);
                truncate(&left, width)
            })
            .collect()
    }

    /// Floating top-right corner status column: directory, git, model, effort, account,
    /// usage (context, plugin quotas, session cost), and active mode/permission/skill-profile indicators,
    /// stacked vertically to stay narrow and compact.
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

        // 1. Directory (+ remote host if any)
        if show("cwd") {
            let mut place = Vec::new();
            // Every remote client names the same host, the computer this session server runs on.
            if let Some(host) = self.clients.iter().map(|client| &client.place.environment).find(|environment| *environment != crate::tailnet::LOCAL) {
                place.push(span(format!("{host} "), PERMISSION.bold()));
            }
            place.push(span(tilde(&self.cwd), BRIGHT.bold()));
            rows.push(place);
        }

        // 2. Git branch / worktree, changes, and extra dirs (stacked to keep the box narrow)
        if show("git") {
            let mut branch_row = Vec::new();
            match (&self.git.main, &self.git.branch) {
                (Some(main), branch) => branch_row.push(vec![span(format!("{} → {}", branch.as_deref().unwrap_or("detached"), main.branch), Style::fg(222))]),
                (None, Some(branch)) => branch_row.push(vec![span(branch, MUTED)]),
                (None, None) => {}
            }
            if self.git.others > 0 {
                branch_row.push(vec![span(format!("+{} wt", self.git.others), DIM)]);
            }
            if !branch_row.is_empty() {
                rows.push(joined(branch_row, span("  ", PLAIN)));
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
                rows.push(vec![span(changes.join(" "), WARN)]);
            }
            for dir in &self.extra_dirs {
                let name = dir.file_name().map_or(dir.display().to_string(), |name| name.to_string_lossy().into_owned());
                rows.push(vec![span(format!("+ {name}"), MUTED)]);
            }
        }

        // 3. Model, 4. Effort (+ Ultracode / speed), 5. Selected account
        if show("model") {
            rows.push(vec![span(self.model().as_ref().map_or(LOADING_MODELS.into(), models::short_label), BRIGHT)]);
            let level = self.efforts().current;
            let mut effort = vec![span(format!("{} {level}", effort_glyph(level)), effort_style(level))];
            if self.ultracode {
                effort.push(span(" ✦ Ultracode", Style::rgb(0x54aaff).bold()));
            }
            // Fast tiers bill up to 6x, so the corner names the one in use.
            if self.settings.speed != "standard" {
                effort.push(span(format!(" {}", self.settings.speed), WARN));
            }
            rows.push(effort);
            if self.settings.footer_account
                && let Some((name, _)) = self.model().and_then(|m| self.client.account(&m.provider))
            {
                rows.push(vec![span(name, PERMISSION)]);
            }
        }

        // 6. Usage: context + cost, and each plugin status (e.g. UsageFleet) on its own line
        let mut ctx_row = Vec::new();
        if show("context") && self.context_tokens > 0 {
            let percent = (self.context_tokens * 100).checked_div(self.context_window()).unwrap_or(0);
            ctx_row.push(vec![span(format!("ctx {} {percent}%", tokens(self.context_tokens)), context_style(percent))]);
        }
        if show("cost")
            && self.settings.footer_cost
            && let Some(cost) = usage::total_cost(&self.session_usage, &self.client.catalog())
        {
            ctx_row.push(vec![span(usage::dollars(cost), MUTED)]);
        }
        let plugin_statuses = self.plugins.statuses();
        if !ctx_row.is_empty() {
            rows.push(joined(ctx_row, span(FOOTER_SEPARATOR, DIM)));
        } else if show("context") && plugin_statuses.is_empty() {
            rows.push(vec![span("ctx 0%", DIM)]);
        }
        for status in plugin_statuses {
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
            if !line.is_empty() {
                rows.push(line);
            }
        }

        // 7. Permission mode, plan, sandbox, code mode, goal, active skill profiles, vim/transcript/raw/stashed/parent
        rows.extend(self.mode_rows());
        rows
    }

    /// The prompt status/shortcut hint: transient hint, shell mode, interrupt hint or `? for shortcuts`.
    pub(super) fn footer_hint(&self) -> Line {
        if let Some((hint, _)) = &self.hint {
            return vec![span(hint, MUTED)];
        }
        if self.editor.text().starts_with('!') {
            return vec![span("! for shell mode", BASH_BORDER)];
        }
        if self.working.is_some() { vec![span("esc to interrupt", MUTED)] } else { vec![span("? for shortcuts", MUTED)] }
    }

    /// Mode indicators stacked one per row for the floating top-right column.
    pub(super) fn mode_rows(&self) -> Vec<Line> {
        let mut rows: Vec<Line> = Vec::new();
        match *self.plan.lock().unwrap() {
            Plan::Drafting => rows.push(vec![span("⏸ plan", PLAN_MODE)]),
            Plan::Ready(_) => rows.push(vec![span("⏸ plan ready", PLAN_MODE)]),
            Plan::Off => {}
        }
        let perm = match self.settings.permission_mode {
            Mode::Ask => span("permission: ask", MUTED),
            Mode::AcceptEdits => span("⏵⏵ accept edits", AUTO_ACCEPT),
            Mode::Auto => span("⏵⏵ auto", WARN),
            Mode::FullAccess => span("⏵⏵ full access", ERROR),
        };
        rows.push(vec![perm]);
        if self.settings.sandbox.enabled() {
            rows.push(vec![span(format!("sandbox {}", self.settings.sandbox.mode.label()), WARN)]);
        }
        if self.settings.code_mode {
            rows.push(vec![span("code mode", OK)]);
        }
        if let Some(goal) = self.goal.lock().unwrap().as_ref() {
            rows.push(vec![span(format!("goal {}", goal.status.as_str()), AUTO_ACCEPT)]);
        }
        let profiles: Vec<&str> = self.settings.active_profiles.iter().filter(|profile| self.settings.skill_profiles.contains_key(*profile)).map(String::as_str).collect();
        if !profiles.is_empty() {
            let label = if profiles.len() == 1 { "skill profile" } else { "skill profiles" };
            rows.push(vec![span(format!("{label}: {}", profiles.join(", ")), BG_PILL)]);
        }
        for line in &self.custom_status_lines {
            rows.push(vec![span(line.clone(), MUTED)]);
        }
        if self.settings.editor_mode == "vim" {
            rows.push(vec![span(if self.editor.vim_mode() == editor::VimMode::Normal { "-- NORMAL --" } else { "-- INSERT --" }, AUTO_ACCEPT)]);
        }
        if self.transcript_nav.active {
            rows.push(vec![span("transcript mode (hjkl · V · y · q)", AUTO_ACCEPT)]);
        }
        if self.raw_mode {
            rows.push(vec![span("raw (/raw to exit)", WARN)]);
        }
        if self.stashed_draft.is_some() {
            rows.push(vec![span("stashed draft (ctrl+s)", MUTED)]);
        }
        // StartSession's child; /back moves to the parent.
        if let Some(parent) = &self.started_by {
            rows.push(vec![span(format!("parent {parent}"), AUTO_ACCEPT)]);
        }
        rows
    }

    /// Single-line summary of the mode indicators (used in tests).
    #[cfg(test)]
    pub(super) fn modes(&self) -> Line {
        joined(self.mode_rows(), span(FOOTER_SEPARATOR, DIM))
    }
}

/// Complete inline shortcuts sheet shown below the prompt when `?` is pressed on an empty editor,
/// arranged in 3 columns like Claude Code (falling back to 2 or 1 column on narrower terminals).
pub(super) fn shortcuts_rows(width: usize) -> Vec<Line> {
    const OPT_ENTER: &str = if cfg!(target_os = "macos") { "opt+enter" } else { "alt+enter" };
    const OPT_UP: &str = if cfg!(target_os = "macos") { "opt+↑" } else { "alt+↑" };
    const OPT_DOWN: &str = if cfg!(target_os = "macos") { "opt+↓" } else { "alt+↓" };
    const OPT_T: &str = if cfg!(target_os = "macos") { "opt+t" } else { "alt+t" };
    const OPT_P: &str = if cfg!(target_os = "macos") { "opt+p" } else { "alt+p" };
    const OPT_SHIFT_P: &str = if cfg!(target_os = "macos") { "opt+shift+p" } else { "alt+shift+p" };
    const OPT_O: &str = if cfg!(target_os = "macos") { "opt+o" } else { "alt+o" };
    const UNDO: &str = if cfg!(target_os = "macos") { "cmd+z/ctrl+_" } else { "ctrl+_" };
    const COPY: &str = if cfg!(target_os = "macos") { "cmd+c" } else { "ctrl+c" };
    const WORD_DEL: &str = if cfg!(target_os = "macos") { "ctrl+w/opt+bs" } else { "ctrl+w/alt+bs" };
    const YANK: &str = if cfg!(target_os = "macos") { "ctrl+y/opt+y" } else { "ctrl+y/alt+y" };
    const WORKTREE: &str = if cfg!(target_os = "macos") { "cmd+shift+b" } else { "super+shift+b" };

    const ITEMS: [(&str, &str); 40] = [
        // Column 1: Prompt, commands & input
        ("!", "for shell mode"),
        ("/", "for commands & skills"),
        ("@", "for file paths"),
        ("/btw", "for side question"),
        ("enter", "send / steer / queue"),
        ("shift+enter", "new line (ctrl+j)"),
        (OPT_ENTER, "alt send / new line"),
        ("ctrl+enter", "send queued now"),
        ("tab", "complete / accept ghost"),
        ("↑/↓", "history & menu (ctrl+p/n)"),
        ("?", "toggle shortcuts"),
        ("ctrl+r", "search prompt history"),
        ("/voice", "enter stop · esc cancel"),
        ("/git", "enter diff · ←/→ fold · q"),
        // Column 2: Navigation, modes & stop
        ("esc", "interrupt / retract"),
        ("esc twice", "rewind prompt & files"),
        ("shift+tab", "cycle permission/plan"),
        (OPT_T, "cycle effort level"),
        (OPT_P, "open model picker"),
        (OPT_SHIFT_P, "cycle pinned models"),
        (OPT_O, "step speed (/fast)"),
        ("ctrl+o", "expand tools & thinking"),
        ("ctrl+t", "transcript nav (shift+↑)"),
        ("ctrl+b", "background running job"),
        (OPT_UP, "edit queued messages"),
        (OPT_DOWN, "jump to latest (pgup/dn)"),
        ("↓", "focus tasks / workflows"),
        // Column 3: Editing, clipboard & system
        (UNDO, "undo last edit"),
        ("ctrl+g", "edit in $EDITOR"),
        ("ctrl+s", "stash / restore draft"),
        ("ctrl+v", "paste images"),
        (COPY, "copy selection"),
        ("ctrl+c", "clear input (2x quit)"),
        ("ctrl+d", "quit (empty input)"),
        ("ctrl+z", "suspend to shell"),
        ("ctrl+a/e", "line start / end"),
        ("ctrl+u/k", "kill to start / end"),
        (WORD_DEL, "delete word back"),
        (YANK, "yank / cycle kill ring"),
        (WORKTREE, "branch / worktree (ctrl+l)"),
    ];

    let cols = if width >= 96 {
        3
    } else if width >= 64 {
        2
    } else {
        1
    };
    let rows_per_col = ITEMS.len().div_ceil(cols);
    let col_widths: Vec<usize> = (0..cols)
        .map(|c| {
            let start = c * rows_per_col;
            let end = (start + rows_per_col).min(ITEMS.len());
            ITEMS[start..end].iter().map(|(k, d)| render::width(k) + 1 + render::width(d)).max().unwrap_or(0)
        })
        .collect();

    let mut out = Vec::with_capacity(rows_per_col + 1);
    out.push(Vec::new());
    for r in 0..rows_per_col {
        let mut line = vec![span("  ", PLAIN)];
        for (c, &col_w) in col_widths.iter().enumerate() {
            let idx = c * rows_per_col + r;
            if idx >= ITEMS.len() {
                continue;
            }
            if c > 0 {
                line.push(span("   ", PLAIN));
            }
            let (key, desc) = ITEMS[idx];
            line.push(span(key, NOTICE_TEXT));
            line.push(span(format!(" {desc}"), MUTED));
            if c + 1 < cols {
                let used = render::width(key) + 1 + render::width(desc);
                line.push(span(" ".repeat(col_w.saturating_sub(used)), PLAIN));
            }
        }
        out.push(truncate(&line, width));
    }
    out
}

/// `rows` in a rounded border, every row padded to the widest so the floating corner covers text under it evenly.
pub(super) fn framed(rows: Vec<Line>, width: usize) -> Vec<Line> {
    // Two borders and a space on each side; whole "─" have to fill the rest, also where one takes two columns.
    let border = render::width("│");
    let inner = rows.iter().map(line_width).max().unwrap_or(0).next_multiple_of(border).min(width.saturating_sub(2 + 2 * border) / border * border);
    let rule = render::rule(inner + 2);
    let mut boxed = vec![vec![span(format!("╭{rule}╮"), PROMPT_BORDER)]];
    for row in rows {
        let row = truncate(&row, inner);
        let pad = " ".repeat(inner - line_width(&row));
        boxed.push([vec![span("│ ", PROMPT_BORDER)], row, vec![span(format!("{pad} "), PLAIN), span("│", PROMPT_BORDER)]].concat());
    }
    boxed.push(vec![span(format!("╰{rule}╯"), PROMPT_BORDER)]);
    boxed
}

pub(super) fn effort_glyph(level: &str) -> &'static str {
    match level {
        "off" | "minimal" | "low" => "○",
        "medium" => "◐",
        "high" => "●",
        "xhigh" => "◉",
        _ => "◈",
    }
}

pub(super) fn effort_style(level: &str) -> Style {
    let index = THINKING_LEVELS.iter().position(|l| *l == level).unwrap_or(0) as u32;
    let (darkest, last) = (0x76, THINKING_LEVELS.len() as u32 - 1);
    let gray = darkest + index * (0xff - darkest) / last;
    Style::rgb(gray * 0x010101)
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

/// Compact 2-line prompt box: editor `rows` directly on line 1, then a single indicator/shortcut row on line 2
/// combining `left` (shells/agents/sessions/viewing) and `right` (`? for shortcuts` / hint).
pub(super) fn prompt_box(rows: Vec<Line>, left: Line, right: Line, width: usize) -> Vec<Line> {
    let footer = if left.is_empty() {
        truncate(&[vec![span("  ", PLAIN)], right].concat(), width)
    } else if right.is_empty() || line_width(&left) + 2 + line_width(&right) + 2 > width {
        truncate(&left, width)
    } else {
        overlay_right(&left, [right, vec![span("  ", PLAIN)]].concat(), width)
    };
    let mut out = Vec::with_capacity(rows.len() + 1);
    out.extend(rows);
    out.push(footer);
    out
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

/// Single-line background indicators for line 2 under the prompt: shells, agents, sessions and scheduled pills
/// (each opening its `/tasks` tab), plus `viewing <label> · Esc back` when inspecting a subagent.
/// `focus` indexes the pills shown, walked to with ↓.
pub(super) fn background_line(shells: usize, agents: usize, sessions: usize, scheduled: usize, viewed: Option<&str>, focus: Option<usize>) -> Line {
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
    let mut row = Vec::new();
    if !counts.is_empty() {
        row.push(span("  ", PLAIN));
        for (index, count) in counts.into_iter().enumerate() {
            if index > 0 {
                row.push(span(" · ", DIM));
            }
            row.push(span(count, if focus == Some(index) { Style::fg(16).on(45) } else { BG_PILL }));
        }
        row.push(span(if focus.is_some() { " · Enter to view" } else { " · ↓ to view" }, DIM));
    }
    if let Some(label) = viewed {
        if row.is_empty() {
            row.push(span("  ", PLAIN));
        } else {
            row.push(span(" · ", DIM));
        }
        row.push(span("viewing ", MUTED));
        row.push(span(label, BRIGHT.bold()));
        row.push(span(" · Esc back", DIM));
    }
    row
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
        let (glyph, style, hint) = if focused { ("  ● ", PERMISSION.bold(), " · Enter to open · x to stop") } else { ("  ○ ", PLAIN, "") };
        rows.push(truncate(&vec![span(glyph, style), span(&run.name, style), span(format!("  {}{hint}", run.summary()), MUTED)], columns));
    }
    rows
}
