use super::*;

#[derive(Default)]
pub(super) struct Info {
    pub tab: usize,
    pub totals: Option<usage::Totals>,
    pub scroll: usize,
    pub period: usize,
    pub models: bool,
    pub focused: bool,
}

impl App {
    pub(super) fn info_key(&mut self, key: KeyEvent) {
        if key.code == KeyCode::Char('s') && key.modifiers.contains(KeyModifiers::CONTROL) {
            let Some(Panel::SettingsInfo(info)) = &self.panel else { return };
            let lines = self.settings_info(info, self.size.0.max(40), usize::MAX);
            let text = lines.iter().map(|line| text_in(line, 0, usize::MAX)).collect::<Vec<_>>().join("\n");
            self.copy_selection(&text);
            return;
        }
        let Some(Panel::SettingsInfo(info)) = &self.panel else { return };
        let max_scroll = if matches!(key.code, KeyCode::Down | KeyCode::PageDown | KeyCode::Up | KeyCode::PageUp) {
            self.settings_info(info, self.size.0, usize::MAX).len().saturating_sub(self.size.1)
        } else {
            usize::MAX
        };
        let Some(Panel::SettingsInfo(info)) = &mut self.panel else { return };
        info.scroll = info.scroll.min(max_scroll);
        let tab = info.tab;
        match key.code {
            KeyCode::Down if tab == 3 && !info.focused => info.focused = true,
            KeyCode::Up if info.focused && info.scroll == 0 => info.focused = false,
            KeyCode::Left | KeyCode::Right if info.focused => {
                info.models = !info.models;
                info.scroll = 0;
            }
            KeyCode::Char('r') if tab == 3 => {
                info.period = (info.period + 1) % 3;
                info.scroll = 0;
            }
            KeyCode::Char(c @ ('d' | 'w')) if tab == USAGE_TAB => {
                info.period = usize::from(c == 'w');
                info.scroll = 0;
            }
            KeyCode::Up | KeyCode::PageUp => info.scroll = info.scroll.saturating_sub(if key.code == KeyCode::Up { 1 } else { self.size.1.saturating_sub(7).max(1) }),
            KeyCode::Down | KeyCode::PageDown => {
                let step = if key.code == KeyCode::Down { 1 } else { self.size.1.saturating_sub(7).max(1) };
                info.scroll = (info.scroll + step).min(max_scroll);
            }
            _ => self.settings_tab_key(tab, key.code),
        }
    }

    pub(super) fn settings_info(&self, info: &Info, width: usize, height: usize) -> Vec<Line> {
        let mut lines = settings_header(info.tab, width);
        if info.focused {
            for span in lines.iter_mut().flatten().filter(|s| s.style.reverse) {
                span.style.fg = BRIGHT.fg;
            }
        }
        let mut body = Vec::new();
        let now = crate::process::now_ms();
        let room = width.saturating_sub(4);
        let mut hint = "←/→ switch · esc close";
        match info.tab {
            0 => body = self.status_rows(),
            USAGE_TAB => {
                body.extend(self.usage_limits(room, now));
                body.extend(usage_breakdown(info.totals.as_ref(), info.period, room));
                body.extend(self.session_summary());
                hint = "←/→ switch · d day · w week · esc close";
            }
            _ => {
                let active = Style { reverse: true, ..if info.focused { CLAUDE } else { BRIGHT }.bold() };
                body.extend([vec![span(" Overview ", if info.models { PLAIN } else { active }), span("  ", PLAIN), span(" Models ", if info.models { active } else { PLAIN })], vec![]]);
                if let Some(report) = &info.totals {
                    body.extend(stats(report, info, room, now));
                } else {
                    body.push(vec![span("Reading the session logs…", MUTED)]);
                }
                hint = if info.focused { "↑ tabs · ←/→ switch · r dates · ctrl+s copy · esc close" } else { "↓ navigate · ←/→ switch · r dates · esc close" };
            }
        }
        let footer = if render::width(hint) <= room { vec![vec![span(hint, MUTED)]] } else { list::hints(&hint.replace(" · ", "     "), room.max(1)) };
        let capacity = height.saturating_sub(lines.len() + footer.len() + 1).max(1);
        let first = info.scroll.min(body.len().saturating_sub(capacity));
        let hidden = body.len().saturating_sub(first + capacity);
        for mut line in body.into_iter().skip(first).take(capacity) {
            line.insert(0, span("  ", PLAIN));
            lines.push(truncate(&line, width));
        }
        lines.push(if hidden > 0 { vec![span(format!("  ↓ {hidden} more"), MUTED)] } else { vec![] });
        lines.extend(footer.into_iter().map(|mut line| {
            line.insert(0, span("  ", PLAIN));
            line
        }));
        lines
    }

