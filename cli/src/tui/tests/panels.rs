use super::*;
use crate::settings::COMMON_LEVELS;

#[test]
fn step_wraps_and_starts_over_from_an_unlisted_value() {
    let models = ["a", "b", "c"];
    assert_eq!(step(&models, &"c", true), "a");
    assert_eq!(step(&models, &"x", true), "a");
}

#[test]
fn a_long_history_prompt_is_cut_so_every_prompt_takes_one_row() {
    let app = test_app(&std::env::temp_dir());
    let entry = |prompt: &str| history::Entry { prompt: prompt.into(), cwd: PathBuf::new(), session: String::new() };
    let history = HistoryPanel { entries: vec![entry("i push"), entry(&"long prompt ".repeat(9))], tab: 0, query: Editor::new(), index: 0 };
    let lines: Vec<String> = app.history_panel(&history, 30).iter().map(|line| line.iter().map(|s| s.text.as_str()).collect::<String>().trim_end().to_string()).collect();
    assert_eq!(lines[lines.iter().position(|line| line == "  → i push").unwrap() + 1..][..2], ["    long prompt long prom…", ""]);
}

#[test]
fn plugin_rows_keep_the_status_when_a_narrow_terminal_cuts_the_description() {
    let home = std::env::temp_dir().join(format!("agent-tui-plugins-{}", std::process::id()));
    let app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    let lines: Vec<String> = app.render_panel(&Panel::Plugins { index: 0, confirm: false }, 40, 40).iter().map(text).collect();
    let version = crate::plugins::Plugins::new(&home).list()[0].version.clone();
    assert!(lines[2].starts_with(&format!("  → usagefleet  {version}    available  ")), "{lines:?}");
}

#[test]
fn changing_a_settings_row_changes_that_row_and_no_other() {
    let home = std::env::temp_dir().join(format!("agent-settings-rows-{}", std::process::id()));
    let mut app = test_app(&home);
    // The first settings change configures the client, which is what the Message threads row reads.
    app.client.configure(&app.settings);
    let all = all_settings();
    use Setting::*;
    // These open their own panel; Ponytail and Caveman would download their rules; Default account needs saved accounts.
    let skipped = [Model, FallbackModel, ReviewerModel, SubagentModel, SmallModel, ContextWindow, HeadroomUrl, HeadroomToken, VoiceModel, Ponytail, Caveman, DefaultAccount];
    let values = |app: &App| all.iter().map(|&row| text(&app.setting_value(row))).collect::<Vec<_>>();
    let mut changed = Vec::new();
    for &row in all.iter().filter(|row| !skipped.contains(row)) {
        let before = values(&app);
        app.change_setting(row, true);
        let after = values(&app);
        changed.push((row, (0..after.len()).filter(|&index| before[index] != after[index]).map(|index| all[index]).collect::<Vec<_>>()));
    }
    let _ = std::fs::remove_dir_all(&home);
    let own: Vec<(Setting, Vec<Setting>)> = all.iter().filter(|row| !skipped.contains(row)).map(|&row| (row, vec![row])).collect();
    assert_eq!(changed, own);
}

/// Every settings row, in declaration order.
fn all_settings() -> Vec<Setting> {
    let mut rows: Vec<Setting> = CONFIG_ROWS.to_vec();
    rows.sort_by_key(|&row| row as usize);
    rows
}

#[test]
fn settings_rows_keep_their_labels() {
    let home = std::env::temp_dir().join(format!("agent-settings-labels-{}", std::process::id()));
    type Field = fn(&Settings) -> String;
    let fields: [(&str, Field); 21] = [
        ("Unload idle sessions after", |s| s.unload_idle_sessions_after_minutes.to_string()),
        ("Voice language", |s| s.voice_language.clone()),
        ("Working animation", |s| s.working_animation.to_string()),
        ("Reduce motion", |s| s.reduce_motion.to_string()),
        ("Thinking level", |s| s.thinking.to_string()),
        ("Auto-compact", |s| s.auto_compact.to_string()),
        ("Compact in background", |s| s.precompute_compaction.to_string()),
        ("Compaction reserve", |s| s.reserve_tokens.to_string()),
        ("Keep recent context", |s| s.keep_recent_tokens.to_string()),
        ("Clear old tool output", |s| s.condense.to_string()),
        ("rtk", |s| s.rtk.to_string()),
        ("Blood tools", |s| s.blood.to_string()),
        ("Headroom proxy", |s| s.headroom.to_string()),
        ("Notifications", |s| s.notifications.to_string()),
        ("Copy on select", |s| s.copy_on_select.to_string()),
        ("Update channel", |s| s.update_channel.to_string()),
        ("Speed", |s| s.speed.to_string()),
        ("Prompt cache TTL", |s| s.cache_ttl.to_string()),
        ("Cost in corner", |s| s.footer_cost.to_string()),
        ("Message threads", |s| s.message_threads.to_string()),
        ("Output style", |s| s.output_style.to_string()),
    ];
    let mut unchanged = Vec::new();
    for (label, field) in fields {
        let mut app = test_app(&home);
        let before = field(&app.settings);
        app.change_setting(*all_settings().iter().find(|row| row.name() == label).unwrap(), true);
        if field(&app.settings) == before {
            unchanged.push(label);
        }
    }
    let _ = std::fs::remove_dir_all(&home);
    assert_eq!(unchanged, [""; 0], "these rows change another setting");
}

#[test]
fn unload_idle_sessions_offers_off_and_keeps_a_value_written_by_hand() {
    let home = std::env::temp_dir().join(format!("agent-settings-unload-{}", std::process::id()));
    let mut app = test_app(&home);
    let labels = |app: &mut App| app.window_setting_choices(Setting::UnloadIdle, None).unwrap().unwrap();
    assert_eq!(labels(&mut app), ["15 min", "30 min", "1 h", "4 h", "24 h", "off"]);
    app.settings.unload_idle_sessions_after_minutes = 45;
    assert_eq!(labels(&mut app), ["15 min", "30 min", "45 min", "1 h", "4 h", "24 h", "off"]);
    assert_eq!(text(&app.setting_value(Setting::UnloadIdle)), "45 min ›");
    app.config_command("unload_idle_sessions_after=off");
    let saved = crate::settings::load(&home).unwrap().unload_idle_sessions_after_minutes;
    let _ = std::fs::remove_dir_all(&home);
    assert_eq!((app.settings.unload_idle_sessions_after_minutes, saved), (0, 0));
}

