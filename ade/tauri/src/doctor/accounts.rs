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

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::path::Path;

    /// An `agent` that prints what a real one would, without any account: a shell script in a folder of its own.
    fn fake(dir: &Path, script: &str) -> String {
        use std::os::unix::fs::PermissionsExt as _;
        let path = dir.join("agent");
        std::fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
        path.display().to_string()
    }

    #[test]
    fn the_providers_are_the_ones_the_cli_takes() {
        let cli = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../cli/src/api");
        let models = std::fs::read_to_string(cli.join("models.rs")).unwrap();
        let accounts = std::fs::read_to_string(cli.join("accounts.rs")).unwrap();
        let line = models.lines().find(|line| line.starts_with("pub const PROVIDERS")).unwrap();
        let pool = accounts.lines().find_map(|line| line.strip_prefix("pub const POOL: &str = \"")).and_then(|rest| rest.strip_suffix("\";")).unwrap();
        let values = line.split_once(" = [").unwrap().1.trim_end_matches("];");
        let listed: Vec<String> = values.split(',').map(|item| item.trim().trim_matches('"').replace("super::accounts::POOL", pool)).collect();
        assert_eq!(listed, PROVIDERS);
    }

    #[test]
    fn every_line_the_cli_prints_is_read_back_with_its_exit_code() {
        let dir = tempfile::tempdir().unwrap();
        let agent = fake(
            dir.path(),
            r#"[ "$1 $2 $3" = "doctor --provider anthropic" ] || { echo "error: wrong arguments: $*" >&2; exit 9; }
echo "OK   anthropic/work claude-fable-5-2 in 1.2s"
echo "FAIL anthropic/home 401 Unauthorized (token sk-ant-api03-ABCDEFGHIJKLMNOPQRSTUVWXYZabcdef0123456789)"
echo "error: 1 of 2 accounts failed." >&2
exit 1"#,
        );
        let report = check(&agent, Some("anthropic"), LIMIT);
        assert_eq!((report.outcome, report.code, report.summary.as_str()), (AccountsOutcome::Failed, Some(1), "1 of 2 accounts failed."));
        assert_eq!(report.command, "agent doctor --provider anthropic");
        assert_eq!(report.lines.len(), 2);
        assert_eq!((report.lines[0].state, report.lines[0].account.as_str(), report.lines[0].detail.as_str()), (AccountState::Ok, "anthropic/work", "claude-fable-5-2 in 1.2s"));
        assert_eq!((report.lines[1].state, report.lines[1].account.as_str()), (AccountState::Failed, "anthropic/home"));
        assert!(!report.lines[1].detail.contains("ABCDEFGHIJKLMNOPQRSTUVWXYZ"), "a key in the output is redacted: {}", report.lines[1].detail);
    }

    #[test]
    fn no_account_a_missing_cli_a_bad_provider_and_a_hang_are_told_apart() {
        let dir = tempfile::tempdir().unwrap();
        let none = check(&fake(dir.path(), "echo 'error: No saved account. Use /login.' >&2; exit 1"), None, LIMIT);
        assert_eq!((none.outcome, none.summary.as_str(), none.command.as_str()), (AccountsOutcome::NoAccount, "No saved account. Use /login.", "agent doctor"));
        let passed = check(&fake(dir.path(), "echo 'OK   openrouter/main some-model in 0.4s'"), None, LIMIT);
        assert_eq!((passed.outcome, passed.code, passed.lines.len()), (AccountsOutcome::Passed, Some(0), 1));
        let missing = check(&dir.path().join("no-such-agent").display().to_string(), None, LIMIT);
        assert_eq!((missing.outcome, missing.summary.as_str()), (AccountsOutcome::Missing, "Install Agent CLI on PATH, then check again."));
        let marker = dir.path().join("ran");
        let bad = check(&fake(dir.path(), &format!("touch '{}'", marker.display())), Some("openai"), LIMIT);
        assert_eq!(bad.outcome, AccountsOutcome::Error);
        assert!(!marker.exists(), "a provider the CLI does not take is refused before anything runs");
        let started = Instant::now();
        let hung = check(&fake(dir.path(), "exec sleep 30"), None, Duration::from_millis(300));
        assert_eq!((hung.outcome, hung.code), (AccountsOutcome::TimedOut, None));
        assert!(started.elapsed() < Duration::from_secs(10), "the hung check was stopped");
    }
}
