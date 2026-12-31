use super::*;
use unicode_segmentation::UnicodeSegmentation;

/// Which vertical zone of `/config` currently holds keyboard focus.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub(super) enum SettingsFocus {
    Tabs,
    Search,
    #[default]
    List,
}

/// One row of the settings panel.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Setting {
    Model,
    Thinking,
    PermissionMode,
    AutoCompact,
    PrecomputeCompaction,
    CompactionReserve,
    KeepRecent,
    ExpandTools,
    ExpandThinking,
    Condense,
    SwitchAt,
    DefaultAccount,
    WhenAllOverLimit,
    FallbackModel,
    ContextWindow,
    Ponytail,
    Caveman,
    Rtk,
    Blood,
    CodeMode,
    MemoryMode,
    ContextSource,
    HeadroomProxy,
    SubagentEffort,
    Notifications,
    ScrollLines,
    CopyOnSelect,
    AutoUpdate,
    UpdateChannel,
    MenuRows,
    PruneSessions,
    UnloadIdle,
    ProviderOrder,
    ConflictPriority,
    Speed,
    CacheTtl,
    ReviewerModel,
    SubagentModel,
    FooterCost,
    FooterAccount,
    ProgressBar,
    HeadroomUrl,
    HeadroomToken,
    MidTurn,
    WorkingAnimation,
    ReduceMotion,
    Theme,
    SyntaxTheme,
    DimBehindDialogs,
    GroupTools,
    ShowHiddenCharacters,
    MessageThreads,
    SmallModel,
    OutputStyle,
    MaxSubagents,
    MaxSessions,
    VoiceModel,
    VoiceLanguage,
}

impl Setting {
    pub(super) fn name(self) -> &'static str {
        match self {
            Setting::Model => "Model",
            Setting::Thinking => "Thinking level",
            Setting::PermissionMode => "Permission mode",
            Setting::AutoCompact => "Auto-compact",
            Setting::PrecomputeCompaction => "Compact in background",
            Setting::CompactionReserve => "Compaction reserve",
            Setting::KeepRecent => "Keep recent context",
            Setting::ExpandTools => "Expand tool output",
            Setting::ExpandThinking => "Thinking on Ctrl+O",
            Setting::Condense => "Clear old tool output",
            Setting::SwitchAt => "Switch account at",
            Setting::DefaultAccount => "Default account",
            Setting::WhenAllOverLimit => "When all over limit",
            Setting::FallbackModel => "Fallback model",
            Setting::ContextWindow => "Context window",
            Setting::Ponytail => "Ponytail",
            Setting::Caveman => "Caveman",
            Setting::Rtk => "rtk",
            Setting::Blood => "Blood tools",
            Setting::CodeMode => "Code mode (experimental)",
            Setting::MemoryMode => "Memory mode",
            Setting::ContextSource => "Skills, instructions & memory source",
            Setting::HeadroomProxy => "Headroom proxy",
            Setting::SubagentEffort => "Subagent effort",
            Setting::Notifications => "Notifications",
            Setting::ScrollLines => "Scroll lines",
            Setting::CopyOnSelect => "Copy on select",
            Setting::AutoUpdate => "Auto-update",
            Setting::UpdateChannel => "Update channel",
            Setting::MenuRows => "Menu rows",
            Setting::PruneSessions => "Auto prune sessions",
            Setting::UnloadIdle => "Unload idle sessions after",
            Setting::ProviderOrder => "Provider order",
            Setting::ConflictPriority => "Name conflicts prefer",
            Setting::Speed => "Speed",
            Setting::CacheTtl => "Prompt cache TTL",
            Setting::ReviewerModel => "Reviewer model",
            Setting::SubagentModel => "Subagent model",
            Setting::FooterCost => "Cost in corner",
            Setting::FooterAccount => "Account in corner",
            Setting::ProgressBar => "Progress bar",
            Setting::HeadroomUrl => "Headroom URL",
            Setting::HeadroomToken => "Headroom token",
            Setting::MidTurn => "Messages while working",
            Setting::WorkingAnimation => "Working animation",
            Setting::ReduceMotion => "Reduce motion",
            Setting::Theme => "Theme",
            Setting::SyntaxTheme => "Syntax theme",
            Setting::DimBehindDialogs => "Dim behind dialogs",
            Setting::GroupTools => "Group tool calls",
            Setting::ShowHiddenCharacters => "Show hidden characters",
            Setting::MessageThreads => "Message threads",
            Setting::SmallModel => "Small model",
            Setting::OutputStyle => "Output style",
            Setting::MaxSubagents => "Max subagents",
            Setting::MaxSessions => "Max sessions",
            Setting::VoiceModel => "Voice model",
            Setting::VoiceLanguage => "Voice language",
        }
    }
}

const SETTINGS_TABS: [&str; 5] = ["Status", "Config", "Usage", "Stats", "Skill Profiles"];
pub(super) const CONFIG_TAB: usize = 1;
pub(super) const USAGE_TAB: usize = 2;
const PROFILES_TAB: usize = 4;
pub(super) const CONFIG_ROWS: &[Setting] = {
    use Setting::*;
    &[
        AutoCompact,
        Model,
        Thinking,
        PermissionMode,
        Theme,
        OutputStyle,
        Notifications,
        SyntaxTheme,
        DimBehindDialogs,
        ContextWindow,
        PrecomputeCompaction,
        CompactionReserve,
        KeepRecent,
        Condense,
        CacheTtl,
        MessageThreads,
        Speed,
        SubagentEffort,
        SubagentModel,
        MaxSubagents,
        MaxSessions,
        ReviewerModel,
        SmallModel,
        DefaultAccount,
        SwitchAt,
        WhenAllOverLimit,
        FallbackModel,
        ProviderOrder,
        Ponytail,
        Caveman,
        Rtk,
        Blood,
        CodeMode,
        MemoryMode,
        ContextSource,
        HeadroomProxy,
        HeadroomUrl,
        HeadroomToken,
        ConflictPriority,
        ExpandTools,
        ExpandThinking,
        GroupTools,
        ShowHiddenCharacters,
        FooterCost,
        FooterAccount,
        ProgressBar,
        ScrollLines,
        MenuRows,
        CopyOnSelect,
        AutoUpdate,
        UpdateChannel,
        PruneSessions,
        UnloadIdle,
        MidTurn,
        WorkingAnimation,
        ReduceMotion,
        VoiceModel,
        VoiceLanguage,
    ]
};
pub(super) const PROVIDER_LISTS: [&[&str]; 2] = [&models::PROVIDERS, &crate::tools::web::SEARCH_PROVIDERS];
// The steps of Claude Code's window slider.
pub(super) const CONTEXT_WINDOWS: [Option<u64>; 11] =
    [None, Some(100_000), Some(200_000), Some(300_000), Some(400_000), Some(500_000), Some(600_000), Some(700_000), Some(800_000), Some(900_000), Some(1_000_000)];
pub(super) const RESERVE_TOKENS: [u64; 5] = [16_384, 32_768, 65_536, 100_000, 150_000];
pub(super) const KEEP_RECENT_TOKENS: [u64; 4] = [10_000, 20_000, 40_000, 80_000];
// 0 = never switch accounts.
pub(super) const SWITCH_AT_PERCENT: [u64; 6] = [70, 80, 90, 95, 100, 0];
// None = unlimited.
pub(super) const MAX_SUBAGENTS: [Option<usize>; 5] = [None, Some(8), Some(16), Some(32), Some(64)];
pub(super) const MAX_SESSIONS: [Option<usize>; 5] = [None, Some(2), Some(4), Some(8), Some(16)];

type ApplySettingChoice = Box<dyn FnOnce(&mut App, usize)>;

/// The displayed options and their typed values stay together until the picker closes.
pub(super) struct SettingOptions {
    rows: Vec<list::Row>,
    current: Option<usize>,
    apply: ApplySettingChoice,
}