#[test]
fn settings_sections_hold_every_row_once_and_search_spans_them() {
    let rows: Vec<usize> = all_settings().into_iter().map(|row| row as usize).collect();
    assert_eq!(rows, (0..=Setting::VoiceLanguage as usize).collect::<Vec<_>>());
    assert_eq!(matching_settings(""), CONFIG_ROWS);
    assert_eq!(matching_settings("CONTEXT WIN"), [Setting::ContextWindow]);
    assert_eq!(matching_settings("headroom"), [Setting::HeadroomProxy, Setting::HeadroomUrl, Setting::HeadroomToken]);
    assert!(matching_settings("no such setting").is_empty());
}

#[test]
fn voice_settings_browse_models_with_meters_and_ctrl_d_deletes_on_the_second_press() {
    let home = std::env::temp_dir().join(format!("agent-tui-voice-models-{}", std::process::id()));
    let mut app = test_app(&home);
    let models = home.join(".agents/models");
    std::fs::create_dir_all(&models).unwrap();
    for name in ["large-v3-turbo-q5_0", "small-q5_1"] {
        std::fs::write(models.join(format!("ggml-{name}.bin")), "x").unwrap();
    }
    app.submit("/voice settings".into(), false);
    assert!(matches!(app.panel, Some(Panel::Settings { row: Setting::VoiceModel, .. })));
    app.key(KeyEvent::from(KeyCode::Enter));
    let lines: Vec<String> = app.render_panel(app.panel.as_ref().unwrap(), 120, 40).iter().map(text).collect();
    assert_eq!(lines[3].trim_end(), "  → large-v3-turbo-q5_0    speed ●●●○○  accuracy ●●●●○   574 MB  ✓ in use", "{lines:?}");
    for key in "small-q5".chars() {
        app.key(KeyEvent::from(KeyCode::Char(key)));
    }
    let lines: Vec<String> = app.render_panel(app.panel.as_ref().unwrap(), 120, 40).iter().map(text).collect();
    assert!(lines[3].starts_with("  → small-q5_1") && lines[3].ends_with("190 MB  installed"), "{lines:?}");
    let ctrl_d = KeyEvent::new(KeyCode::Char('d'), KeyModifiers::CONTROL);
    app.key(ctrl_d);
    assert!(models.join("ggml-small-q5_1.bin").exists());
    app.key(ctrl_d);
    assert!(!models.join("ggml-small-q5_1.bin").exists());
    app.panel = Some(Panel::VoiceModels { query: Editor::new(), index: 0, confirm: false });
    app.key(ctrl_d);
    app.key(ctrl_d);
    let in_use = models.join("ggml-large-v3-turbo-q5_0.bin").exists();
    std::fs::remove_dir_all(&home).unwrap();
    assert!(in_use, "the model in use survives ctrl+d");
}

#[test]
fn model_search_matches_provider_account_or_id_ignoring_case() {
    let model = |provider: &str, id: &str, accounts: &[&str]| Model { provider: provider.into(), id: id.into(), accounts: accounts.iter().map(|a| a.to_string()).collect(), ..Model::default() };
    let catalog = [model("anthropic", "claude-haiku-5-5", &["work"]), model("openai-codex", "gpt-6-luna", &["pro", "plus"]), model("openai-codex", "gpt-6-sol", &["pro"])];
    let mut settings = settings::load(Path::new("/nonexistent")).unwrap();
    let ids = |settings: &Settings, row, query| matching_models(&catalog, settings, row, "", query).iter().map(|m| m.map_or("auto", |m| m.id.as_str()).to_string()).collect::<Vec<_>>();
    assert_eq!(ids(&settings, Setting::Model, "HAIKU"), ["claude-haiku-5-5"]);
    assert_eq!(ids(&settings, Setting::Model, "codex"), ["gpt-6-luna", "gpt-6-sol"]);
    assert_eq!(ids(&settings, Setting::Model, "plus"), ["gpt-6-luna"]);
    assert_eq!(model_owners(&catalog[1]), "openai-codex · pro, plus");
    assert_eq!(ids(&settings, Setting::Model, "").len(), catalog.len());
    assert_eq!(ids(&settings, Setting::ReviewerModel, "").len(), catalog.len() + 1);
    assert_eq!(ids(&settings, Setting::FallbackModel, "aut"), ["auto", "gpt-6-luna"]);
    assert!(ids(&settings, Setting::ReviewerModel, "xyz").is_empty());
    settings.provider_sort = "manual".into();
    settings.provider_order = vec!["openai-codex".into()];
    assert_eq!(ids(&settings, Setting::ReviewerModel, ""), ["auto", "gpt-6-luna", "gpt-6-sol", "claude-haiku-5-5"]);
    settings.pinned_models = vec!["openai-codex/gpt-6-sol".into()];
    assert_eq!(ids(&settings, Setting::ReviewerModel, ""), ["auto", "gpt-6-sol", "gpt-6-luna", "claude-haiku-5-5"]);
}

#[test]
fn the_model_picker_without_accounts_keeps_only_custom_models() {
    let settings = settings::load(Path::new("/nonexistent")).unwrap();
    let catalog = ["anthropic", "openai-codex", "local"].map(|provider| Model { provider: provider.into(), id: format!("{provider}/test"), ..Model::default() });
    let models = picker_models(&catalog, &settings, Setting::Model, "", "");
    assert_eq!(models.len(), 1);
    assert_eq!(models[0].unwrap().id, "local/test");
    assert!(picker_models(&catalog, &settings, Setting::Model, "", "anthropic").is_empty());
    // OpenRouter's models never name an account; the catalog leaves them out while none is set up.
    let router = [Model { provider: "openrouter".into(), id: "x/free".into(), ..Model::default() }];
    assert_eq!(picker_models(&router, &settings, Setting::Model, "", "").len(), 1);
}

