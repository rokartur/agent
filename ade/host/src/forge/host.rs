//! The nine hosts (T3-123): which one a remote is on, what is signed in on this machine, and whose token a call uses.

use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::run::{Cli, Program, READ, git_ok};
use super::settings::{ForgeSettings, secret};
use super::{ForgeKind, bitbucket_data_center};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum Provider {
    #[default]
    Github,
    Gitlab,
    Forgejo,
    Bitbucket,
    BitbucketDataCenter,
    AzureDevops,
    Gitcafe,
    CursorOrigin,
    TanstackSource,
}

pub const PROVIDERS: [Provider; 9] = [
    Provider::Github,
    Provider::Gitlab,
    Provider::Forgejo,
    Provider::Bitbucket,
    Provider::BitbucketDataCenter,
    Provider::AzureDevops,
    Provider::Gitcafe,
    Provider::CursorOrigin,
    Provider::TanstackSource,
];

impl Provider {
    pub fn label(self) -> &'static str {
        match self {
            Provider::Github => "GitHub",
            Provider::Gitlab => "GitLab",
            Provider::Forgejo => "Forgejo / Gitea",
            Provider::Bitbucket => "Bitbucket",
            Provider::BitbucketDataCenter => "Bitbucket Data Center",
            Provider::AzureDevops => "Azure DevOps",
            Provider::Gitcafe => "GitCafe",
            Provider::CursorOrigin => "Cursor Origin",
            Provider::TanstackSource => "TanStack Source",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Provider::Github => "github",
            Provider::Gitlab => "gitlab",
            Provider::Forgejo => "forgejo",
            Provider::Bitbucket => "bitbucket",
            Provider::BitbucketDataCenter => "bitbucket-data-center",
            Provider::AzureDevops => "azure-devops",
            Provider::Gitcafe => "gitcafe",
            Provider::CursorOrigin => "cursor-origin",
            Provider::TanstackSource => "tanstack-source",
        }
    }

    /// What its pull requests are called.
    pub fn review_term(self) -> &'static str {
        if self == Provider::Gitlab { "merge request" } else { "pull request" }
    }

    /// What Agent can do on this host. The page hides an action its host lacks.
    pub fn can(self) -> Vec<&'static str> {
        match self {
            Provider::Github => vec![
                "list",
                "read",
                "merge",
                "squash",
                "merge_commit",
                "rebase",
                "auto_merge",
                "update_branch",
                "close",
                "reopen",
                "draft",
                "edit",
                "base",
                "reviewers",
                "labels",
                "comment",
                "edit_comment",
                "review",
                "line_comments",
                "reactions",
                "reply",
                "resolve",
                "viewed",
                "revert",
                "approve_workflows",
                "maintainer_edits",
                "delete_branch",
                "stack",
                "ci_logs",
                "ci_rerun",
                "issues",
                "issue_write",
                "publish",
                "create",
                "commit_diff",
            ],
            Provider::Gitlab => vec![
                "list",
                "read",
                "merge",
                "squash",
                "merge_commit",
                "rebase",
                "auto_merge",
                "update_branch",
                "close",
                "reopen",
                "draft",
                "edit",
                "base",
                "reviewers",
                "labels",
                "comment",
                "edit_comment",
                "review",
                "line_comments",
                "reactions",
                "reply",
                "resolve",
                "revert",
                "maintainer_edits",
                "delete_branch",
                "ci_logs",
                "ci_rerun",
                "issues",
                "issue_write",
                "publish",
                "create",
            ],
            Provider::Forgejo => vec![
                "list",
                "read",
                "merge",
                "squash",
                "merge_commit",
                "rebase",
                "auto_merge",
                "update_branch",
                "close",
                "reopen",
                "edit",
                "reviewers",
                "labels",
                "comment",
                "edit_comment",
                "review",
                "line_comments",
                "reactions",
                "issues",
                "issue_write",
                "create",
                "commit_diff",
            ],
            // A declined pull request does not open again there.
            Provider::Bitbucket => {
                vec![
                    "list",
                    "read",
                    "merge",
                    "squash",
                    "merge_commit",
                    "rebase",
                    "close",
                    "edit",
                    "reviewers",
                    "comment",
                    "edit_comment",
                    "review",
                    "line_comments",
                    "reply",
                    "resolve",
                    "ci_logs",
                    "ci_rerun",
                    "create",
                    "commit_diff",
                ]
            }
            Provider::BitbucketDataCenter => vec![
                "list",
                "read",
                "merge",
                "squash",
                "merge_commit",
                "rebase",
                "auto_merge",
                "update_branch",
                "close",
                "reopen",
                "draft",
                "edit",
                "reviewers",
                "comment",
                "edit_comment",
                "review",
                "line_comments",
                "reactions",
                "reply",
                "resolve",
                "delete_branch",
                "create",
                "commit_diff",
            ],
            // `az` writes no comments: the page leads to the host for them.
            Provider::AzureDevops => vec!["list", "read", "merge", "squash", "merge_commit", "auto_merge", "close", "reopen", "draft", "edit", "reviewers", "create", "issues", "issue_write"],
            _ => Vec::new(),
        }
    }

    /// What Agent can do with one pull request or issue there: Azure's work items take what its pull requests do not.
    pub fn can_on(self, kind: ForgeKind) -> Vec<&'static str> {
        let all = self.can();
        match (kind, self) {
            (ForgeKind::PullRequests, _) => all,
            (ForgeKind::Issues, Provider::AzureDevops) => {
                vec!["read", "edit", "labels", "assignees", "comment", "edit_comment", "reactions", "close", "reopen", "states", "issues", "issue_write"]
            }
            (ForgeKind::Issues, _) if all.contains(&"issue_write") => [all, vec!["assignees"]].concat(),
            (ForgeKind::Issues, _) => all,
        }
    }

    fn host(self) -> &'static str {
        match self {
            Provider::Github => "github.com",
            Provider::Gitlab => "gitlab.com",
            Provider::Forgejo => "codeberg.org",
            Provider::Bitbucket => "bitbucket.org",
            // Each company runs its own.
            Provider::BitbucketDataCenter => "",
            Provider::AzureDevops => "dev.azure.com",
            Provider::Gitcafe => "git.cafe",
            Provider::CursorOrigin => "origin.cursor.com",
            Provider::TanstackSource => "tanstack.dev",
        }
    }
}