impl SettingOptions {
    fn new<T: Copy + 'static, V: PartialEq<T>, L: ToString>(values: Vec<T>, current: &V, label: impl Fn(T) -> L, save: impl FnOnce(&mut App, T) + 'static) -> Self {
        let current = values.iter().position(|v| current == v);
        let rows = values.iter().enumerate().map(|(i, &v)| list::Row { left: label(v).to_string(), right: if Some(i) == current { vec![span("✓", OK)] } else { vec![] } }).collect();
        Self { rows, current, apply: Box::new(move |app, index| save(app, values[index])) }
    }

    fn field<T: Copy + 'static, V: From<T> + PartialEq<T> + 'static, L: ToString>(settings: &mut Settings, values: &[T], label: impl Fn(T) -> L, field: fn(&mut Settings) -> &mut V) -> Self {
        Self::new(values.to_vec(), field(settings), label, move |app, value| app.update_settings(|s| *field(s) = value.into()))
    }

    pub(super) fn render(&self, row: Setting, index: usize, width: usize, height: usize) -> Vec<Line> {
        let title = if row == Setting::DefaultAccount { "Default account · one per provider".into() } else { row.name().into() };
        list::List { title, tabs: &[], tab: 0, search: None, rows: &self.rows, selected: index, empty: "", hint: "↑↓ navigate     enter select     esc back" }
            .render(width, PANEL_ROWS.min(height.saturating_sub(8)).max(1))
    }
}

impl App {
    pub(super) fn open_settings_tab(&mut self, tab: usize) {
        if matches!(tab, USAGE_TAB | 3)
            && let Some(Panel::SettingsInfo(info)) = &mut self.panel
            && matches!(info.tab, USAGE_TAB | 3)
        {
            *info = settings_info::Info { tab, totals: info.totals.take(), ..Default::default() };
            if tab == USAGE_TAB {
                self.refresh_usage_in_background();
            }
            return;
        }
        self.panel = Some(match tab {
            CONFIG_TAB => Panel::Settings { row: CONFIG_ROWS[0], query: None, focus: SettingsFocus::List },
            PROFILES_TAB => Panel::Profiles { index: 0, naming: None, confirm: false },
            _ => Panel::SettingsInfo(settings_info::Info { tab, ..Default::default() }),
        });
        match tab {
            USAGE_TAB => {
                self.refresh_usage_in_background();
                self.read_usage_totals_in_background();
            }
            3 => self.read_usage_totals_in_background(),
            _ => {}
        }
    }

    pub(super) fn settings_tab_key(&mut self, tab: usize, code: KeyCode) {
        let n = SETTINGS_TABS.len();
        match code {
            KeyCode::Tab | KeyCode::Right => self.open_settings_tab((tab + 1) % n),
            KeyCode::BackTab | KeyCode::Left => self.open_settings_tab((tab + n - 1) % n),
            _ => {}
        }
    }

    pub(super) fn settings_key(&mut self, key: KeyEvent) {
        let Some(Panel::Settings { row, query, focus }) = self.panel.as_mut() else { return };
        let rows = matching_settings(&query.as_ref().map_or_else(String::new, Editor::text));
        let index = rows.iter().position(|v| v == row);
        match *focus {
            SettingsFocus::Tabs => match key.code {
                KeyCode::Esc => self.panel = None,
                KeyCode::Down => *focus = SettingsFocus::Search,
                KeyCode::Left | KeyCode::Right | KeyCode::Tab | KeyCode::BackTab => self.settings_tab_key(CONFIG_TAB, key.code),
                KeyCode::Char('/') => {
                    *focus = SettingsFocus::Search;
                    query.get_or_insert_with(Editor::new);
                }
                KeyCode::Char(_) => {
                    *focus = SettingsFocus::Search;
                    let input = query.get_or_insert_with(Editor::new);
                    if input.edit_key(key)
                        && let Some(&first) = matching_settings(&input.text()).first()
                    {
                        *row = first;
                    }
                }
                _ => {}
            },
            SettingsFocus::Search => match key.code {
                KeyCode::Esc if query.as_ref().is_some_and(|q| !q.is_empty()) => {
                    *query = None;
                    *focus = SettingsFocus::List;
                }
                KeyCode::Esc => self.panel = None,
                KeyCode::Up => *focus = SettingsFocus::Tabs,
                KeyCode::Down if !rows.is_empty() => {
                    if query.as_ref().is_some_and(Editor::is_empty) {
                        *query = None;
                    }
                    *focus = SettingsFocus::List;
                    if index.is_none() {
                        *row = rows[0];
                    }
                }
                KeyCode::Tab | KeyCode::BackTab => self.settings_tab_key(CONFIG_TAB, key.code),
                KeyCode::Enter if *row == Setting::ProviderOrder && index.is_some() => self.panel = Some(Panel::ProviderOrder { tab: 0, index: 0 }),
                KeyCode::Enter if index.is_some() => {
                    let row = *row;
                    if let Some(options) = self.setting_options(row) {
                        let Some(Panel::Settings { query, focus, .. }) = self.panel.take() else { unreachable!() };
                        self.panel = Some(Panel::SettingChoices { row, index: options.current.unwrap_or(0), options, query, focus });
                    } else {
                        self.change_setting(row, true);
                    }
                }
                _ => {
                    let input = query.get_or_insert_with(Editor::new);
                    if input.edit_key(key)
                        && let Some(&first) = matching_settings(&input.text()).first()
                    {
                        *row = first;
                    }
                }
            },
            SettingsFocus::List => match key.code {
                KeyCode::Esc if query.is_some() => *query = None,
                KeyCode::Esc => self.panel = None,
                KeyCode::Up if index.unwrap_or(0) == 0 => *focus = SettingsFocus::Search,
                KeyCode::Up | KeyCode::Down | KeyCode::PageUp | KeyCode::PageDown if !rows.is_empty() => {
                    let step = if matches!(key.code, KeyCode::PageUp | KeyCode::PageDown) { self.size.1.saturating_sub(11).max(1) } else { 1 };
                    let i = index.unwrap_or(0);
                    *row = rows[if matches!(key.code, KeyCode::Up | KeyCode::PageUp) { i.saturating_sub(step) } else { (i + step).min(rows.len() - 1) }];
                }
                KeyCode::Home if !rows.is_empty() => *row = rows[0],
                KeyCode::End if !rows.is_empty() => *row = *rows.last().unwrap(),
                KeyCode::Left | KeyCode::Right | KeyCode::Tab | KeyCode::BackTab => self.settings_tab_key(CONFIG_TAB, key.code),
                KeyCode::Char('/') => {
                    *focus = SettingsFocus::Search;
                    query.get_or_insert_with(Editor::new);
                }
                KeyCode::Enter if *row == Setting::ProviderOrder && index.is_some() => self.panel = Some(Panel::ProviderOrder { tab: 0, index: 0 }),
                KeyCode::Enter | KeyCode::Char(' ') if index.is_some() => {
                    let row = *row;
                    if key.code == KeyCode::Enter
                        && let Some(options) = self.setting_options(row)
                    {
                        let Some(Panel::Settings { query, focus, .. }) = self.panel.take() else { unreachable!() };
                        self.panel = Some(Panel::SettingChoices { row, index: options.current.unwrap_or(0), options, query, focus });
                    } else {
                        self.change_setting(row, true);
                    }
                }
                KeyCode::Char(_) => {
                    *focus = SettingsFocus::Search;
                    let input = query.get_or_insert_with(Editor::new);
                    if input.edit_key(key)
                        && let Some(&first) = matching_settings(&input.text()).first()
                    {
                        *row = first;
                    }
                }
                _ => {}
            },
        }
    }