#[test]
fn account_rows_group_subscriptions_and_api_keys_in_shared_columns() {
    let account = |name: &str, oauth: bool, id: Option<&str>, usage: Option<(Option<f64>, f64)>| AccountView {
        provider: "anthropic".into(),
        name: name.into(),
        oauth,
        account_id: id.map(String::from),
        usage: usage.map(|(five_hour, seven_day)| crate::api::accounts::Usage { five_hour, seven_day, resets_at: None, windows: Vec::new(), accounts: 1 }),
        current: name == "claudescom",
        pinned: name == "rokartur",
        status: AccountStatus::Unchecked,
    };
    let windows = vec![crate::api::accounts::Window { title: "Current session".into(), used: 21.0, resets_at: None }];
    let claudescom = account("claudescom", true, Some("uuid-1"), Some((Some(21.0), 73.0)));
    let accounts = [
        AccountView { status: AccountStatus::Working, usage: claudescom.usage.clone().map(|u| crate::api::accounts::Usage { windows, ..u }), ..claudescom },
        AccountView { status: AccountStatus::Failed("Usage request failed (401): token expired, sign in again with /login.\nbody".into()), ..account("rokartur", true, Some("uuid-2"), None) },
        AccountView { status: AccountStatus::Limited, ..account("ultra", true, Some("uuid-3"), Some((None, 41.0))) },
        AccountView { provider: "openai-codex".into(), status: AccountStatus::Checking, ..account("codex", true, None, None) },
        account("claudescom-api", false, None, None),
    ];
    let (rows, account_rows) = account_rows(&accounts);
    let table: Vec<(&str, String)> = rows.iter().map(|row| (row.left.as_str(), text(&row.right).trim_end().to_string())).collect();
    assert_eq!(
        table,
        [
            ("  Subscription", "Provider       5h   7d  Status".to_string()),
            ("✓ claudescom", "anthropic     21%  73%  ok".to_string()),
            ("  rokartur", "anthropic       -    -  error".to_string()),
            ("  ultra", "anthropic       -  41%  rate limited".to_string()),
            ("  codex", "openai-codex    -    -  checking…".to_string()),
            ("", String::new()),
            ("  API key", "Provider".to_string()),
            ("  claudescom-api", "anthropic".to_string()),
        ]
    );
    assert_eq!(account_rows, [1, 2, 3, 4, 7]);
    assert_eq!([1, 2].map(|row| rows[row].right.last().unwrap().style), [OK, ERROR]);
    let names = |query| matching_accounts(accounts.to_vec(), query).into_iter().map(|a| a.name).collect::<Vec<_>>();
    assert_eq!(names("API"), ["claudescom-api", "claudescom", "rokartur", "ultra"]);
    assert_eq!(names("anthropic").len(), 4);

    let labels = [("usagefleet".to_string(), HashMap::from([("uuid-1".to_string(), "uf_tVdC…".to_string())]))];
    let detail = |a: &AccountView, width| account_detail(a, &labels, width, 0).iter().map(|line| text(line).trim_end().to_string()).collect::<Vec<_>>();
    let working = detail(&accounts[0], 60);
    assert_eq!(working[1..], ["claudescom  anthropic · usagefleet uf_tVdC…", "████▏                 21%  Current session"]);
    assert_eq!(working[0].chars().count(), 58);
    // The table shows only "error"; the detail wraps the whole first line instead of cutting it.
    assert_eq!(detail(&accounts[1], 40)[1..], ["rokartur  anthropic · pinned", "Usage request failed (401): token", "expired, sign in again with /login."]);
}

#[test]
fn limits_draw_claude_codes_bars_and_reset_times() {
    use crate::api::accounts::{Usage, Window};
    let windows = vec![Window { title: "Current session".into(), used: 29.6, resets_at: None }, Window { title: "Current week (all models)".into(), used: 100.0, resets_at: None }];
    let usage = Usage { five_hour: Some(29.6), seven_day: 100.0, resets_at: None, windows, accounts: 1 };
    let claude = AccountView { provider: "anthropic".into(), name: "a".into(), oauth: true, account_id: None, usage: Some(usage), current: true, pinned: false, status: AccountStatus::Working };
    let lines: Vec<String> = limits_body(std::slice::from_ref(&claude), 100, 0).iter().map(text).collect();
    let bar = format!("{}▉{}", "█".repeat(14), " ".repeat(35));
    let full = "█".repeat(50);
    let expected = ["", "Current session", &format!("{bar} 29% used"), "", "Current week (all models)", &format!("{full} 100% used")];
    assert_eq!(lines, expected.map(String::from));
    let narrow: Vec<String> = limits_body(std::slice::from_ref(&claude), 30, 0).iter().map(text).collect();
    assert_eq!(narrow[1..4], ["Current session", &format!("{}▎{}", "█".repeat(8), " ".repeat(19)), "29% used"]);
    let loading = AccountView { usage: None, status: AccountStatus::Unchecked, ..claude.clone() };
    let failed = AccountView { usage: None, status: AccountStatus::Failed("Usage request failed (401).".into()), ..claude };
    let pool = AccountView { provider: crate::api::accounts::POOL.into(), ..loading.clone() };
    let lines: Vec<String> = limits_body(&[loading, failed, pool], 100, 0).iter().map(text).collect();
    assert_eq!(lines[0..6], ["", "a (anthropic)", "", "Loading usage data…", "", "a (anthropic)"]);
    assert_eq!(lines[7], "Error: Usage request failed (401).");
    assert_eq!(lines[8..12], ["", "a (usagefleet)", "", "Shown after the first reply on this account."]);
    assert!(limits_body(&[], 100, 0).is_empty());
}

#[test]
fn heatmap_draws_codexs_year_of_weeks() {
    let now_ms = 1_790_000_000_000;
    let today = crate::process::local_time(now_ms / 1000).tm_wday as usize;
    let day_ms = 24 * 60 * 60 * 1000;
    let days = usage::Days::from([(usage::local_day(now_ms / 1000), 100), (usage::local_day((now_ms - day_ms) / 1000), 40)]);
    let lines = activity_grid(&days, 30, now_ms);
    let texts: Vec<String> = lines.iter().map(text).collect();
    assert_eq!(texts.len(), 10);
    assert!(texts[0].starts_with("    ") && texts[0].chars().count() <= 56, "{texts:?}");
    assert!(texts[2].starts_with("Mon ") && texts[6].starts_with("Fri "));
    assert!(texts[1..8].iter().all(|row| row.chars().count() == 4 + 26), "{texts:?}");
    let shade = |weekday: usize, week: usize| lines[1 + weekday][1 + week].clone();
    assert_eq!(shade(today, 25).style, Style::fg(ui_block::HEAT[4]));
    let (yesterday, week) = if today == 0 { (6, 24) } else { (today - 1, 25) };
    assert_eq!(shade(yesterday, week).style, Style::fg(ui_block::HEAT[2]), "40 of 100 is the second shade");
    assert_eq!((shade(today, 0).text.as_str(), shade(today, 0).style), ("·", DIM));
    if today < 6 {
        assert_eq!(shade(today + 1, 25).text, " ", "future days stay blank");
    }
    assert_eq!(texts[9], "   Less █ █ █ █ █ More");
}