/// Where a remote points: `owner` holds GitLab's nested groups and Azure's `org/project`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, specta::Type)]
pub struct Remote {
    pub host: String,
    pub owner: String,
    pub name: String,
}

impl Remote {
    pub fn slug(&self) -> String {
        format!("{}/{}", self.owner, self.name)
    }
}

/// A remote URL's host, owner and repository: `git@host:owner/repo.git`, `ssh://git@host:22/owner/repo` or
/// `https://host/owner/repo`.
pub fn parse_remote(url: &str) -> Option<Remote> {
    let url = url.trim();
    let (host, path) = if let Some((_, rest)) = url.split_once("://") {
        let (authority, path) = rest.split_once('/')?;
        let host = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
        (host.split(':').next()?, path)
    } else {
        let (authority, path) = url.split_once(':')?;
        (authority.rsplit_once('@').map_or(authority, |(_, host)| host), path)
    };
    if host.is_empty() || host.contains(['/', ' ']) {
        return None;
    }
    let path = path.trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    let host = host.to_lowercase();
    let azure = [".azure.com", ".visualstudio.com"].iter().any(|end| host.ends_with(end));
    let mut parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    // Azure over SSH: `ssh.dev.azure.com:v3/org/project/repo`.
    if azure && parts.first() == Some(&"v3") {
        parts.remove(0);
    }
    if let Some(at) = parts.iter().position(|part| *part == "_git") {
        parts.remove(at);
        // Azure leaves out the project of a repository of the same name: `org/_git/repo`.
        if azure && at + 1 == parts.len() && at == usize::from(host == "dev.azure.com") {
            parts.push(parts[at]);
        }
    }
    if parts.len() < 2 {
        return None;
    }
    // Azure's projects and repositories may have spaces in their names.
    let named = |part: &str| if azure { crate::client_access::http::percent_decode(part).unwrap_or_else(|| part.to_string()) } else { part.to_string() };
    let name = named(parts.pop()?);
    Some(Remote { host, owner: parts.into_iter().map(named).collect::<Vec<_>>().join("/"), name })
}