    pub(super) fn settings_panel(&self, row: Setting, query: Option<&Editor>, focus: SettingsFocus, width: usize, height: usize) -> Vec<Line> {
        let rows = matching_settings(&query.map_or_else(String::new, Editor::text));
        let selected = rows.iter().position(|r| *r == row).unwrap_or(0);
        let mut lines = settings_header(CONFIG_TAB, width);
        if focus != SettingsFocus::Tabs {
            for piece in lines.iter_mut().flatten().filter(|s| s.style.reverse) {
                piece.style.fg = BRIGHT.fg;
            }
        }
        let accent = Style::rgb(0x9caaff).bold();
        let search = match (focus == SettingsFocus::Search, query) {
            (true, Some(input)) if !input.is_empty() => {
                let field = input.field(None);
                let before = input.before_cursor();
                let mut start = before.len();
                let mut room = width.saturating_sub(6);
                for (i, grapheme) in before.grapheme_indices(true).rev() {
                    let Some(left) = room.checked_sub(render::width(grapheme)) else { break };
                    room = left;
                    start = i;
                }
                vec![span("  ⌕ ", accent), span(&field[start..], BRIGHT)]
            }
            (true, _) => vec![span("  ⌕ ", accent), span(format!("{}{}", render::CURSOR, "Search settings…"), MUTED)],
            (false, Some(input)) if !input.is_empty() => vec![span("  ⌕ ", MUTED), span(input.text(), MUTED)],
            (false, _) => vec![span("  ⌕ Search settings…", MUTED)],
        };
        lines.extend([truncate(&search, width), vec![]]);
        let has_query = query.is_some_and(|q| !q.is_empty());
        let hint = match focus {
            SettingsFocus::Tabs => {
                if width >= 54 {
                    "  ←→ tabs · ↓ search · esc close".into()
                } else {
                    "  ←→ tabs · ↓ · esc close".into()
                }
            }
            SettingsFocus::Search => {
                let esc = if has_query { "esc back" } else { "esc close" };
                if width >= 72 {
                    format!("  ↑ tabs · ↓ settings · enter change · {esc}")
                } else if width >= 38 {
                    format!("  enter change · {esc}")
                } else {
                    format!("enter change · {esc}")
                }
            }
            SettingsFocus::List => {
                let action = if has_query { "enter change · esc back" } else { "enter edit · / search · esc close" };
                if width >= 72 {
                    format!("  ↑↓ navigate · ←→ tabs · {action}")
                } else if width >= 40 && !has_query {
                    "  ↑↓ rows · ←→ tabs · enter · esc close".into()
                } else if width >= 38 {
                    format!("  {action}")
                } else if has_query {
                    "enter change · esc back".into()
                } else {
                    "/ search · esc close".into()
                }
            }
        };
        let capacity = height.saturating_sub(lines.len() + 5).max(1);
        let first = selected.saturating_sub(capacity / 2).min(rows.len().saturating_sub(capacity));
        let end = (first + capacity).min(rows.len());
        if first > 0 {
            lines.push(vec![span(format!("    ↑ {first} more"), MUTED)]);
        }
        if rows.is_empty() {
            lines.push(vec![span("    No matching settings.", MUTED)]);
        }
        let split = (width / 2).min(54);
        let list_active = focus == SettingsFocus::List || (focus == SettingsFocus::Search && has_query);
        for &setting in &rows[first..end] {
            let active = setting == row;
            let mut line = vec![if active { span("  → ", if list_active { OK } else { MUTED }) } else { span("    ", PLAIN) }];
            let label_style = if active && list_active { BRIGHT.bold() } else { PLAIN };
            line.extend(truncate(&vec![span(setting.name(), label_style)], split.saturating_sub(5)));
            line.push(span(" ".repeat(split.saturating_sub(line_width(&line))), PLAIN));
            line.extend(self.setting_value(setting));
            lines.push(truncate(&line, width));
        }
        if end < rows.len() {
            lines.push(vec![span(format!("    ↓ {} more", rows.len() - end), MUTED)]);
        }
        lines.extend([vec![], truncate(&vec![span(hint, MUTED.italic())], width)]);
        lines
    }

    fn setting_options(&mut self, row: Setting) -> Option<SettingOptions> {
        use Setting::*;
        let s = &mut self.settings;
        Some(match row {
            Thinking => {
                let efforts = self.efforts();
                SettingOptions::new(efforts.levels, &efforts.current, |v| v, |app, value| app.pick_effort(value, false, None))
            }
            PermissionMode => SettingOptions::field(s, &MODES, |v| v.label(), |s| &mut s.permission_mode),
            CompactionReserve => SettingOptions::field(s, &RESERVE_TOKENS, tokens, |s| &mut s.reserve_tokens),
            KeepRecent => SettingOptions::field(s, &KEEP_RECENT_TOKENS, tokens, |s| &mut s.keep_recent_tokens),
            SwitchAt => SettingOptions::field(s, &SWITCH_AT_PERCENT, switch_label, |s| &mut s.switch_at_percent),
            WhenAllOverLimit => SettingOptions::field(s, &Policy::ALL, |v| v.label(), |s| &mut s.when_all_over_limit),
            Ponytail => SettingOptions::field(s, &PONYTAIL_LEVELS, |v| v, |s| &mut s.ponytail),
            Caveman => SettingOptions::field(s, &CAVEMAN_LEVELS, |v| v, |s| &mut s.caveman),
            ContextSource => SettingOptions::field(s, &settings::ContextSource::ALL, |v| v.label(), |s| &mut s.context_source),
            SubagentEffort => SettingOptions::field(s, &THINKING_LEVELS, |v| v, |s| &mut s.subagent_effort),
            ScrollLines => SettingOptions::field(s, &SCROLL_LINES, |v| v, |s| &mut s.scroll_lines),
            UpdateChannel => SettingOptions::field(s, &crate::update::CHANNELS, |v| v, |s| &mut s.update_channel),
            MenuRows => SettingOptions::field(s, &MENU_ROWS, |v| v, |s| &mut s.menu_rows),
            PruneSessions => SettingOptions::field(s, &PRUNE_SESSIONS, |v| v, |s| &mut s.prune_sessions),
            UnloadIdle => SettingOptions::field(s, &unload_steps(s.unload_idle_sessions_after_minutes), unload_label, |s| &mut s.unload_idle_sessions_after_minutes),
            ProviderOrder => SettingOptions::field(s, &PROVIDER_SORTS, |v| v, |s| &mut s.provider_sort),
            ConflictPriority => SettingOptions::field(s, &CONFLICT_PRIORITIES, |v| v, |s| &mut s.conflict_priority),
            Speed => SettingOptions::field(s, &SPEEDS, |v| v, |s| &mut s.speed),
            CacheTtl => SettingOptions::field(s, &CACHE_TTLS, |v| v, |s| &mut s.cache_ttl),
            MidTurn => SettingOptions::field(s, &MID_TURN, |v| v, |s| &mut s.mid_turn),
            WorkingAnimation => SettingOptions::field(s, &WORKING_ANIMATIONS, |v| v, |s| &mut s.working_animation),
            ReduceMotion => SettingOptions::field(s, &settings::REDUCE_MOTION, |v| v, |s| &mut s.reduce_motion),
            Theme => SettingOptions::field(s, &settings::THEMES, |v| v, |s| &mut s.theme),
            SyntaxTheme => SettingOptions::field(s, &settings::SYNTAX_THEMES, |v| v, |s| &mut s.syntax_theme),
            GroupTools => SettingOptions::field(s, &GROUP_TOOLS, |v| v, |s| &mut s.group_tools),
            OutputStyle => SettingOptions::field(s, &OUTPUT_STYLES, |v| v, |s| &mut s.output_style),
            MaxSubagents => SettingOptions::field(s, &MAX_SUBAGENTS, limit_label, |s| &mut s.max_subagents),
            MaxSessions => SettingOptions::field(s, &MAX_SESSIONS, limit_label, |s| &mut s.max_sessions),
            VoiceLanguage => SettingOptions::field(s, &voice_models::VOICE_LANGUAGES, |v| v, |s| &mut s.voice_language),
            DefaultAccount => {
                let accounts = self.client.accounts();
                if accounts.is_empty() {
                    return None;
                }
                let rows = accounts.iter().map(|a| list::Row { left: format!("{} · {}", a.provider, a.name), right: if a.pinned { vec![span("✓", OK)] } else { vec![] } }).collect();
                // No current: picking the session's pinned account must still save it.
                SettingOptions { rows, current: None, apply: Box::new(move |app, index| app.save_default_account(&accounts[index].provider, &accounts[index].name)) }
            }
            _ => return None,
        })
    }

    /// Saves the account even when /account or --resume already picked it for this session only.
    fn save_default_account(&mut self, provider: &str, name: &str) {
        let mut before = self.apply_settings(|s| {
            s.default_accounts.insert(provider.into(), name.into());
        });
        before.default_accounts.remove(provider);
        if let Err(error) = settings::save_change(&self.home, &before, &self.settings) {
            self.push(Item::Error(error));
        }
    }