#[test]
fn overview_counts_tokens_and_streaks() {
    let now_ms = 1_790_000_000_000;
    let day = |ago: u64| usage::local_day((now_ms - ago * 24 * 60 * 60 * 1000) / 1000);
    // Today is empty, so the current streak runs from yesterday; the longest is the older three days.
    let days = usage::Days::from([(day(1), 1_500), (day(2), 2_000_000), (day(5), 10), (day(6), 10), (day(7), 10)]);
    assert_eq!(streaks(&days, now_ms), (2, 3));
}

#[test]
fn reset_times_read_like_claude_codes() {
    let tm = |year, month, day, hour, minute| {
        // SAFETY: a zeroed tm is a valid value of that C struct.
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        (tm.tm_year, tm.tm_mon, tm.tm_mday, tm.tm_hour, tm.tm_min) = (year - 1900, month - 1, day, hour, minute);
        tm
    };
    let now = tm(2026, 10, 1, 9, 0);
    assert_eq!(clock_label(&tm(2026, 10, 1, 17, 0), &now, false), "5pm");
    assert_eq!(clock_label(&tm(2026, 10, 1, 0, 30), &now, false), "12:30am");
    assert_eq!(clock_label(&tm(2026, 10, 9, 14, 5), &now, true), "Oct 9, 2:05pm");
    assert_eq!(clock_label(&tm(2027, 1, 2, 12, 0), &now, true), "Jan 2, 2027, 12pm");
}

#[test]
fn default_account_row_saves_the_picked_account_even_when_this_session_already_uses_it() {
    use crate::api::accounts::{self, Account, Secret};
    let home = std::env::temp_dir().join(format!("agent-default-account-{}", std::process::id()));
    let mut app = test_app(&home);
    let key = |name: &str| Account { provider: "anthropic".into(), name: name.into(), secret: Secret::ApiKey(format!("sk-{name}")) };
    accounts::update(&home, |list| {
        *list = vec![key("home"), key("work")];
        Ok(())
    })
    .unwrap();
    app.client = Client::new(&home).unwrap();
    app.settings.default_accounts.insert("anthropic".into(), "work".into());
    app.client.configure(&app.settings);
    let pick = |app: &mut App, index: usize| {
        app.panel = Some(Panel::Settings { row: Setting::DefaultAccount, query: None, focus: SettingsFocus::List });
        app.settings_key(KeyEvent::from(KeyCode::Enter));
        let Some(Panel::SettingChoices { index: selected, .. }) = &mut app.panel else { panic!() };
        *selected = index;
        app.setting_choices_key(KeyCode::Enter);
    };
    let saved = |home: &Path| crate::settings::load(home).unwrap().default_accounts;
    pick(&mut app, 1);
    assert_eq!(saved(&home), HashMap::from([("anthropic".to_string(), "work".to_string())]));
    pick(&mut app, 0);
    assert_eq!(saved(&home), HashMap::from([("anthropic".to_string(), "home".to_string())]));
    assert_eq!(text(&app.setting_value(Setting::DefaultAccount)), "anthropic · home ›");
    std::fs::remove_dir_all(&home).ok();
}

#[test]
fn usagefleet_updates_the_picked_pool_while_the_model_stays_on_anthropic() {
    use crate::api::accounts::{self, Account, Secret};
    let home = std::env::temp_dir().join(format!("agent-usagefleet-pick-{}", std::process::id()));
    let mut app = test_app(&home);
    let (commands, rx) = mpsc::channel();
    app.commands = commands;
    let claude = Account {
        provider: "anthropic".into(),
        name: "rokartur".into(),
        secret: Secret::OAuth(Tokens { access: "access".into(), refresh: "refresh".into(), expires: 0, account_id: Some("uuid".into()), enterprise: None }),
    };
    let pool = |name: &str, token: &str| Account { provider: accounts::POOL.into(), name: name.into(), secret: Secret::Pool { url: "https://fleet.example".into(), token: token.into() } };
    let saved = vec![claude.clone(), pool("adescom", "old"), pool("other", "untouched")];
    accounts::update(&home, |list| {
        *list = saved;
        Ok(())
    })
    .unwrap();
    app.client = Client::new(&home).unwrap();
    std::fs::create_dir_all(home.join(".agents/cache")).unwrap();
    std::fs::write(home.join(".agents/cache/models.json"), models::to_cache(&[Model { provider: "anthropic".into(), id: "claude".into(), ..Default::default() }])).unwrap();
    assert!(app.client.load_cached_catalog("claude"));
    let session = Session::start(&home.join("sessions"), false, &home, "m").unwrap();
    let mut agent = Agent::new(app.client.clone(), &app.settings, home.clone(), home.clone(), session, home.join("sessions"), None);
    agent.model = "claude".into();
    let mut pick = |name: &str| {
        let index = matching_accounts(app.client.accounts(), "").iter().position(|a| a.name == name).unwrap();
        app.panel = Some(Panel::Accounts { logout: false, query: Editor::new(), index });
        app.accounts_key(KeyEvent::from(KeyCode::Enter));
        let Command::AccountPicked(Some(target)) = rx.try_recv().unwrap() else { panic!() };
        target
    };
    pick("rokartur");
    let target = pick("adescom");
    assert_eq!(agent.plugin_context()["accountName"], "rokartur");
    let command = |args| worker::plugin_command(&agent, "usagefleet", args, Some(&target), crate::plugins::Viewer::Terminal);
    assert_eq!(command("uf_test_secret").unwrap(), "UsageFleet account adescom now uses token uf_test….");
    assert_eq!(command("").unwrap(), "UsageFleet account adescom uses token uf_test….");
    assert_eq!(accounts::load(&home).unwrap(), [claude, pool("adescom", "uf_test_secret"), pool("other", "untouched")]);
    agent.client.remove(accounts::POOL, "adescom").unwrap();
    assert!(command("another").is_err());
    std::fs::remove_dir_all(&home).unwrap();
}