/// The host a remote is on: a host the user named in Settings first, then the hosts each provider is known by.
pub fn provider_of(host: &str, settings: &ForgeSettings) -> Option<Provider> {
    if let Some(named) = settings.hosts.iter().find(|named| named.host.eq_ignore_ascii_case(host)) {
        return Some(named.provider);
    }
    let host = host.to_lowercase();
    let is = |name: &str| host == name || host.ends_with(&format!(".{name}"));
    if is("github.com") || is("ghe.com") {
        Some(Provider::Github)
    } else if is("gitlab.com") || host.starts_with("gitlab.") {
        Some(Provider::Gitlab)
    } else if is("bitbucket.org") {
        Some(Provider::Bitbucket)
    } else if host.split('.').any(|label| label == "bitbucket") {
        Some(Provider::BitbucketDataCenter)
    } else if is("dev.azure.com") || is("visualstudio.com") {
        Some(Provider::AzureDevops)
    } else if is("codeberg.org") || host.starts_with("gitea.") || host.starts_with("forgejo.") {
        Some(Provider::Forgejo)
    } else if is("git.cafe") {
        Some(Provider::Gitcafe)
    } else if is("origin.cursor.com") {
        Some(Provider::CursorOrigin)
    } else if is("tanstack.dev") {
        Some(Provider::TanstackSource)
    } else {
        None
    }
}

/// The repository `dir` pushes to: its `origin`, or its only remote.
pub fn remote_of(cli: &Cli, dir: &Path) -> Option<Remote> {
    let url = git_ok(cli, dir, &["remote", "get-url", "origin"]).or_else(|| {
        let remotes = git_ok(cli, dir, &["remote"])?;
        let mut names = remotes.lines();
        let (only, None) = (names.next()?, names.next()) else { return None };
        git_ok(cli, dir, &["remote", "get-url", only])
    })?;
    parse_remote(&url)
}

/// `remote_of` with the owner and name the host itself uses: a clone address of Bitbucket Data Center holds more.
pub fn repository_of(cli: &Cli, dir: &Path, settings: &ForgeSettings) -> Option<Remote> {
    let remote = remote_of(cli, dir)?;
    Some(if provider_of(&remote.host, settings) == Some(Provider::BitbucketDataCenter) { bitbucket_data_center::remote(remote) } else { remote })
}

/// The repository of a folder and how Agent talks to it.
#[derive(Clone, Debug, Serialize, specta::Type)]
pub struct ForgeRepo {
    pub provider: Option<Provider>,
    /// "GitHub", or the host's name when Agent does not know it.
    pub label: String,
    pub remote: Option<Remote>,
    /// The repository's page where that is not `https://host/owner/name`; empty otherwise.
    pub page: String,
    /// "pull request" or "merge request".
    pub term: String,
    pub can: Vec<String>,
    /// Whose sign-in the calls use: a login, "saved token", "GH_TOKEN", or empty for the CLI's active one.
    pub account: String,
    /// Why nothing can be listed; empty when it can.
    pub blocked: String,
}

pub fn repo(cli: &Cli, dir: &Path, settings: &ForgeSettings) -> ForgeRepo {
    let remote = repository_of(cli, dir, settings);
    let provider = remote.as_ref().and_then(|remote| provider_of(&remote.host, settings));
    let disabled = remote.as_ref().is_some_and(|remote| settings.hosts.iter().any(|host| host.disabled && host.host.eq_ignore_ascii_case(&remote.host)));
    let blocked = match (&remote, provider) {
        (None, _) => "This folder has no Git remote. Publish the repository from Git actions, or add a remote, to see its pull requests and issues.".to_string(),
        (Some(remote), _) if disabled => format!("{} is turned off in Settings → Source control & issues.", remote.host),
        (Some(remote), None) => format!("Agent does not know the host {}. Name its kind in Settings → Source control & issues.", remote.host),
        (Some(_), Some(provider)) if provider.can().is_empty() => format!("Agent cannot list {} yet. Open the repository on the host.", provider.label()),
        _ => String::new(),
    };
    let account = match (&remote, provider) {
        (Some(remote), Some(Provider::Github)) => match github_credential(settings, remote, &|name| cli.var(name), None) {
            Credential::Saved(_) => "saved token".to_string(),
            Credential::Env(name) => name,
            Credential::Account(login) => login,
            Credential::Active => String::new(),
        },
        _ => String::new(),
    };
    let page = match (&remote, provider) {
        (Some(remote), Some(Provider::BitbucketDataCenter)) => bitbucket_data_center::page(settings, &format!("{}/{}", remote.host, remote.slug())),
        _ => Ok(String::new()),
    };
    let blocked = if blocked.is_empty() { page.as_ref().err().cloned().unwrap_or_default() } else { blocked };
    ForgeRepo {
        page: page.unwrap_or_default(),
        provider,
        label: provider.map_or_else(|| remote.as_ref().map(|remote| remote.host.clone()).unwrap_or_default(), |provider| provider.label().to_string()),
        term: provider.map_or("pull request", Provider::review_term).to_string(),
        can: provider.map(|provider| provider.can().into_iter().map(String::from).collect()).unwrap_or_default(),
        remote,
        account,
        blocked,
    }
}