    pub(super) fn setting_choices_key(&mut self, code: KeyCode) {
        let Some(Panel::SettingChoices { options, index, .. }) = self.panel.as_mut() else { return };
        let last = options.rows.len() - 1;
        match code {
            KeyCode::Up => *index = index.saturating_sub(1),
            KeyCode::Down => *index = (*index + 1).min(last),
            KeyCode::Home => *index = 0,
            KeyCode::End => *index = last,
            KeyCode::Esc | KeyCode::Enter => {
                let Some(Panel::SettingChoices { row, options, index, query, focus }) = self.panel.take() else { unreachable!() };
                if code == KeyCode::Enter && options.current != Some(index) {
                    (options.apply)(self, index);
                }
                self.panel = Some(Panel::Settings { row, query, focus });
            }
            _ => {}
        }
    }

    /// Moves setting `row` to its next (or previous) value, then saves and applies it.
    pub(super) fn change_setting(&mut self, row: Setting, forward: bool) {
        use Setting::*;
        if let Some(options) = self.setting_options(row) {
            let count = options.rows.len();
            let index = options.current.map_or(0, |i| if forward { (i + 1) % count } else { (i + count - 1) % count });
            (options.apply)(self, index);
            return;
        }
        match row {
            Model | FallbackModel | ReviewerModel | SubagentModel | SmallModel => return self.open_models(row, "", ModelsBack::Settings),
            ContextWindow => return self.open_context_windows(),
            VoiceModel => return self.open_voice_models(),
            DefaultAccount => return self.push(Item::Error("No saved accounts. Use /login to add one.".into())),
            HeadroomUrl | HeadroomToken => {
                let mut input = Editor::new();
                input.set(match row {
                    HeadroomUrl => &self.settings.headroom_url,
                    _ => &self.settings.headroom_token,
                });
                self.panel = Some(Panel::Headroom { row, input });
                return;
            }
            _ => {}
        }
        self.update_settings(|s| step_setting(s, row, forward));
    }

    /// `/config key=value` sets the Config row named `key` when `value` is one of its options; `/config key` opens Config on that row.
    pub(super) fn config_command(&mut self, args: &str) {
        let (key, value) = args.split_once('=').map_or((args, ""), |(key, value)| (key.trim(), value.trim()));
        let Some(row) = CONFIG_ROWS.iter().copied().find(|row| squash(row.name()) == squash(key)) else {
            return self.push(Item::Error(format!("Unknown setting {key}. Use a row name from /config, such as /config theme=light.")));
        };
        use Setting::*;
        match row {
            _ if value.is_empty() => self.panel = Some(Panel::Settings { row, query: None, focus: SettingsFocus::List }),
            Thinking => self.effort_command(value),
            Model => self.open_models(row, value, ModelsBack::Close),
            FallbackModel | ReviewerModel | SubagentModel | SmallModel | ContextWindow | HeadroomUrl | HeadroomToken | VoiceModel | DefaultAccount => {
                self.push(Item::Error(format!("{} has its own picker: /config {key} opens it.", row.name())));
            }
            _ => self.set_config_row(row, value),
        }
    }

    /// Steps a copy of the settings through `row`'s options and saves the one whose label is `value`; nothing changes when none is.
    fn set_config_row(&mut self, row: Setting, value: &str) {
        let wanted = match value {
            "true" => "on",
            "false" => "off",
            value => value,
        };
        let mut candidate = self.settings.clone();
        let mut options: Vec<String> = Vec::new();
        loop {
            let line = self.value_line(&candidate, row);
            let option = without_arrow(&line[0].text);
            if option.eq_ignore_ascii_case(wanted) {
                self.update_settings(|s| *s = candidate);
                return self.system("config", format!("{} set to {option}", row.name()));
            }
            if options.contains(&option) {
                break;
            }
            options.push(option);
            step_setting(&mut candidate, row, true);
        }
        self.push(Item::Error(format!("{} takes {}, got {value}. Nothing changed.", row.name(), options.join(", "))));
    }

    /// Window pickers use the same labels and typed values. A stale selection never maps to a different
    /// setting by position, even if a model refresh changed the available choices.
    pub(super) fn window_setting_choices(&mut self, row: Setting, select: Option<&str>) -> Result<Option<Vec<String>>, String> {
        let Some(options) = self.setting_options(row) else { return Ok(None) };
        let labels = options.rows.into_iter().map(|row| row.left).collect::<Vec<_>>();
        if let Some(selected) = select {
            let index = labels.iter().position(|label| label == selected).ok_or("That setting value is no longer available.")?;
            (options.apply)(self, index);
        }
        Ok(Some(labels))
    }

    pub(super) fn setting_value(&self, row: Setting) -> Line {
        self.value_line(&self.settings, row)
    }

    fn value_line(&self, s: &Settings, row: Setting) -> Line {
        let auto = |model: &str| choice(if model.is_empty() { "auto" } else { model });
        match row {
            Setting::Model => choice(&s.model),
            Setting::Thinking => {
                let efforts = self.efforts();
                choice(efforts.current)
            }
            Setting::PermissionMode => choice(s.permission_mode.label()),
            Setting::AutoCompact => on_off(s.auto_compact),
            Setting::PrecomputeCompaction => on_off(s.precompute_compaction),
            Setting::CompactionReserve => choice(tokens(s.reserve_tokens)),
            Setting::KeepRecent => choice(tokens(s.keep_recent_tokens)),
            Setting::ExpandTools => on_off(s.expand_tools),
            Setting::ExpandThinking => on_off(s.expand_thinking),
            Setting::Condense => on_off(s.condense),
            Setting::SwitchAt => choice(switch_label(s.switch_at_percent)),
            Setting::DefaultAccount => {
                let mut pinned: Vec<String> = s.default_accounts.iter().map(|(provider, name)| format!("{provider} · {name}")).collect();
                pinned.sort();
                choice(if pinned.is_empty() { "first saved".into() } else { pinned.join(", ") })
            }
            Setting::WhenAllOverLimit => choice(s.when_all_over_limit.label()),
            Setting::FallbackModel => auto(&s.fallback_model),
            Setting::ContextWindow => match self.model() {
                Some(model) => vec![span(tokens(s.context_window(&model)), MUTED), span(format!("  {}", window_source(s, &model)), MUTED)],
                None => vec![span(LOADING_MODELS, MUTED)],
            },
            Setting::Ponytail => choice(&s.ponytail),
            Setting::Caveman => choice(&s.caveman),
            Setting::Rtk => optional_tool(s.rtk, "rtk"),
            Setting::Blood => on_off(s.blood),
            Setting::CodeMode => on_off(s.code_mode),
            Setting::MemoryMode => on_off(s.memory_mode),
            Setting::ContextSource => choice(s.context_source.label()),
            Setting::HeadroomProxy => {
                if s.headroom_url.is_empty() {
                    optional_tool(s.headroom, "headroom")
                } else {
                    on_off(s.headroom)
                }
            }
            Setting::SubagentEffort => choice(&s.subagent_effort),
            Setting::Notifications => on_off(s.notifications),
            Setting::ScrollLines => choice(s.scroll_lines),
            Setting::CopyOnSelect => on_off(s.copy_on_select),
            Setting::AutoUpdate => on_off(s.auto_update),
            Setting::UpdateChannel => choice(&s.update_channel),
            Setting::MenuRows => choice(s.menu_rows),
            Setting::PruneSessions => choice(&s.prune_sessions),
            Setting::UnloadIdle => choice(unload_label(s.unload_idle_sessions_after_minutes)),
            Setting::ProviderOrder => choice(&s.provider_sort),
            Setting::ConflictPriority => choice(&s.conflict_priority),
            Setting::Speed => choice(&s.speed),
            Setting::CacheTtl => choice(&s.cache_ttl),
            Setting::ReviewerModel => auto(&s.reviewer_model),
            Setting::SubagentModel => auto(&s.subagent_model),
            Setting::MaxSubagents => choice(limit_label(s.max_subagents)),
            Setting::MaxSessions => choice(limit_label(s.max_sessions)),
            Setting::FooterCost => on_off(s.footer_cost),
            Setting::FooterAccount => on_off(s.footer_account),
            Setting::ProgressBar => on_off(s.progress_bar),
            Setting::HeadroomUrl => choice(if s.headroom_url.is_empty() { "local" } else { &s.headroom_url }),
            Setting::HeadroomToken => choice(if s.headroom_token.is_empty() { "none" } else { "set" }),
            Setting::MidTurn => choice(&s.mid_turn),
            Setting::WorkingAnimation => choice(&s.working_animation),
            Setting::ReduceMotion => choice(&s.reduce_motion),
            Setting::Theme => choice(&s.theme),
            Setting::SyntaxTheme => choice(&s.syntax_theme),
            Setting::DimBehindDialogs => on_off(s.dim_behind_dialogs),
            Setting::GroupTools => choice(&s.group_tools),
            Setting::ShowHiddenCharacters => {
                let mut line = on_off(s.show_hidden_characters);
                if s.show_hidden_characters && self.hides_hidden_characters() {
                    line.push(span(format!("  off while {}=0 is set", hidden::ENV), MUTED));
                }
                line
            }
            Setting::MessageThreads => {
                if s.message_threads && !self.client.message_threads() {
                    [on_off(true), vec![span("  Anthropic accounts: unused behind headroom or ANTHROPIC_BASE_URL", MUTED)]].concat()
                } else {
                    on_off(s.message_threads)
                }
            }
            Setting::SmallModel => auto(&s.small_model),
            Setting::OutputStyle => choice(&s.output_style),
            Setting::VoiceModel => {
                let installed = self.home.join(".agents").join(crate::tools::video::whisper_model_file(&s.voice_model)).exists();
                let model = voice_models::WHISPER_MODELS.iter().find(|model| model.name == s.voice_model);
                let state = match model.and_then(|model| self.voice_download_state(model.name, model.bytes)) {
                    _ if installed => span("enter browse and download", MUTED),
                    Some(state) => state,
                    None => span("not downloaded, enter to get it", WARN),
                };
                vec![span(&s.voice_model, MUTED), span("   ", PLAIN), state]
            }
            Setting::VoiceLanguage => choice(&s.voice_language),
        }
    }

