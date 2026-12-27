//! What the page of the providers and the banner of a reached limit say, computed from the host's answers without
//! drawing (`providers.ts`). Models are never listed here: they come from the agents.

use ade_core::event::Limit;
use ade_host::ipc::{SessionChoice, SessionReply};
use ade_host::providers::{Auth, AuthState, Done, EnvVar, FailoverOutcome, Health, Model, ModelSource, ProviderEntry, ProviderStatus, ProvidersView, Resend, RunPath, SessionLimits, Suggestion};

use crate::ui::kit::badge;

/// The colour a state is said in.
pub type Tone = badge::Tone;

/// The chat's session when the page was opened from one.
#[derive(Clone, Debug, PartialEq)]
pub struct SessionLink {
    pub id: String,
    /// The agent it runs, by the name the list of the providers gives it.
    pub agent: String,
    pub account: String,
    pub agent_cli: bool,
    /// It runs `agent serve`: `/account`, `/model` and `/usage` reach its CLI.
    pub slash_commands: bool,
    pub running: bool,
}

pub fn session_link(limits: &SessionLimits) -> SessionLink {
    SessionLink {
        id: limits.session.clone(),
        agent: limits.agent.clone(),
        account: limits.account.clone(),
        agent_cli: limits.agent_cli,
        slash_commands: limits.slash_commands,
        running: limits.running,
    }
}

/// The providers the window offers, Agent first. The rest of `view` is there for the threads they began.
pub fn offered_providers(view: &ProvidersView) -> Vec<ProviderEntry> {
    let mut offered: Vec<ProviderEntry> = view.providers.iter().filter(|entry| entry.offered).cloned().collect();
    if offered.len() < view.providers.len() {
        offered.sort_by_key(|entry| entry.id != "agent-serve");
    }
    offered
}

pub fn health(health: Health) -> (&'static str, Tone) {
    match health {
        Health::Unknown => ("Not checked", Tone::Neutral),
        Health::Ready => ("Ready", Tone::Success),
        Health::Warning => ("Needs attention", Tone::Warning),
        Health::Error => ("Error", Tone::Danger),
        Health::Disabled => ("Off", Tone::Neutral),
        Health::Missing => ("Not installed", Tone::Neutral),
    }
}

pub fn run_path(run: RunPath) -> &'static str {
    match run {
        RunPath::Codex => "Codex app server",
        RunPath::Acp => "Agent Client Protocol",
        RunPath::Terminal => "Runs in a terminal",
        RunPath::AgentServe => "Agent CLI session server",
    }
}

pub fn model_source(source: ModelSource) -> &'static str {
    match source {
        ModelSource::Codex => "Codex lists its models.",
        ModelSource::Fx => "fx lists the models of its backends.",
        ModelSource::Kiro => "Kiro lists the models of the signed-in account.",
        ModelSource::Session => "The agent names its models when a session starts. Load models starts it once to read them.",
        ModelSource::AgentCli => "Agent CLI keeps its own models: /model in an Agent CLI session.",
        ModelSource::None => "The agent picks its model in its own terminal.",
    }
}

/// The empty account is the agent's own config directory, as `~/.codex`.
pub fn account_label(name: &str) -> &str {
    if name.is_empty() { "Default login" } else { name }
}

/// The buttons of a CLI's ways to sign in, as T3 words them.
pub fn method_label(method: &str) -> String {
    match method {
        "device" => "Sign in with a device code".into(),
        "claudeai" => "Sign in with Claude.ai".into(),
        "console" => "Sign in with the Anthropic Console".into(),
        "sso" => "Sign in with SSO".into(),
        method => format!("Sign in with {method}"),
    }
}

/// One line of what a probe found of the sign-in.
pub fn auth_text(auth: Option<&Auth>) -> String {
    let Some(auth) = auth else { return "Not checked yet".into() };
    match auth.state {
        AuthState::SignedOut => "Not signed in".into(),
        AuthState::Unknown => "The CLI does not say whether it is signed in".into(),
        AuthState::SignedIn => {
            let who = if !auth.email.is_empty() {
                format!("Signed in as {}", auth.email)
            } else if !auth.method.is_empty() {
                format!("Signed in with {}", auth.method)
            } else {
                "Signed in".into()
            };
            if auth.plan.is_empty() { who } else { format!("{who} · {}", auth.plan) }
        }
    }
}