    pub(super) fn usage_limits(&self, room: usize, now: u64) -> Vec<Line> {
        let mut body = Vec::new();
        let accounts: Vec<_> = self.client.accounts().into_iter().filter(|a| a.oauth && crate::api::accounts::reports_usage(&a.provider)).collect();
        if !accounts.is_empty() {
            body.extend(limits_body(&accounts, room, now).into_iter().skip(1));
            body.push(vec![]);
        }
        body
    }

    pub(super) fn session_summary(&self) -> Vec<Line> {
        let mut body = Vec::new();
        body.push(vec![span("Session", BRIGHT.bold())]);
        let mut sum = Usage::default();
        for m in &self.session_usage {
            sum.add(m.usage());
        }
        let cost = usage::total_cost(&self.session_usage, &self.client.catalog()).map_or("unavailable".into(), usage::dollars);
        for (key, value) in [
            ("WebSearch", self.searches.status()),
            ("Estimated cost", cost),
            ("Time on tasks", duration(self.spent.time)),
            ("Input / output", format!("{} / {}", tokens(sum.input), tokens(sum.output))),
            ("Cache read / write", format!("{} / {}", tokens(sum.cache_read), tokens(sum.cache_write))),
        ] {
            body.push(vec![span(format!("{key:<22}"), BRIGHT.bold()), span(value, PLAIN)]);
        }
        body
    }

    /// One row for each `MEMORY.md` the model gets, in the warning color when part of it is left out.
    fn memory_rows(&self) -> Vec<Line> {
        let row = |key: &str, text: String, style| vec![span(format!("{key:<19}"), MUTED), span(text, style)];
        let indexes = self.memory_indexes.lock().unwrap();
        match indexes.as_deref() {
            _ if !self.settings.memory_mode => vec![row("Memory:", "Off".into(), BRIGHT)],
            None => vec![row("Memory:", "Not loaded yet".into(), BRIGHT)],
            Some([]) => vec![row("Memory:", "No MEMORY.md".into(), BRIGHT)],
            Some(indexes) => (indexes.iter().enumerate())
                .map(|(i, index)| row(if i == 0 { "Memory:" } else { "" }, format!("{} · {}", index.path, index.summary()), if index.truncated() { WARN } else { BRIGHT }))
                .collect(),
        }
    }