    pub(super) fn models_key(&mut self, key: KeyEvent) {
        let Some(Panel::Models { row, query, index, back, effort, provider }) = self.panel.as_mut() else { return };
        let row = *row;
        let from_settings = matches!(back, ModelsBack::Settings);
        let back = match back {
            ModelsBack::Close => None,
            ModelsBack::Settings => Some(Panel::Settings { row, query: None, focus: SettingsFocus::List }),
            ModelsBack::PlanFresh => Some(Panel::PlanFresh { index: 0 }),
        };
        let catalog = self.client.catalog();
        let matches = picker_models(&catalog, &self.settings, row, provider, &query.text());
        if row == Setting::Model && matches!(key.code, KeyCode::Left | KeyCode::Right) && key.modifiers.is_empty() {
            if let Some(Some(model)) = matches.get(*index) {
                let choices = Efforts::new(Some(model), effort.unwrap_or(&self.settings.thinking));
                *effort = Some(choices.moved(key.code == KeyCode::Right));
            }
            return;
        }
        match key.code {
            KeyCode::Esc => self.panel = back,
            KeyCode::BackTab => {
                let tabs = model_providers(&catalog, &self.settings);
                let at = tabs.iter().position(|tab| tab == provider).map_or(0, |at| at + 1);
                *provider = tabs.get(at % (tabs.len() + 1)).map_or(String::new(), |tab| tab.to_string());
                *effort = None;
                *index = 0;
            }
            KeyCode::Up | KeyCode::Down => {
                let next = if key.code == KeyCode::Up { index.saturating_sub(1) } else { (*index + 1).min(matches.len().saturating_sub(1)) };
                if next != *index {
                    *effort = None;
                    *index = next;
                }
            }
            KeyCode::Enter => {
                let Some(model) = matches.get(*index) else { return };
                let id = model.map_or(String::new(), |m| m.id.clone());
                let effort = *effort;
                // A set default_model overrides `model` at start, so /settings edits it; /model stays session only.
                if from_settings && row == Setting::Model && !self.settings.default_model.is_empty() {
                    self.update_settings(|s| s.default_model = id.clone());
                }
                if let Some(level) = effort {
                    self.pick_effort(Efforts::new(*model, level).current, false, Some(id));
                } else {
                    self.update_settings(|s| *model_setting(s, row) = id);
                }
                self.panel = back;
            }
            KeyCode::Tab => {
                let Some(Some(model)) = matches.get(*index) else { return };
                let key = model_key(model);
                let (query, provider) = (query.text(), provider.clone());
                self.update_settings(|s| match s.pinned_models.iter().position(|pinned| *pinned == key) {
                    Some(at) => _ = s.pinned_models.remove(at),
                    None => s.pinned_models.push(key.clone()),
                });
                let catalog = self.client.catalog();
                let matches = picker_models(&catalog, &self.settings, row, &provider, &query);
                let Some(Panel::Models { index, .. }) = self.panel.as_mut() else { return };
                *index = matches.iter().position(|m| m.is_some_and(|m| model_key(m) == key)).unwrap_or(0);
            }
            _ => {
                if query.edit_key(key) {
                    *effort = None;
                    *index = 0;
                }
            }
        }
    }

    pub(super) fn models_panel(&self, row: &Setting, query: &Editor, index: &usize, effort: Option<&str>, provider: &str, width: usize) -> Vec<Line> {
        let catalog = self.client.catalog();
        let providers = model_providers(&catalog, &self.settings);
        let tabs: Vec<&str> = std::iter::once("All").chain(providers.iter().copied()).collect();
        let rows: Vec<list::Row> = picker_models(&catalog, &self.settings, *row, provider, &query.text())
            .into_iter()
            .enumerate()
            .map(|(i, m)| match m {
                Some(m) => {
                    let pin = if self.settings.pinned_models.contains(&model_key(m)) { "★ " } else { "" };
                    let suffix = if *row == Setting::Model && i == *index { format!(" · {}", Efforts::new(Some(m), effort.unwrap_or(&self.settings.thinking)).current) } else { String::new() };
                    list::Row { left: format!("{pin}{}{suffix}", m.id), right: vec![span(model_description(&self.settings, m), MUTED)] }
                }
                None => list::Row { left: "auto".into(), right: vec![] },
            })
            .collect();
        let view = list::List {
            title: row.name().into(),
            tabs: &tabs,
            tab: providers.iter().position(|tab| *tab == provider).map_or(0, |at| at + 1),
            search: Some(query.field(None)),
            rows: &rows,
            selected: *index,
            empty: "No matching models.",
            hint: if *row == Setting::Model {
                "type to search     ↑↓ navigate     ←→ effort     tab pin     shift+tab provider     enter select     esc back"
            } else {
                "type to search     ↑↓ navigate     tab pin     shift+tab provider     enter select     esc back"
            },
        };
        view.render(width, PANEL_ROWS)
    }

    /// The model picker for settings `row`, on the current model when it matches `query`.
    pub(super) fn open_models(&mut self, row: Setting, query: &str, back: ModelsBack) {
        let current = model_setting(&mut self.settings, row).clone();
        let index = picker_models(&self.client.catalog(), &self.settings, row, "", query).iter().position(|m| m.map_or("", |m| &m.id) == current).unwrap_or(0);
        self.panel = Some(Panel::Models { row, query: Editor::from_text(query), index, back, effort: None, provider: String::new() });
    }

    pub(super) fn open_context_windows(&mut self) {
        let Some(current) = self.loaded_model_key() else { return };
        let index = context_window_targets(&self.client.catalog(), &self.settings, 1, "").iter().position(|(key, _)| *key == current).unwrap_or(0);
        self.panel = Some(Panel::ContextWindows { tab: 1, query: Editor::new(), index });
    }

    pub(super) fn context_windows_key(&mut self, key: KeyEvent) {
        let Some(Panel::ContextWindows { tab, query, index }) = self.panel.as_mut() else { return };
        let catalog = self.client.catalog();
        let targets = context_window_targets(&catalog, &self.settings, *tab, &query.text());
        match key.code {
            KeyCode::Esc => self.panel = Some(Panel::Settings { row: Setting::ContextWindow, query: None, focus: SettingsFocus::List }),
            KeyCode::Tab | KeyCode::BackTab => {
                *tab = 1 - *tab;
                *index = 0;
            }
            KeyCode::Up => *index = index.saturating_sub(1),
            KeyCode::Down => *index = (*index + 1).min(targets.len().saturating_sub(1)),
            KeyCode::Left | KeyCode::Right => {
                let Some((target, _)) = targets.into_iter().nth(*index) else { return };
                let forward = key.code == KeyCode::Right;
                self.update_settings(|s| {
                    match step(&CONTEXT_WINDOWS, &s.context_windows.get(&target).copied(), forward) {
                        Some(window) => s.context_windows.insert(target, window),
                        None => s.context_windows.remove(&target),
                    };
                });
            }
            _ => {
                if *tab == 1 && query.edit_key(key) {
                    *index = 0;
                }
            }
        }
    }

