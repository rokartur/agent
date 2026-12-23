//! A session's usage limits and what its failover does about them: the latest `limits` record of its log, the limits
//! the window saw of each account of its agent, and then the next account, a wait for the reset or the fallback agent,
//! as `providers.failover` says. A switch moves the session from its next start, as switching agents does, and never
//! widens what it may do: its mode and `max_mode` stay as they are.

use std::sync::Mutex;

use ade_core::agents;
use ade_core::event::{Event, Limits, Record, SUBAGENT};
use ade_core::log::redact;
use ade_core::store::{self, SessionMeta, Store};
use tauri::{AppHandle, Manager};

use super::{AccountLimits, AllLimited, Done, FailoverMode, FailoverOutcome, FailoverPolicy, Probes, Resend, RunPath, SessionLimits, Suggestion, catalog, config};

/// How long a used-up limit that names no reset keeps its account out of the rotation: the shortest window.
const UNKNOWN_RESET_MS: u64 = 5 * 60 * 60 * 1000;

/// How a turn that a limit stopped ends: with an error, or `aborted` when a crash left it open. A turn the user
/// cancelled, or one that ended for any other reason, is never sent again.
const STOPPED: [&str; 2] = ["error", "aborted"];

/// The tool kinds that only look: reading, searching and thinking change nothing, and a subagent's own calls count
/// apart. A tool of any other kind, `fetch` and `other` included, may have changed something.
const LOOKS: [&str; 4] = ["read", "search", "think", SUBAGENT];

/// Session `id`'s limits and what its failover would do now.
pub(super) fn limits(app: &AppHandle, id: &str) -> Result<SessionLimits, String> {
    state(app, id).map(|(limits, _, _)| limits)
}

/// Runs the failover for session `id`'s limits record `seq`: once per record, in `auto` mode, while no turn runs. The
/// prompt the limit stopped goes back to the window to send once more only when nothing of its turn could happen twice;
/// otherwise the user decides, and a new draft stays as it is either way.
pub(super) async fn run(app: &AppHandle, id: &str, seq: u64, requested: Option<&str>) -> Result<FailoverOutcome, String> {
    let (now, records, draft) = state(app, id)?;
    if now.seq == 0 || now.seq != seq {
        return nothing("A newer limits record came: the failover acts on the latest one.", now);
    }
    if let Some(chosen) = requested {
        if !matches!(&now.suggestion,Suggestion::SwitchModel{model} if model==chosen) {
            return Err("The suggested model changed. Review the new limit.".into());
        }
    } else if now.policy.mode != FailoverMode::Auto {
        return nothing("The failover asks first: pick what to do in the banner.", now);
    }
    if now.running {
        return nothing("A turn is running: the failover waits for it to end.", now);
    }
    if !first_time(&app.state::<Probes>(), id, seq) {
        return nothing("The failover already acted on this limit.", now);
    }
    let done = match &now.suggestion {
        Suggestion::SwitchModel { model } => {
            crate::ipc::switch_fallback_model(app, id, model.clone()).await?;
            let mut store = app.state::<Mutex<Store>>().inner().lock().unwrap();
            let mut meta = store.session(id).ok_or("The session was closed.")?;
            remember_prior_limit(&mut meta, &records);
            store.save_session(meta)?;
            Done::SwitchedModel { model: model.clone() }
        }
        Suggestion::SwitchAccount { account } => {
            switch_account(app, id, account)?;
            Done::SwitchedAccount { from: now.account.clone(), to: account.clone() }
        }
        Suggestion::SwitchAgent { name, command } => {
            crate::ipc::switch_agent(app.clone(), id.to_string(), command.clone())?;
            Done::SwitchedAgent { name: name.clone() }
        }
        Suggestion::Wait { .. } => return nothing("Every account is limited: the session waits for the earliest reset.", now),
        Suggestion::Stop => return nothing("Every account is limited: the failover stops here.", now),
        Suggestion::None => return nothing("There is nothing to switch to.", now),
    };
    let stopped = if requested.is_none() && now.policy.resume { unanswered(&records) } else { None };
    let (resend, confirm) = resume(stopped, &draft);
    Ok(FailoverOutcome { done, resend, confirm, limits: limits(app, id)? })
}

/// An outcome that changed nothing, and why.
fn nothing(reason: &str, limits: SessionLimits) -> Result<FailoverOutcome, String> {
    Ok(FailoverOutcome { done: Done::Nothing { reason: reason.to_string() }, resend: None, confirm: None, limits })
}

/// Moves session `id` to `account` of its agent from its next start, as ADE's own window does: refused while a turn
/// runs; after a prompt, a handoff record says so and the next prompt carries the history to the new login.
pub(super) fn switch_account(app: &AppHandle, id: &str, account: &str) -> Result<(), String> {
    switch_checked(app, id, account, None)
}