/// The account the detail shows: the one picked while it is still listed, else the default for new sessions.
pub fn shown_account(entry: &ProviderEntry, picked: Option<&String>) -> String {
    match picked {
        Some(picked) if picked.is_empty() || entry.accounts.contains(picked) => picked.clone(),
        _ => entry.default_account.clone(),
    }
}

/// The line the list shows under a provider's name: the probe's, else what settings and `PATH` already say. A check
/// that failed (`failure`) says so instead of waiting for one.
pub fn row_status(entry: &ProviderEntry, status: Option<&ProviderStatus>, failure: &str) -> (String, Health) {
    match status {
        _ if !entry.enabled => ("Turned off".into(), Health::Disabled),
        _ if entry.path.is_none() => ("Not installed".into(), Health::Missing),
        Some(status) => (status.headline.clone(), status.health),
        None if !failure.is_empty() => (failure.into(), Health::Error),
        None => ("Checking…".into(), Health::Unknown),
    }
}

/// Where a variable's value comes from, as the page names it.
pub fn source_label(variable: &EnvVar) -> &'static str {
    match variable.source.as_str() {
        "keychain" => "Keychain",
        "1password" => "1Password",
        _ if variable.secret => "Plain value: move it to the Keychain",
        _ => "Value",
    }
}

/// A model's reasoning efforts, its default marked: "Reasoning: low, medium (default), high".
pub fn efforts_text(model: &Model) -> String {
    if model.efforts.is_empty() {
        return String::new();
    }
    let efforts: Vec<String> = model.efforts.iter().map(|effort| if *effort == model.default_effort { format!("{effort} (default)") } else { effort.clone() }).collect();
    format!("Reasoning: {}", efforts.join(", "))
}

/// The fill of a limit's bar: past 80 % it warns, at 100 % the limit is reached.
pub fn limit_tone(used: u32) -> Tone {
    match used {
        100.. => Tone::Danger,
        80.. => Tone::Warning,
        _ => Tone::Neutral,
    }
}

/// "5-hour window" for `5h`, as the agents name their windows.
pub fn window_name(window: &str) -> String {
    let unit = match window.chars().last() {
        Some('m') => "minute",
        Some('h') => "hour",
        Some('d') => "day",
        _ => "",
    };
    let number = &window[..window.len() - usize::from(!unit.is_empty())];
    if !unit.is_empty() && !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit()) {
        return format!("{number}-{unit} window");
    }
    if window.is_empty() { "Window".into() } else { format!("{window} window") }
}

/// When `resets_at` (seconds) comes, from `now` (milliseconds): "resets in 2 h 5 min"; empty when unknown.
pub fn format_reset(resets_at: u64, now: i64) -> String {
    if resets_at == 0 {
        return String::new();
    }
    let left = resets_at as i64 * 1000 - now;
    if left <= 0 {
        return "resets now".into();
    }
    let minutes = (left as u64).div_ceil(60_000);
    let (hours, days) = (minutes / 60, minutes / 1440);
    let two = |big: u64, unit: &str, small: u64, rest: &str| if small == 0 { format!("resets in {big} {unit}") } else { format!("resets in {big} {unit} {small} {rest}") };
    match minutes {
        ..60 => format!("resets in {minutes} min"),
        60..1440 => two(hours, "h", minutes % 60, "min"),
        _ => two(days, "d", hours % 24, "h"),
    }
}

/// "checked 3 min ago" for the time of a probe.
pub fn format_checked(checked_at: u64, now: i64) -> String {
    let round = |value: i64, by: i64| (value + by / 2) / by;
    let seconds = round((now - checked_at as i64).max(0), 1000);
    let minutes = round(seconds, 60);
    match (seconds, minutes) {
        (..60, _) => "checked just now".into(),
        (_, ..60) => format!("checked {minutes} min ago"),
        _ => format!("checked {} h ago", round(minutes, 60)),
    }
}