    pub(super) fn context_windows_panel(&self, tab: &usize, query: &Editor, index: &usize, width: usize) -> Vec<Line> {
        let rows: Vec<list::Row> = context_window_targets(&self.client.catalog(), &self.settings, *tab, &query.text())
            .into_iter()
            .map(|(target, model)| {
                let mut right = choices(CONTEXT_WINDOWS.map(context_window_label), &context_window_label(self.settings.context_windows.get(&target).copied()));
                let Some(model) = model else { return list::Row { left: target, right } };
                right.push(span(format!("   {} catalog {}", model.provider, tokens(model.context_window)), MUTED));
                list::Row { left: model.id.clone(), right }
            })
            .collect();
        let view = list::List {
            title: "Context window".into(),
            tabs: &["Providers", "Models"],
            tab: *tab,
            search: (*tab == 1).then(|| query.field(None)),
            rows: &rows,
            selected: *index,
            empty: "No matching models.",
            hint: "↑↓ navigate     ←→ change     tab providers/models     type to search     esc back",
        };
        view.render(width, PANEL_ROWS)
    }

    pub(super) fn headroom_key(&mut self, key: KeyEvent) {
        let Some(Panel::Headroom { row, input }) = self.panel.as_mut() else { return };
        let row = *row;
        match key.code {
            KeyCode::Esc => {}
            KeyCode::Enter if row == Setting::HeadroomUrl => {
                let url = input.text().trim().trim_end_matches('/').to_string();
                self.update_settings(|s| s.headroom_url = url);
            }
            KeyCode::Enter => {
                let token = input.text().trim().to_string();
                self.update_settings(|s| s.headroom_token = token);
            }
            _ => {
                input.edit_key(key);
                return;
            }
        }
        self.panel = Some(Panel::Settings { row, query: None, focus: SettingsFocus::List });
    }

    pub(super) fn headroom_panel(&self, row: &Setting, input: &Editor, width: usize) -> Vec<Line> {
        let token = *row == Setting::HeadroomToken;
        let view = list::List {
            title: row.name().into(),
            tabs: &[],
            tab: 0,
            search: Some(input.field(token.then_some('•'))),
            rows: &[],
            selected: 0,
            empty: match row {
                Setting::HeadroomToken => "The remote headroom's HEADROOM_PROXY_TOKEN, sent as x-headroom-proxy-token.",
                _ => "Empty uses the local headroom.",
            },
            hint: "enter save     esc back",
        };
        view.render(width, PANEL_ROWS)
    }

    pub(super) fn provider_order_key(&mut self, key: KeyEvent) {
        let Some(Panel::ProviderOrder { tab, index }) = self.panel.as_mut() else { return };
        let providers = PROVIDER_LISTS[*tab];
        let last = providers.len() - 1;
        match key.code {
            KeyCode::Esc => self.panel = Some(Panel::Settings { row: Setting::ProviderOrder, query: None, focus: SettingsFocus::List }),
            KeyCode::Tab | KeyCode::BackTab => {
                *tab = 1 - *tab;
                *index = 0;
            }
            KeyCode::Up | KeyCode::Down if key.modifiers.contains(KeyModifiers::SHIFT) => {
                let (moved, up) = (*index, key.code == KeyCode::Up);
                *index = if up { moved.saturating_sub(1) } else { (moved + 1).min(last) };
                self.update_settings(|s| s.move_provider(providers, moved, up));
            }
            KeyCode::Up => *index = index.saturating_sub(1),
            KeyCode::Down => *index = (*index + 1).min(last),
            _ => {}
        }
    }

    pub(super) fn provider_order_panel(&self, tab: &usize, index: &usize, width: usize) -> Vec<Line> {
        let rows: Vec<list::Row> = self.settings.sort_providers(PROVIDER_LISTS[*tab]).into_iter().map(|provider| list::Row { left: provider.into(), right: vec![] }).collect();
        let view = list::List {
            title: "Provider order".into(),
            tabs: &["Models", "Web search"],
            tab: *tab,
            search: None,
            rows: &rows,
            selected: *index,
            empty: "No providers.",
            hint: "↑↓ navigate     shift+↑↓ move     tab models/web search     esc back",
        };
        view.render(width, PANEL_ROWS)
    }

    pub(super) fn profiles_key(&mut self, key: KeyEvent) {
        let Some(Panel::Profiles { index, naming, confirm }) = self.panel.as_mut() else { return };
        let selected = self.settings.skill_profiles.keys().nth(*index).cloned();
        if let Some(input) = naming {
            match key.code {
                KeyCode::Esc => *naming = None,
                KeyCode::Enter => {
                    let name = input.text().split_whitespace().collect::<Vec<_>>().join("-");
                    *naming = None;
                    self.name_profile(selected, name);
                }
                _ => _ = input.edit_key(key),
            }
            return;
        }
        let deleting = std::mem::take(confirm);
        match (key.code, selected) {
            (KeyCode::Esc, _) => self.panel = None,
            (KeyCode::Tab | KeyCode::BackTab | KeyCode::Left | KeyCode::Right, _) => self.settings_tab_key(PROFILES_TAB, key.code),
            (KeyCode::Up, _) => *index = index.saturating_sub(1),
            (KeyCode::Down, _) => *index = (*index + 1).min(self.settings.skill_profiles.len()),
            (KeyCode::Enter, None) => *naming = Some(Editor::new()),
            (KeyCode::Enter, Some(profile)) => self.panel = Some(Panel::ProfileSkills { profile, query: Editor::new(), index: 0 }),
            (KeyCode::Char(' '), Some(profile)) => self.update_settings(|s| s.toggle_profile(&profile)),
            (KeyCode::Char('r'), Some(profile)) => {
                let mut input = Editor::new();
                input.set(&profile);
                *naming = Some(input);
            }
            (KeyCode::Char('d'), Some(profile)) if deleting => self.update_settings(|s| s.delete_profile(&profile)),
            (KeyCode::Char('d'), Some(_)) => *confirm = true,
            _ => {}
        }
    }

    pub(super) fn profiles_panel(&self, index: &usize, naming: &Option<Editor>, confirm: &bool, width: usize) -> Vec<Line> {
        let renaming = self.settings.skill_profiles.keys().nth(*index);
        if let Some(input) = naming {
            let view = list::List {
                title: renaming.map_or("New skill profile".into(), |profile| format!("Rename {profile}")),
                tabs: &[],
                tab: 0,
                search: Some(input.field(None)),
                rows: &[],
                selected: 0,
                empty: "Its name runs it as /profile:<name>.",
                hint: "enter save     esc cancel",
            };
            return view.render(width, PANEL_ROWS);
        }
        let profiles: Vec<_> = self.settings.skill_profiles.keys().map(|name| (name, self.profile_skill_count(name))).collect();
        // Measure the whole list so scrolling and toggling a profile never shift the columns.
        let digits = profiles.iter().map(|(_, n)| n.to_string().len()).max().unwrap_or(1);
        let longest = profiles.iter().map(|(name, _)| render::width(name)).max().unwrap_or(0);
        let name_width = longest.max("New skill profile".len()).min(width.saturating_sub(4 + 4 + 3 + 4 + digits + " skills".len()));
        let hint = match renaming {
            Some(profile) if *confirm => format!("d again deletes {profile}     any other key keeps it"),
            Some(_) => "←→ tabs     ↑↓ navigate     space on/off     enter edit skills     r rename     d delete     esc close".into(),
            None => "←→ tabs     ↑↓ navigate     enter new skill profile     esc close".into(),
        };
        let mut lines = settings_header(PROFILES_TAB, width);
        let selected = (*index).min(profiles.len());
        lines.extend(list::frame(Vec::new(), profiles.len() + 1, selected, &hint, width, PANEL_ROWS, |i| {
            let (name, value) = if let Some(&(name, count)) = profiles.get(i) {
                let state = if self.settings.active_profiles.contains(name) { "on" } else { "off" };
                let unit = if count == 1 { "skill" } else { "skills" };
                (name.as_str(), format!("{state:<3}    {count:>digits$} {unit}"))
            } else {
                ("New skill profile", "enter name".into())
            };
            let mut left = truncate(&vec![span(name, if selected == i { BRIGHT.bold() } else { PLAIN })], name_width);
            left.push(span(" ".repeat(name_width - line_width(&left) + 4), PLAIN));
            (left, vec![span(value, MUTED)])
        }));
        lines
    }