pub(super) fn switch_checked(app: &AppHandle, id: &str, account: &str, grok_from: Option<&str>) -> Result<(), String> {
    let store = app.state::<Mutex<Store>>();
    let mut store = store.lock().unwrap();
    let mut meta = store.session(id).ok_or_else(|| format!("There is no session {id}."))?;
    if let Some(expected) = grok_from {
        super::grok::check_switch(&store, &meta, expected, account)?;
    }
    if store.running().contains(id) {
        return Err("A turn is running: switch the account once it ends.".into());
    }
    let command = crate::ipc::command_of(&meta);
    if agents::attaches(&command) {
        return Err("Agent CLI switches its accounts itself: pick one with /account in the session.".into());
    }
    let known = agents::known(&command).filter(|known| !known.home.is_empty());
    let known = known.ok_or_else(|| format!("{} keeps one login of its own, so it has no accounts here.", agents::name(&command)))?;
    if meta.account == account {
        // Said again, it is the user's own choice all the same.
        return if crate::bots::account_chosen(&mut meta) { store.save_session(meta) } else { Ok(()) };
    }
    let listed = store.settings(Some(meta.project())).agents.get(known.name).is_some_and(|own| own.accounts.iter().any(|listed| listed == account));
    if !account.is_empty() && !listed {
        return Err(format!("{} has no account {account}.", known.name));
    }
    let sessions = app.state::<crate::ipc::Sessions>();
    let records = sessions.records(&store, &meta)?;
    let prompted = records.iter().any(|record| matches!(record.event, Event::User { .. }));
    let mut target = meta.clone();
    target.account = account.to_string();
    let chatgpt = super::chatgpt::runs(&store, &target);
    let shared = !chatgpt && !on_chatgpt(&store, &meta) && super::profile::same_history(&store, known.name, &meta.account, account)?;
    if known.name == "Claude Code" && !shared && (prompted || !meta.agent_session.is_empty()) {
        return Err("This Claude session belongs to another CLAUDE_CONFIG_DIR. Choose an account with the same home or start a new session.".into());
    }
    let name = |account: &str| if account.is_empty() { "the default account".to_string() } else { account.to_string() };
    let (from, to) = (name(&meta.account), name(account));
    remember_prior_limit(&mut meta, &records);
    meta.account = account.to_string();
    if !shared {
        leave_history(&store, &sessions, &mut meta, prompted, from, to)?;
        mark_chatgpt(&mut meta, chatgpt);
    }
    crate::bots::account_chosen(&mut meta);
    store.save_session(meta)?;
    sessions.forget(id);
    Ok(())
}

/// The next start opens a new session of the agent, for its login keeps other conversations; the next prompt carries
/// this one's history.
fn leave_history(store: &Store, sessions: &crate::ipc::Sessions, meta: &mut SessionMeta, prompted: bool, from: String, to: String) -> Result<(), String> {
    if prompted {
        let (mut log, stored) = store.open_session(&meta.id)?;
        let seq = stored.last().map_or(0, |record| record.seq + 1);
        let record = Record { seq, at: store::now_ms(), event: Event::Handoff { from, to, fresh: false } };
        log.append(std::slice::from_ref(&record))?;
        log.sync()?;
        // The recorder of the agent that starts next continues after it: an open thread learns of it only here.
        sessions.announce(&meta.id, &[record]);
    }
    meta.agent_session.clear();
    meta.handoff |= prompted;
    Ok(())
}

/// Whether the session's agent last started on the ChatGPT connection, whose home keeps conversations of its own.
const CHATGPT: &str = "codex_chatgpt";

/// A thread without the mark is older than it, or has never been on the connection: the connection's home tells. A
/// thread that another agent took over may still carry the mark.
fn on_chatgpt(store: &Store, meta: &SessionMeta) -> bool {
    super::chatgpt::codex_here(meta) && meta.extra.get(CHATGPT).map_or_else(|| super::chatgpt::holds(store, meta), |on| on == true)
}

fn mark_chatgpt(meta: &mut SessionMeta, on: bool) {
    if on || meta.extra.contains_key(CHATGPT) {
        meta.extra.insert(CHATGPT.into(), on.into());
    }
}

/// Moves a Codex session to the login its account uses now, once that changed between the CLI's own and the ChatGPT
/// connection. Without it Codex would look for the conversation in a home that never had it. Another agent or account
/// already left that conversation behind, and said so.
pub(crate) fn follow_codex_login(store: &mut Store, sessions: &crate::ipc::Sessions, mut meta: SessionMeta) -> Result<SessionMeta, String> {
    let chatgpt = super::chatgpt::runs(store, &meta);
    if chatgpt == on_chatgpt(store, &meta) || store.running().contains(&meta.id) {
        return Ok(meta);
    }
    let records = sessions.records(store, &meta)?;
    let prompted = records.iter().any(|record| matches!(record.event, Event::User { .. }));
    remember_prior_limit(&mut meta, &records);
    let (cli, plan) = ("the Codex CLI login".to_string(), "the ChatGPT connection".to_string());
    let (from, to) = if chatgpt { (cli, plan) } else { (plan, cli) };
    if !meta.agent_session.is_empty() {
        leave_history(store, sessions, &mut meta, prompted, from, to)?;
    }
    mark_chatgpt(&mut meta, chatgpt);
    store.save_session(meta.clone())?;
    sessions.forget(&meta.id);
    Ok(meta)
}