/// Whose sign-in a GitHub call uses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Credential {
    /// The token reference saved for the host in Settings.
    Saved(String),
    /// A token in the app's environment, by its variable's name.
    Env(String),
    /// A `gh` login the user chose for the repository, its owner or the host.
    Account(String),
    /// `gh`'s active login.
    Active,
}

/// A saved token or `GH_TOKEN` wins over every account choice; then the repository's choice, its owner's, the
/// host's, and `gh`'s active login. A login `gh` no longer holds (`logins`, when known) falls through to the next.
pub fn github_credential(settings: &ForgeSettings, remote: &Remote, var: &dyn Fn(&str) -> Option<String>, logins: Option<&[String]>) -> Credential {
    let host = settings.hosts.iter().find(|host| host.host.eq_ignore_ascii_case(&remote.host));
    if let Some(token) = host.map(|host| host.token.trim()).filter(|token| !token.is_empty()) {
        return Credential::Saved(token.to_string());
    }
    let names: &[&str] = if remote.host == "github.com" || remote.host.ends_with(".ghe.com") { &["GH_TOKEN", "GITHUB_TOKEN"] } else { &["GH_ENTERPRISE_TOKEN", "GITHUB_ENTERPRISE_TOKEN"] };
    if let Some(name) = names.iter().find(|name| var(name).is_some()) {
        return Credential::Env(name.to_string());
    }
    let held = |login: &&String| logins.is_none_or(|logins| logins.iter().any(|held| held.eq_ignore_ascii_case(login)));
    let repo = settings.repo_accounts.get(&format!("{}/{}/{}", remote.host, remote.owner, remote.name).to_lowercase());
    let owner = settings.owner_accounts.get(&format!("{}/{}", remote.host, remote.owner).to_lowercase());
    let of_host = host.map(|host| &host.account);
    match [repo, owner, of_host].into_iter().flatten().filter(|login| !login.is_empty()).find(held) {
        Some(login) => Credential::Account(login.clone()),
        None => Credential::Active,
    }
}

/// `cli` set up for the repository of `dir`: with the token of the saved reference or of the chosen `gh` login.
pub fn cli_for(cli: &Cli, dir: &Path, settings: &ForgeSettings) -> Result<Cli, String> {
    let Some(remote) = remote_of(cli, dir) else { return Ok(cli.clone()) };
    cli_for_remote(cli, dir, settings, &remote)
}

/// Use the same remote for the account choice and the request, even if the checkout changes meanwhile.
pub(super) fn cli_for_remote(cli: &Cli, dir: &Path, settings: &ForgeSettings, remote: &Remote) -> Result<Cli, String> {
    if provider_of(&remote.host, settings) != Some(Provider::Github) {
        return Ok(cli.clone());
    }
    let variable = if remote.host == "github.com" || remote.host.ends_with(".ghe.com") { "GH_TOKEN" } else { "GH_ENTERPRISE_TOKEN" };
    match github_credential(settings, remote, &|name| cli.var(name), None) {
        Credential::Saved(reference) => Ok(cli.with_env(variable, secret(cli, &reference)?)),
        Credential::Account(login) => match account_token(cli, dir, &remote.host, &login) {
            Some(token) => Ok(cli.with_env(variable, token)),
            // `gh` no longer holds the login: its active one answers, as the fall-through rule says.
            None => Ok(cli.clone()),
        },
        Credential::Active if remote.host == "github.com" => Ok(match super::github_app::token()? {
            Some(token) => cli.with_env(variable, token),
            None => cli.clone(),
        }),
        Credential::Env(_) | Credential::Active => Ok(cli.clone()),
    }
}