    /// Creates the profile `name`, or renames `from` to it, and selects it.
    pub(super) fn name_profile(&mut self, from: Option<String>, name: String) {
        if name.is_empty() || from.as_ref() == Some(&name) {
            return;
        }
        if self.settings.skill_profiles.contains_key(&name) {
            return self.push(Item::Error(format!("A profile named {name} already exists.")));
        }
        self.update_settings(|s| s.rename_profile(from.as_deref(), &name));
        if let Some(Panel::Profiles { index, .. }) = self.panel.as_mut() {
            *index = self.settings.skill_profiles.keys().position(|profile| *profile == name).expect("the profile was just saved");
        }
    }

    pub(super) fn profile_skills_key(&mut self, key: KeyEvent) {
        let Some(Panel::ProfileSkills { profile, query, index }) = self.panel.as_mut() else { return };
        let profile = profile.clone();
        let matching = matching_skills(&self.skills, &query.text());
        let mut settings = self.settings.clone();
        match key.code {
            KeyCode::Esc => {
                let index = self.settings.skill_profiles.keys().position(|name| *name == profile).unwrap_or(0);
                self.panel = Some(Panel::Profiles { index, naming: None, confirm: false });
                return;
            }
            KeyCode::Up => *index = index.saturating_sub(1),
            KeyCode::Down => *index = (*index + 1).min(matching.len().saturating_sub(1)),
            // Skill names and sources hold no spaces, so space stays the toggle while typing searches.
            KeyCode::Char(' ') => {
                let Some(skill) = matching.get(*index) else { return };
                settings.toggle_profile_skill(&profile, skill, &self.skills);
            }
            KeyCode::Enter => {
                let Some(source) = matching.get(*index).and_then(|skill| skill.source.as_ref()) else { return };
                settings.toggle_profile_repo(&profile, source, &self.skills);
            }
            _ => {
                if query.edit_key(key) {
                    *index = 0;
                }
            }
        }
        if settings != self.settings {
            self.update_settings(|s| *s = settings);
        }
    }

    pub(super) fn profile_skills_panel(&self, profile: &str, query: &Editor, index: &usize, width: usize) -> Vec<Line> {
        let entries = self.settings.skill_profiles.get(profile).map_or(&[][..], Vec::as_slice);
        let rows = self.skill_rows(&query.text(), width, |skill| {
            if skill.source.as_ref().is_some_and(|source| entries.contains(source)) {
                ("[x]", span("via repo", MUTED))
            } else if entries.contains(&skill.name) {
                ("[x]", span("", PLAIN))
            } else {
                ("[ ]", span("", PLAIN))
            }
        });
        let view = list::List {
            title: format!("Skill profile {profile}"),
            tabs: &[],
            tab: 0,
            search: Some(query.field(None)),
            rows: &rows,
            selected: *index,
            empty: if self.skills.is_empty() { "No skills. Add one under ~/.agents/skills/<name>/SKILL.md." } else { "No matching skills." },
            hint: "type to search name or owner/repo     ↑↓ navigate     space in/out     enter whole repo in/out     esc back",
        };
        view.render(width, PANEL_ROWS)
    }
}

pub(super) fn context_window_label(window: Option<u64>) -> String {
    window.map_or("auto".to_string(), tokens)
}

pub(super) fn matching_settings(query: &str) -> Vec<Setting> {
    if query.is_empty() {
        return CONFIG_ROWS.to_vec();
    }
    list::search(CONFIG_ROWS.iter().copied(), query, |r| r.name().to_string())
}

pub(super) fn settings_header(tab: usize, width: usize) -> Vec<Line> {
    let mut lines = vec![vec![span("─".repeat(width), PROMPT_BORDER)]];
    let compact = width < 56;
    let mut line = vec![span("  Settings", BRIGHT.bold())];
    if compact {
        lines.push(std::mem::take(&mut line));
    }
    for (i, name) in SETTINGS_TABS.iter().enumerate() {
        line.push(span(" ", PLAIN));
        let style = if tab == i { ACTIVE_TAB } else { PLAIN };
        line.push(span(if compact { name.to_string() } else { format!(" {name} ") }, style));
    }
    lines.extend(wrap(&line, width, &vec![]));
    lines.push(vec![]);
    lines
}

/// Override keys for the context windows panel: providers on tab 0, models matching `query` on tab 1.
pub(super) fn context_window_targets<'a>(catalog: &'a [Model], settings: &Settings, tab: usize, query: &str) -> Vec<(String, Option<&'a Model>)> {
    if tab == 0 {
        return settings.sort_providers(&models::PROVIDERS).into_iter().map(|provider| (provider.to_string(), None)).collect();
    }
    matching_models(catalog, settings, Setting::Model, "", query).into_iter().flatten().map(|model| (model_key(model), Some(model))).collect()
}

/// Where the window in effect for `model` comes from.
pub(super) fn window_source(settings: &Settings, model: &Model) -> &'static str {
    if settings.context_windows.contains_key(&model_key(model)) {
        "model"
    } else if settings.context_windows.contains_key(&model.provider) {
        "provider"
    } else {
        "catalog"
    }
}

/// Picker rows for settings `row` whose provider or id matches `query` (see `list::search`): pinned models first, each part grouped in provider order.
/// `None` is "auto", offered for every model setting but the main one.
pub(super) fn matching_models<'a>(catalog: &'a [Model], settings: &Settings, row: Setting, provider: &str, query: &str) -> Vec<Option<&'a Model>> {
    let auto = (row != Setting::Model && list::search_rank("auto", query).is_some()).then_some(None);
    let providers = settings.sort_providers(&models::PROVIDERS);
    let mut matches = list::search(catalog, query, |m| format!("{} {}", model_owners(m), m.id));
    matches.retain(|m| provider.is_empty() || m.provider == provider);
    matches.sort_by_key(|m| (!settings.pinned_models.contains(&model_key(m)), providers.iter().position(|provider| *provider == m.provider).unwrap_or(usize::MAX)));
    auto.into_iter().chain(matches.into_iter().map(Some)).collect()
}

/// The providers with a model in `catalog`, in the /settings provider order.
fn model_providers<'a>(catalog: &'a [Model], settings: &Settings) -> Vec<&'a str> {
    let order = settings.sort_providers(&models::PROVIDERS);
    let mut providers: Vec<&str> = Vec::new();
    for model in catalog {
        if !providers.contains(&model.provider.as_str()) {
            providers.push(&model.provider);
        }
    }
    providers.sort_by_key(|provider| order.iter().position(|listed| listed == provider).unwrap_or(usize::MAX));
    providers
}

/// The cache may still include a built-in model with no eligible account.
pub(super) fn picker_models<'a>(catalog: &'a [Model], settings: &Settings, row: Setting, provider: &str, query: &str) -> Vec<Option<&'a Model>> {
    let mut rows = matching_models(catalog, settings, row, provider, query);
    if row == Setting::Model {
        rows.retain(|model| model.is_some_and(controls::usable));
    }
    rows
}

/// Show the effective window, including per-model and per-provider overrides, on both pickers.
pub(super) fn model_description(settings: &Settings, model: &Model) -> String {
    let owners = model_owners(model);
    match settings.context_window(model) {
        0 => owners,
        size => format!("{owners} · {} context", tokens(size)),
    }
}

/// "openai-codex · pro, plus": the provider and the accounts whose model list has the model.
pub(super) fn model_owners(model: &Model) -> String {
    if model.accounts.is_empty() {
        return model.provider.clone();
    }
    format!("{} · {}", model.provider, model.accounts.join(", "))
}

/// The model id settings `row` edits.
pub(super) fn model_setting(settings: &mut Settings, row: Setting) -> &mut String {
    match row {
        Setting::Model => &mut settings.model,
        Setting::FallbackModel => &mut settings.fallback_model,
        Setting::ReviewerModel => &mut settings.reviewer_model,
        Setting::SubagentModel => &mut settings.subagent_model,
        Setting::SmallModel => &mut settings.small_model,
        _ => unreachable!("{row:?} is not a model setting"),
    }
}