#[test]
fn effort_picker_cancels_previews_and_can_save_a_session_pick() {
    let home = std::env::temp_dir().join(format!("agent-579-picker-{}", std::process::id()));
    let mut app = test_app(&home);
    app.submit("/effort high".into(), false);
    let path = settings::path(&home);
    let before = std::fs::read(&path).unwrap();
    app.editor.set("/effort");
    app.key(KeyCode::Enter.into());
    assert!(matches!(app.panel, Some(Panel::Effort { level: "high", .. })));
    let lines = app.render_panel(app.panel.as_ref().unwrap(), 40, 40);
    assert!(lines.iter().all(|l| line_width(l) <= 40), "{lines:?}");
    assert!(lines.iter().any(|l| text(l).contains("high (current)")));
    for key in [KeyCode::Left, KeyCode::Down, KeyCode::Up, KeyCode::Right, KeyCode::Char('k'), KeyCode::Char('l'), KeyCode::Char('j'), KeyCode::Char('h')] {
        app.key(key.into());
    }
    app.key(KeyEvent::new(KeyCode::Right, KeyModifiers::ALT));
    assert!(matches!(app.panel, Some(Panel::Effort { level: "high", .. })));
    app.key(KeyCode::Char('1').into());
    app.key(KeyCode::Esc.into());
    assert_eq!(app.settings.thinking, "high");
    app.submit("/thinking".into(), false);
    app.key(KeyCode::Char('3').into());
    app.key(KeyCode::Char('s').into());
    assert_eq!(app.settings.thinking, "low");
    assert_eq!(std::fs::read(&path).unwrap(), before);
    app.submit("/effort status".into(), false);
    assert!(matches!(&app.entries.last().unwrap().item, Item::System{text,..} if text.contains("low (session only)")));
    app.submit("/effort".into(), false);
    app.key(KeyCode::Enter.into());
    assert_eq!(settings::load(&home).unwrap().thinking, "low");
    app.settings.default_thinking = "medium".into();
    app.submit("/effort".into(), false);
    app.key(KeyCode::Char('5').into());
    app.key(KeyCode::Char('s').into());
    assert_eq!(app.settings.thinking, "high");
    assert_eq!(settings::load(&home).unwrap().default_thinking, "");
    app.submit("/clear".into(), false);
    assert_eq!(app.settings.thinking, "medium");
    app.submit("/effort".into(), false);
    app.key(KeyCode::Char('7').into());
    app.key(KeyCode::Enter.into());
    let saved = settings::load(&home).unwrap();
    assert_eq!((saved.default_thinking.as_str(), saved.thinking.as_str()), ("max", "low"));
    app.submit("/clear".into(), false);
    assert_eq!(app.settings.thinking, "max");
    app.submit("/effort high".into(), false);
    app.key(KeyEvent::new(KeyCode::Char('t'), KeyModifiers::ALT));
    assert_eq!(app.settings.thinking, "xhigh");
    assert_eq!(settings::load(&home).unwrap().default_thinking, "high");
    std::fs::remove_dir_all(home).unwrap();
}

/// The cached catalog lists only the models of saved accounts.
fn add_claude_and_a_pool(app: &App) {
    use crate::api::accounts::{Account, POOL, Secret};
    app.client.add(Account { provider: "anthropic".into(), name: "work".into(), secret: Secret::ApiKey("sk".into()) }).unwrap();
    app.client.add(Account { provider: POOL.into(), name: "work".into(), secret: Secret::Pool { url: "https://fleet.example".into(), token: "t".into() } }).unwrap();
}

#[test]
fn shift_tab_steps_the_model_picker_through_provider_tabs() {
    let home = std::env::temp_dir().join(format!("agent-model-tabs-{}", std::process::id()));
    let mut app = test_app(&home);
    add_claude_and_a_pool(&app);
    let model = |provider: &str, id: &str| Model { provider: provider.into(), id: id.into(), accounts: vec!["work".into()], ..Model::default() };
    let cache = home.join(".agents/cache");
    std::fs::create_dir_all(&cache).unwrap();
    std::fs::write(cache.join("models.json"), models::to_cache(&[model("usagefleet", "usagefleet/claude/opus"), model("anthropic", "opus")])).unwrap();
    assert!(app.client.load_cached_catalog("opus"));
    app.open_models(Setting::Model, "", ModelsBack::Close);
    let mut seen = Vec::new();
    for _ in 0..3 {
        app.models_key(KeyCode::BackTab.into());
        let Some(panel) = &app.panel else { panic!() };
        let lines: Vec<String> = app.render_panel(panel, 120, 40).iter().map(text).collect();
        seen.push((lines[1].clone(), lines.iter().filter(|line| line.contains("opus")).count()));
    }
    app.models_key(KeyCode::BackTab.into());
    app.models_key(KeyCode::Enter.into());
    std::fs::remove_dir_all(&home).ok();
    assert_eq!(seen, [("  Model  All   anthropic   usagefleet".into(), 1), ("  Model  All  anthropic   usagefleet ".into(), 1), ("  Model   All   anthropic  usagefleet".into(), 2)]);
    assert_eq!(app.settings.model, "opus");
}

#[test]
fn settings_model_row_saves_default_model_while_model_picks_stay_session_only() {
    let home = std::env::temp_dir().join(format!("agent-settings-default-model-{}", std::process::id()));
    let mut app = test_app(&home);
    add_claude_and_a_pool(&app);
    let model = |provider: &str, id: &str| Model { provider: provider.into(), id: id.into(), accounts: vec!["work".into()], ..Model::default() };
    let cache = home.join(".agents/cache");
    std::fs::create_dir_all(&cache).unwrap();
    std::fs::write(cache.join("models.json"), models::to_cache(&[model("anthropic", "opus"), model("usagefleet", "usagefleet/claude/opus")])).unwrap();
    assert!(app.client.load_cached_catalog("opus"));
    app.update_settings(|s| s.default_model = "opus".into());
    app.open_models(Setting::Model, "usagefleet", ModelsBack::Close);
    app.models_key(KeyCode::Enter.into());
    assert_eq!((app.settings.model.as_str(), settings::load(&home).unwrap().default_model.as_str()), ("usagefleet/claude/opus", "opus"));
    app.open_models(Setting::Model, "usagefleet", ModelsBack::Settings);
    app.models_key(KeyCode::Enter.into());
    let mut saved = settings::load(&home).unwrap();
    std::fs::remove_dir_all(&home).ok();
    saved.reset_to_defaults();
    assert_eq!(saved.model, "usagefleet/claude/opus");
}

