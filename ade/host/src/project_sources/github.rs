//! The GitHub source, through the GitHub CLI as T3 Code asks it: whether `gh` is installed and signed in, and a
//! repository's clone URLs. No token is read or kept here; gh does the talking.

use std::collections::BTreeMap;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::run::{RunError, Tool, first_safe_line, run};

pub const INSTALL_HINT: &str = "Install the GitHub command-line tool (`gh`) via https://cli.github.com/ or your package manager (for example `brew install gh`).";
const LOGIN_HINT: &str = "Run `gh auth login` to authenticate GitHub CLI with an active account.";
const TOO_OLD: &str = "GitHub CLI is too old to report sign-in status. Update `gh` to 2.81.0 or newer (for example `brew upgrade gh`) and rescan.";
pub const INCOMPLETE: &str = "Enter the full owner/repository name.";

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct GithubStatus {
    /// gh is installed and signed in, so the GitHub source can be used.
    pub ready: bool,
    /// What to do when it cannot.
    pub hint: Option<String>,
    pub login: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct GithubRepository {
    pub name_with_owner: String,
    /// The HTTPS address, which clones by default.
    pub url: String,
    pub ssh_url: String,
}

/// `gh` from `PATH`, never prompting and never checking for its own updates.
pub fn gh() -> Tool {
    Tool { program: "gh".into(), env: vec![("GH_PROMPT_DISABLED".into(), "1".into()), ("GH_NO_UPDATE_NOTIFIER".into(), "1".into())], unset: Vec::new() }
}

pub fn status(gh: &Tool) -> GithubStatus {
    let mut version = gh.command();
    version.arg("--version");
    if let Err(error) = run(version, Duration::from_secs(10)) {
        return not_ready(match error {
            RunError::Missing => INSTALL_HINT,
            _ => "Provider status unavailable. Open Source Control settings and rescan.",
        });
    }
    let mut auth = gh.command();
    auth.args(["auth", "status", "--json", "hosts"]);
    match run(auth, Duration::from_secs(20)) {
        Ok(output) => read_auth(output.status.success(), &String::from_utf8_lossy(&output.stdout), &String::from_utf8_lossy(&output.stderr)),
        Err(RunError::Missing) => not_ready(INSTALL_HINT),
        Err(_) => not_ready("GitHub CLI auth status could not be parsed."),
    }
}

fn not_ready(hint: &str) -> GithubStatus {
    GithubStatus { ready: false, hint: Some(hint.to_string()), login: None }
}

#[derive(Deserialize)]
struct AuthStatus {
    hosts: BTreeMap<String, Vec<Account>>,
}

#[derive(Deserialize)]
struct Account {
    #[serde(default)]
    state: String,
    #[serde(default)]
    active: bool,
    #[serde(default)]
    login: Option<String>,
    #[serde(default)]
    error: Option<String>,
}

/// What `gh auth status --json hosts` said: signed in when an account's state is `success`, the active one first.
pub fn read_auth(success: bool, stdout: &str, stderr: &str) -> GithubStatus {
    let output = format!("{stdout}\n{stderr}");
    if let Ok(parsed) = serde_json::from_str::<AuthStatus>(stdout) {
        let accounts: Vec<&Account> = parsed.hosts.values().flatten().collect();
        let signed_in = accounts.iter().find(|account| account.active && account.state == "success").or_else(|| accounts.iter().find(|account| account.state == "success"));
        if let Some(account) = signed_in {
            return GithubStatus { ready: true, hint: None, login: account.login.clone() };
        }
        let failed = accounts.iter().find(|account| account.active).or(accounts.first());
        return not_ready(failed.and_then(|account| account.error.as_deref()).filter(|error| !error.trim().is_empty()).unwrap_or(LOGIN_HINT));
    }
    // gh before 2.81.0 refuses --json with an exit that looks like a signed-out CLI.
    if !success && output.contains("unknown flag: --json") {
        return not_ready(TOO_OLD);
    }
    let fallback = if success { "GitHub CLI auth status could not be parsed." } else { "Run `gh auth login` to authenticate GitHub CLI." };
    not_ready(&first_safe_line(&output).unwrap_or_else(|| fallback.to_string()))
}

/// `owner/name`, or `host/owner/name` for GitHub Enterprise: names gh reads as a repository and never as a flag.
fn valid_repository(repository: &str) -> bool {
    let parts: Vec<&str> = repository.split('/').collect();
    (2..=3).contains(&parts.len())
        && !repository.starts_with('-')
        && parts.iter().all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-')))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Found {
    name_with_owner: String,
    url: String,
    ssh_url: String,
}

pub fn lookup(gh: &Tool, repository: &str) -> Result<GithubRepository, String> {
    let repository = repository.trim().trim_end_matches('/');
    if !valid_repository(repository) {
        return Err(INCOMPLETE.into());
    }
    let mut command = gh.command();
    command.args(["repo", "view", repository, "--json", "nameWithOwner,url,sshUrl"]);
    match run(command, Duration::from_secs(30)) {
        Ok(output) if output.status.success() => serde_json::from_slice::<Found>(&output.stdout)
            .map(|found| GithubRepository { name_with_owner: found.name_with_owner, url: found.url, ssh_url: found.ssh_url })
            .map_err(|_| "GitHub CLI answered with something that is not a repository.".to_string()),
        Ok(output) => Err(first_safe_line(&String::from_utf8_lossy(&output.stderr)).unwrap_or_else(|| format!("Could not find {repository} on GitHub."))),
        Err(RunError::Missing) => Err(INSTALL_HINT.into()),
        Err(RunError::TimedOut) => Err("GitHub took too long to answer. Try again.".into()),
        Err(RunError::Other(error)) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signed_in_accounts_make_the_source_ready() {
        let json = r#"{"hosts":{"github.com":[{"state":"error","active":false,"host":"github.com","login":"old","error":"bad token"},{"state":"success","active":true,"host":"github.com","login":"octo","tokenSource":"keyring"}]}}"#;
        assert_eq!(read_auth(true, json, ""), GithubStatus { ready: true, hint: None, login: Some("octo".into()) });
    }

    #[test]
    fn signed_out_or_old_cli_say_what_to_do() {
        let failed = r#"{"hosts":{"github.com":[{"state":"error","active":true,"host":"github.com","login":"octo","error":"The token in keyring is invalid."}]}}"#;
        assert_eq!(read_auth(false, failed, "").hint.as_deref(), Some("The token in keyring is invalid."));
        assert_eq!(read_auth(true, r#"{"hosts":{}}"#, "").hint.as_deref(), Some(LOGIN_HINT));
        assert_eq!(read_auth(false, "", "unknown flag: --json\n\nUsage:  gh auth status [flags]").hint.as_deref(), Some(TOO_OLD));
        assert_eq!(
            read_auth(false, "", "You are not logged into any GitHub hosts. To log in, run: gh auth login\n").hint.as_deref(),
            Some("You are not logged into any GitHub hosts. To log in, run: gh auth login")
        );
        assert_eq!(read_auth(false, "", "").hint.as_deref(), Some("Run `gh auth login` to authenticate GitHub CLI."));
        assert!(!read_auth(true, "{}", "").ready);
    }

    #[test]
    fn only_repository_names_reach_gh() {
        for good in ["octo/demo", "octo/demo.js", "ghe.example/octo/demo"] {
            assert!(valid_repository(good), "{good}");
        }
        for bad in ["octo", "octo/", "/demo", "-R/x", "a/b/c/d", "octo/de mo", "octo/demo;rm"] {
            assert!(!valid_repository(bad), "{bad}");
        }
        assert_eq!(lookup(&gh(), "octo/").unwrap_err(), INCOMPLETE);
    }

    #[cfg(unix)]
    #[test]
    fn a_fake_gh_answers_status_and_lookup() {
        use std::os::unix::fs::PermissionsExt;
        let temp = tempfile::tempdir().unwrap();
        let script = temp.path().join("gh");
        std::fs::write(
            &script,
            r#"#!/bin/sh
case "$1 $2" in
  "--version ") echo "gh version 2.81.0 (2026-01-01)";;
  "auth status") echo '{"hosts":{"github.com":[{"state":"success","active":true,"host":"github.com","login":"octo"}]}}';;
  "repo view")
    if [ "$3" = "octo/demo" ]; then echo '{"nameWithOwner":"octo/demo","sshUrl":"git@github.com:octo/demo.git","url":"https://github.com/octo/demo"}'; exit 0; fi
    echo "GraphQL: Could not resolve to a Repository with the name '$3'. (repository)" >&2; exit 1;;
esac
"#,
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let gh = Tool { program: script.into_os_string(), ..gh() };
        assert_eq!(status(&gh), GithubStatus { ready: true, hint: None, login: Some("octo".into()) });
        assert_eq!(
            lookup(&gh, " octo/demo/ ").unwrap(),
            GithubRepository { name_with_owner: "octo/demo".into(), url: "https://github.com/octo/demo".into(), ssh_url: "git@github.com:octo/demo.git".into() }
        );
        assert_eq!(lookup(&gh, "octo/missing").unwrap_err(), "GraphQL: Could not resolve to a Repository with the name 'octo/missing'. (repository)");
        let missing = Tool { program: temp.path().join("no-gh").into_os_string(), ..Tool::default() };
        assert_eq!(status(&missing).hint.as_deref(), Some(INSTALL_HINT));
    }
}