/// Moves `row` to its next (or previous) value in `s`. Rows with their own panel have no steps.
fn step_setting(s: &mut Settings, row: Setting, forward: bool) {
    use Setting::*;
    match row {
        PermissionMode => s.permission_mode = step(&MODES, &s.permission_mode, forward),
        AutoCompact => s.auto_compact = !s.auto_compact,
        PrecomputeCompaction => s.precompute_compaction = !s.precompute_compaction,
        CompactionReserve => s.reserve_tokens = step(&RESERVE_TOKENS, &s.reserve_tokens, forward),
        KeepRecent => s.keep_recent_tokens = step(&KEEP_RECENT_TOKENS, &s.keep_recent_tokens, forward),
        ExpandTools => s.expand_tools = !s.expand_tools,
        ExpandThinking => s.expand_thinking = !s.expand_thinking,
        Condense => s.condense = !s.condense,
        SwitchAt => s.switch_at_percent = step(&SWITCH_AT_PERCENT, &s.switch_at_percent, forward),
        WhenAllOverLimit => s.when_all_over_limit = step(&Policy::ALL, &s.when_all_over_limit, forward),
        Ponytail => s.ponytail = step(&PONYTAIL_LEVELS, &s.ponytail.as_str(), forward).to_string(),
        Caveman => s.caveman = step(&CAVEMAN_LEVELS, &s.caveman.as_str(), forward).to_string(),
        Rtk => s.rtk = !s.rtk,
        Blood => s.blood = !s.blood,
        CodeMode => s.code_mode = !s.code_mode,
        MemoryMode => s.memory_mode = !s.memory_mode,
        ContextSource => s.context_source = step(&settings::ContextSource::ALL, &s.context_source, forward),
        HeadroomProxy => s.headroom = !s.headroom,
        SubagentEffort => s.subagent_effort = step(&THINKING_LEVELS, &s.subagent_effort.as_str(), forward).to_string(),
        Notifications => s.notifications = !s.notifications,
        ScrollLines => s.scroll_lines = step(&SCROLL_LINES, &s.scroll_lines, forward),
        CopyOnSelect => s.copy_on_select = !s.copy_on_select,
        AutoUpdate => s.auto_update = !s.auto_update,
        UpdateChannel => s.update_channel = step(&crate::update::CHANNELS, &s.update_channel.as_str(), forward).to_string(),
        MenuRows => s.menu_rows = step(&MENU_ROWS, &s.menu_rows, forward),
        PruneSessions => s.prune_sessions = step(&PRUNE_SESSIONS, &s.prune_sessions.as_str(), forward).to_string(),
        UnloadIdle => s.unload_idle_sessions_after_minutes = step(&unload_steps(s.unload_idle_sessions_after_minutes), &s.unload_idle_sessions_after_minutes, forward),
        ProviderOrder => s.provider_sort = step(&PROVIDER_SORTS, &s.provider_sort.as_str(), forward).to_string(),
        ConflictPriority => s.conflict_priority = step(&CONFLICT_PRIORITIES, &s.conflict_priority.as_str(), forward).to_string(),
        Speed => s.speed = step(&SPEEDS, &s.speed.as_str(), forward).to_string(),
        CacheTtl => s.cache_ttl = step(&CACHE_TTLS, &s.cache_ttl.as_str(), forward).to_string(),
        FooterCost => s.footer_cost = !s.footer_cost,
        FooterAccount => s.footer_account = !s.footer_account,
        ProgressBar => s.progress_bar = !s.progress_bar,
        MidTurn => s.mid_turn = step(&MID_TURN, &s.mid_turn.as_str(), forward).to_string(),
        WorkingAnimation => s.working_animation = step(&WORKING_ANIMATIONS, &s.working_animation.as_str(), forward).to_string(),
        ReduceMotion => s.reduce_motion = step(&settings::REDUCE_MOTION, &s.reduce_motion.as_str(), forward).to_string(),
        Theme => s.theme = step(&settings::THEMES, &s.theme.as_str(), forward).to_string(),
        SyntaxTheme => s.syntax_theme = step(&settings::SYNTAX_THEMES, &s.syntax_theme.as_str(), forward).to_string(),
        DimBehindDialogs => s.dim_behind_dialogs = !s.dim_behind_dialogs,
        GroupTools => s.group_tools = step(&GROUP_TOOLS, &s.group_tools.as_str(), forward).to_string(),
        ShowHiddenCharacters => s.show_hidden_characters = !s.show_hidden_characters,
        MessageThreads => s.message_threads = !s.message_threads,
        OutputStyle => s.output_style = step(&OUTPUT_STYLES, &s.output_style.as_str(), forward).to_string(),
        MaxSubagents => s.max_subagents = step(&MAX_SUBAGENTS, &s.max_subagents, forward),
        MaxSessions => s.max_sessions = step(&MAX_SESSIONS, &s.max_sessions, forward),
        VoiceLanguage => s.voice_language = step(&voice_models::VOICE_LANGUAGES, &s.voice_language.as_str(), forward).to_string(),
        Thinking | Model | FallbackModel | ReviewerModel | SubagentModel | SmallModel | ContextWindow | HeadroomUrl | HeadroomToken | VoiceModel | DefaultAccount => {
            unreachable!("{row:?} opens its own panel")
        }
    }
}

/// `Auto-compact`, `auto_compact` and `autocompact` name the same row.
fn squash(name: &str) -> String {
    name.chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_lowercase()).collect()
}

/// The option after (or before) `current`, wrapping around; the first option if `current` is not listed.
pub(super) fn step<T: PartialEq + Clone>(options: &[T], current: &T, forward: bool) -> T {
    let position = options.iter().position(|o| o == current);
    let index = match (position, forward) {
        (None, _) => 0,
        (Some(i), true) => (i + 1) % options.len(),
        (Some(i), false) => (i + options.len() - 1) % options.len(),
    };
    options[index].clone()
}

fn limit_label(limit: Option<usize>) -> String {
    limit.map_or("unlimited".into(), |n| n.to_string())
}

pub(super) fn switch_label(percent: u64) -> String {
    if percent == 0 { "never".into() } else { format!("{percent}%") }
}

/// Minutes to unload an idle session after, 0 (never) last. A `current` written by hand keeps its place among them.
fn unload_steps(current: u64) -> Vec<u64> {
    let mut steps = vec![15, 30, 60, 240, 1440];
    if current > 0 && !steps.contains(&current) {
        steps.push(current);
        steps.sort_unstable();
    }
    steps.push(0);
    steps
}

fn unload_label(minutes: u64) -> String {
    match minutes {
        0 => "off".into(),
        _ if minutes.is_multiple_of(60) => format!("{} h", minutes / 60),
        _ => format!("{minutes} min"),
    }
}

/// fx's inline setting values: every option, the current one checked and bright. A current value missing from the options is appended.
pub(super) fn choices(options: impl IntoIterator<Item = String>, current: &str) -> Line {
    let mut line = Vec::new();
    let mut listed = false;
    for option in options {
        if !line.is_empty() {
            line.push(span("  ", PLAIN));
        }
        listed |= option == current;
        line.push(if option == current { span(format!("✓\u{a0}{option}"), BRIGHT.bold()) } else { span(option, MUTED) });
    }
    if !listed {
        line.push(span(format!("  ✓\u{a0}{current}"), BRIGHT.bold()));
    }
    line
}

fn choice(value: impl std::fmt::Display) -> Line {
    vec![span(format!("{value} ›"), MUTED)]
}

/// The value `choice` drew, also where `glyphs: ascii` turned its arrow into ">".
pub(super) fn without_arrow(text: &str) -> String {
    text.trim_end_matches([' ', '›', '>']).to_string()
}

fn on_off(on: bool) -> Line {
    vec![span(if on { "on" } else { "off" }, MUTED)]
}

/// A disabled tool still shows whether the executable is installed.
fn optional_tool(on: bool, binary: &str) -> Line {
    let mut line = on_off(on);
    if !crate::process::installed(binary) {
        line.push(span(format!("  {binary} is not installed"), MUTED));
    }
    line
}