/// Whether a turn ended well after the record `seq`: the agent answers again, so that limit is over.
fn answered_since(records: &[Record], seq: u64) -> bool {
    records.iter().any(|record| record.seq > seq && matches!(&record.event, Event::TurnEnd { stop_reason, .. } if stop_reason == "end_turn"))
}

/// The session's limits, its records and its draft, read under the store's lock.
fn state(app: &AppHandle, id: &str) -> Result<(SessionLimits, Vec<Record>, Draft), String> {
    let store = app.state::<Mutex<Store>>();
    let store = store.lock().unwrap();
    let meta = store.session(id).ok_or_else(|| format!("There is no session {id}."))?;
    let records = app.state::<crate::ipc::Sessions>().records(&store, &meta)?;
    let limits = read(&store, &app.state::<Probes>(), &meta, &records, store::now_ms());
    Ok((limits, records, Draft { text: meta.draft, attachments: meta.draft_attachments }))
}

/// A session's draft as the store keeps it: the composer's text and the files attached to it.
struct Draft {
    text: String,
    attachments: Vec<String>,
}

impl Draft {
    /// Something new waits in the composer besides `prompt`. The store saves the composer a moment after each edit, so
    /// right after a send it may still hold the prompt just sent, which is no new draft.
    fn waits_besides(&self, prompt: &Resend) -> bool {
        let text = self.text.trim();
        (!text.is_empty() || !self.attachments.is_empty()) && (text != prompt.text.trim() || self.attachments != prompt.attachments)
    }
}

/// What the window knows of the limits of `meta`'s session at `now` (milliseconds since the Unix epoch). The session's
/// latest limits record is also kept as its account's, so another session of the agent skips that account.
pub(super) fn read(store: &Store, probes: &Probes, meta: &SessionMeta, records: &[Record], now: u64) -> SessionLimits {
    let command = crate::ipc::command_of(meta);
    let known = agents::known(&command);
    let agent = known.map_or_else(|| agents::name(&command).to_string(), |known| known.name.to_string());
    let agent_cli = known.is_some_and(|known| known.program() == "agent");
    let chatgpt = super::chatgpt::runs(store, meta);
    // A limit from before the login changed says nothing about the one the next turn runs on.
    let current = current_limits(meta, records).filter(|_| chatgpt == on_chatgpt(store, meta));
    let current = if chatgpt {
        current.filter(|(seq, _, limits)| limits.reached && !answered_since(records, *seq)).map(|(seq, at, _)| (seq, at, Limits { reached: true, ..Limits::default() }))
    } else {
        current
    };
    let (seq, limits) = match current {
        Some((seq, at, limits)) => {
            probes.limits.lock().unwrap().insert((agent.clone(), meta.account.clone()), (limits.clone(), at));
            (seq, Some(limits))
        }
        None => (0, None),
    };
    let settings = store.settings(Some(meta.project()));
    let listed = known.and_then(|known| settings.agents.get(known.name)).map(|own| own.accounts.clone()).unwrap_or_default();
    let seen = probes.limits.lock().unwrap();
    let accounts: Vec<AccountLimits> = listed
        .into_iter()
        .map(|name| {
            let (limits, at) = seen.get(&(agent.clone(), name.clone())).map_or((None, 0), |(limits, at)| (Some(limits.clone()), *at));
            let limited = limits.as_ref().is_some_and(|limits| limited(limits, at, now));
            let resets_at = limits.as_ref().map_or(0, reset_of);
            AccountLimits { current: name == meta.account, name, limits, limited, resets_at }
        })
        .collect();
    drop(seen);
    let config = config::read(store);
    let reached = limits.as_ref().is_some_and(|limits| limits.reached);
    let suggestion = if agent_cli || config.failover.mode == FailoverMode::Off {
        Suggestion::None
    } else if reached && let Some(model) = super::models::fallback(store, &command, records) {
        Suggestion::SwitchModel { model }
    } else {
        suggest(&config.failover, reached, &accounts, limits.as_ref().map_or(0, reset_of), fallback(store, &config.failover, &command))
    };
    SessionLimits {
        session: meta.id.clone(),
        agent,
        account: meta.account.clone(),
        agent_cli,
        slash_commands: agents::attaches(&command),
        accounts_supported: known.is_some_and(|known| !known.home.is_empty()),
        chatgpt,
        resets_at: limits.as_ref().map_or(0, reset_of),
        limits,
        seq,
        running: store.running().contains(&meta.id),
        accounts,
        policy: config.failover,
        suggestion,
    }
}