    pub(super) fn status_rows(&self) -> Vec<Line> {
        let mut rows = Vec::new();
        let mut field = |key: &str, value: String| rows.push(vec![span(format!("{key:<19}"), MUTED), span(value, BRIGHT)]);
        field("Version:", env!("CARGO_PKG_VERSION").into());
        field("Session name:", self.title.trim_start_matches("\x1b]0;").trim_end_matches('\x07').to_string());
        field("Session ID:", self.session_id.clone());
        field("Peer address:", crate::serve::socket(&self.home, std::process::id()).display().to_string());
        field("cwd:", self.cwd.display().to_string());
        if let Some(branch) = &self.git.branch {
            field("Git branch:", branch.clone());
        }
        if let Some(model) = self.model() {
            field("Provider:", model.provider.clone());
            if let Some((name, _)) = self.client.account(&model.provider) {
                field("Account:", name);
            }
        }
        field("Model:", self.settings.model.clone());
        field("Effort:", self.efforts().current.into());
        field("Speed:", self.settings.speed.clone());
        field("Permissions:", self.settings.permission_mode.label().into());
        let window = self.context_window();
        field("Context:", format!("{} of {} ({}%)", tokens(self.context_tokens), tokens(window), (self.context_tokens * 100).checked_div(window).unwrap_or(0)));
        field("Update channel:", self.settings.update_channel.clone());
        let mut sources = vec![];
        if settings::path(&self.home).is_file() {
            sources.push("User settings");
        }
        let global = self.home.join(".agents");
        let global = crate::process::canonicalize(&global).unwrap_or(global);
        let dirs = agent::prompt::project_agents_dirs(&self.cwd, self.settings.trusts(&self.cwd));
        for (file, label) in [("settings.json", "Shared project settings"), ("settings.local.json", "Local project settings")] {
            if dirs.iter().any(|d| *d != global && d.join(file).is_file()) {
                sources.push(label);
            }
        }
        field("Setting sources:", if sources.is_empty() { "Defaults".into() } else { sources.join(", ") });
        rows.extend(self.memory_rows());
        let (servers, _) = self.mcp.list();
        let ready = servers.iter().filter(|s| matches!(s.status, crate::mcp::Status::Ready { .. })).count();
        let idle = servers.iter().filter(|s| matches!(s.status, crate::mcp::Status::Idle { .. })).count();
        let off = servers.iter().filter(|s| matches!(s.status, crate::mcp::Status::Off)).count();
        let mut line = vec![span("MCP servers:       ", MUTED), span(format!("{ready} connected"), OK)];
        if idle > 0 {
            line.push(span(format!(", {idle} start on first use"), MUTED));
        }
        if servers.len() > ready + idle + off {
            line.push(span(format!(", {} pending or failed", servers.len() - ready - idle - off), WARN));
        }
        if off > 0 {
            line.push(span(format!(", {off} off"), MUTED));
        }
        line.push(span(" · /mcp", MUTED));
        rows.push(line);
        rows
    }
}

pub(super) fn usage_breakdown(report: Option<&usage::Totals>, period: usize, room: usize) -> Vec<Line> {
    let mut body = Vec::new();
    if let Some(report) = report {
        body.push(vec![span("What’s contributing to your usage?", BRIGHT.bold())]);
        body.push(vec![span(if period == 0 { "Last 24 hours · local sessions" } else { "Last 7 days · local sessions" }, MUTED)]);
        body.push(vec![]);
        if let Some(summary) = report.timing[period + 1].summary() {
            body.extend(wrap(&[span(summary, MUTED)], room, &vec![]));
        }
        let mut models: Vec<_> = report.scopes[period + 1].iter().map(|m| (&m.model, m.usage().context_tokens())).collect();
        models.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        let total = models.iter().map(|(_, n)| n).sum::<u64>();
        if total == 0 {
            body.push(vec![span("No usage recorded yet.", MUTED)]);
        }
        for (name, n) in models {
            body.push(vec![span(format!("{:>5.1}%  ", 100. * n as f64 / total.max(1) as f64), BRIGHT.bold()), span(name, PLAIN), span(format!(" · {} tokens", tokens(n)), MUTED)]);
        }
        body.push(vec![]);
    } else {
        body.push(vec![span("Reading the session logs…", MUTED)]);
    }
    body
}

