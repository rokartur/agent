use ade_core::event::Limits;
use ade_host::providers::{AccountLimits, FailoverPolicy, Step};

use super::*;

const NOW: i64 = 1_798_113_600_000;
const SECONDS: u64 = NOW as u64 / 1000;

pub fn entry(id: &str, name: &str) -> ProviderEntry {
    ProviderEntry {
        accent: String::new(),
        project_enabled: Default::default(),
        id: id.into(),
        name: name.into(),
        t3: Some("codex".into()),
        custom: false,
        offered: true,
        run: RunPath::Codex,
        command: vec!["codex".into(), "app-server".into()],
        runs: vec!["codex".into(), "app-server".into()],
        program: "codex".into(),
        path: Some("~/.local/bin/codex".into()),
        install: "npm install -g @openai/codex".into(),
        enabled: true,
        accounts_supported: true,
        accounts: vec!["work".into(), "personal".into()],
        default_account: "work".into(),
        can_login: true,
        can_logout: true,
        login_methods: vec!["device".into()],
        models: ModelSource::Codex,
        env: Vec::new(),
        note: String::new(),
    }
}

fn codex() -> ProviderEntry {
    entry("codex", "Codex")
}

fn status() -> ProviderStatus {
    ProviderStatus {
        id: "codex".into(),
        account: "work".into(),
        checked_at: NOW as u64 - 3 * 60_000,
        health: Health::Ready,
        headline: "Signed in as dev@example.test · Pro".into(),
        version: "0.179.0".into(),
        auth: Auth { state: AuthState::SignedIn, method: "ChatGPT".into(), email: "dev@example.test".into(), plan: "Pro".into() },
        ..ProviderStatus::default()
    }
}

fn limit(used: f64) -> Limit {
    Limit { window: "5h".into(), used, resets_at: SECONDS + 2 * 3600 }
}

fn limits() -> SessionLimits {
    let account = |name: &str, current| AccountLimits { name: name.into(), current, limits: None, limited: current, resets_at: 0 };
    SessionLimits {
        session: "s1".into(),
        agent: "Codex".into(),
        account: "work".into(),
        agent_cli: false,
        slash_commands: false,
        accounts_supported: true,
        chatgpt: false,
        limits: Some(Limits { windows: vec![limit(100.)], credits: String::new(), reached: true }),
        seq: 7,
        resets_at: SECONDS + 2 * 3600,
        running: false,
        accounts: vec![account("work", true), account("personal", false)],
        policy: FailoverPolicy::default(),
        suggestion: Suggestion::SwitchAccount { account: "personal".into() },
    }
}

fn stopped() -> Resend {
    Resend { text: "go on".into(), attachments: Vec::new(), actions: Vec::new(), draft: false }
}

fn reply(choices: &[(&str, &str)]) -> SessionReply {
    let choices: Vec<_> = choices.iter().map(|(label, command)| serde_json::json!({"label": label, "command": command})).collect();
    serde_json::from_value(serde_json::json!({"text": "", "choices": choices, "started": false, "reloading": false})).unwrap()
}

#[test]
fn a_window_is_named_as_the_agents_name_it() {
    assert_eq!(["5h", "7d", "45m", "weekly", "", "h"].map(window_name), ["5-hour window", "7-day window", "45-minute window", "weekly window", "Window", "h window"]);
}

#[test]
fn a_reset_is_said_from_now_and_an_unknown_one_not_at_all() {
    let said = |after: i64| format_reset((SECONDS as i64 + after) as u64, NOW);
    assert_eq!(format_reset(0, NOW), "");
    assert_eq!([said(-60), said(30 * 60), said(2 * 3600 + 5 * 60)], ["resets now", "resets in 30 min", "resets in 2 h 5 min"]);
    assert_eq!([said(3 * 3600), said(50 * 3600), said(24 * 3600)], ["resets in 3 h", "resets in 2 d 2 h", "resets in 1 d"]);
}

#[test]
fn the_used_percent_is_whole_and_stays_in_its_bounds() {
    assert_eq!([41.5, 104.6, -3., f64::NAN].map(|used| used_percent(&limit(used))), [42, 100, 0, 0]);
    assert_eq!([10, 80, 100].map(limit_tone), [Tone::Neutral, Tone::Warning, Tone::Danger]);
}