// Switching between shared homes preserves the native conversation, so it has no
// handoff event. A status can also arrive before the first prompt. Remember only
// the previous limit's identity, never account credentials or the limit contents.
pub(crate) fn remember_prior_limit(meta: &mut SessionMeta, records: &[Record]) {
    if let Some((seq, at, _)) = latest_limits(records) {
        meta.extra.insert("previous_account_limit".into(), serde_json::json!([seq, at]));
    }
}

pub(super) fn current_limits(meta: &SessionMeta, records: &[Record]) -> Option<(u64, u64, Limits)> {
    latest_limits(records).filter(|(seq, at, _)| meta.extra.get("previous_account_limit") != Some(&serde_json::json!([seq, at])))
}

/// The session's latest limits record with its `seq` and time. One from before the session's last handoff was the
/// account's or agent's it ran on then, not the current one's.
fn latest_limits(records: &[Record]) -> Option<(u64, u64, Limits)> {
    let since = records.iter().rposition(|record| matches!(record.event, Event::Handoff { .. })).map_or(0, |at| at + 1);
    records[since..].iter().rev().find_map(|record| match &record.event {
        Event::Limits { limits } => Some((record.seq, record.at, limits.clone())),
        _ => None,
    })
}

/// The fallback provider's name and the command line a session switches to: on, installed, run as a thread, and not
/// the agent the session runs already.
fn fallback(store: &Store, policy: &FailoverPolicy, command: &[String]) -> Option<(String, Vec<String>)> {
    if policy.fallback.is_empty() {
        return None;
    }
    let provider = catalog::find(store, &policy.fallback).ok()?;
    let enabled = !config::read(store).disabled.contains(&provider.id);
    let runs = catalog::run_path(&provider.command) != RunPath::Terminal && catalog::locate(catalog::program_of(&provider.command)).is_some();
    if enabled && runs && provider.command != command { Some((provider.name, provider.command)) } else { None }
}

/// What the policy does for a session whose limits say `reached`: the first account after the current one, in the
/// list's order, that no limit holds, else what `when_all_limited` says. The agent's own config directory, the empty
/// account, is not in the rotation.
fn suggest(policy: &FailoverPolicy, reached: bool, accounts: &[AccountLimits], current_reset: u64, fallback: Option<(String, Vec<String>)>) -> Suggestion {
    if !reached || policy.mode == FailoverMode::Off {
        return Suggestion::None;
    }
    let start = accounts.iter().position(|account| account.current).map_or(0, |at| at + 1);
    let next = accounts.iter().cycle().skip(start).take(accounts.len()).find(|account| !account.current && !account.limited);
    if let Some(next) = next {
        return Suggestion::SwitchAccount { account: next.name.clone() };
    }
    let resets = accounts.iter().filter(|account| account.limited).map(|account| account.resets_at).chain([current_reset]);
    let until = resets.filter(|at| *at > 0).min().unwrap_or(0);
    match (policy.when_all_limited, fallback) {
        (AllLimited::Stop, _) => Suggestion::Stop,
        (AllLimited::Fallback, Some((name, command))) => Suggestion::SwitchAgent { name, command },
        _ => Suggestion::Wait { until },
    }
}

/// The record `seq` of session `id` has not been acted on; it is marked as acted on from now.
fn first_time(probes: &Probes, id: &str, seq: u64) -> bool {
    let mut handled = probes.handled.lock().unwrap();
    if handled.get(id).is_some_and(|done| *done >= seq) {
        return false;
    }
    handled.insert(id.to_string(), seq);
    true
}

/// A used-up limit, seen at `seen` (milliseconds), still holds at `now`: until its reset, or for the shortest window
/// when it names none.
fn limited(limits: &Limits, seen: u64, now: u64) -> bool {
    let resets_at = reset_of(limits);
    limits.reached && if resets_at == 0 { now.saturating_sub(seen) < UNKNOWN_RESET_MS } else { resets_at.saturating_mul(1000) > now }
}

/// When the limits let a turn run again, in seconds since the Unix epoch: the last reset of the windows that are full,
/// else the reset of the tightest window; 0 when unknown.
pub(super) fn reset_of(limits: &Limits) -> u64 {
    let full = limits.windows.iter().filter(|window| window.used >= 100.0).map(|window| window.resets_at).max();
    full.or_else(|| limits.tightest().map(|window| window.resets_at)).unwrap_or(0)
}

/// The last prompt, when its turn has not ended or ended only as a limit ends one: the prompt the limit stopped, with
/// what its turn did before that a second run could do again.
pub(super) fn unanswered(records: &[Record]) -> Option<Resend> {
    let last = records.iter().rposition(|record| matches!(record.event, Event::User { .. }))?;
    let Event::User { text, attachments } = &records[last].event else { return None };
    let after = &records[last + 1..];
    if after.iter().any(|record| matches!(&record.event, Event::TurnEnd { stop_reason, .. } if !STOPPED.contains(&stop_reason.as_str()))) {
        return None;
    }
    let mut actions: Vec<String> = Vec::new();
    for done in after.iter().filter_map(|record| action(&record.event)) {
        if !actions.contains(&done) {
            actions.push(done);
        }
    }
    Some(Resend { text: text.clone(), attachments: attachments.clone(), actions, draft: false })
}