/// The used percent shown for a window: whole, between 0 and 100.
pub fn used_percent(limit: &Limit) -> u32 {
    // A half goes up, and what is no number is nothing.
    (limit.used + 0.5).floor().clamp(0., 100.) as u32
}

/// What the banner says the session can do next.
pub fn suggestion_text(suggestion: &Suggestion, now: i64) -> String {
    match suggestion {
        Suggestion::SwitchAccount { account } => format!("Switch to {}", account_label(account)),
        Suggestion::SwitchModel { model } => format!("Switch to model {model}"),
        Suggestion::SwitchAgent { name, .. } => format!("Switch to {name}"),
        Suggestion::Wait { until } if *until > 0 => format!("Every account is limited: {}", format_reset(*until, now)),
        Suggestion::Wait { .. } | Suggestion::Stop => "Every account is limited.".into(),
        Suggestion::None => String::new(),
    }
}

/// What the banner says once the failover ran: where the session moved, or why it stayed.
pub fn outcome_text(outcome: &FailoverOutcome) -> String {
    // What becomes of the prompt the limit stopped, after a switch.
    let resume = if outcome.resend.is_some() {
        " Sending the prompt the limit stopped once more."
    } else if outcome.confirm.is_some() {
        " The prompt the limit stopped goes once more only if you confirm it."
    } else {
        ""
    };
    match &outcome.done {
        Done::SwitchedAccount { to, .. } => format!("Moved to {}: the next prompt runs there.{resume}", account_label(to)),
        Done::SwitchedModel { model } => format!("Switched to model {model}.{resume}"),
        Done::SwitchedAgent { name } => format!("Moved to {name}: the next prompt carries the conversation so far.{resume}"),
        Done::Nothing { reason } => reason.clone(),
    }
}

/// How many actions of a stopped turn the banner lists before it counts the rest.
const ACTIONS_LISTED: usize = 4;

pub fn listed_actions(actions: &[String]) -> Vec<String> {
    let mut listed: Vec<String> = actions.iter().take(ACTIONS_LISTED).cloned().collect();
    if actions.len() > ACTIONS_LISTED {
        listed.push(format!("and {} more", actions.len() - ACTIONS_LISTED));
    }
    listed
}

/// Why the window asks before it sends the stopped prompt once more; the actions follow the first line.
pub fn confirm_lines(resend: &Resend) -> Vec<String> {
    let acted = (!resend.actions.is_empty()).then(|| "Its turn already did this before the limit stopped it, and sending it again may do it twice:".to_string());
    let draft = resend.draft.then(|| "A new draft waits in the composer. Sending this prompt leaves it as it is.".to_string());
    acted.into_iter().chain(draft).collect()
}

/// The stopped prompt as the banner quotes it: its first line, or what it attached.
pub fn prompt_line(resend: &Resend) -> String {
    match resend.text.lines().map(str::trim).find(|line| !line.is_empty()) {
        Some(line) => line.into(),
        None if resend.attachments.len() == 1 => "One attachment".into(),
        None => format!("{} attachments", resend.attachments.len()),
    }
}

/// Why the stopped prompt was not sent again: nothing retries it.
pub fn resend_failed(failure: &str) -> String {
    let why = match failure.trim() {
        "" => "The window refused it.",
        why => why,
    };
    let stop = if why.ends_with(['.', '!', '?']) { "" } else { "." };
    format!("{why}{stop} It is not retried, so nothing runs twice, and your draft stays as it is.")
}

/// The banner shows for the latest record that says a limit is reached, once the user has not hidden it.
pub fn banner_shows(limits: &SessionLimits, dismissed: u64) -> bool {
    limits.limits.as_ref().is_some_and(|limits| limits.reached) && limits.seq > dismissed
}