#[test]
fn effort_follows_the_model_in_the_picker_completion_and_model_list() {
    let home = std::env::temp_dir().join(format!("agent-579-model-{}", std::process::id()));
    let mut app = test_app(&home);
    let mut catalog = models::parse_codex(&json!({"models":[
        {"slug":"test","visibility":"list","context_window":10000,"default_reasoning_level":"max","supported_reasoning_levels":[{"effort":"max"},{"effort":"low"}]},
        {"slug":"other","visibility":"list","context_window":10000,"supported_reasoning_levels":[{"effort":"none"},{"effort":"high"}]}
    ]}));
    for model in &mut catalog {
        model.accounts.push("work".into());
    }
    let cache = home.join(".agents/cache");
    std::fs::create_dir_all(&cache).unwrap();
    std::fs::write(cache.join("models.json"), models::to_cache(&catalog)).unwrap();
    assert!(app.client.load_cached_catalog("test"));
    app.settings.model = "test".into();
    app.settings.thinking = "xhigh".into();
    app.editor.set("/effort ");
    assert_eq!(app.menu_matches().into_iter().map(|m| m.0).collect::<Vec<_>>(), ["effort low", "effort max"]);
    app.submit("/effort bogus".into(), false);
    assert!(matches!(&app.entries.last().unwrap().item,Item::Error(msg) if msg.ends_with("Levels: low, max")));
    app.submit("/effort".into(), false);
    let lines = app.render_panel(app.panel.as_ref().unwrap(), 40, 40);
    assert!(lines.iter().any(|l| text(l).contains("low (current)")));
    assert!(lines.iter().any(|l| text(l).contains("max (default)")));
    app.key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL));
    assert!(app.panel.is_none());
    app.submit("/effort auto".into(), false);
    assert_eq!(app.settings.thinking, "max");
    app.submit("/model".into(), false);
    app.key(KeyCode::Down.into());
    app.key(KeyCode::Left.into());
    assert!(app.render_panel(app.panel.as_ref().unwrap(), 80, 40).iter().any(|l| text(l).contains("other · off")));
    assert_eq!(app.settings.thinking, "max");
    app.key(KeyCode::Enter.into());
    assert_eq!(app.settings.model, "other");
    assert_eq!(app.settings.thinking, "off");
    assert_eq!(settings::load(&home).unwrap().thinking, "off");
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn shift_arrows_and_their_chords_step_the_effort_unless_rebound_or_in_a_draft_of_several_lines() {
    let home = std::env::temp_dir().join(format!("agent-tui-effort-step-{}", std::process::id()));
    let mut app = test_app(&home);
    std::fs::remove_dir_all(&home).ok();
    app.settings.thinking = "medium".into();
    let _ = app.frame(80, 24);
    let shift = |app: &mut App, code| app.key(KeyEvent::new(code, KeyModifiers::SHIFT));
    let chord = |app: &mut App, sign| {
        app.key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::CONTROL));
        app.key(KeyEvent::from(KeyCode::Char(sign)));
    };

    shift(&mut app, KeyCode::Up);
    assert_eq!(app.settings.thinking, "high");
    assert!(app.hint.as_ref().is_some_and(|(text, _)| text.starts_with("Effort: high")));
    app.editor.set("one line");
    shift(&mut app, KeyCode::Down);
    chord(&mut app, '-');
    assert_eq!(app.settings.thinking, "low");
    chord(&mut app, '=');
    assert_eq!((app.settings.thinking.as_str(), app.editor.text().as_str()), ("medium", "one line"));
    for _ in 0..THINKING_LEVELS.len() {
        shift(&mut app, KeyCode::Up);
    }
    assert_eq!(app.settings.thinking, "max", "the top level is the end, not a turn back to off");

    app.editor.set("two\nlines");
    shift(&mut app, KeyCode::Up);
    shift(&mut app, KeyCode::Down);
    assert_eq!(app.settings.thinking, "max");
    app.editor.set("");
    (app.keymap, _) = keybindings::Keymap::parse(r#"{"chat:effortDown": null, "chat:effortUp": "ctrl+up"}"#);
    app.settings.thinking = "low".into();
    shift(&mut app, KeyCode::Up);
    shift(&mut app, KeyCode::Down);
    assert_eq!(app.settings.thinking, "low");
    app.key(KeyEvent::new(KeyCode::Up, KeyModifiers::CONTROL));
    assert_eq!(app.settings.thinking, "medium");
}