/// What `event`, of the turn a limit stopped, did that sending its prompt again may do twice, as one line the user
/// recognizes from the thread with any key or password in it hidden: a tool of a kind that does more than look, a
/// written file, a coordinator's task. `None` for what only said, showed, read or asked something.
fn action(event: &Event) -> Option<String> {
    let said = match event {
        Event::ToolCall { kind, title, .. } if !LOOKS.contains(&kind.as_str()) => title.clone(),
        Event::Wrote { path, .. } => format!("Changed {path}"),
        Event::Task { name, .. } => format!("Started the task {name}"),
        Event::Dispatched { task, .. } => format!("Started a session for the task {task}"),
        _ => return None,
    };
    let shown = redact(&said);
    Some(shown.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or("Ran a tool").to_string())
}

/// Who sends the stopped prompt once more after a switch: the window right away, when its turn did nothing that could
/// happen twice and no new draft waits; otherwise the user, once they confirm it. Neither touches the draft.
fn resume(stopped: Option<Resend>, draft: &Draft) -> (Option<Resend>, Option<Resend>) {
    match stopped.map(|prompt| Resend { draft: draft.waits_besides(&prompt), ..prompt }) {
        Some(prompt) if prompt.actions.is_empty() && !prompt.draft => (Some(prompt), None),
        confirm => (None, confirm),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ade_core::event::Limit;

    const NOW: u64 = 1_800_000_000_000;

    fn policy(mode: FailoverMode, when_all_limited: AllLimited) -> FailoverPolicy {
        FailoverPolicy { mode, when_all_limited, resume: false, fallback: String::new() }
    }

    fn account(name: &str, current: bool, limited: bool, resets_at: u64) -> AccountLimits {
        AccountLimits { name: name.into(), current, limits: None, limited, resets_at }
    }

    fn reached(windows: &[(f64, u64)]) -> Limits {
        Limits { windows: windows.iter().map(|(used, resets_at)| Limit { window: "5h".into(), used: *used, resets_at: *resets_at }).collect(), credits: String::new(), reached: true }
    }

    #[test]
    fn the_next_account_after_the_current_one_that_no_limit_holds_is_suggested() {
        let ask = policy(FailoverMode::Ask, AllLimited::Wait);
        let accounts = [account("a", false, false, 0), account("b", true, false, 0), account("c", false, true, 9), account("d", false, false, 0)];
        assert_eq!(suggest(&ask, true, &accounts, 0, None), Suggestion::SwitchAccount { account: "d".into() });
        // From the agent's own directory, the rotation starts at the top.
        let from_own = [account("a", false, true, 7), account("b", false, false, 0)];
        assert_eq!(suggest(&ask, true, &from_own, 0, None), Suggestion::SwitchAccount { account: "b".into() });
        let wraps = [account("a", false, false, 0), account("b", true, false, 0)];
        assert_eq!(suggest(&ask, true, &wraps, 0, None), Suggestion::SwitchAccount { account: "a".into() });
        assert_eq!(suggest(&ask, false, &accounts, 0, None), Suggestion::None, "no limit reached");
        assert_eq!(suggest(&policy(FailoverMode::Off, AllLimited::Wait), true, &accounts, 0, None), Suggestion::None);
    }

    #[test]
    fn with_every_account_limited_the_policy_waits_stops_or_falls_back() {
        let all = [account("a", true, true, 500), account("b", false, true, 300), account("c", false, true, 0)];
        assert_eq!(suggest(&policy(FailoverMode::Auto, AllLimited::Wait), true, &all, 400, None), Suggestion::Wait { until: 300 });
        assert_eq!(suggest(&policy(FailoverMode::Auto, AllLimited::Wait), true, &[], 0, None), Suggestion::Wait { until: 0 });
        assert_eq!(suggest(&policy(FailoverMode::Auto, AllLimited::Stop), true, &all, 400, None), Suggestion::Stop);
        let codex = Some(("Codex".to_string(), vec!["codex".to_string(), "app-server".to_string()]));
        assert_eq!(
            suggest(&policy(FailoverMode::Auto, AllLimited::Fallback), true, &all, 400, codex),
            Suggestion::SwitchAgent { name: "Codex".into(), command: vec!["codex".into(), "app-server".into()] }
        );
        // A fallback that cannot run leaves the session waiting.
        assert_eq!(suggest(&policy(FailoverMode::Auto, AllLimited::Fallback), true, &all, 400, None), Suggestion::Wait { until: 300 });
    }

    #[test]
    fn a_limit_holds_until_its_last_full_window_resets() {
        let resets = NOW / 1000 + 60;
        assert!(limited(&reached(&[(100.0, resets), (40.0, resets + 9999)]), NOW, NOW));
        assert_eq!(reset_of(&reached(&[(100.0, 10), (100.0, 20), (50.0, 99)])), 20);
        assert_eq!(reset_of(&reached(&[(70.0, 10), (90.0, 30)])), 30, "no full window: the tightest one");
        assert!(!limited(&reached(&[(100.0, NOW / 1000 - 1)]), NOW - 10_000_000, NOW), "it has reset");
        assert!(limited(&reached(&[]), NOW - 1000, NOW), "no reset named: it holds for a while");
        assert!(!limited(&reached(&[]), NOW - UNKNOWN_RESET_MS, NOW));
        assert!(!limited(&Limits { reached: false, ..reached(&[(100.0, NOW)]) }, NOW, NOW));
    }

    #[test]
    fn a_failover_acts_once_on_each_limits_record() {
        let probes = Probes::default();
        assert!(first_time(&probes, "s", 4));
        assert!(!first_time(&probes, "s", 4));
        assert!(!first_time(&probes, "s", 3), "an older record");
        assert!(first_time(&probes, "s", 9));
        assert!(first_time(&probes, "t", 4), "another session");
    }

    #[test]
    fn a_limit_from_before_a_handoff_is_not_the_new_accounts() {
        let record = |seq: u64, event: Event| Record { seq, at: NOW + seq, event };
        let limits = reached(&[(100.0, 0)]);
        let mut records = vec![record(0, Event::User { text: "one".into(), attachments: vec![] }), record(1, Event::Limits { limits: limits.clone() })];
        assert_eq!(latest_limits(&records), Some((1, NOW + 1, limits.clone())));
        records.push(record(2, Event::Handoff { from: "work".into(), to: "personal".into(), fresh: false }));
        assert_eq!(latest_limits(&records), None, "the limit was the work account's");
        records.push(record(3, Event::Limits { limits: limits.clone() }));
        assert_eq!(latest_limits(&records).map(|(seq, _, _)| seq), Some(3));
    }

    #[test]
    fn switching_without_a_handoff_skips_only_the_previous_accounts_limit() {
        let mut meta = SessionMeta::default();
        let event = Event::Limits { limits: reached(&[(100.0, 0)]) };
        let mut records = vec![record(1, event.clone())];
        assert!(current_limits(&meta, &records).is_some());
        remember_prior_limit(&mut meta, &records);
        let saved: SessionMeta = serde_json::from_value(serde_json::to_value(meta).unwrap()).unwrap();
        assert_eq!(current_limits(&saved, &records), None);
        records.push(record(2, event));
        assert_eq!(current_limits(&saved, &records).unwrap().0, 2);
    }

    /// The two Codex logins keep their conversations apart, so a thread changes to the other one with its history.
    #[test]
    fn a_codex_thread_follows_its_accounts_chatgpt_connection_and_shows_no_windows_there() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(dir.path()).unwrap();
        let sessions = crate::ipc::Sessions::default();
        let probes = Probes::default();
        let full = || Event::Limits { limits: reached(&[(100.0, NOW / 1000 + 60)]) };
        let codex = |id: &str| SessionMeta { id: id.into(), command: vec!["codex".into(), "app-server".into()], agent_session: "cli-thread".into(), ..SessionMeta::default() };
        let append = |store: &Store, events: Vec<Event>| {
            let (mut log, stored) = store.open_session("chat").unwrap();
            let next = stored.len() as u64;
            log.append(&events.into_iter().enumerate().map(|(at, event)| record(next + at as u64, event)).collect::<Vec<_>>()).unwrap();
        };
        store.save_session(codex("chat")).unwrap();
        store.save_session(codex("draft")).unwrap();
        append(&store, vec![user("one"), full(), ended("end_turn")]);
        let shown = |store: &Store| {
            let meta = store.session("chat").unwrap();
            let records = sessions.records(store, &meta).unwrap();
            read(store, &probes, &meta, &records, NOW)
        };
        let handoffs = |store: &Store| sessions.records(store, &store.session("chat").unwrap()).unwrap().iter().filter(|r| matches!(r.event, Event::Handoff { .. })).count();
        let follow = |store: &mut Store, id: &str| {
            let meta = store.session(id).unwrap();
            follow_codex_login(store, &sessions, meta).unwrap()
        };
        assert_eq!(follow(&mut store, "chat").agent_session, "cli-thread", "the login did not change");
        assert_eq!(shown(&store).limits.unwrap().windows.len(), 1);

        store.set_key(None, &["codexChatGptConnections", "account:"], Some(serde_json::json!(true))).unwrap();
        assert!(shown(&store).chatgpt && shown(&store).limits.is_none(), "the CLI login's limit is not the connection's");
        let window = sessions.tap("main");
        let moved = follow(&mut store, "chat");
        assert!(moved.agent_session.is_empty() && moved.handoff);
        let shown_live = window.try_recv().unwrap();
        assert!(shown_live.session == "chat" && matches!(shown_live.record.event, Event::Handoff { .. }), "an open thread shows the move at once");
        assert!(follow(&mut store, "chat").handoff);
        assert_eq!(handoffs(&store), 1, "it moves once");
        store.save_session(SessionMeta { agent_session: "plan-thread".into(), handoff: false, ..store.session("chat").unwrap() }).unwrap();
        assert_eq!(follow(&mut store, "chat").agent_session, "plan-thread");
        let draft = follow(&mut store, "draft");
        assert!(draft.agent_session.is_empty() && !draft.handoff, "a thread without a prompt has no history to carry");
        assert!(sessions.records(&store, &draft).unwrap().is_empty());

        append(&store, vec![user("two"), full(), ended("error")]);
        let limits = shown(&store).limits.unwrap();
        assert!(limits.reached && limits.windows.is_empty());
        append(&store, vec![user("three"), ended("end_turn")]);
        assert!(shown(&store).limits.is_none(), "it answers again");

        store.set_key(None, &["codexChatGptConnections", "account:"], None).unwrap();
        assert!(!shown(&store).chatgpt);
        let back = follow(&mut store, "chat");
        assert!(back.agent_session.is_empty() && back.handoff);
        assert_eq!(handoffs(&store), 2);
    }

    /// As `change_agent` leaves a thread: the other agent's handoff is told, and no conversation is open.
    #[test]
    fn a_switch_of_the_agent_is_no_change_of_the_codex_login() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(dir.path()).unwrap();
        let sessions = crate::ipc::Sessions::default();
        store.set_key(None, &["codexChatGptConnections", "account:"], Some(serde_json::json!(true))).unwrap();
        let codex = || vec!["codex".to_string(), "app-server".to_string()];
        let claude = || vec!["claude-agent-acp".to_string()];
        for (id, command, was) in [("to-codex", codex(), false), ("to-claude", claude(), true)] {
            let mut meta = SessionMeta { id: id.into(), command, handoff: true, ..SessionMeta::default() };
            mark_chatgpt(&mut meta, was);
            store.save_session(meta.clone()).unwrap();
            let (mut log, _) = store.open_session(id).unwrap();
            log.append(&[record(0, user("one")), record(1, Event::Handoff { from: "Claude Code".into(), to: "Codex".into(), fresh: false })]).unwrap();
            let moved = follow_codex_login(&mut store, &sessions, meta).unwrap();
            assert_eq!(sessions.records(&store, &moved).unwrap().len(), 2, "{id}: only the agent changed");
            assert!(moved.handoff, "{id}: its history still goes along");
            assert_eq!(on_chatgpt(&store, &store.session(id).unwrap()), !was, "{id}");
        }
    }

    #[test]
    fn a_thread_from_before_the_mark_stays_on_the_login_that_holds_it() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(dir.path()).unwrap();
        let sessions = crate::ipc::Sessions::default();
        store.set_key(None, &["codexChatGptConnections", "account:"], Some(serde_json::json!(true))).unwrap();
        let day = super::super::chatgpt::directory(&store, "").unwrap().join("sessions/2026/12/20");
        std::fs::create_dir_all(&day).unwrap();
        std::fs::write(day.join("rollout-2026-12-20T10-00-00-plan-thread.jsonl"), "").unwrap();
        for (thread, kept) in [("plan-thread", "plan-thread"), ("cli-thread", "")] {
            let meta = SessionMeta { id: thread.into(), command: vec!["codex".into(), "app-server".into()], agent_session: thread.into(), ..SessionMeta::default() };
            store.save_session(meta.clone()).unwrap();
            assert_eq!(follow_codex_login(&mut store, &sessions, meta).unwrap().agent_session, kept);
        }
        // Back on the CLI's login, the thread the connection holds moves there.
        store.set_key(None, &["codexChatGptConnections", "account:"], None).unwrap();
        let meta = store.session("plan-thread").unwrap();
        assert!(follow_codex_login(&mut store, &sessions, meta).unwrap().agent_session.is_empty());
    }

    fn record(seq: u64, event: Event) -> Record {
        Record { seq, at: NOW, event }
    }

    fn user(text: &str) -> Event {
        Event::User { text: text.into(), attachments: vec!["/tmp/shot.png".into()] }
    }

    fn ended(reason: &str) -> Event {
        Event::TurnEnd { stop_reason: reason.into(), tokens: None }
    }

    fn call(kind: &str, title: &str) -> Event {
        let (id, status) = (title.to_string(), "completed".to_string());
        Event::ToolCall { id, title: title.into(), kind: kind.into(), status, input: serde_json::Value::Null, content: vec![], locations: vec![], parent: String::new() }
    }

    /// The turn of prompt "two" did `events`, and then a limit stopped it.
    fn stopped_after(events: Vec<Event>) -> Vec<Record> {
        let mut turn = vec![user("one"), ended("end_turn"), user("two"), Event::TurnStart];
        turn.extend(events);
        turn.extend([Event::Error { text: "You've hit your usage limit.".into() }, Event::Limits { limits: reached(&[(100.0, 0)]) }, ended("error")]);
        turn.into_iter().enumerate().map(|(seq, event)| record(seq as u64, event)).collect()
    }

    #[test]
    fn the_prompt_a_limit_stopped_is_sent_again_and_an_answered_or_cancelled_one_is_not() {
        let stopped = stopped_after(vec![Event::AgentText { text: "Looking".into() }]);
        let resend = Resend { text: "two".into(), attachments: vec!["/tmp/shot.png".into()], actions: vec![], draft: false };
        assert_eq!(unanswered(&stopped), Some(resend));
        assert_eq!(unanswered(&stopped[..2]), None, "its turn ended well");
        assert_eq!(unanswered(&[]), None);
        let open = [record(0, user("two")), record(1, Event::TurnStart)];
        assert_eq!(unanswered(&open).map(|prompt| prompt.text), Some("two".into()), "a turn still open stopped there");
        let crashed = [record(0, user("two")), record(1, ended("aborted"))];
        assert_eq!(unanswered(&crashed).map(|prompt| prompt.text), Some("two".into()));
        for reason in ["cancelled", "refusal", "max_tokens", "max_turn_requests"] {
            let finished = [record(0, user("two")), record(1, ended(reason))];
            assert_eq!(unanswered(&finished), None, "a turn that ended {reason} is not sent again");
        }
    }

    #[test]
    fn a_turn_that_only_looked_is_sent_again_and_one_that_acted_lists_what_it_did() {
        let looked = [call("read", "Read src/main.rs"), call("search", "grep limit"), call("think", "Plan"), call(SUBAGENT, "Explore the repo")];
        let quiet = [Event::Thought { text: "hm".into() }, Event::Plan { entries: vec![] }, Event::Usage { used: 1, size: 2, cost: None }, Event::Notice { text: "slow".into() }];
        let stopped = stopped_after(looked.into_iter().chain(quiet).collect());
        assert_eq!(unanswered(&stopped).map(|prompt| prompt.actions), Some(vec![]));

        let acted = stopped_after(vec![
            call("read", "Read Cargo.toml"),
            call("execute", "cargo test"),
            call("edit", "Edit src/lib.rs"),
            Event::Wrote { path: "/work/src/lib.rs".into(), first: 0, removed: 1, added: 2, hashes: vec![] },
            call("fetch", "Fetch https://example.com/hook"),
            call("other", "mcp: create_issue"),
            call("", ""),
            call("execute", "cargo test"),
            call("execute", "git push\n--force"),
            Event::ToolUpdate { id: "cargo test".into(), status: Some("completed".into()), title: None, content: None, output: None, input: None },
            Event::Task { name: "docs".into(), after: vec![], prompt: "Write the docs".into() },
            Event::Dispatched { task: "docs".into(), session: "s2".into() },
        ]);
        let actions = unanswered(&acted).unwrap().actions;
        assert_eq!(
            actions,
            [
                "cargo test",
                "Edit src/lib.rs",
                "Changed /work/src/lib.rs",
                "Fetch https://example.com/hook",
                "mcp: create_issue",
                "Ran a tool",
                "git push",
                "Started the task docs",
                "Started a session for the task docs",
            ],
            "each once, in the order the turn did them, on one line each"
        );
    }

    #[test]
    fn an_action_never_shows_a_key_or_a_password() {
        let acted = stopped_after(vec![call("execute", "deploy --token sk-ant-api03-FAKEfakeFAKEfakeFAKEfake"), call("execute", "curl http://user:fake-pass@proxy:3128/hook")]);
        let actions = unanswered(&acted).unwrap().actions;
        assert_eq!(actions.len(), 2);
        assert!(actions.iter().all(|action| !action.contains("FAKEfake") && !action.contains("fake-pass")), "{actions:?}");
    }

    #[test]
    fn the_window_resends_by_itself_only_a_prompt_whose_turn_did_nothing_and_with_no_new_draft() {
        let prompt = |actions: &[&str]| Resend { text: "two".into(), attachments: vec![], actions: actions.iter().map(|action| action.to_string()).collect(), draft: false };
        let draft = |text: &str, attachments: &[&str]| Draft { text: text.into(), attachments: attachments.iter().map(|path| path.to_string()).collect() };
        let none = draft("", &[]);
        assert_eq!(resume(Some(prompt(&[])), &none), (Some(prompt(&[])), None));
        assert_eq!(resume(Some(prompt(&["cargo test"])), &none), (None, Some(prompt(&["cargo test"]))), "its turn acted: the user decides");
        let drafted = Resend { draft: true, ..prompt(&[]) };
        assert_eq!(resume(Some(prompt(&[])), &draft("something else", &[])), (None, Some(drafted.clone())), "a new draft: the user decides which goes first");
        assert_eq!(resume(Some(prompt(&[])), &draft("", &["/blobs/a.png"])), (None, Some(drafted)), "a file alone is a draft too");
        assert_eq!(resume(Some(prompt(&[])), &draft(" two\n", &[])), (Some(prompt(&[])), None), "a store a moment behind still holds the prompt just sent");
        assert_eq!(resume(None, &draft("something else", &[])), (None, None));
    }
}