/// An account of Agent CLI's `/account` panel: `✓ openai · work · working`, picked with `/account ["openai","work"]`.
#[derive(Clone, Debug, PartialEq)]
pub struct CliAccount {
    pub provider: String,
    pub name: String,
    pub state: String,
    pub current: bool,
    pub command: String,
}

pub fn cli_accounts(reply: &SessionReply) -> Vec<CliAccount> {
    let account = |choice: &SessionChoice| {
        let [provider, name]: [String; 2] = serde_json::from_str(choice.command.strip_prefix("/account ")?).ok()?;
        let state = choice.label.rsplit(" · ").next().unwrap_or_default().to_string();
        Some(CliAccount { provider, name, state, current: choice.label.starts_with("✓ "), command: choice.command.clone() })
    };
    reply.choices.iter().filter_map(account).collect()
}

/// The models of Agent CLI's `/model` panel, each picked with its command.
pub fn cli_models(reply: &SessionReply) -> Vec<&SessionChoice> {
    reply.choices.iter().filter(|choice| choice.command.starts_with("/model ")).collect()
}

/// The arguments of a local ACP command, one a line: no shell, no quoting. A line keeps its spaces, which can belong to
/// the argument; a pasted Windows line ending does not.
pub fn command_lines(program: &str, args: &str) -> Vec<String> {
    let args = args.split('\n').map(|line| line.strip_suffix('\r').unwrap_or(line)).filter(|line| !line.trim().is_empty());
    std::iter::once(program.trim()).chain(args).map(str::to_string).collect()
}

/// A provider's diagnostics for "Copy diagnostics". The host has already redacted the steps and written the home folder
/// as `~`; no variable's value is in the view.
pub fn diagnostics(entry: &ProviderEntry, status: Option<&ProviderStatus>) -> String {
    let t3 = entry.t3.as_ref().map(|t3| format!(", T3 {t3}")).unwrap_or_default();
    let mut lines = vec![
        format!("{} ({}{t3})", entry.name, entry.id),
        format!("Runs: {} · {}", run_path(entry.run), entry.runs.join(" ")),
        format!("Program: {}", entry.path.clone().unwrap_or_else(|| format!("{} is not on PATH", entry.program))),
        format!("On: {}", if entry.enabled { "yes" } else { "no" }),
    ];
    if let Some(status) = status {
        lines.push(format!("Account: {}", account_label(&status.account)));
        lines.push(format!("Health: {} · {}", health(status.health).0, status.headline));
        lines.extend((!status.version.is_empty()).then(|| format!("Version: {}", status.version)));
        let checked = jiff::Timestamp::from_millisecond(status.checked_at as i64).unwrap_or_default();
        lines.push(format!("Checked: {checked:.3}"));
        lines.extend(status.steps.iter().map(|step| format!("{} {}: {}", if step.ok { "ok  " } else { "fail" }, step.name, step.detail)));
    }
    lines.join("\n")
}

/// The place a key of the list moves to among `count` rows, or none for another key.
pub fn move_index(key: &str, index: usize, count: usize) -> Option<usize> {
    let last = count.checked_sub(1)?;
    match key {
        "down" => Some(last.min(index + 1)),
        "up" => Some(index.saturating_sub(1)),
        "home" => Some(0),
        "end" => Some(last),
        _ => None,
    }
}

/// The brand mark of a provider, from `ade/assets/brands`; none when there is none.
pub fn brand_of(id: &str) -> Option<&'static str> {
    Some(match id {
        "codex" | "codex-terminal" => "openai",
        "claudeAgent" | "claude-terminal" => "claude",
        "cursor" => "cursor",
        "opencode" => "opencode",
        "gemini" => "geminicli",
        "antigravity" => "gemini",
        "qwen" => "qwen",
        "vibe" => "mistral",
        "agent" | "agent-serve" => "agent",
        _ => return None,
    })
}

/// A long list draws the rows in view alone; a short one is drawn whole.
pub const VIRTUAL_FROM: usize = 40;

#[cfg(test)]
#[path = "model_tests.rs"]
mod tests;