fn account_token(cli: &Cli, dir: &Path, host: &str, login: &str) -> Option<String> {
    let token = cli.text(Program::Gh, dir, &["auth", "token", &format!("--hostname={host}"), &format!("--user={login}")], READ).ok()?;
    Some(token.trim().to_string()).filter(|token| !token.is_empty())
}

/// What an agent started in `cwd` gets: the chosen login's token as `GH_TOKEN` on github.com and GHE.com. Nothing on
/// GitHub Enterprise Server, for the active login, or when the app's environment already holds a token.
pub fn agent_env(cli: &Cli, cwd: &Path, settings: &ForgeSettings) -> Vec<(String, String)> {
    // No login is chosen anywhere: the agent keeps `gh`'s active one, and Git is not asked where `cwd` points.
    if settings.repo_accounts.is_empty() && settings.owner_accounts.is_empty() && settings.hosts.iter().all(|host| host.account.is_empty()) {
        return Vec::new();
    }
    let Some(remote) = remote_of(cli, cwd) else { return Vec::new() };
    if !(remote.host == "github.com" || remote.host.ends_with(".ghe.com")) || provider_of(&remote.host, settings) != Some(Provider::Github) {
        return Vec::new();
    }
    match github_credential(settings, &remote, &|name| cli.var(name), None) {
        Credential::Account(login) => account_token(cli, cwd, &remote.host, &login).map(|token| vec![("GH_TOKEN".to_string(), token)]).unwrap_or_default(),
        _ => Vec::new(),
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, specta::Type)]
pub struct ForgeAccount {
    pub host: String,
    pub login: String,
    /// The login the CLI uses when none is chosen.
    pub active: bool,
    /// Why this login does not work; empty when it does.
    pub error: String,
}

#[derive(Clone, Debug, Serialize, specta::Type)]
pub struct ForgeHostStatus {
    pub provider: Provider,
    pub label: String,
    /// The command-line tool Agent uses for it; empty for a host reached by token only.
    pub cli: String,
    pub installed: bool,
    pub version: String,
    pub accounts: Vec<ForgeAccount>,
    /// `saved`, `env`, `cli` or `none`.
    pub auth: String,
    /// What to do next when it is not ready.
    pub hint: String,
    /// A page the hint links to.
    pub link: String,
    pub can: Vec<String>,
}

#[derive(Clone, Debug, Serialize, specta::Type)]
pub struct ForgeHostsView {
    pub hosts: Vec<ForgeHostStatus>,
    /// Git itself: without it nothing here works.
    pub git: String,
}

/// Atlassian's token page with the Bitbucket app and every scope Agent uses already picked.
pub const BITBUCKET_TOKEN_LINK: &str = "https://id.atlassian.com/manage-profile/security/api-tokens?autofillToken&expiryDays=30&appId=bitbucket&selectedScopes=read:user:bitbucket,read:workspace:bitbucket,read:repository:bitbucket,write:repository:bitbucket,admin:repository:bitbucket,read:pullrequest:bitbucket,write:pullrequest:bitbucket,read:pipeline:bitbucket,write:pipeline:bitbucket";

/// Rescan: what each host's tool says about its sign-in. Reads only; no token leaves its tool.
pub fn scan(cli: &Cli, dir: &Path, settings: &ForgeSettings) -> ForgeHostsView {
    let git = version(cli, Program::Git, dir).unwrap_or_default();
    ForgeHostsView { hosts: PROVIDERS.iter().map(|provider| status(cli, dir, settings, *provider)).collect(), git }
}

fn version(cli: &Cli, program: Program, dir: &Path) -> Option<String> {
    let text = cli.text(program, dir, &["--version"], READ).ok()?;
    Some(text.lines().next().unwrap_or("").trim().to_string())
}

