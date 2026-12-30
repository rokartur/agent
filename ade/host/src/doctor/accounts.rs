//! CLI-09 in the window: the Agent CLI's own `agent doctor [--provider p]`, run only when asked, its lines read back.
//! Nothing here reads an account or a credential: the CLI checks its accounts itself and prints one line for each.

use std::io::Read as _;
use std::process::Stdio;
use std::time::{Duration, Instant};

use super::model::{AccountLine, AccountState, AccountsOutcome, AccountsReport};

/// `api::models::PROVIDERS` in `cli/`, the last one `api::accounts::POOL`: a test keeps them the same.
pub const PROVIDERS: [&str; 6] = ["anthropic", "openai-codex", "openrouter", "github-copilot", "xai-grok", "usagefleet"];
/// A check sends one request per account; a run longer than this is stopped.
pub const LIMIT: Duration = Duration::from_secs(60);

/// `OK   provider/name model in 1.2s` and `FAIL provider/name error`, as `Client::doctor` prints them.
pub fn parse(stdout: &str) -> Vec<AccountLine> {
    stdout
        .lines()
        .filter_map(|line| {
            let (state, rest) = if let Some(rest) = line.strip_prefix("OK ") { (AccountState::Ok, rest) } else { (AccountState::Failed, line.strip_prefix("FAIL ")?) };
            let rest = rest.trim_start();
            let (account, detail) = rest.split_once(' ').unwrap_or((rest, ""));
            Some(AccountLine { state, account: account.into(), detail: detail.trim().into() })
        })
        .collect()
}

/// Runs `program doctor [--provider p]` and reads its result. Output passes `ade_core::log::redact` before it is kept.
pub fn check(program: &str, provider: Option<&str>, limit: Duration) -> AccountsReport {
    let mut args = vec!["doctor".to_string()];
    if let Some(provider) = provider {
        args.extend(["--provider".to_string(), provider.to_string()]);
    }
    let command = format!("agent {}", args.join(" "));
    let report = |outcome, code, lines, summary: String| AccountsReport { command: command.clone(), outcome, code, lines, summary };
    if let Some(provider) = provider.filter(|provider| !PROVIDERS.contains(provider)) {
        return report(AccountsOutcome::Error, None, Vec::new(), format!("Agent CLI has no provider {provider}. Choose one of {}.", PROVIDERS.join(", ")));
    }
    let spawned = ade_core::agents::attach::isolated(program).args(&args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn();
    let mut child = match spawned {
        Ok(child) => child,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return report(AccountsOutcome::Missing, None, Vec::new(), "Install Agent CLI on PATH, then check again.".into()),
        Err(error) => return report(AccountsOutcome::Error, None, Vec::new(), format!("Cannot run agent: {error}")),
    };
    let reader = |pipe: Option<Box<dyn std::io::Read + Send>>| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            if let Some(mut pipe) = pipe {
                let _ = pipe.read_to_end(&mut bytes);
            }
            String::from_utf8_lossy(&bytes).into_owned()
        })
    };
    let stdout = reader(child.stdout.take().map(|pipe| Box::new(pipe) as Box<dyn std::io::Read + Send>));
    let stderr = reader(child.stderr.take().map(|pipe| Box::new(pipe) as Box<dyn std::io::Read + Send>));
    let deadline = Instant::now() + limit;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(25)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let out = ade_core::log::redact(&stdout.join().unwrap_or_default());
    let err = ade_core::log::redact(&stderr.join().unwrap_or_default());
    let lines = parse(&out);
    let last_error = err.lines().rev().find_map(|line| line.strip_prefix("error: ")).map(str::to_string);
    let Some(status) = status else {
        return report(AccountsOutcome::TimedOut, None, lines, format!("agent doctor ran for over {} seconds and was stopped.", limit.as_secs()));
    };
    let summary = last_error.or_else(|| err.lines().rev().find(|line| !line.trim().is_empty()).map(str::to_string)).unwrap_or_default();
    let outcome = if status.success() {
        AccountsOutcome::Passed
    } else if summary.starts_with("No saved account") {
        AccountsOutcome::NoAccount
    } else if lines.iter().any(|line| line.state == AccountState::Failed) {
        AccountsOutcome::Failed
    } else {
        AccountsOutcome::Error
    };
    let summary = if summary.is_empty() && !status.success() { format!("agent doctor ended with {status}.") } else { summary };
    report(outcome, status.code(), lines, summary)
}