#[test]
fn effort_slider_tracks_the_label_and_confirms_ultracode_only_for_the_session() {
    let home = std::env::temp_dir().join(format!("agent-579-slider-{}", std::process::id()));
    let mut app = test_app(&home);
    let (send, recv) = mpsc::channel();
    app.commands = send;
    app.submit("/effort high".into(), false);
    app.submit("/effort".into(), false);
    app.key(KeyCode::Tab.into());
    app.key(KeyCode::Esc.into());
    assert!(!app.ultracode);
    let every: Vec<Value> = THINKING_LEVELS.iter().map(|level| json!({"effort": if *level == "off" { "none" } else { level }})).collect();
    let mut catalog = models::parse_codex(&json!({"models": [{"slug": "deep", "visibility": "list", "context_window": 10000, "supported_reasoning_levels": every}]}));
    catalog[0].accounts.push("work".into());
    std::fs::create_dir_all(home.join(".agents/cache")).unwrap();
    std::fs::write(home.join(".agents/cache/models.json"), models::to_cache(&catalog)).unwrap();
    assert!(app.client.load_cached_catalog("deep"));
    let unlisted = std::mem::replace(&mut app.settings.model, "deep".into());
    app.submit("/thinking".into(), false);
    for (columns, levels) in [40, 80, 120].into_iter().flat_map(|columns| [(columns, &THINKING_LEVELS[..]), (columns, &COMMON_LEVELS[..])]) {
        app.settings.model = if levels.len() == THINKING_LEVELS.len() { "deep".into() } else { unlisted.clone() };
        for (i, level) in levels.iter().enumerate() {
            app.key(KeyCode::Char((b'1' + i as u8) as char).into());
            let lines = app.render_panel(app.panel.as_ref().unwrap(), columns, 40);
            assert!(lines.iter().all(|l| line_width(l) <= columns));
            let track = lines.iter().position(|l| text(l).contains('▲')).unwrap();
            let at = text(&lines[track]).chars().position(|c| c == '▲').unwrap();
            let labels = text(&lines[track + 1]);
            assert_eq!(&labels[at - (level.len() - 1) / 2..][..level.len()], *level);
            app.key(KeyCode::Tab.into());
            assert_eq!(lines.len(), app.render_panel(app.panel.as_ref().unwrap(), columns, 40).len());
            app.key(KeyCode::Tab.into());
        }
    }
    app.key(KeyCode::Tab.into());
    app.key(KeyCode::Enter.into());
    assert!(app.ultracode);
    assert_eq!(app.settings.thinking, "max");
    assert_eq!(settings::load(&home).unwrap().thinking, "max");
    app.submit("Check the parser".into(), false);
    assert!(recv.try_iter().any(|cmd| matches!(cmd,Command::Prompt(body,..) if body.contains(ULTRACODE_NOTE))));
    app.working = None;
    app.submit("/clear".into(), false);
    assert!(!app.ultracode);
    assert_eq!(app.settings.thinking, "max");
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn settings_arrows_navigate_without_changing_values() {
    let home = std::env::temp_dir().join(format!("agent-settings-arrows-{}", std::process::id()));
    let mut app = test_app(&home);
    app.settings.skill_profiles.insert("test".into(), vec![]);
    let before = app.settings.auto_compact;
    app.submit("/settings".into(), false);
    app.key(KeyCode::Down.into());
    assert!(matches!(app.panel, Some(Panel::Settings { row: Setting::Model, .. })));
    app.key(KeyCode::Up.into());
    app.key(KeyCode::Left.into());
    assert_eq!(app.settings.auto_compact, before);
    assert!(matches!(app.panel, Some(Panel::SettingsInfo(ref info)) if info.tab == 0));
    app.key(KeyCode::Left.into());
    assert!(matches!(app.panel, Some(Panel::Profiles { .. })));
    app.key(KeyCode::Char(' ').into());
    app.key(KeyCode::Right.into());
    assert_eq!(app.settings.active_profiles, ["test"]);
    assert!(matches!(app.panel, Some(Panel::SettingsInfo(ref info)) if info.tab == 0));
    app.key(KeyCode::Right.into());
    for key in [KeyCode::Char('a'), KeyCode::Left, KeyCode::Char('c')] {
        app.key(key.into());
    }
    assert!(matches!(app.panel, Some(Panel::Settings { query: Some(ref input), .. }) if input.text() == "ca"));
    app.key(KeyCode::Esc.into());
    app.key(KeyCode::Right.into());
    assert!(matches!(app.panel, Some(Panel::SettingsInfo(ref info)) if info.tab == 2));
    // Up/Down moves cleanly between List <-> Search <-> Tabs.
    app.key(KeyCode::Left.into());
    assert!(matches!(app.panel, Some(Panel::Settings { focus: SettingsFocus::List, .. })));
    app.key(KeyCode::Up.into());
    assert!(matches!(app.panel, Some(Panel::Settings { focus: SettingsFocus::Search, .. })));
    app.key(KeyCode::Up.into());
    assert!(matches!(app.panel, Some(Panel::Settings { focus: SettingsFocus::Tabs, .. })));
    app.key(KeyCode::Down.into());
    assert!(matches!(app.panel, Some(Panel::Settings { focus: SettingsFocus::Search, .. })));
    app.key(KeyCode::Down.into());
    assert!(matches!(app.panel, Some(Panel::Settings { focus: SettingsFocus::List, .. })));
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn config_scrolls_and_search_owns_spaces_until_escape() {
    let home = std::env::temp_dir().join(format!("agent-579-config-{}", std::process::id()));
    let mut app = test_app(&home);
    app.submit("/config".into(), false);
    let screen = |app: &mut App, w, h| app.frame(w, h).0.iter().map(text).collect::<Vec<_>>().join("\n");
    let wide = screen(&mut app, 108, 32);
    assert!(wide.contains("Search settings…") && wide.contains("→ Auto-compact") && wide.contains("↓ ") && wide.contains("Thinking level"), "{wide}");
    let before = app.settings.auto_compact;
    app.key(KeyCode::Char(' ').into());
    assert_ne!(before, app.settings.auto_compact);
    assert_eq!(settings::load(&home).unwrap().auto_compact, !before);
    app.key(KeyCode::End.into());
    let narrow = screen(&mut app, 40, 18);
    assert!(narrow.contains("↑ ") && narrow.contains("→ Voice language") && narrow.ends_with("esc close"), "{narrow}");
    for c in "/thinking level".chars() {
        app.key(KeyCode::Char(c).into());
    }
    let filtered = screen(&mut app, 80, 24);
    assert!(filtered.contains("→ Thinking level") && !filtered.contains("Auto-compact"), "{filtered}");
    let before = app.settings.thinking.clone();
    app.key(KeyCode::Enter.into());
    assert_eq!(before, app.settings.thinking);
    assert!(matches!(app.panel, Some(Panel::SettingChoices { row: Setting::Thinking, .. })));
    app.key(KeyCode::Home.into());
    app.key(KeyCode::Down.into());
    app.key(KeyCode::Enter.into());
    assert_eq!(app.settings.thinking, app.efforts().levels[1]);
    assert!(matches!(app.panel, Some(Panel::Settings { query: Some(ref input), .. }) if input.text() == "thinking level"));
    app.key(KeyCode::Esc.into());
    assert!(matches!(app.panel, Some(Panel::Settings { row: Setting::Thinking, query: None, focus: SettingsFocus::List })));
    app.key(KeyCode::BackTab.into());
    assert!(screen(&mut app, 80, 24).contains("Version"));
    app.key(KeyCode::Tab.into());
    app.key(KeyCode::Esc.into());
    assert!(app.panel.is_none());
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn config_theme_picker_browses_before_saving_and_returns_to_search() {
    let home = std::env::temp_dir().join(format!("agent-config-theme-{}", std::process::id()));
    let mut app = test_app(&home);
    app.submit("/settings".into(), false);
    app.paste("Theme");
    let before = app.settings.theme.clone();
    app.key(KeyCode::Enter.into());
    let lines = app.frame(44, 18).0;
    assert!(lines.iter().any(|line| text(line).contains(&format!("→ {before}")) && text(line).contains('✓')));
    app.key(KeyCode::End.into());
    app.key(KeyCode::Esc.into());
    assert_eq!(app.settings.theme, before);
    assert_eq!(settings::load(&home).unwrap().theme, before);
    assert!(matches!(app.panel, Some(Panel::Settings { row: Setting::Theme, query: Some(ref input), .. }) if input.text() == "Theme"));
    app.key(KeyCode::Enter.into());
    app.key(KeyCode::End.into());
    app.key(KeyCode::Enter.into());
    assert_eq!(app.settings.theme, "ansi");
    assert_eq!(settings::load(&home).unwrap().theme, "ansi");
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn profile_columns_align_states_and_right_align_counts_by_terminal_width() {
    let home = std::env::temp_dir().join(format!("agent-579-profile-columns-{}", std::process::id()));
    let mut app = test_app(&home);
    app.skills = (0..83)
        .map(|i| Skill {
            name: format!("skill-{i}"),
            description: String::new(),
            path: home.join("SKILL.md"),
            model_invocable: true,
            shadows: None,
            source: None,
            arguments: Vec::new(),
            argument_hint: None,
        })
        .collect();
    for (name, count) in [("bug-hunt", 83), ("matt", 27), ("seo", 7), ("世界", 1), ("very-long-profile-name-for-truncation", 0)] {
        app.settings.skill_profiles.insert(name.into(), app.skills.iter().take(count).map(|s| s.name.clone()).collect());
    }
    app.settings.toggle_profile("matt");
    for columns in [40, 100] {
        let lines = app.profiles_panel(&1, &None, &false, columns);
        let mut positions = Vec::new();
        for line in &lines {
            let row = text(line);
            if let Some((before, _)) = row.rsplit_once(" skill")
                && (row.ends_with(" skills") || row.ends_with(" skill"))
            {
                let state = if row.contains("matt") { "on " } else { "off " };
                positions.push((width(before.split_once(state).unwrap().0), width(before)));
                assert!(line_width(line) <= columns);
            }
        }
        assert_eq!(positions.len(), 5);
        assert!(positions.windows(2).all(|p| p[0] == p[1]), "{positions:?}");
    }
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn settings_stats_switches_models_ranges_and_scrolls_to_the_last_row() {
    let home = std::env::temp_dir().join(format!("agent-579-stats-{}", std::process::id()));
    let mut app = test_app(&home);
    let now = crate::process::now_ms();
    let usage = Usage { input: 4200, output: 100, ..Usage::default() };
    std::fs::create_dir_all(&app.sessions_dir).unwrap();
    std::fs::write(
        app.sessions_dir.join("sample.jsonl"),
        format!("{}\n{}\n{}\n", usage::entry("recent", usage, now), usage::entry("older", usage, now - 10 * 86400000), json!({"type":"tool_time","ms":125,"timestamp":now})),
    )
    .unwrap();
    let totals = usage::totals(&app.sessions_dir, "sample", now);
    app.panel = Some(Panel::SettingsInfo(settings_info::Info { tab: 2, totals: Some(totals), ..Default::default() }));
    let screen = |app: &mut App, w, h| {
        app.size = (w, h);
        let lines = app.frame(w, h).0;
        assert!(lines.iter().all(|l| line_width(l) <= w));
        lines.iter().map(text).collect::<Vec<_>>().join("\n")
    };
    assert!(screen(&mut app, 90, 35).contains("100.0%  recent"));
    app.key(KeyCode::Right.into());
    assert!(screen(&mut app, 90, 35).contains("Sessions: 1"));
    assert!(screen(&mut app, 90, 35).contains("Tool time: 125ms"));
    app.key(KeyCode::Down.into());
    app.key(KeyCode::Right.into());
    let plot = screen(&mut app, 90, 35);
    assert!(plot.contains("Tokens per day") && plot.contains("older (50.0%)"), "{plot}");
    app.key(KeyCode::Char('r').into());
    let week = screen(&mut app, 90, 35);
    assert!(week.contains("recent (100.0%)") && !week.contains("older ("), "{week}");
    screen(&mut app, 40, 16);
    for _ in 0..3 {
        app.key(KeyCode::PageDown.into());
    }
    assert!(screen(&mut app, 40, 16).contains("Cache "));
    app.key(KeyCode::PageUp.into());
    assert!(!screen(&mut app, 40, 16).contains("Cache "));
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn permissions_lists_rules_by_source_and_edits_only_global_ones_and_session_grants() {
    let home = std::env::temp_dir().join(format!("agent-permissions-panel-{}", std::process::id()));
    std::fs::create_dir_all(home.join(".agents")).unwrap();
    std::fs::write(home.join(".agents/settings.json"), r#"{"permissions": {"deny": ["Bash(rm*)"]}}"#).unwrap();
    let mut app = test_app(&home);
    app.settings.permissions.deny.push("Read(.env*)".into());
    let ls = crate::agent::permissions::request_for("Bash", &json!({"command": "ls"}), &[]).unwrap();
    app.grants.lock().unwrap().add(&ls);
    let saved_deny = |home: &Path| settings::load(home).unwrap().permissions.deny;
    let screen = |app: &mut App| app.frame(100, 30).0.iter().map(text).collect::<Vec<_>>().join("\n");
    let type_rule = |app: &mut App, rule: &str| {
        app.key(KeyCode::Char('a').into());
        for c in rule.chars() {
            app.key(KeyCode::Char(c).into());
        }
        app.key(KeyCode::Enter.into());
    };

    app.submit("/permissions".into(), false);
    assert!(screen(&mut app).contains("✓ ") && screen(&mut app).contains("accept edits"));
    let tab = |app: &App| matches!(&app.panel, Some(Panel::Permissions(panel)) if panel.tab == 0);
    for (away, back) in [(KeyCode::Tab, KeyCode::BackTab), (KeyCode::Left, KeyCode::Right)] {
        app.key(away.into());
        assert!(!tab(&app));
        app.key(back.into());
        assert!(tab(&app));
    }
    app.key(KeyCode::Down.into());
    app.key(KeyCode::Enter.into());
    assert_eq!(app.settings.permission_mode, crate::agent::permissions::MODES[1]);
    for _ in 0..3 {
        app.key(KeyCode::Right.into());
    }
    let deny = screen(&mut app);
    assert!(deny.contains("Bash(rm*)") && deny.contains("global") && deny.contains("Read(.env*)") && deny.contains("project, read-only"), "{deny}");
    app.key(KeyCode::Down.into());
    app.key(KeyCode::Char('d').into());
    assert_eq!(app.settings.permissions.deny, ["Bash(rm*)", "Read(.env*)"], "a project rule is read-only");
    type_rule(&mut app, "Edit(secrets/**)");
    assert_eq!(saved_deny(&home), ["Bash(rm*)", "Edit(secrets/**)"], "the project rule stays out of the global file");
    app.key(KeyCode::Up.into());
    app.key(KeyCode::Up.into());
    app.key(KeyCode::Char('d').into());
    assert_eq!(saved_deny(&home), ["Edit(secrets/**)"]);
    type_rule(&mut app, "Read(.env");
    assert!(matches!(&app.panel, Some(Panel::Permissions(PermissionsPanel { adding: Some(_), .. }))), "a rule that does not parse stays in the field");
    app.key(KeyCode::Esc.into());
    app.key(KeyCode::Right.into());
    assert!(screen(&mut app).contains("bash:ls"));
    app.key(KeyCode::Char('d').into());
    let granted = app.grants.lock().unwrap().allows(&ls);
    std::fs::remove_dir_all(&home).ok();
    assert!(!granted, "a removed grant asks again");
}