pub(super) fn stats(report: &usage::Totals, info: &Info, width: usize, now: u64) -> Vec<Line> {
    let period = &report.periods[info.period];
    let mut models: Vec<_> = period.models.iter().collect();
    models.sort_by_key(|(_, usage)| std::cmp::Reverse(usage.context_tokens()));
    let mut sum = Usage::default();
    for (_, u) in &models {
        sum.add(**u);
    }
    let total = sum.context_tokens();
    let mut rows = Vec::new();
    if info.models {
        if let Some((&start, _)) = period.daily.first_key_value() {
            let mut title = vec![span("Tokens per day", BRIGHT.bold())];
            if models.len() > 6 {
                title.push(span(" · top 6 models", MUTED));
            }
            rows.push(title);
            let series = models.iter().take(6).map(|(name, _)| (*name).clone()).collect();
            let mut labels = Vec::new();
            let mut values = Vec::new();
            for (noon, _) in last_days(&report.days, 366, now) {
                let day = usage::local_day(noon);
                if day < start {
                    continue;
                }
                labels.push(format!("{:02}/{:02}", day / 100 % 100, day % 100));
                values.push(models.iter().take(6).map(|(name, _)| period.daily.get(&day).and_then(|m| m.get(*name)).copied().unwrap_or(0) as f64).collect());
            }
            if !labels.is_empty() && width >= 24 {
                rows.extend(ui_block::line(&ui_block::Table { series, labels, values }, width.saturating_sub(4).min(84)));
            }
        }
    } else {
        rows.extend(activity_grid(&report.days, width, now));
    }
    rows.push(vec![]);
    let mut ranges = vec![];
    for (i, label) in ["All time", "Last 7 days", "Last 30 days"].iter().enumerate() {
        if i > 0 {
            ranges.push(span(" · ", MUTED));
        }
        ranges.push(span(*label, if info.period == i { BRIGHT.bold() } else { MUTED }));
    }
    rows.extend(wrap(&ranges, width, &vec![]));
    rows.push(vec![]);
    if let Some(summary) = period.timing.summary() {
        rows.extend(wrap(&[span(summary, MUTED)], width, &vec![]));
    }
    if models.is_empty() {
        rows.push(vec![span("No usage recorded yet.", MUTED)]);
        return rows;
    }
    let mut pair = |left: Line, right: Line| {
        let column = (width / 2).min(42);
        if info.models && width >= 80 {
            let left = truncate(&left, column - 2);
            let pad = column - line_width(&left);
            rows.push([left, vec![span(" ".repeat(pad), PLAIN)], truncate(&right, width - column)].concat());
        } else if line_width(&left) + 2 <= column && line_width(&right) + column <= width {
            let pad = column - line_width(&left);
            rows.push([left, vec![span(" ".repeat(pad), PLAIN)], right].concat());
        } else {
            rows.push(left);
            if !right.is_empty() {
                rows.push(right);
            }
        }
    };
    if info.models {
        let card = |(name, u): (&String, &Usage)| {
            [
                vec![span(format!("● {name} "), BRIGHT.bold()), span(format!("({:.1}%)", 100. * u.context_tokens() as f64 / total.max(1) as f64), MUTED)],
                vec![span(format!("  In {} · Out {}", tokens(u.input), tokens(u.output)), MUTED)],
                vec![span(format!("  Cache {} read · {} write", tokens(u.cache_read), tokens(u.cache_write)), MUTED)],
            ]
        };
        for group in models.chunks(if width >= 80 { 2 } else { 1 }) {
            let right = group.get(1).copied().map(card).unwrap_or_default();
            for (a, b) in card(group[0]).into_iter().zip(right) {
                pair(a, b);
            }
        }
    } else {
        let days: usage::Days = period.daily.keys().map(|d| (*d, report.days[d])).collect();
        let (current, longest) = streaks(&days, now);
        let peak = days.iter().max_by_key(|(day, n)| (**n, **day)).map(|(day, _)| format!("{} {}", MONTHS[(day / 100 % 100 - 1) as usize], day % 100)).unwrap_or_default();
        let field = |key: &str, value: String| vec![span(format!("{key}: "), MUTED), span(value, BRIGHT)];
        pair(field("Favorite model", models[0].0.clone()), field("Total tokens", tokens(total)));
        pair(field("Sessions", period.sessions.to_string()), field("Longest session span", duration(Duration::from_millis(period.longest_ms))));
        pair(field("Active days", days.len().to_string()), field("Longest streak", format!("{longest} days")));
        pair(field("Most active day", peak), field("Current streak", format!("{current} days")));
        rows.extend(wrap(
            &[span(format!("Input {} · Output {} · Cache read {} · Cache write {}", tokens(sum.input), tokens(sum.output), tokens(sum.cache_read), tokens(sum.cache_write)), MUTED)],
            width,
            &vec![],
        ));
    }
    rows
}