#[test]
fn a_row_says_what_is_known_before_a_check_then_the_check() {
    let off = ProviderEntry { enabled: false, ..codex() };
    let absent = ProviderEntry { path: None, ..codex() };
    let found = status();
    assert_eq!(row_status(&off, Some(&found), ""), ("Turned off".into(), Health::Disabled));
    assert_eq!(row_status(&absent, None, ""), ("Not installed".into(), Health::Missing));
    assert_eq!(row_status(&codex(), None, ""), ("Checking…".into(), Health::Unknown));
    assert_eq!(row_status(&codex(), None, "No answer."), ("No answer.".into(), Health::Error));
    assert_eq!(row_status(&codex(), Some(&found), "old"), ("Signed in as dev@example.test · Pro".into(), Health::Ready));
}

#[test]
fn agent_leads_only_where_the_window_offers_a_few() {
    let view = |hidden: bool| ProvidersView {
        providers: vec![codex(), ProviderEntry { offered: !hidden, ..entry("kiro", "Kiro") }, entry("agent-serve", "Agent")],
        failover: FailoverPolicy::default(),
        providers_locked: false,
        agents_locked: false,
        max_mode: String::new(),
    };
    let ids = |view: &ProvidersView| offered_providers(view).into_iter().map(|entry| entry.id).collect::<Vec<_>>();
    assert_eq!(ids(&view(false)), ["codex", "kiro", "agent-serve"]);
    assert_eq!(ids(&view(true)), ["agent-serve", "codex"]);
}

#[test]
fn arrows_home_and_end_move_within_the_list() {
    let moves = [("down", 0), ("down", 2), ("up", 0), ("home", 2), ("end", 0), ("a", 0)].map(|(key, at)| move_index(key, at, 3));
    assert_eq!(moves, [Some(1), Some(2), Some(0), Some(0), Some(2), None]);
    assert_eq!(move_index("down", 0, 0), None);
}

#[test]
fn the_shown_account_is_the_picked_one_while_it_is_listed() {
    let shown = |picked: Option<&str>| shown_account(&codex(), picked.map(str::to_string).as_ref());
    assert_eq!([shown(None), shown(Some("personal")), shown(Some("")), shown(Some("removed"))], ["work", "personal", "", "work"]);
    assert_eq!(account_label(""), "Default login");
}

#[test]
fn a_sign_in_is_said_from_what_the_probe_found() {
    let auth = |state, method: &str| Auth { state, method: method.into(), ..Auth::default() };
    assert_eq!(auth_text(None), "Not checked yet");
    assert_eq!(auth_text(Some(&status().auth)), "Signed in as dev@example.test · Pro");
    assert_eq!(auth_text(Some(&auth(AuthState::SignedIn, "API key"))), "Signed in with API key");
    assert_eq!(auth_text(Some(&auth(AuthState::SignedOut, ""))), "Not signed in");
    assert_eq!([method_label("device"), method_label("other")], ["Sign in with a device code", "Sign in with other"]);
}

#[test]
fn a_plain_secret_is_told_apart_from_a_value() {
    let label = |source: &str, secret| source_label(&EnvVar { name: "X".into(), source: source.into(), secret });
    assert_eq!([label("keychain", true), label("1password", true), label("value", false), label("value", true)], ["Keychain", "1Password", "Value", "Plain value: move it to the Keychain"]);
}

#[test]
fn a_models_efforts_mark_the_default() {
    let efforts = ["low", "medium", "high"].map(str::to_string).to_vec();
    assert_eq!(efforts_text(&Model::default()), "");
    assert_eq!(efforts_text(&Model { efforts, default_effort: "medium".into(), ..Model::default() }), "Reasoning: low, medium (default), high");
}

#[test]
fn a_local_command_takes_its_arguments_a_line_each_as_written() {
    assert_eq!(command_lines(" dsh ", "--profile\r\nwork space\n\nacp\n"), ["dsh", "--profile", "work space", "acp"]);
    assert_eq!(command_lines("devin", ""), ["devin"]);
}

#[test]
fn diagnostics_hold_what_was_found_and_no_variables_value() {
    let entry = ProviderEntry { env: vec![EnvVar { name: "ANTHROPIC_API_KEY".into(), source: "keychain".into(), secret: true }], ..codex() };
    let step = |name: &str, ok, detail: &str| Step { name: name.into(), ok, detail: detail.into() };
    let found = ProviderStatus { steps: vec![step("Program", true, "~/.local/bin/codex"), step("Start", false, "exited with 1: [secret]")], ..status() };
    let text = diagnostics(&entry, Some(&found));
    for line in
        ["Codex (codex, T3 codex)", "Program: ~/.local/bin/codex", "Account: work", "ok   Program: ~/.local/bin/codex", "fail Start: exited with 1: [secret]", "Checked: 2026-12-24T11:57:00.000Z"]
    {
        assert!(text.lines().any(|found| found == line), "{line} in {text}");
    }
    assert!(!text.contains("ANTHROPIC_API_KEY"));
    assert!(diagnostics(&ProviderEntry { path: None, ..codex() }, None).contains("codex is not on PATH"));
    assert_eq!([format_checked(NOW as u64 - 3 * 60_000, NOW), format_checked(NOW as u64 - 10_000, NOW)], ["checked 3 min ago", "checked just now"]);
}