fn status(cli: &Cli, dir: &Path, settings: &ForgeSettings, provider: Provider) -> ForgeHostStatus {
    let saved = settings.hosts.iter().any(|host| host.provider == provider && !(host.token.is_empty() && host.api_token.is_empty()));
    let mut status = ForgeHostStatus {
        provider,
        label: provider.label().to_string(),
        cli: String::new(),
        installed: false,
        version: String::new(),
        accounts: Vec::new(),
        auth: "none".to_string(),
        hint: String::new(),
        link: String::new(),
        can: provider.can().into_iter().map(String::from).collect(),
    };
    let tool = |program: Program, status: &mut ForgeHostStatus| {
        status.cli = program.name().to_string();
        if let Some(found) = version(cli, program, dir) {
            status.installed = true;
            status.version = found;
        }
        status.installed
    };
    let env = |names: &[&str]| names.iter().any(|name| cli.var(name).is_some());
    match provider {
        Provider::Github => {
            if tool(Program::Gh, &mut status) {
                match cli.run(Program::Gh, dir, &["auth", "status", "--json", "hosts"], None, READ) {
                    Ok(output) => {
                        let (accounts, old) = gh_accounts(&String::from_utf8_lossy(&output.stdout), &String::from_utf8_lossy(&output.stderr));
                        status.accounts = accounts;
                        if old {
                            status.hint = "GitHub CLI is too old to report its sign-ins. Update `gh` to 2.81.0 or newer, or save a token here.".to_string();
                        }
                    }
                    Err(error) => status.hint = error,
                }
            }
            status.auth = if saved {
                "saved"
            } else if env(&["GH_TOKEN", "GITHUB_TOKEN", "GH_ENTERPRISE_TOKEN"]) {
                "env"
            } else if status.accounts.iter().any(|account| account.error.is_empty()) {
                "cli"
            } else {
                "none"
            }
            .to_string();
            if status.auth == "none" && status.hint.is_empty() {
                status.hint = if status.installed { "Run `gh auth login`, set GH_TOKEN, or save a token here.".to_string() } else { super::run::not_installed(Program::Gh) };
            }
        }
        Provider::Gitlab => {
            if tool(Program::Glab, &mut status)
                && let Ok(output) = cli.run(Program::Glab, dir, &["auth", "status"], None, READ)
            {
                status.accounts = glab_accounts(&format!("{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr)));
            }
            signed(&mut status, env(&["GITLAB_TOKEN", "GLAB_TOKEN"]), saved, "Run `glab auth login`.", Program::Glab);
        }
        Provider::Forgejo => {
            // `fj` first; `gt` when `fj` is missing or holds no sign-in.
            let fj = tool(Program::Fj, &mut status) && listed(cli, Program::Fj, dir, &["auth", "list"], &mut status);
            if !fj && version(cli, Program::Gt, dir).is_some() {
                tool(Program::Gt, &mut status);
                listed(cli, Program::Gt, dir, &["auth", "list"], &mut status);
            }
            signed(&mut status, false, saved, "Run `fj --host https://your-server auth add-token`, or `gt auth login --host https://your-server`.", Program::Fj);
        }
        Provider::Bitbucket => {
            let host = settings.hosts.iter().find(|host| host.provider == Provider::Bitbucket);
            let access = host.is_some_and(|host| !host.token.is_empty()) || env(&["AGENT_BITBUCKET_ACCESS_TOKEN"]);
            let api = host.is_some_and(|host| !host.api_token.is_empty()) || env(&["AGENT_BITBUCKET_API_TOKEN"]);
            let email = host.is_some_and(|host| !host.email.is_empty()) || env(&["AGENT_BITBUCKET_EMAIL"]);
            status.auth = if access || (api && email) { if saved { "saved" } else { "env" } } else { "none" }.to_string();
            status.link = BITBUCKET_TOKEN_LINK.to_string();
            status.hint = if access && api {
                "A saved access token wins over the API token. Clear the Access token field to use the Atlassian API token.".to_string()
            } else if api && !email {
                "An Atlassian API token needs your Atlassian account email. A repository, project or workspace token goes in the Access token field instead. Create an API token with the right scopes from the link.".to_string()
            } else if status.auth == "none" {
                "Save a repository, project or workspace Access token, or your Atlassian email and an API token.".to_string()
            } else {
                String::new()
            };
        }
        Provider::BitbucketDataCenter => {
            let server = settings.hosts.iter().find(|host| host.provider == provider && !host.disabled && !host.url.is_empty() && !host.token.is_empty());
            match server.map(|server| (server, bitbucket_data_center::account(cli, server))) {
                Some((server, said)) => {
                    status.auth = "saved".to_string();
                    let (login, error) = said.map_or_else(|error| (String::new(), error), |login| (login, String::new()));
                    status.accounts.push(ForgeAccount { host: server.host.clone(), login, active: true, error });
                }
                None => status.hint = "Add your Bitbucket server URL and an HTTP access token.".to_string(),
            }
        }
        Provider::AzureDevops => {
            let signed_in = tool(Program::Az, &mut status) && cli.run(Program::Az, dir, &["account", "show"], None, READ).is_ok_and(|output| output.status.success());
            if signed_in {
                status.accounts.push(ForgeAccount { host: "dev.azure.com".to_string(), active: true, ..ForgeAccount::default() });
            }
            signed(&mut status, env(&["AZURE_DEVOPS_EXT_PAT"]), saved, "Run `az extension add --name azure-devops`, then `az login`.", Program::Az);
        }
        Provider::Gitcafe => {
            _ = tool(Program::Cafe, &mut status) && listed(cli, Program::Cafe, dir, &["auth", "status"], &mut status);
            signed(&mut status, env(&["CAFE_TOKEN"]), saved, "Save a token here, set CAFE_TOKEN, or run `cafe auth login --host https://git.cafe/api`.", Program::Cafe);
        }
        Provider::CursorOrigin => {
            _ = tool(Program::Origin, &mut status) && listed(cli, Program::Origin, dir, &["auth", "status"], &mut status);
            signed(&mut status, false, saved, "Run `origin auth login`.", Program::Origin);
        }
        Provider::TanstackSource => {
            _ = tool(Program::Src, &mut status) && listed(cli, Program::Src, dir, &["auth", "status"], &mut status);
            signed(&mut status, env(&["SRC_TOKEN"]), saved, "Save a token here, set SRC_TOKEN, or run `src auth login --web`.", Program::Src);
        }
    }
    status
}

/// A tool whose sign-ins Agent cannot read one by one: signed in when its status command succeeds.
fn listed(cli: &Cli, program: Program, dir: &Path, args: &[&str], status: &mut ForgeHostStatus) -> bool {
    let signed_in = cli.run(program, dir, args, None, READ).is_ok_and(|output| output.status.success() && !(output.stdout.is_empty() && output.stderr.is_empty()));
    if signed_in {
        status.accounts.push(ForgeAccount { host: status.provider.host().to_string(), active: true, ..ForgeAccount::default() });
    }
    signed_in
}

fn signed(status: &mut ForgeHostStatus, env: bool, saved: bool, login: &str, program: Program) {
    status.auth = if saved {
        "saved"
    } else if env {
        "env"
    } else if status.accounts.iter().any(|account| account.error.is_empty()) {
        "cli"
    } else {
        "none"
    }
    .to_string();
    if status.auth == "none" {
        status.hint = if status.installed { login.to_string() } else { super::run::not_installed(program) };
    }
}

/// The logins of `gh auth status --json hosts`, and whether this `gh` is too old to print them.
pub fn gh_accounts(stdout: &str, stderr: &str) -> (Vec<ForgeAccount>, bool) {
    let Ok(read) = serde_json::from_str::<Value>(stdout) else {
        return (Vec::new(), stderr.contains("unknown flag") || stderr.contains("--json"));
    };
    let mut accounts = Vec::new();
    for (host, logins) in read["hosts"].as_object().into_iter().flatten() {
        for login in logins.as_array().into_iter().flatten() {
            let error = if login["state"] == "success" { String::new() } else { login["error"].as_str().unwrap_or("This sign-in no longer works.").to_string() };
            accounts.push(ForgeAccount { host: host.clone(), login: login["login"].as_str().unwrap_or("").to_string(), active: login["active"] == true, error });
        }
    }
    (accounts, false)
}

/// The logins of `glab auth status`: a host on its own line, then `Logged in to <host> as <login>`.
pub fn glab_accounts(text: &str) -> Vec<ForgeAccount> {
    let mut accounts = Vec::new();
    for line in text.lines() {
        let Some((_, rest)) = line.split_once("Logged in to ") else { continue };
        let Some((host, login)) = rest.split_once(" as ") else { continue };
        let login = login.split_whitespace().next().unwrap_or("").trim_matches(['(', ')']);
        accounts.push(ForgeAccount { host: host.trim().to_string(), login: login.to_string(), active: accounts.is_empty(), error: String::new() });
    }
    accounts
}