#[test]
fn the_clis_panels_become_accounts_and_models() {
    let accounts = cli_accounts(&reply(&[
        ("✓ openai · work · working", "/account [\"openai\",\"work\"]"),
        ("anthropic · personal · limited", "/account [\"anthropic\",\"personal\"]"),
        ("Add an account", "/login"),
        ("broken", "/account [nope"),
    ]));
    let read: Vec<_> = accounts.iter().map(|account| (account.provider.as_str(), account.name.as_str(), account.state.as_str(), account.current)).collect();
    assert_eq!(read, [("openai", "work", "working", true), ("anthropic", "personal", "limited", false)]);
    let models = reply(&[("gpt-5.5", "/model set gpt-5.5"), ("Add a provider", "/login")]);
    assert_eq!(cli_models(&models).iter().map(|model| model.label.as_str()).collect::<Vec<_>>(), ["gpt-5.5"]);
}

#[test]
fn the_banner_shows_for_a_reached_limit_until_that_record_is_dismissed() {
    assert!(banner_shows(&limits(), 0) && !banner_shows(&limits(), 7));
    assert!(banner_shows(&SessionLimits { seq: 8, ..limits() }, 7));
    assert!(!banner_shows(&SessionLimits { limits: Some(Limits::default()), ..limits() }, 0));
    assert!(!banner_shows(&SessionLimits { limits: None, ..limits() }, 0));
}

#[test]
fn the_banner_words_what_the_failover_offers_and_did() {
    assert_eq!(suggestion_text(&Suggestion::SwitchAccount { account: String::new() }, NOW), "Switch to Default login");
    assert_eq!(suggestion_text(&Suggestion::Wait { until: SECONDS + 600 }, NOW), "Every account is limited: resets in 10 min");
    let outcome = |done, resend, confirm| outcome_text(&FailoverOutcome { done, resend, confirm, limits: limits() });
    let moved = || Done::SwitchedAccount { from: "work".into(), to: "personal".into() };
    let there = "Moved to personal: the next prompt runs there.";
    assert_eq!(outcome(moved(), None, None), there);
    assert_eq!(outcome(moved(), Some(stopped()), None), format!("{there} Sending the prompt the limit stopped once more."));
    assert_eq!(outcome(moved(), None, Some(stopped())), format!("{there} The prompt the limit stopped goes once more only if you confirm it."));
    assert_eq!(outcome(Done::Nothing { reason: "A turn is running.".into() }, None, None), "A turn is running.");
}

#[test]
fn a_stopped_prompt_says_why_it_waits_and_what_may_happen_twice() {
    let acted = Resend { actions: vec!["cargo test".into()], draft: true, ..stopped() };
    assert!(confirm_lines(&stopped()).is_empty());
    assert_eq!(confirm_lines(&acted).len(), 2);
    let many = ["a", "b", "c", "d", "e", "f"].map(str::to_string);
    assert_eq!(listed_actions(&many), ["a", "b", "c", "d", "and 2 more"]);
    assert_eq!(listed_actions(&many[..4]), ["a", "b", "c", "d"]);
}

#[test]
fn the_stopped_prompt_is_quoted_by_its_first_line_or_what_it_attached() {
    let line = |text: &str, files: usize| prompt_line(&Resend { text: text.into(), attachments: vec!["/blobs/a.png".into(); files], ..stopped() });
    assert_eq!([line("\n  fix the build \nthen push", 0), line(" ", 1), line("", 2)], ["fix the build", "One attachment", "2 attachments"]);
}

#[test]
fn a_refused_send_says_why_and_that_nothing_runs_twice() {
    let after = "It is not retried, so nothing runs twice, and your draft stays as it is.";
    assert_eq!(resend_failed("A turn is running."), format!("A turn is running. {after}"));
    assert_eq!(resend_failed("no session s1"), format!("no session s1. {after}"));
    assert_eq!(resend_failed("  "), format!("The window refused it. {after}"));
}
