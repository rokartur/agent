//! Each test builds a throwaway repository and fake `gh`, `glab` and `curl` in a temp folder: no real host, sign-in
//! or profile is touched. A fake answers by the start of its arguments and logs every call beside itself.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use serde_json::{Value, json};

use super::confirm::ask;
use super::git::{self, ForgeGitAction};
use super::host::{self, Credential, Provider, Remote};
use super::pr::{self, ForgeCiAction, ForgeIssueInput, ForgeLineComment, ForgeQuery};
use super::run::{Cli, Program};
use super::settings::{self, ForgeHostSetting, ForgeJira, ForgeLinear, ForgeSettings, WritingStyle};
use super::stack::{self, ForgeStackAction};
use super::tracker::{self, ForgeTrackerRequest};
use super::{ForgeAction, ForgeKind, Reach, ensure_pr_head};

pub(super) struct Lab {
    _temp: tempfile::TempDir,
    bin: PathBuf,
    pub(super) repo: PathBuf,
    pub(super) root: PathBuf,
}

impl Lab {
    pub(super) fn new() -> Lab {
        let temp = tempfile::tempdir().unwrap();
        let base = ade_core::workspace::canonicalize(temp.path()).unwrap();
        let (bin, repo, root) = (base.join("bin"), base.join("repo"), base.join("store"));
        for dir in [&bin, &repo, &root] {
            std::fs::create_dir_all(dir).unwrap();
        }
        // The real git, reached through the fakes' folder, so `Cli.bin` finds it there.
        let git = which("git");
        std::os::unix::fs::symlink(git, bin.join("git")).unwrap();
        Lab { _temp: temp, bin, repo, root }
    }

    pub(super) fn cli(&self) -> Cli {
        Cli { bin: Some(self.bin.clone()), vars: Some(Vec::new()), ..Cli::default() }
    }

    /// A fake `program`: each answer is (the start of its arguments, its stdout, its exit status). Stdin is logged too.
    /// A file `<program>-answer-<at>.<n>` holds the answer to the nth such call alone.
    pub(super) fn fake(&self, program: &str, answers: &[(&str, &str, i32)]) {
        let log = self.bin.join(format!("{program}.log"));
        let mut script = format!(
            "#!/bin/sh\necho \"$*\" >> '{}'\nif [ ! -t 0 ]; then cat >> '{}.stdin'; fi\nlast=; for each; do if [ \"$last\" = --in-file ]; then cat \"$each\" >> '{}.bodies'; fi; last=$each; done\n",
            log.display(),
            log.display(),
            log.display()
        );
        for (at, (args, reply, status)) in answers.iter().enumerate() {
            let file = self.bin.join(format!("{program}-answer-{at}"));
            std::fs::write(&file, reply).unwrap();
            let out = if *status == 0 { String::new() } else { " >&2".to_string() };
            script.push_str(&format!(
                "case \"$*\" in '{args}'*) each='{}'; nth=\"$each.$(grep -cF -- '{args}' '{}')\"; [ -e \"$nth\" ] && each=$nth; cat \"$each\"{out}; exit {status};; esac\n",
                file.display(),
                log.display()
            ));
        }
        script.push_str("echo \"no answer for $*\" >&2; exit 1\n");
        let path = self.bin.join(program);
        // Copied by a process of its own: a file this one holds open for writing may leak into a child another test
        // starts at that moment, and Linux then refuses to run it ("Text file busy").
        let text = self.bin.join(format!("{program}.script"));
        std::fs::write(&text, script).unwrap();
        assert!(std::process::Command::new("cp").args([&text, &path]).status().unwrap().success());
        std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    }

    /// A fake `curl`: each answer is (the start of "METHOD URL", its reply, its exit status). What was sent is logged.
    pub(super) fn curl(&self, answers: &[(&str, &str, i32)]) {
        self.fake("curl", &[]);
        let at = |name: &str| self.bin.join(name).display().to_string();
        let mut script = format!(
            "#!/bin/sh\nconfig=$(cat)\nof() {{ printf '%s\\n' \"$config\" | sed -n \"s/^$1 = \\\"\\(.*\\)\\\"\\$/\\1/p\"; }}\nasked=\"$(of request) $(of url)\"\nprintf '%s\\n' \"$asked\" >> '{}'\nprintf '%s\\n' \"$config\" >> '{}'\n",
            at("curl.log"),
            at("curl.log.stdin")
        );
        for (number, (asked, reply, status)) in answers.iter().enumerate() {
            let file = at(&format!("curl-answer-{number}"));
            std::fs::write(&file, reply).unwrap();
            script.push_str(&format!("case \"$asked\" in '{asked}'*) cat '{file}'; exit {status};; esac\n"));
        }
        script.push_str("echo \"no answer for $asked\" >&2; exit 1\n");
        std::fs::write(self.bin.join("curl.script"), script).unwrap();
        assert!(std::process::Command::new("cp").args([at("curl.script"), at("curl")]).status().unwrap().success());
    }

    /// A shell script at `path`, copied into place as `fake` does.
    fn script(&self, path: &Path, text: &str) {
        let from = self.bin.join("script");
        std::fs::write(&from, format!("#!/bin/sh\n{text}\n")).unwrap();
        std::fs::set_permissions(&from, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        assert!(std::process::Command::new("cp").args([&from, path]).status().unwrap().success());
    }

    /// The JSON bodies `curl` was given, unescaped from its config.
    pub(super) fn sent(&self) -> Vec<Value> {
        let unquoted = |text: &str| text.replace("\\\"", "\"").replace("\\\\", "\\");
        self.stdin("curl").lines().filter_map(|line| line.strip_prefix("data = \"")?.strip_suffix('"')).map(|data| serde_json::from_str(&unquoted(data)).unwrap()).collect()
    }

    pub(super) fn calls(&self, program: &str) -> Vec<String> {
        std::fs::read_to_string(self.bin.join(format!("{program}.log"))).unwrap_or_default().lines().map(String::from).collect()
    }

    pub(super) fn stdin(&self, program: &str) -> String {
        std::fs::read_to_string(self.bin.join(format!("{program}.log.stdin"))).unwrap_or_default()
    }

    /// The JSON `program` was given in a file (`--in-file`), in order.
    pub(super) fn bodies(&self, program: &str) -> Vec<Value> {
        let text = std::fs::read_to_string(self.bin.join(format!("{program}.log.bodies"))).unwrap_or_default();
        serde_json::Deserializer::from_str(&text).into_iter::<Value>().map(Result::unwrap).collect()
    }

    pub(super) fn git(&self, args: &[&str]) -> String {
        super::run::git(&self.cli(), &self.repo, args).unwrap()
    }

    /// One commit on `main`, with an identity of its own.
    pub(super) fn init(&self) {
        self.git(&["init", "--quiet", "--initial-branch=main"]);
        self.git(&["config", "user.email", "ann@example.com"]);
        self.git(&["config", "user.name", "Ann"]);
        self.git(&["config", "commit.gpgsign", "false"]);
        std::fs::write(self.repo.join("a.txt"), "a\n").unwrap();
        self.git(&["add", "--all"]);
        self.git(&["commit", "--quiet", "--message=first"]);
    }

    /// A bare repository as `origin`, with `main` pushed.
    pub(super) fn origin(&self) -> PathBuf {
        let origin = self.repo.parent().unwrap().join("origin.git");
        super::run::git(&self.cli(), self.repo.parent().unwrap(), &["init", "--quiet", "--bare", "--initial-branch=main", &origin.to_string_lossy()]).unwrap();
        self.git(&["remote", "add", "origin", &origin.to_string_lossy()]);
        self.git(&["push", "--quiet", "--set-upstream", "origin", "main"]);
        origin
    }
}

fn which(program: &str) -> PathBuf {
    std::env::var_os("PATH").into_iter().flat_map(|paths| std::env::split_paths(&paths).collect::<Vec<_>>()).map(|dir| dir.join(program)).find(|path| path.is_file()).unwrap()
}

fn soon(what: &str, done: impl Fn() -> bool) {
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    while !done() {
        assert!(std::time::Instant::now() < deadline, "{what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn confirmed<T>(mut call: impl FnMut(Option<&str>) -> Result<T, String>, token: impl Fn(&T) -> Option<String>) -> T {
    let asked = call(None).unwrap();
    let token = token(&asked).expect("the first call asks");
    call(Some(&token)).unwrap()
}

fn outcome_token(outcome: &super::ForgeOutcome) -> Option<String> {
    outcome.confirm.as_ref().map(|confirm| confirm.token.clone())
}

// --- T3-123: hosts, accounts, tokens ---

#[test]
fn a_remote_url_names_its_host_owner_and_repository() {
    let remote = |host: &str, owner: &str, name: &str| Some(Remote { host: host.into(), owner: owner.into(), name: name.into() });
    assert_eq!(host::parse_remote("git@github.com:me/api.git"), remote("github.com", "me", "api"));
    assert_eq!(host::parse_remote("https://github.com/me/api"), remote("github.com", "me", "api"));
    assert_eq!(host::parse_remote("ssh://git@gitlab.example.com:2222/group/sub/api.git"), remote("gitlab.example.com", "group/sub", "api"));
    assert_eq!(host::parse_remote("https://user:secret@bitbucket.org/team/api.git"), remote("bitbucket.org", "team", "api"));
    assert_eq!(host::parse_remote("https://dev.azure.com/org/project/_git/api"), remote("dev.azure.com", "org/project", "api"));
    assert_eq!(host::parse_remote("git@ssh.dev.azure.com:v3/org/project/api"), remote("ssh.dev.azure.com", "org/project", "api"));
    // Azure leaves out a project named as its repository, writes spaces as %20 and has an older host.
    assert_eq!(host::parse_remote("https://dev.azure.com/org/_git/api"), remote("dev.azure.com", "org/api", "api"));
    assert_eq!(host::parse_remote("https://org@dev.azure.com/org/My%20Project/_git/My%20Repo"), remote("dev.azure.com", "org/My Project", "My Repo"));
    assert_eq!(host::parse_remote("https://org.visualstudio.com/project/_git/api"), remote("org.visualstudio.com", "project", "api"));
    assert_eq!(host::parse_remote("https://org.visualstudio.com/_git/api"), remote("org.visualstudio.com", "api", "api"));
    assert_eq!(host::parse_remote("org@vs-ssh.visualstudio.com:v3/org/project/api"), remote("vs-ssh.visualstudio.com", "org/project", "api"));
    assert_eq!(host::parse_remote("/tmp/origin.git"), None);
    assert_eq!(host::parse_remote("not a url"), None);
}

#[test]
fn each_of_the_eight_hosts_is_known_by_its_host_name_and_a_named_host_wins() {
    let none = ForgeSettings::default();
    let known = [
        ("github.com", Provider::Github),
        ("acme.ghe.com", Provider::Github),
        ("gitlab.com", Provider::Gitlab),
        ("gitlab.acme.dev", Provider::Gitlab),
        ("codeberg.org", Provider::Forgejo),
        ("bitbucket.org", Provider::Bitbucket),
        ("dev.azure.com", Provider::AzureDevops),
        ("git.cafe", Provider::Gitcafe),
        ("origin.cursor.com", Provider::CursorOrigin),
        ("tanstack.dev", Provider::TanstackSource),
    ];
    for (name, provider) in known {
        assert_eq!(host::provider_of(name, &none), Some(provider), "{name}");
    }
    assert_eq!(host::provider_of("git.acme.dev", &none), None);
    let named = ForgeSettings { hosts: vec![ForgeHostSetting { host: "git.acme.dev".into(), provider: Provider::Forgejo, ..ForgeHostSetting::default() }], ..ForgeSettings::default() };
    assert_eq!(host::provider_of("git.acme.dev", &named), Some(Provider::Forgejo));
    assert_eq!(host::PROVIDERS.len(), 8);
}

#[test]
fn a_saved_token_or_gh_token_wins_over_every_account_choice() {
    let remote = Remote { host: "github.com".into(), owner: "Acme".into(), name: "Api".into() };
    let mut settings = ForgeSettings::default();
    let no_env = |_: &str| None;
    assert_eq!(host::github_credential(&settings, &remote, &no_env, None), Credential::Active);
    settings.hosts.push(ForgeHostSetting { host: "github.com".into(), account: "host-login".into(), ..ForgeHostSetting::default() });
    assert_eq!(host::github_credential(&settings, &remote, &no_env, None), Credential::Account("host-login".into()));
    settings.owner_accounts.insert("github.com/acme".into(), "work".into());
    assert_eq!(host::github_credential(&settings, &remote, &no_env, None), Credential::Account("work".into()));
    settings.repo_accounts.insert("github.com/acme/api".into(), "bot".into());
    assert_eq!(host::github_credential(&settings, &remote, &no_env, None), Credential::Account("bot".into()));
    // A login gh no longer holds falls through to the next choice, then to the active login.
    assert_eq!(host::github_credential(&settings, &remote, &no_env, Some(&["work".into()])), Credential::Account("work".into()));
    assert_eq!(host::github_credential(&settings, &remote, &no_env, Some(&["someone".into()])), Credential::Active);
    let env = |name: &str| (name == "GH_TOKEN").then(|| "ghp_fromenvironment".to_string());
    assert_eq!(host::github_credential(&settings, &remote, &env, None), Credential::Env("GH_TOKEN".into()));
    settings.hosts[0].token = "keychain:agent-github".into();
    assert_eq!(host::github_credential(&settings, &remote, &env, None), Credential::Saved("keychain:agent-github".into()));
    // GitHub Enterprise Server reads its own variable, not github.com's.
    let server = Remote { host: "github.acme.dev".into(), ..remote };
    assert_eq!(host::github_credential(&ForgeSettings::default(), &server, &env, None), Credential::Active);
}

#[test]
fn a_chosen_login_gives_gh_its_token_and_an_agent_gh_token_only_off_enterprise_server() {
    let lab = Lab::new();
    lab.init();
    lab.git(&["remote", "add", "origin", "git@github.com:acme/api.git"]);
    lab.fake("gh", &[("auth token --hostname=github.com --user=work", "ghp_workworkwork\n", 0), ("pr list", "[]", 0)]);
    let mut settings = ForgeSettings::default();
    settings.owner_accounts.insert("github.com/acme".into(), "work".into());
    let cli = host::cli_for(&lab.cli(), &lab.repo, &settings).unwrap();
    assert_eq!(cli.env, [("GH_TOKEN".to_string(), "ghp_workworkwork".to_string())]);
    for program in [Program::Git, Program::Curl, Program::Glab, Program::Gh] {
        let injected = cli.command(program, &lab.repo).get_envs().any(|(name, value)| name == "GH_TOKEN" && value.is_some());
        assert_eq!(injected, program == Program::Gh);
    }
    assert_eq!(host::agent_env(&lab.cli(), &lab.repo, &settings), [("GH_TOKEN".to_string(), "ghp_workworkwork".to_string())]);
    // With no login chosen anywhere there is nothing to hand over, whatever the remote is.
    assert!(host::agent_env(&lab.cli(), &lab.repo, &ForgeSettings::default()).is_empty());
    // The token never shows in an error.
    assert_eq!(cli.redact("bad credentials for ghp_workworkwork"), "bad credentials for [secret]");
    // An environment token is the agent's already; Enterprise Server keeps gh's own login.
    let with_env = Cli { vars: Some(vec![("GH_TOKEN".into(), "ghp_environment".into())]), ..lab.cli() };
    assert!(host::agent_env(&with_env, &lab.repo, &settings).is_empty());
    lab.git(&["remote", "set-url", "origin", "git@github.acme.dev:acme/api.git"]);
    settings.hosts.push(ForgeHostSetting { host: "github.acme.dev".into(), provider: Provider::Github, account: "work".into(), ..ForgeHostSetting::default() });
    assert!(host::agent_env(&lab.cli(), &lab.repo, &settings).is_empty());
}

#[test]
fn rescan_reads_each_tools_sign_ins_and_says_what_to_do_for_the_rest() {
    let lab = Lab::new();
    let hosts = json!({"hosts": {"github.com": [
        {"state": "success", "active": true, "host": "github.com", "login": "ann"},
        {"state": "error", "active": false, "host": "github.com", "login": "old", "error": "The token is invalid."}]}});
    lab.fake("gh", &[("--version", "gh version 2.83.0 (2026-01-01)\n", 0), ("auth status --json hosts", &hosts.to_string(), 0)]);
    lab.fake("glab", &[("--version", "glab 1.60.0\n", 0), ("auth status", "gitlab.com\n  ✓ Logged in to gitlab.com as ann (GITLAB_TOKEN)\n", 0)]);
    let mut settings = ForgeSettings::default();
    settings.hosts.push(ForgeHostSetting { host: "bitbucket.org".into(), provider: Provider::Bitbucket, api_token: "keychain:bb".into(), ..ForgeHostSetting::default() });
    let scanned = host::scan(&lab.cli(), &lab.repo, &settings);
    let of = |provider: Provider| scanned.hosts.iter().find(|host| host.provider == provider).unwrap();
    assert_eq!(scanned.hosts.len(), 8);
    let github = of(Provider::Github);
    assert_eq!((github.installed, github.auth.as_str(), github.accounts.len()), (true, "cli", 2));
    assert_eq!(github.accounts[1].error, "The token is invalid.");
    let gitlab = of(Provider::Gitlab);
    assert_eq!((gitlab.auth.as_str(), gitlab.accounts[0].login.as_str()), ("cli", "ann"));
    // Bitbucket: an API token without its email is the wrong kind for that field; the hint links to the right page.
    let bitbucket = of(Provider::Bitbucket);
    assert_eq!(bitbucket.auth, "none");
    assert!(bitbucket.hint.contains("Atlassian account email") && bitbucket.link.starts_with("https://id.atlassian.com/"), "{}", bitbucket.hint);
    let azure = of(Provider::AzureDevops);
    assert!(!azure.installed && azure.hint.contains("az is not installed"), "{}", azure.hint);
}

#[test]
fn an_old_gh_is_told_to_update() {
    let (accounts, old) = host::gh_accounts("", "unknown flag: --json");
    assert!(accounts.is_empty() && old);
}

#[test]
fn a_token_typed_as_its_value_is_refused_and_unknown_keys_survive_a_save() {
    let lab = Lab::new();
    let mut settings = ForgeSettings::default();
    settings.hosts.push(ForgeHostSetting { host: "github.com".into(), token: "ghp_plainplainplain".into(), ..ForgeHostSetting::default() });
    let refused = settings::save(&lab.root, &settings).unwrap_err();
    assert!(refused.contains("keychain:<service>") && !refused.contains("ghp_plain"), "{refused}");
    assert!(!settings::path(&lab.root).exists());
    settings.hosts[0].token = "op://vault/github/token".into();
    std::fs::write(settings::path(&lab.root), r#"{"from_a_newer_agent": 7, "auto_pull": true}"#).unwrap();
    settings::save(&lab.root, &settings).unwrap();
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(settings::path(&lab.root)).unwrap()).unwrap();
    assert_eq!(saved["from_a_newer_agent"], 7);
    assert_eq!(settings::load(&lab.root).unwrap(), settings);
    let mode = std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(settings::path(&lab.root)).unwrap().permissions());
    assert_eq!(mode & 0o777, 0o600);
    // A file that is not JSON is not written over.
    std::fs::write(settings::path(&lab.root), "{").unwrap();
    assert!(settings::load(&lab.root).unwrap_err().contains("is not valid"));
    assert!(settings::save(&lab.root, &settings).is_err());
    assert_eq!(std::fs::read_to_string(settings::path(&lab.root)).unwrap(), "{");
}

#[test]
fn a_saved_reference_is_read_by_the_keychains_own_tool() {
    let lab = Lab::new();
    lab.fake("security", &[("find-generic-password -s agent-github -w", "ghp_fromkeychain\n", 0)]);
    assert_eq!(settings::secret(&lab.cli(), "keychain:agent-github").unwrap(), "ghp_fromkeychain");
    let missing = settings::secret(&lab.cli(), "keychain:nothing").unwrap_err();
    assert!(missing.contains("could not read keychain:nothing"), "{missing}");
    assert!(settings::secret(&lab.cli(), "ghp_plain").is_err());
}

// --- T3-124: commit and pull request settings ---

#[test]
fn the_defaults_match_t3_code() {
    let settings = ForgeSettings::default();
    assert!(!settings.auto_pull && !settings.remove_agent_credits && !settings.review_guides && !settings.git_actions_shown);
    assert!(settings.follow_templates && settings.pr_links_open_in_app);
    assert_eq!(settings.writing_style, WritingStyle::RepoConventions);
    assert_eq!(settings.offered, [Provider::Github]);
}

#[test]
fn the_merge_menu_starts_on_the_setting_then_the_method_last_used_then_squash() {
    let mut settings = ForgeSettings::default();
    assert_eq!(settings::merge_method(&settings, "github.com/me/api"), "squash");
    settings.merge_methods.insert("github.com/me/api".into(), "rebase".into());
    assert_eq!(settings::merge_method(&settings, "github.com/Me/API"), "rebase");
    settings.merge_method = "merge".into();
    assert_eq!(settings::merge_method(&settings, "github.com/me/api"), "merge");
    settings.merge_method = "fast".into();
    assert!(settings::check(&settings).unwrap_err().contains("squash, merge or rebase"));
}

#[test]
fn agent_credits_go_and_human_co_authors_stay() {
    let message = "Add the API\n\nDetails.\n\nCo-authored-by: Ann <ann@example.com>\nCo-Authored-By: Claude Fable 5.2 <noreply@anthropic.com>\nCo-authored-by: Copilot <198982749+Copilot@users.noreply.github.com>\nCo-authored-by: Bob <noreply@github.com>\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n";
    assert_eq!(git::remove_agent_credits(message), "Add the API\n\nDetails.\n\nCo-authored-by: Ann <ann@example.com>\nCo-authored-by: Bob <noreply@github.com>");
    // A code block that shows a trailer is text, and a message without credits comes back as it was.
    let fenced = "Explain trailers\n\n```\nCo-authored-by: Claude <noreply@anthropic.com>\n```\n";
    assert_eq!(git::remove_agent_credits(fenced), fenced);
    assert_eq!(git::remove_agent_credits("Plain\n"), "Plain\n");
    assert_eq!(git::remove_agent_credits("One\n\nGenerated by Codex."), "One");
}

#[test]
fn the_writing_brief_follows_the_style_and_the_template_only_when_asked() {
    let mut settings = ForgeSettings::default();
    let template = Some("## Summary\n");
    assert!(git::writing_brief(&settings, template).contains("## Summary"));
    settings.follow_templates = false;
    settings.writing_style = WritingStyle::ConventionalCommits;
    let brief = git::writing_brief(&settings, template);
    assert!(brief.contains("Conventional Commits") && !brief.contains("## Summary"), "{brief}");
    settings.writing_style = WritingStyle::Custom;
    settings.writing_instructions = "Write in Polish.".into();
    assert_eq!(git::writing_brief(&settings, None), "Write in Polish.");
}

#[test]
fn automatic_pull_fast_forwards_a_clean_checkout_and_leaves_any_other_alone() {
    let lab = Lab::new();
    lab.init();
    let origin = lab.origin();
    let other = lab.repo.parent().unwrap().join("other");
    super::run::git(&lab.cli(), lab.repo.parent().unwrap(), &["clone", "--quiet", &origin.to_string_lossy(), &other.to_string_lossy()]).unwrap();
    let push_from_other = |name: &str| {
        let git = |args: &[&str]| super::run::git(&lab.cli(), &other, args).unwrap();
        git(&["pull", "--quiet"]);
        std::fs::write(other.join(name), "x\n").unwrap();
        git(&["add", "--all"]);
        git(&["-c", "user.email=bob@example.com", "-c", "user.name=Bob", "-c", "commit.gpgsign=false", "commit", "--quiet", "--message=theirs"]);
        git(&["push", "--quiet"]);
    };
    let mut settings = ForgeSettings::default();
    let pull = |settings: &ForgeSettings| git::act(&lab.cli(), &lab.repo, settings, ForgeGitAction::AutoPull, None).unwrap();
    push_from_other("b.txt");
    assert_eq!(pull(&settings).message, "Automatic pull is off.");
    assert!(!lab.repo.join("b.txt").exists());
    settings.auto_pull = true;
    // A project may turn it off for itself.
    settings.auto_pull_projects.insert(lab.repo.to_string_lossy().into_owned(), false);
    assert_eq!(pull(&settings).message, "Automatic pull is off.");
    settings.auto_pull_projects.clear();
    std::fs::write(lab.repo.join("untracked.txt"), "mine\n").unwrap();
    assert_eq!(pull(&settings).message, "Not pulled: the checkout has local changes or untracked files.");
    std::fs::remove_file(lab.repo.join("untracked.txt")).unwrap();
    let pulled = pull(&settings);
    assert!(pulled.done && pulled.message == "Pulled 1 commit.", "{}", pulled.message);
    assert!(lab.repo.join("b.txt").exists());
    // Commits of its own: left alone.
    std::fs::write(lab.repo.join("mine.txt"), "mine\n").unwrap();
    lab.git(&["add", "--all"]);
    lab.git(&["commit", "--quiet", "--message=mine"]);
    push_from_other_after_local(&lab, &other);
    assert_eq!(pull(&settings).message, "Not pulled: the branch has commits of its own.");
    // No upstream: left alone.
    lab.git(&["switch", "--quiet", "-c", "topic"]);
    assert_eq!(pull(&settings).message, "Not pulled: the branch has no upstream.");
    lab.git(&["branch", "--set-upstream-to=origin/main", "topic"]);
    assert_eq!(pull(&settings).message, "Not pulled: not on the default branch.");
}

fn push_from_other_after_local(lab: &Lab, other: &Path) {
    let git = |args: &[&str]| super::run::git(&lab.cli(), other, args).unwrap();
    std::fs::write(other.join("c.txt"), "x\n").unwrap();
    git(&["add", "--all"]);
    git(&["-c", "user.email=bob@example.com", "-c", "user.name=Bob", "-c", "commit.gpgsign=false", "commit", "--quiet", "--message=theirs again"]);
    git(&["push", "--quiet"]);
}

// --- T3-125: Git actions ---

#[test]
fn a_folder_outside_git_offers_only_initialize_and_init_makes_main() {
    let lab = Lab::new();
    let settings = ForgeSettings::default();
    assert!(!git::status(&lab.cli(), &lab.repo, &settings).repo);
    let done = git::act(&lab.cli(), &lab.repo, &settings, ForgeGitAction::Init, None).unwrap();
    assert!(done.done);
    let now = git::status(&lab.cli(), &lab.repo, &settings);
    assert!(now.repo && now.branch == "main" && now.remote.is_empty());
    assert!(git::act(&lab.cli(), &lab.repo, &settings, ForgeGitAction::Init, None).unwrap_err().contains("already"));
}

#[test]
fn a_commit_takes_only_the_chosen_files_and_asks_first_on_the_default_branch() {
    let lab = Lab::new();
    lab.init();
    let settings = ForgeSettings::default();
    std::fs::write(lab.repo.join("a.txt"), "changed\n").unwrap();
    std::fs::write(lab.repo.join("new.txt"), "new\n").unwrap();
    std::fs::write(lab.repo.join("-odd.txt"), "odd\n").unwrap();
    let files: Vec<String> = git::status(&lab.cli(), &lab.repo, &settings).files.into_iter().map(|file| format!("{}{}", file.status, file.path)).collect();
    assert_eq!(files, [" Ma.txt", "??-odd.txt", "??new.txt"]);
    let commit = |message: &str, paths: &[&str], confirm: Option<&str>| {
        git::act(
            &lab.cli(),
            &lab.repo,
            &settings,
            ForgeGitAction::Commit { message: message.into(), paths: paths.iter().map(|path| path.to_string()).collect(), push: false, branch: String::new() },
            confirm,
        )
    };
    assert!(commit("  ", &[], None).unwrap_err().contains("no message"));
    assert!(commit("x", &["gone.txt"], None).unwrap_err().contains("gone.txt has no change"));
    // On main: nothing happens until the ask is confirmed, and a token for one message is not a yes to another.
    let asked = commit("Add new", &["new.txt", "-odd.txt"], None).unwrap();
    let confirm = asked.confirm.expect("a commit on main asks");
    assert!(!asked.done && confirm.title == "Commit to main?" && confirm.detail.contains("2 files"), "{confirm:?}");
    assert_eq!(lab.git(&["log", "--format=%s"]), "first");
    assert!(commit("Another message", &["new.txt", "-odd.txt"], Some(&confirm.token)).unwrap().confirm.is_some());
    let done = commit("Add new", &["new.txt", "-odd.txt"], Some(&confirm.token)).unwrap();
    assert!(done.done && done.message.starts_with("Committed "), "{}", done.message);
    assert_eq!(lab.git(&["show", "--format=%s", "--name-only", "HEAD"]), "Add new\n\n-odd.txt\nnew.txt");
    // The file that was not chosen is still changed and uncommitted.
    assert_eq!(lab.git(&["status", "--porcelain"]), " M a.txt");
    std::fs::write(lab.repo.join("*.txt"), "literal name").unwrap();
    let confirm = commit("Literal", &["*.txt"], None).unwrap().confirm.unwrap();
    assert!(commit("Literal", &["*.txt"], Some(&confirm.token)).unwrap().done);
    assert_eq!(lab.git(&["show", "--format=", "--name-only", "HEAD"]), "*.txt");
    assert_eq!(lab.git(&["status", "--porcelain"]), " M a.txt");
}

#[test]
fn commit_on_a_new_branch_needs_no_ask_and_a_failed_hook_keeps_everything() {
    let lab = Lab::new();
    lab.init();
    let settings = ForgeSettings::default();
    std::fs::write(lab.repo.join("a.txt"), "changed\n").unwrap();
    let hook = lab.repo.join(".git/hooks/pre-commit");
    std::fs::write(&hook, "#!/bin/sh\necho 'lint failed' >&2\nexit 1\n").unwrap();
    std::fs::set_permissions(&hook, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let commit = |branch: &str| git::act(&lab.cli(), &lab.repo, &settings, ForgeGitAction::Commit { message: "Change a".into(), paths: vec![], push: false, branch: branch.into() }, None);
    let failed = commit("topic").unwrap_err();
    assert!(failed.contains("lint failed") && failed.contains("your message and the files you picked are kept"), "{failed}");
    assert_eq!(lab.git(&["branch", "--list"]), "* main", "the branch made for the commit is gone again");
    assert_eq!(lab.git(&["status", "--porcelain"]), " M a.txt", "nothing stays staged that was not");
    std::fs::remove_file(&hook).unwrap();
    assert!(commit("bad name").unwrap_err().contains("not a branch name"));
    lab.git(&["switch", "--quiet", "main"]);
    let done = commit("topic-2").unwrap();
    assert!(done.done && done.confirm.is_none());
    assert_eq!(lab.git(&["branch", "--show-current"]), "topic-2");
}

#[test]
fn a_detached_head_blocks_push_and_pull_request_until_a_branch_exists() {
    let lab = Lab::new();
    lab.init();
    lab.origin();
    let settings = ForgeSettings::default();
    lab.git(&["switch", "--quiet", "--detach"]);
    let now = git::status(&lab.cli(), &lab.repo, &settings);
    assert!(now.detached && now.warning.contains("HEAD is detached"));
    let act = |action: ForgeGitAction| git::act(&lab.cli(), &lab.repo, &settings, action, None);
    assert!(act(ForgeGitAction::Push).unwrap_err().contains("HEAD is detached"));
    assert!(act(ForgeGitAction::CreatePr { title: "T".into(), body: String::new(), draft: false, base: String::new() }).unwrap_err().contains("HEAD is detached"));
    std::fs::write(lab.repo.join("a.txt"), "changed\n").unwrap();
    let pushed = act(ForgeGitAction::Commit { message: "m".into(), paths: vec![], push: true, branch: String::new() }).unwrap_err();
    assert!(pushed.contains("Commit on new branch") && pushed.contains("Nothing was committed"), "{pushed}");
    assert!(act(ForgeGitAction::CreateBranch { name: "rescue".into() }).unwrap().done);
    assert!(act(ForgeGitAction::Push).unwrap().done);
    assert_eq!(lab.git(&["rev-parse", "--abbrev-ref", "@{upstream}"]), "origin/rescue");
}

#[test]
fn a_push_to_the_default_branch_asks_and_a_cancelled_push_keeps_the_commit() {
    let lab = Lab::new();
    lab.init();
    lab.origin();
    let settings = ForgeSettings::default();
    std::fs::write(lab.repo.join("a.txt"), "changed\n").unwrap();
    lab.git(&["commit", "--quiet", "--all", "--message=second"]);
    let asked = git::act(&lab.cli(), &lab.repo, &settings, ForgeGitAction::Push, None).unwrap();
    assert_eq!(asked.confirm.as_ref().map(|confirm| confirm.title.as_str()), Some("Push to main?"));
    assert_eq!(lab.git(&["rev-list", "--count", "origin/main..main"]), "1");
    // A remote that never answers, nor stops when told to: Cancel ends every program of the push, and the commit stays.
    lab.git(&["switch", "--quiet", "-c", "slow"]);
    let group = lab.bin.join("group");
    let slow = lab.bin.join("slow-remote");
    lab.script(&slow, &format!("trap '' TERM\nps -o pgid= -p $$ > '{0}.new' && mv '{0}.new' '{0}'\nwhile :; do sleep 1; done", group.display()));
    lab.git(&["remote", "set-url", "origin", &format!("ext::{}", slow.display())]);
    lab.git(&["config", "protocol.ext.allow", "always"]);
    std::fs::write(lab.repo.join("a.txt"), "third\n").unwrap();
    let push = ForgeGitAction::Commit { message: "third".into(), paths: vec![], push: true, branch: String::new() };
    let done = std::thread::scope(|scope| {
        let done = scope.spawn(|| git::act(&lab.cli(), &lab.repo, &settings, push, None).unwrap());
        soon("the push reaches the remote", || group.exists());
        let group: i32 = std::fs::read_to_string(&group).unwrap().trim().parse().unwrap();
        let cancelled = std::time::Instant::now();
        assert!(git::cancel(&lab.repo));
        // SAFETY: signal 0 only asks whether the group has a process.
        soon("the push's programs end", || unsafe { libc::kill(-group, 0) } != 0);
        assert!(cancelled.elapsed() < Duration::from_secs(2), "{:?}", cancelled.elapsed());
        done.join().unwrap()
    });
    let made = lab.git(&["rev-parse", "--short", "HEAD"]);
    assert_eq!(done.message, format!("Push cancelled, but the remote did not say whether it already has it. The commit {made} is kept."));
    assert_eq!(lab.git(&["log", "-1", "--format=%s"]), "third");
    assert!(!git::status(&lab.cli(), &lab.repo, &settings).pushing);
    assert!(!git::cancel(&lab.repo), "nothing runs after the cancel");
}

#[test]
fn a_cancelled_push_says_whether_the_remote_already_has_it() {
    let lab = Lab::new();
    lab.init();
    let origin = lab.origin();
    let settings = ForgeSettings::default();
    let reached = lab.bin.join("reached");
    let wait = format!("touch '{}'\nexec sleep 30", reached.display());
    // Before the remote takes the push, and once it has: `post-receive` is the last thing it runs.
    for (hook, taken) in [(lab.repo.join(".git/hooks/pre-push"), false), (origin.join("hooks/post-receive"), true)] {
        let branch = if taken { "taken" } else { "stopped" };
        lab.git(&["switch", "--quiet", "-c", branch]);
        lab.git(&["commit", "--quiet", "--allow-empty", &format!("--message={branch}")]);
        std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
        lab.script(&hook, &wait);
        let reported = Mutex::new(Vec::new());
        let done = std::thread::scope(|scope| {
            let done = scope.spawn(|| git::act_for_session(&lab.cli(), &lab.repo, &settings, ForgeGitAction::Push, None, &|branch| reported.lock().unwrap().push(branch.to_string())).unwrap());
            soon("the hook runs", || reached.exists());
            assert!(git::cancel(&lab.repo));
            done.join().unwrap()
        });
        std::fs::remove_file(&hook).unwrap();
        std::fs::remove_file(&reached).unwrap();
        let now = git::status(&lab.cli(), &lab.repo, &settings);
        if taken {
            assert_eq!(done.message, "Too late to cancel: the remote already has the push. Your commits are kept.");
            assert_eq!((now.upstream.as_str(), now.ahead, reported.into_inner().unwrap()), ("origin/taken", 0, vec!["taken".to_string()]));
        } else {
            assert_eq!(done.message, "Push cancelled. Your commits are kept.");
            assert_eq!((now.upstream.as_str(), reported.into_inner().unwrap()), ("", vec![]));
        }
    }
}

#[test]
fn publish_asks_then_creates_the_repository_with_the_chosen_visibility() {
    let lab = Lab::new();
    lab.init();
    lab.fake("gh", &[("repo create me/api --private --source=. --remote=origin --push", "https://github.com/me/api\n", 0)]);
    let settings = ForgeSettings::default();
    let publish = |name: &str, confirm: Option<&str>| git::act(&lab.cli(), &lab.repo, &settings, ForgeGitAction::Publish { provider: Provider::Github, name: name.into(), private: true }, confirm);
    assert!(publish("--source=/etc", None).unwrap_err().contains("not a repository name"));
    let asked = publish("me/api", None).unwrap();
    assert!(asked.confirm.as_ref().unwrap().detail.contains("private repository me/api on GitHub"));
    assert!(lab.calls("gh").is_empty(), "nothing is created before the yes");
    let done = publish("me/api", outcome_token(&asked).as_deref()).unwrap();
    assert_eq!((done.done, done.url.as_str()), (true, "https://github.com/me/api"));
    lab.git(&["remote", "add", "origin", "git@github.com:me/api.git"]);
    assert!(publish("me/api", None).unwrap_err().contains("already has a remote"));
    let bitbucket = git::act(&lab.cli(), &Lab::new().repo, &settings, ForgeGitAction::Publish { provider: Provider::Bitbucket, name: "x".into(), private: true }, None);
    assert!(bitbucket.is_err());
}

#[test]
fn create_pr_pushes_the_branch_and_refuses_the_default_branch() {
    let lab = Lab::new();
    lab.init();
    lab.origin();
    lab.fake("gh", &[("pr create --head=topic --title=Add --body=-x starts with a dash --draft", "Creating pull request\nhttps://github.com/me/api/pull/9\n", 0)]);
    let settings = ForgeSettings::default();
    let open = || git::act(&lab.cli(), &lab.repo, &settings, ForgeGitAction::CreatePr { title: "Add".into(), body: "-x starts with a dash".into(), draft: true, base: String::new() }, None);
    assert!(open().unwrap_err().contains("the default branch"));
    lab.git(&["switch", "--quiet", "-c", "topic"]);
    std::fs::write(lab.repo.join("a.txt"), "changed\n").unwrap();
    lab.git(&["commit", "--quiet", "--all", "--message=second"]);
    let done = open().unwrap();
    assert_eq!(done.url, "https://github.com/me/api/pull/9");
    assert_eq!(lab.git(&["rev-parse", "origin/topic"]), lab.git(&["rev-parse", "topic"]));
}

// --- T3-126, T3-127: lists, details, actions ---

fn pr_json(number: u64, head: &str, base: &str) -> Value {
    json!({"number": number, "title": format!("PR {number}"), "state": "OPEN", "isDraft": false, "headRefName": head, "baseRefName": base, "headRefOid": format!("oid{number}"),
        "mergeStateStatus": "CLEAN", "mergeable": "MERGEABLE", "reviewDecision": "APPROVED", "statusCheckRollup": [{"name": "build", "conclusion": "SUCCESS"}]})
}

#[test]
fn the_list_passes_filters_as_single_arguments() {
    let lab = Lab::new();
    lab.fake("gh", &[("pr list", "[]", 0), ("issue list", "[]", 0)]);
    let query = ForgeQuery { state: "merged".into(), search: "--web is:open".into(), author: "ann".into(), label: "bug fix".into(), ..ForgeQuery::default() };
    pr::list(&lab.cli(), &lab.repo, Provider::Github, ForgeKind::PullRequests, &query).unwrap();
    let call = lab.calls("gh").pop().unwrap();
    assert!(call.starts_with("pr list --state merged --limit 100 --json ") && call.ends_with("--search=--web is:open --author=ann --label=bug fix"), "{call}");
    assert!(pr::list(&lab.cli(), &lab.repo, Provider::Github, ForgeKind::Issues, &ForgeQuery { state: "merged".into(), ..ForgeQuery::default() }).unwrap_err().contains("No state merged"));
    assert!(pr::list(&lab.cli(), &lab.repo, Provider::Bitbucket, ForgeKind::PullRequests, &ForgeQuery::default()).unwrap_err().contains("cannot list Bitbucket"));
}

#[test]
fn a_gitlab_merge_request_reads_as_the_fields_gh_prints() {
    let lab = Lab::new();
    let mr = json!({"iid": 4, "title": "Add API", "description": "Body", "web_url": "https://gitlab.com/me/api/-/merge_requests/4", "author": {"username": "ann"}, "state": "opened", "draft": false,
        "source_branch": "api", "target_branch": "main", "sha": "abc", "detailed_merge_status": "not_approved", "labels": ["bug"], "reviewers": [{"username": "bob"}],
        "head_pipeline": {"status": "failed", "web_url": "https://gitlab.com/me/api/-/pipelines/1"}});
    let notes = json!([{"id": 1, "system": true, "body": "changed the title", "author": {"username": "ann"}}, {"id": 2, "system": false, "body": "Looks good", "author": {"username": "bob"}, "created_at": "2026-01-02T00:00:00Z"}]);
    lab.fake(
        "glab",
        &[
            ("mr list --output=json --per-page=100", &json!([mr]).to_string(), 0),
            ("api projects/:id/merge_requests/4/notes", &notes.to_string(), 0),
            ("api projects/:id/merge_requests/4", &mr.to_string(), 0),
            ("mr diff 4", "diff --git a/x.rs b/x.rs\n--- a/x.rs\n+++ b/x.rs\n@@ -1 +1,2 @@\n a\n+b\n", 0),
        ],
    );
    let listed = pr::list(&lab.cli(), &lab.repo, Provider::Gitlab, ForgeKind::PullRequests, &ForgeQuery::default()).unwrap();
    assert_eq!((listed[0]["number"].as_u64(), listed[0]["headRefName"].as_str(), listed[0]["state"].as_str()), (Some(4), Some("api"), Some("OPEN")));
    let (read, patch) = pr::read(&lab.cli(), &lab.repo, Provider::Gitlab, ForgeKind::PullRequests, 4).unwrap();
    assert_eq!(read["comments"].as_array().unwrap().len(), 1, "system notes are not comments");
    assert_eq!(ade_core::forge::blocked_reason(&read).unwrap(), "1 required check failed.");
    assert_eq!(read["files"], json!([{"path": "x.rs", "additions": 1, "deletions": 0}]));
    assert!(patch.starts_with("diff --git"));
}

#[test]
fn a_merge_asks_first_names_the_head_it_read_and_refuses_a_head_that_moved() {
    let lab = Lab::new();
    lab.fake("gh", &[("pr view 7 --json", &pr_json(7, "api", "main").to_string(), 0), ("pr merge 7 --squash --match-head-commit=oid7", "", 0)]);
    let settings = ForgeSettings::default();
    let merge = |head: &str, confirm: Option<&str>| {
        act_in(&lab, Provider::Github, &settings, ForgeKind::PullRequests, 7, ForgeAction::Merge { method: "squash".into(), auto: false, head: head.into() }, confirm)
    };
    let moved = merge("an-older-oid", None).unwrap_err();
    assert!(moved.contains("New commits were pushed to #7") && moved.contains("Load new commits") && moved.contains("Nothing was changed"), "{moved}");
    let asked = merge("oid7", None).unwrap();
    assert_eq!(asked.confirm.as_ref().unwrap().title, "Merge #7?");
    assert!(!lab.calls("gh").iter().any(|call| call.starts_with("pr merge")), "nothing merges before the yes");
    // A yes to squash is not a yes to rebase.
    let other =
        act_in(&lab, Provider::Github, &settings, ForgeKind::PullRequests, 7, ForgeAction::Merge { method: "rebase".into(), auto: false, head: "oid7".into() }, outcome_token(&asked).as_deref())
            .unwrap();
    assert!(other.confirm.is_some());
    let done = merge("oid7", outcome_token(&asked).as_deref()).unwrap();
    assert_eq!((done.done, done.message.as_str()), (true, "Merged #7."));
    assert_eq!(lab.calls("gh").last().unwrap(), "pr merge 7 --squash --match-head-commit=oid7");
    assert!(merge("oid7", Some("not-a-token")).unwrap().confirm.is_some());
}

#[test]
fn a_squash_merge_drops_agent_credits_when_the_setting_is_on() {
    let lab = Lab::new();
    let mut pr = pr_json(7, "api", "main");
    pr["commits"] = json!([{"messageHeadline": "Add API", "messageBody": "Body.\n\nCo-authored-by: Ann <ann@example.com>\nCo-Authored-By: Claude <noreply@anthropic.com>"}]);
    lab.fake("gh", &[("pr view 7 --json", &pr.to_string(), 0), ("pr merge 7", "", 0)]);
    let settings = ForgeSettings { remove_agent_credits: true, ..ForgeSettings::default() };
    confirmed(
        |confirm| act_in(&lab, Provider::Github, &settings, ForgeKind::PullRequests, 7, ForgeAction::Merge { method: "squash".into(), auto: false, head: String::new() }, confirm),
        outcome_token,
    );
    // The body has several lines, so the whole log is read, not its last line.
    let calls = lab.calls("gh").join("\n");
    assert!(calls.contains("pr merge 7 --squash --match-head-commit=oid7 --body=Body.\n\nCo-authored-by: Ann <ann@example.com>") && !calls.contains("anthropic"), "{calls}");
    assert_eq!(pr::squash_body_without_credits(&pr_json(1, "a", "b")), None);
}

#[test]
fn each_pull_request_action_runs_its_own_command() {
    let lab = Lab::new();
    let mut closed = pr_json(7, "api", "main");
    closed["state"] = json!("MERGED");
    lab.fake(
        "gh",
        &[
            ("pr view 7 --json id", r#"{"id":"PR_1"}"#, 0),
            ("pr view 7 --json", &closed.to_string(), 0),
            ("pr revert 7", "https://github.com/me/api/pull/8\n", 0),
            ("api graphql", r#"{"data":{}}"#, 0),
            ("api repos/{owner}/{repo}/actions/runs?head_sha=oid7&status=action_required", r#"{"workflow_runs":[{"id":41}]}"#, 0),
            ("pr ", "", 0),
            ("api ", "", 0),
            ("issue ", "", 0),
        ],
    );
    let settings = ForgeSettings::default();
    let act = |kind: ForgeKind, action: ForgeAction| confirmed_or_done(&lab, &settings, kind, action);
    let pull = ForgeKind::PullRequests;
    let expect: Vec<(ForgeAction, &str)> = vec![
        (ForgeAction::Close { reason: String::new() }, "pr close 7"),
        (ForgeAction::Reopen, "pr reopen 7"),
        (ForgeAction::Draft, "pr ready 7 --undo"),
        (ForgeAction::Ready, "pr ready 7"),
        (ForgeAction::DisableAutoMerge, "pr merge 7 --disable-auto"),
        (ForgeAction::UpdateBranch, "pr update-branch 7"),
        (ForgeAction::Rename { title: "-new title".into() }, "pr edit 7 --title=-new title"),
        (ForgeAction::SetBody { body: "text".into() }, "pr edit 7 --body=text"),
        (ForgeAction::SetBase { base: "release".into() }, "pr edit 7 --base=release"),
        (ForgeAction::AddReviewer { login: "bob".into() }, "pr edit 7 --add-reviewer=bob"),
        (ForgeAction::RemoveReviewer { login: "bob".into() }, "pr edit 7 --remove-reviewer=bob"),
        (ForgeAction::AddLabel { name: "bug".into() }, "pr edit 7 --add-label=bug"),
        (ForgeAction::RemoveLabel { name: "bug".into() }, "pr edit 7 --remove-label=bug"),
        (ForgeAction::Comment { body: "hi".into() }, "pr comment 7 --body=hi"),
        (ForgeAction::Review { verdict: "approve".into(), body: String::new(), comments: vec![], head: String::new() }, "pr review 7 --approve --body="),
        (ForgeAction::MaintainerEdits { allow: true }, "api --method=PATCH repos/{owner}/{repo}/pulls/7 -F maintainer_can_modify=true"),
        (ForgeAction::DeleteBranch, "api --method=DELETE repos/{owner}/{repo}/git/refs/heads/api"),
        (ForgeAction::ApproveWorkflows, "api --method=POST repos/{owner}/{repo}/actions/runs/41/approve"),
    ];
    for (action, call) in expect {
        act(pull, action);
        assert_eq!(lab.calls("gh").last().unwrap(), call);
    }
    assert_eq!(act(pull, ForgeAction::Revert).url, "https://github.com/me/api/pull/8");
    for action in [
        ForgeAction::Resolve { thread: "T_1".into() },
        ForgeAction::Unresolve { thread: "T_1".into() },
        ForgeAction::Reply { thread: "T_1".into(), body: "ok".into() },
        ForgeAction::React { comment: "C_1".into(), content: "rocket".into(), remove: false },
        ForgeAction::Viewed { path: "src/a.rs".into(), viewed: true },
    ] {
        act(pull, action);
        assert!(lab.calls("gh").last().unwrap().starts_with("api graphql -f query="));
    }
    assert!(lab.calls("gh").last().unwrap().ends_with("-f id=PR_1 -f path=src/a.rs"));
    // Issues: the same actions through `gh issue`, and a close reason.
    act(ForgeKind::Issues, ForgeAction::Close { reason: "not planned".into() });
    assert_eq!(lab.calls("gh").last().unwrap(), "issue close 7 --reason=not planned");
    act(ForgeKind::Issues, ForgeAction::Rename { title: "t".into() });
    assert_eq!(lab.calls("gh").last().unwrap(), "issue edit 7 --title=t");
    let refuse = |kind, action| act_in(&lab, Provider::Github, &settings, kind, 7, action, None).unwrap_err();
    assert!(refuse(ForgeKind::Issues, ForgeAction::Draft).contains("An issue has no draft state"));
    assert!(refuse(pull, ForgeAction::React { comment: "C".into(), content: "party".into(), remove: false }).contains("No reaction party"));
    assert!(refuse(pull, ForgeAction::Review { verdict: "dismiss".into(), body: String::new(), comments: vec![], head: String::new() }).contains("No review verdict"));
}

/// `pr::act` in the lab's checkout, as the host the test names.
fn act_in(lab: &Lab, provider: Provider, settings: &ForgeSettings, kind: ForgeKind, number: u64, action: ForgeAction, confirm: Option<&str>) -> Result<super::ForgeOutcome, String> {
    pr::act(pr::Site { cli: &lab.cli(), dir: &lab.repo, provider, settings }, kind, number, action, confirm)
}

fn confirmed_or_done(lab: &Lab, settings: &ForgeSettings, kind: ForgeKind, action: ForgeAction) -> super::ForgeOutcome {
    // The action is built twice from its debug text being stable: a confirming action is asked, then repeated.
    let text = format!("{action:?}");
    let first = act_in(lab, Provider::Github, settings, kind, 7, action, None).unwrap();
    let Some(token) = outcome_token(&first) else { return first };
    let again = match text.as_str() {
        "Close { reason: \"\" }" => ForgeAction::Close { reason: String::new() },
        "Close { reason: \"not planned\" }" => ForgeAction::Close { reason: "not planned".into() },
        "DeleteBranch" => ForgeAction::DeleteBranch,
        "Revert" => ForgeAction::Revert,
        "ApproveWorkflows" => ForgeAction::ApproveWorkflows,
        other => panic!("{other} asked for confirmation"),
    };
    let done = act_in(lab, Provider::Github, settings, kind, 7, again, Some(&token)).unwrap();
    assert!(done.done, "{text}");
    done
}

#[test]
fn a_branch_of_an_open_pull_request_or_of_a_fork_is_not_deleted() {
    let lab = Lab::new();
    lab.fake("gh", &[("pr view 7 --json", &pr_json(7, "api", "main").to_string(), 0)]);
    let delete = || act_in(&lab, Provider::Github, &ForgeSettings::default(), ForgeKind::PullRequests, 7, ForgeAction::DeleteBranch, None);
    assert!(delete().unwrap_err().contains("#7 is still open"));
    let mut fork = pr_json(7, "api", "main");
    (fork["state"], fork["isCrossRepository"]) = (json!("CLOSED"), json!(true));
    lab.fake("gh", &[("pr view 7 --json", &fork.to_string(), 0)]);
    assert!(delete().unwrap_err().contains("fork"));
}

#[test]
fn a_review_sends_its_drafted_line_comments_for_the_head_it_read() {
    let lab = Lab::new();
    lab.fake("gh", &[("pr view 7 --json", &pr_json(7, "api", "main").to_string(), 0), ("api --method=POST repos/{owner}/{repo}/pulls/7/reviews --input=-", "{}", 0)]);
    let comments = || {
        vec![
            ForgeLineComment { path: "src/a.rs".into(), line: 3, start_line: None, side: "new".into(), body: "Why?".into() },
            ForgeLineComment { path: "src/a.rs".into(), line: 1, start_line: None, side: "old".into(), body: "Gone".into() },
        ]
    };
    let review = |head: &str| {
        act_in(
            &lab,
            Provider::Github,
            &ForgeSettings::default(),
            ForgeKind::PullRequests,
            7,
            ForgeAction::Review { verdict: "request-changes".into(), body: "See lines".into(), comments: comments(), head: head.into() },
            None,
        )
    };
    let older = review("older").unwrap_err();
    assert!(older.contains("Load new commits"), "{older}");
    assert!(lab.stdin("gh").is_empty(), "nothing is sent for an older head");
    // An approval without a word is of the commits that were read as well.
    let alone = |verdict: &str, head: &str| {
        let review = ForgeAction::Review { verdict: verdict.into(), body: String::new(), comments: vec![], head: head.into() };
        act_in(&lab, Provider::Github, &ForgeSettings::default(), ForgeKind::PullRequests, 7, review, None)
    };
    assert!(alone("approve", "older").unwrap_err().contains("Load new commits"));
    assert!(alone("request-changes", "oid7").unwrap_err().contains("Write the review's text first"));
    assert!(lab.stdin("gh").is_empty(), "nothing is sent for an older head or without a word");
    assert_eq!(review("oid7").unwrap().message, "Sent the review with 2 line comments.");
    let sent = || serde_json::Deserializer::from_str(&lab.stdin("gh")).into_iter::<Value>().map(Result::unwrap).last().unwrap();
    assert_eq!(
        sent(),
        json!({"event": "REQUEST_CHANGES", "body": "See lines", "commit_id": "oid7", "comments": [{"path": "src/a.rs", "line": 3, "side": "RIGHT", "body": "Why?"}, {"path": "src/a.rs", "line": 1, "side": "LEFT", "body": "Gone"}]})
    );
    assert_eq!(alone("approve", "oid7").unwrap().message, "Sent the review.");
    assert_eq!(sent(), json!({"event": "APPROVE", "body": "", "commit_id": "oid7", "comments": []}));
}

#[test]
fn gitlab_actions_go_through_glab_and_what_it_lacks_says_so() {
    let lab = Lab::new();
    let mr = json!({"iid": 7, "state": "opened", "sha": "abc", "source_branch": "api", "target_branch": "main"});
    lab.fake("glab", &[("api projects/:id/merge_requests/7", &mr.to_string(), 0), ("mr ", "", 0), ("issue ", "", 0)]);
    let settings = ForgeSettings::default();
    let act = |kind, action| {
        confirmed(|confirm| act_in(&lab, Provider::Gitlab, &settings, kind, 7, clone_action(&action), confirm), |outcome: &super::ForgeOutcome| outcome_token(outcome).or(Some(String::new())))
    };
    act(ForgeKind::PullRequests, ForgeAction::Merge { method: "squash".into(), auto: true, head: "abc".into() });
    assert_eq!(lab.calls("glab").last().unwrap(), "mr merge 7 --yes --auto-merge=true --squash --sha=abc");
    act(ForgeKind::PullRequests, ForgeAction::Comment { body: "hi".into() });
    assert_eq!(lab.calls("glab").last().unwrap(), "mr note 7 --message=hi");
    act(ForgeKind::Issues, ForgeAction::Close { reason: String::new() });
    assert_eq!(lab.calls("glab").last().unwrap(), "issue close 7");
    let refused = act_in(&lab, Provider::Gitlab, &settings, ForgeKind::PullRequests, 7, ForgeAction::ApproveWorkflows, None).unwrap_err();
    assert_eq!(refused, "Agent cannot approve fork workflows on GitLab. Do it on the host.");
    let azure = act_in(&lab, Provider::AzureDevops, &settings, ForgeKind::PullRequests, 7, ForgeAction::Comment { body: "x".into() }, None).unwrap_err();
    assert_eq!(azure, "Agent cannot write a comment on Azure DevOps. Do it on the host.");
}

fn clone_action(action: &ForgeAction) -> ForgeAction {
    match action {
        ForgeAction::Merge { method, auto, head } => ForgeAction::Merge { method: method.clone(), auto: *auto, head: head.clone() },
        ForgeAction::Comment { body } => ForgeAction::Comment { body: body.clone() },
        ForgeAction::Close { reason } => ForgeAction::Close { reason: reason.clone() },
        other => panic!("{other:?} is not cloned here"),
    }
}

#[test]
fn the_timeline_orders_commits_comments_and_reviews_by_time() {
    let item = json!({"createdAt": "2026-01-01T00:00:00Z", "author": {"login": "ann"}, "state": "MERGED", "mergedAt": "2026-01-05T00:00:00Z", "closedAt": "2026-01-05T00:00:00Z",
        "commits": [{"committedDate": "2026-01-03T00:00:00Z", "messageHeadline": "Fix", "authors": [{"login": "ann"}]}],
        "comments": [{"id": "C_1", "createdAt": "2026-01-02T00:00:00Z", "author": {"login": "bob"}, "body": "Hm"}],
        "reviews": [{"submittedAt": "2026-01-04T00:00:00Z", "state": "APPROVED", "author": {"login": "bob"}, "body": ""}]});
    let kinds: Vec<String> = pr::timeline(&item).into_iter().map(|event| event.kind).collect();
    assert_eq!(kinds, ["opened", "comment", "commit", "review", "merged"]);
}

#[test]
fn ci_logs_and_reruns_take_only_a_github_actions_run() {
    let lab = Lab::new();
    lab.fake(
        "gh",
        &[
            ("run view --job=55 --log-failed", "step\tError: boom\n", 0),
            ("run rerun 41 --failed", "", 0),
            ("pr view 7 --json headRefOid,files", r#"{"headRefOid":"abc","files":[{"path":"docs/a b.md"}]}"#, 0),
            ("api -H Accept: application/vnd.github.raw repos/{owner}/{repo}/contents/docs/a%20b.md?ref=abc", "# Doc\n", 0),
        ],
    );
    assert_eq!(pr::run_of("https://github.com/me/api/actions/runs/41/job/55?pr=7"), Some(("41".into(), Some("55".into()))));
    assert_eq!(pr::run_of("https://ci.example.com/build/41"), None);
    assert_eq!(pr::run_of("https://github.com/me/api/actions/runs/41;rm -rf/job/1"), None);
    let reach = Reach { cli: lab.cli(), provider: Provider::Github, settings: ForgeSettings::default(), repo: "github.com/me/api".into() };
    let ci = |action| pr::ci(&reach, &lab.repo, 7, action);
    assert_eq!(ci(ForgeCiAction::Logs { url: "https://github.com/me/api/actions/runs/41/job/55".into() }).unwrap(), "step\tError: boom");
    assert_eq!(ci(ForgeCiAction::Rerun { url: "https://github.com/me/api/actions/runs/41/job/55".into(), failed_only: true }).unwrap(), "Running the failed jobs again.");
    assert!(ci(ForgeCiAction::Logs { url: "https://ci.example.com/1".into() }).unwrap_err().contains("did not run on GitHub Actions"));
    assert_eq!(ci(ForgeCiAction::Artifact { path: "docs/a b.md".into() }).unwrap(), "# Doc\n");
    assert!(ci(ForgeCiAction::Artifact { path: "../../etc/passwd".into() }).unwrap_err().contains("is not a file of #7"));
    assert_eq!(pr::artifacts(&json!({"files": [{"path": "a.md"}, {"path": "b.rs"}, {"path": "c.HTML"}, {"path": "gone.md", "changeType": "DELETED"}]})), ["a.md", "c.HTML"]);
}

// --- T3-128: stacks ---

fn stack_lab(second: Value) -> Lab {
    let lab = Lab::new();
    let open = json!([pr_json(1, "a", "main"), pr_json(2, "b", "a"), pr_json(3, "c", "b")]);
    lab.fake(
        "gh",
        &[
            ("pr list", &open.to_string(), 0),
            ("pr view 1", &pr_json(1, "a", "main").to_string(), 0),
            ("pr view 2", &second.to_string(), 0),
            ("pr view 3", &pr_json(3, "c", "b").to_string(), 0),
            ("pr edit", "", 0),
            ("pr merge", "", 0),
            ("pr update-branch 1", "", 0),
            ("pr update-branch 2", "merge conflict in src/a.rs\n", 1),
            ("pr update-branch 3", "", 0),
        ],
    );
    lab
}

fn stack_token(outcome: &stack::ForgeStackOutcome) -> Option<String> {
    outcome.confirm.as_ref().map(|confirm| confirm.token.clone())
}

#[test]
fn merge_stack_merges_the_picked_layer_and_those_below_it_bottom_first() {
    let lab = stack_lab(pr_json(2, "b", "a"));
    let asked = stack::run(&lab.cli(), &lab.repo, 2, ForgeStackAction::Merge, "squash", None).unwrap();
    assert_eq!(asked.confirm.as_ref().unwrap().title, "Merge 2 pull requests?");
    assert_eq!(lab.calls("gh"), ["pr list --state open --limit 100 --json number,title,state,isDraft,headRefName,baseRefName,headRefOid,mergeStateStatus,mergeable,reviewDecision,statusCheckRollup"]);
    let done = stack::run(&lab.cli(), &lab.repo, 2, ForgeStackAction::Merge, "squash", stack_token(&asked).as_deref()).unwrap();
    assert!(done.done && done.message == "Merged #1, #2.", "{}", done.message);
    let writes: Vec<String> = lab.calls("gh").into_iter().filter(|call| call.starts_with("pr merge") || call.starts_with("pr edit")).collect();
    assert_eq!(writes, ["pr merge 1 --squash --match-head-commit=oid1", "pr edit 2 --base=main", "pr merge 2 --squash --match-head-commit=oid2"]);
    assert!(!lab.calls("gh").iter().any(|call| call.contains("force")), "no force push");
}

#[test]
fn a_blocked_layer_stops_the_stack_and_is_named() {
    let mut blocked = pr_json(2, "b", "a");
    (blocked["mergeStateStatus"], blocked["reviewDecision"]) = (json!("BLOCKED"), json!("CHANGES_REQUESTED"));
    let lab = stack_lab(blocked.clone());
    let stopped = |lab: &Lab| {
        let done = confirmed(|confirm| stack::run(&lab.cli(), &lab.repo, 3, ForgeStackAction::Merge, "merge", confirm), stack_token);
        assert!(!done.done);
        let merges = lab.calls("gh").into_iter().filter(|call| call.starts_with("pr merge")).count();
        (done.message, done.layers.into_iter().map(|layer| (layer.number, layer.result)).collect::<Vec<_>>(), merges)
    };
    let results = |first: &str| vec![(1, first.to_string()), (2, "blocked".to_string()), (3, "waiting".to_string())];
    // Known before the first merge, so nothing is merged.
    let message = "Stopped at #2: A reviewer requested changes. Nothing was merged. Nothing was force-pushed. Fix #2, then run it again.";
    assert_eq!(stopped(&lab), (message.to_string(), results("waiting"), 0));
    // Blocked only once its base is the trunk: the second look, after the merge under it.
    let lab = stack_lab(pr_json(2, "b", "a"));
    std::fs::write(lab.bin.join("gh-answer-2.2"), blocked.to_string()).unwrap();
    let message = "Stopped at #2: A reviewer requested changes. #1 is already merged and stays so. Nothing was force-pushed. Fix #2, then run it again.";
    assert_eq!(stopped(&lab), (message.to_string(), results("merged"), 1));
}

#[test]
fn merge_stack_waits_for_github_after_a_change_of_the_base_and_keeps_the_computer_awake() {
    let lab = stack_lab(pr_json(2, "b", "a"));
    let mut unknown = pr_json(2, "b", "main");
    unknown["mergeStateStatus"] = json!("UNKNOWN");
    std::fs::write(lab.bin.join("gh-answer-2.2"), unknown.to_string()).unwrap();
    let looks = || lab.calls("gh").iter().filter(|call| call.starts_with("pr view 2")).count();
    let done = std::thread::scope(|scope| {
        let done = scope.spawn(|| confirmed(|confirm| stack::run(&lab.cli(), &lab.repo, 3, ForgeStackAction::Merge, "squash", confirm), stack_token));
        soon("GitHub is asked after the change", || looks() == 2);
        if cfg!(target_os = "macos") {
            let caffeinate = std::process::Command::new("pgrep").args(["-P", &std::process::id().to_string(), "caffeinate"]).output().unwrap();
            assert!(caffeinate.status.success(), "the computer stays awake");
        }
        done.join().unwrap()
    });
    assert!(done.done && done.message == "Merged #1, #2, #3.", "{}", done.message);
    assert_eq!(looks(), 3);
}

#[test]
fn merge_stack_takes_no_commit_pushed_after_the_yes() {
    let mut pushed = pr_json(3, "c", "b");
    pushed["headRefOid"] = json!("oid3b");
    let lab = stack_lab(pr_json(2, "b", "a"));
    std::fs::write(lab.bin.join("gh-answer-3.1"), pushed.to_string()).unwrap();
    let done = confirmed(|confirm| stack::run(&lab.cli(), &lab.repo, 3, ForgeStackAction::Merge, "squash", confirm), stack_token);
    assert_eq!(done.message, "Stopped at #3: new commits were pushed since you confirmed. Nothing was merged. Nothing was force-pushed. Fix #3, then run it again.");
}

#[test]
fn rebase_stack_updates_remote_branches_bottom_to_top_and_stops_at_a_conflict() {
    let lab = stack_lab(pr_json(2, "b", "a"));
    let head = |lab: &Lab| std::fs::read_dir(&lab.repo).unwrap().count();
    let before = head(&lab);
    let done = confirmed(|confirm| stack::run(&lab.cli(), &lab.repo, 2, ForgeStackAction::Rebase, "squash", confirm), stack_token);
    assert!(!done.done && done.message.starts_with("Stopped at #2: it conflicts with a. #1 is already rebased"), "{}", done.message);
    let updates: Vec<String> = lab.calls("gh").into_iter().filter(|call| call.starts_with("pr update-branch")).collect();
    assert_eq!(updates, ["pr update-branch 1 --rebase", "pr update-branch 2 --rebase"]);
    assert_eq!(head(&lab), before, "the local checkout is not touched");
    assert!(stack::run(&lab.cli(), &lab.repo, 9, ForgeStackAction::Rebase, "squash", None).unwrap_err().contains("is not in a stack"));
}

// --- T3-131: issues, Linear, Jira ---

#[test]
fn forgejo_templates_stay_inside_the_repository() {
    let lab = Lab::new();
    let folder = lab.repo.join(".forgejo/ISSUE_TEMPLATE");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("feature.md"), "Feature request").unwrap();
    let outside = lab.root.join("ISSUE_TEMPLATE");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("other.md"), "Unrelated").unwrap();
    std::os::unix::fs::symlink(outside.join("other.md"), folder.join("linked.md")).unwrap();
    std::os::unix::fs::symlink(&lab.root, lab.repo.join(".gitea")).unwrap();
    let templates = pr::issue_templates(&lab.repo);
    assert_eq!(templates.len(), 1);
    assert_eq!(templates[0].name, "feature");
}

#[test]
fn issue_templates_come_from_the_repository_and_a_new_issue_keeps_dashes_as_text() {
    let lab = Lab::new();
    let folder = lab.repo.join(".github/ISSUE_TEMPLATE");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("bug.md"), "---\nname: Bug report\nabout: Something broke\ntitle: \"[bug] \"\nlabels: bug, needs-triage\n---\n## What happened\n").unwrap();
    std::fs::write(folder.join("plain.md"), "Just text\n").unwrap();
    std::fs::write(folder.join("config.yml"), "blank_issues_enabled: false\n").unwrap();
    let templates = pr::issue_templates(&lab.repo);
    assert_eq!(templates.len(), 2);
    assert_eq!((templates[0].name.as_str(), templates[0].title.as_str(), templates[0].body.as_str()), ("Bug report", "[bug] ", "## What happened"));
    assert_eq!(templates[0].labels, ["bug", "needs-triage"]);
    assert_eq!(templates[1].name, "plain");
    lab.fake("gh", &[("issue create", "https://github.com/me/api/issues/13\n", 0)]);
    let input = ForgeIssueInput { title: "--web".into(), body: "-b".into(), labels: vec!["bug".into()], assignees: vec![] };
    let made = pr::issue_create(&lab.cli(), &lab.repo, Provider::Github, &input).unwrap();
    assert_eq!(made.url, "https://github.com/me/api/issues/13");
    assert_eq!(lab.calls("gh"), ["issue create --title=--web --body=-b --label=bug"]);
    assert!(pr::issue_create(&lab.cli(), &lab.repo, Provider::Github, &ForgeIssueInput::default()).unwrap_err().contains("no title"));
}

fn tracker_settings() -> ForgeSettings {
    let mut settings = ForgeSettings::default();
    let mut linear = ForgeLinear { name: "Acme".into(), key: "keychain:linear".into(), ..ForgeLinear::default() };
    linear.teams.insert("/work/api".into(), vec!["ENG".into()]);
    settings.linear.push(linear);
    let mut jira = ForgeJira { site: "acme.atlassian.net".into(), email: "ann@example.com".into(), token: "keychain:jira".into(), ..ForgeJira::default() };
    jira.projects.insert("/work/api".into(), vec!["OPS".into()]);
    settings.jira.push(jira);
    settings
}

#[test]
fn linear_gets_its_key_on_stdin_and_a_full_url_needs_no_team() {
    let lab = Lab::new();
    lab.fake("security", &[("find-generic-password -s linear -w", "lin_api_secretsecret\n", 0)]);
    lab.fake("curl", &[("--silent", r#"{"data":{"issues":{"nodes":[{"identifier":"ENG-1","title":"Crash"}]},"issue":{"id":"uuid-1","identifier":"ENG-12"}}}"#, 0)]);
    let settings = tracker_settings();
    let listed = tracker::call(&lab.cli(), &settings, ForgeTrackerRequest::LinearIssues { account: "Acme".into(), project: "/work/api".into(), search: String::new() }).unwrap();
    assert_eq!(listed[0]["identifier"], "ENG-1");
    let config = lab.stdin("curl");
    assert!(config.contains("url = \"https://api.linear.app/graphql\"") && config.contains("header = \"Authorization: lin_api_secretsecret\""), "{config}");
    assert!(config.contains(r#"\"team\":{\"key\":{\"in\":[\"ENG\"]}}"#), "{config}");
    assert!(!lab.calls("curl").iter().any(|call| call.contains("lin_api")), "the key is in no argument");
    assert_eq!(tracker::linear_id("https://linear.app/acme/issue/ENG-12/crash-on-start"), "ENG-12");
    let read = tracker::call(&lab.cli(), &settings, ForgeTrackerRequest::LinearIssue { account: "Acme".into(), id: "https://linear.app/other/issue/ENG-12/x".into() }).unwrap();
    assert_eq!(read["identifier"], "ENG-12");
    let unknown = tracker::call(&lab.cli(), &settings, ForgeTrackerRequest::LinearIssues { account: "Nobody".into(), project: String::new(), search: String::new() }).unwrap_err();
    assert!(unknown.contains("No Linear workspace Nobody"));
}

#[test]
fn the_second_tracker_uses_its_own_workspace_team_and_transition_site() {
    let lab = Lab::new();
    lab.fake("security", &[("find-generic-password -s other-linear -w", "fixture_linear_second\n", 0), ("find-generic-password -s other-jira -w", "fixture_jira_second\n", 0)]);
    lab.fake("curl", &[("--silent", r#"{"data":{"issues":{"nodes":[]}},"issues":[]}"#, 0)]);
    let mut settings = tracker_settings();
    let mut linear = ForgeLinear { name: "Other".into(), key: "keychain:other-linear".into(), ..ForgeLinear::default() };
    linear.teams.insert("/work/api".into(), vec!["WEB".into()]);
    settings.linear.push(linear);
    let mut jira = ForgeJira { site: "other.atlassian.net".into(), email: "other@example.invalid".into(), token: "keychain:other-jira".into(), ..ForgeJira::default() };
    jira.projects.insert("/work/api".into(), vec!["SRE".into()]);
    settings.jira.push(jira);
    let call = |request| tracker::call(&lab.cli(), &settings, request).unwrap();
    call(ForgeTrackerRequest::LinearIssues { account: "Other".into(), project: "/work/api".into(), search: String::new() });
    let config = lab.stdin("curl");
    assert!(config.contains("Authorization: fixture_linear_second") && config.contains(r#"\"in\":[\"WEB\"]"#) && !config.contains("ENG"));
    call(ForgeTrackerRequest::JiraIssues { site: "other.atlassian.net".into(), project: "/work/api".into(), search: String::new() });
    call(ForgeTrackerRequest::JiraTransition { site: "other.atlassian.net".into(), key: "SRE-9".into(), transition: "31".into() });
    let config = lab.stdin("curl");
    assert!(config.contains("SRE") && !config.contains("OPS") && !config.contains("acme.atlassian.net"));
    assert!(config.contains("https://other.atlassian.net/rest/api/3/issue/SRE-9/transitions") && config.contains(r#"\"transition\":{\"id\":\"31\"}"#));
    assert!(!lab.calls("curl").iter().any(|call| call.contains("fixture_")));
}

#[test]
fn a_jira_service_comment_is_an_internal_note_unless_switched() {
    let lab = Lab::new();
    lab.fake("security", &[("find-generic-password -s jira -w", "jira_token_secret\n", 0)]);
    lab.fake("curl", &[("--silent", r#"{"id":"1","transitions":[{"id":"31","name":"Done"}]}"#, 0)]);
    let settings = tracker_settings();
    let comment =
        |internal| tracker::call(&lab.cli(), &settings, ForgeTrackerRequest::JiraComment { site: "acme.atlassian.net".into(), key: "OPS-3".into(), body: "Looking.".into(), internal }).unwrap();
    comment(true);
    let config = lab.stdin("curl");
    assert!(config.contains("url = \"https://acme.atlassian.net/rest/api/3/issue/OPS-3/comment\"") && config.contains(r#"\"sd.public.comment\",\"value\":{\"internal\":true}"#), "{config}");
    assert!(config.contains("Authorization: Basic ") && !config.contains("jira_token_secret"), "the token goes base64 in the header only");
    std::fs::remove_file(lab.bin.join("curl.log.stdin")).unwrap();
    comment(false);
    assert!(!lab.stdin("curl").contains("sd.public.comment"));
    let transitions = tracker::call(&lab.cli(), &settings, ForgeTrackerRequest::JiraTransitions { site: "acme.atlassian.net".into(), key: "OPS-3".into() }).unwrap();
    assert_eq!(transitions[0]["name"], "Done");
    let bad = |request| tracker::call(&lab.cli(), &settings, request).unwrap_err();
    assert!(bad(ForgeTrackerRequest::JiraIssue { site: "acme.atlassian.net".into(), key: "../../admin".into() }).contains("is not a Jira key"));
    assert!(bad(ForgeTrackerRequest::JiraTransition { site: "acme.atlassian.net".into(), key: "OPS-3".into(), transition: "x".into() }).contains("Pick one"));
    assert!(bad(ForgeTrackerRequest::JiraIssues { site: "acme.atlassian.net".into(), project: "/elsewhere".into(), search: String::new() }).contains("No Jira project is bound"));
}

// --- confirmation and the fixed program list ---

#[test]
fn a_token_is_a_yes_to_exactly_what_was_asked() {
    let asked = ask(None, &["merge", "/repo", "7", "oid"], "Merge #7?", "detail").unwrap();
    let token = asked.confirm.unwrap().token;
    assert!(ask(Some(&token), &["merge", "/repo", "7", "oid"], "", "").is_none());
    assert!(ask(Some(&token), &["merge", "/repo", "7", "oid2"], "", "").is_some(), "another head");
    assert!(ask(Some(&token), &["merge", "/other", "7", "oid"], "", "").is_some(), "another folder");
    assert!(ask(Some(&token), &["merge/repo", "7", "oid"], "", "").is_some(), "parts do not run together");
    assert!(ask(Some(""), &["merge", "/repo", "7", "oid"], "", "").is_some());
}

#[test]
fn forge_runs_only_its_fixed_programs_and_says_how_to_install_a_missing_one() {
    let names: Vec<&str> =
        [Program::Git, Program::Gh, Program::Glab, Program::Fj, Program::Gt, Program::Az, Program::Cafe, Program::Origin, Program::Src, Program::Curl, Program::Security, Program::Op]
            .iter()
            .map(|program| program.name())
            .collect();
    assert_eq!(names, ["git", "gh", "glab", "fj", "gt", "az", "cafe", "origin", "src", "curl", "security", "op"]);
    let lab = Lab::new();
    let missing = lab.cli().text(Program::Glab, &lab.repo, &["mr", "list"], Duration::from_secs(5)).unwrap_err();
    assert!(missing.starts_with("glab is not installed. Install the GitLab CLI"), "{missing}");
}

#[test]
fn pr_push_confirmation_tracks_files_and_config_without_disclosing_command_values() {
    use std::os::unix::fs::PermissionsExt;
    let lab = Lab::new();
    lab.init();
    lab.origin();
    lab.git(&["switch", "--quiet", "-c", "orchard"]);
    let folder = lab.repo.join("local hooks");
    std::fs::create_dir(&folder).unwrap();
    lab.git(&["config", "core.hooksPath", "local hooks"]);
    let hook = folder.join("pre-push");
    for name in ["pre-push", "reference-transaction"] {
        let path = folder.join(name);
        std::fs::write(&path, "#!/bin/sh\nexit 0\n").unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    lab.git(&["config", "hook.audit.command", "private-test-value"]);
    let open = |token: Option<&str>| {
        git::act(&lab.cli(), &lab.repo, &ForgeSettings::default(), ForgeGitAction::CreatePr { title: "Fruit".into(), body: String::new(), draft: false, base: String::new() }, token).unwrap()
    };
    let asked = open(None).confirm.unwrap();
    assert!(asked.title.contains("orchard"));
    assert!(asked.detail.contains(hook.to_str().unwrap()));
    assert!(asked.detail.contains("reference-transaction"));
    assert!(asked.detail.contains("hook.audit.command") && asked.detail.contains(".git/config"));
    assert!(!asked.detail.contains("private-test-value"));
    lab.git(&["config", "--unset", "hook.audit.command"]);
    let changed = open(Some(&asked.token)).confirm.unwrap();
    assert_ne!(asked.token, changed.token);
    std::fs::write(&hook, "#!/bin/sh\necho approved > approved.txt\n").unwrap();
    let fresh = open(Some(&changed.token)).confirm.unwrap();
    assert_ne!(fresh.token, changed.token);
    assert!(!lab.repo.join("approved.txt").exists());
    assert!(lab.git(&["branch", "-r", "--list", "origin/orchard"]).is_empty());
    lab.fake("gh", &[("pr create", "https://github.com/me/api/pull/12\n", 0)]);
    assert!(open(Some(&fresh.token)).done);
    assert!(lab.repo.join("approved.txt").exists());
    assert_eq!(lab.git(&["rev-parse", "origin/orchard"]), lab.git(&["rev-parse", "HEAD"]));
}

#[test]
fn agent_watches_are_bound_to_the_current_repository_and_thread() {
    let resolve = |value| {
        let target: super::WatchTarget = serde_json::from_value(value).unwrap();
        target.resolve("a", "github.com/me/api", Provider::Github)
    };
    let expected = (7, "https://github.com/me/api/pull/7".to_string());
    assert_eq!(resolve(json!({"number":7})).unwrap(), expected);
    assert_eq!(resolve(json!({"url":"https://github.com/Me/API/pull/7/","threadId":"a","host":"github.com","repository":"Me/API"})).unwrap(), expected);
    for input in [
        json!({"url":"https://github.com/me/api/pull/8","number":7}),
        json!({"url":"https://github.com/me/other/pull/7"}),
        json!({"number":7,"threadId":"b"}),
        json!({"number":7,"host":"another.example"}),
        json!({"number":7,"repository":"me/other"}),
        json!({"number":0}),
        json!({}),
    ] {
        assert!(resolve(input).is_err());
    }
    assert!(serde_json::from_value::<super::WatchTarget>(json!({"number":7,"cwd":"/another"})).is_err());
}

#[test]
fn a_linked_pull_request_says_what_the_thread_details_card_shows() {
    let item = json!({
        "isDraft": false, "headRefName": "card", "baseRefName": "main", "headRefOid": "abc", "mergeable": "CONFLICTING", "mergeStateStatus": "DIRTY",
        "additions": 12, "deletions": 3, "changedFiles": 2, "statusCheckRollup": [{"name": "build", "conclusion": "SUCCESS"}, {"name": "test", "conclusion": "FAILURE"}],
        "files": [{"path": "src/a.rs", "additions": 10, "deletions": 3}, {"path": "README.md", "additions": 2, "deletions": 0}],
    });
    let github = Reach { cli: Cli::default(), provider: Provider::Github, settings: ForgeSettings::default(), repo: "github.com/me/api".into() };
    let pull = super::linked_pull(&github, &item, "rebase");
    assert_eq!((pull.draft, pull.conflicting, pull.mergeable), (false, true, false));
    assert_eq!((pull.base.as_str(), pull.branch.as_str(), pull.head.as_str(), pull.method.as_str()), ("main", "card", "abc", "rebase"));
    assert_eq!((pull.additions, pull.deletions, pull.changed_files), (12, 3, 2));
    assert_eq!(pull.checks.iter().map(|check| check.outcome.as_str()).collect::<Vec<_>>(), ["passed", "failed"]);
    let parts: Vec<_> = pull.breakdown.iter().filter(|part| part.files > 0).map(|part| (part.kind.as_str(), part.added, part.removed)).collect();
    assert_eq!(parts, [("Code", 10, 3), ("Docs", 2, 0)]);
    let clean = super::linked_pull(&github, &json!({"mergeStateStatus": "CLEAN", "mergeable": "MERGEABLE"}), "squash");
    assert!(clean.mergeable && !clean.conflicting && clean.checks.is_empty());
}

#[test]
fn a_commit_the_host_shortened_is_found_here_or_comes_with_its_branch() {
    let lab = Lab::new();
    lab.init();
    let origin = lab.origin();
    let head = |dir: &Path| super::run::git(&lab.cli(), dir, &["rev-parse", "HEAD"]).unwrap();
    let here = head(&lab.repo);
    assert_eq!(ensure_pr_head(&lab.repo, &here[..12], ""), Err("The host did not report a full pull request commit. Reload the pull request.".into()));
    assert_eq!(ensure_pr_head(&lab.repo, &here[..12].to_uppercase(), "main").unwrap(), here);

    // Someone else pushes `topic`, then one more commit.
    let other = lab.root.join("other");
    let git = |args: &[&str]| super::run::git(&lab.cli(), &other, args).unwrap();
    super::run::git(&lab.cli(), &lab.root, &["clone", "--quiet", &origin.to_string_lossy(), &other.to_string_lossy()]).unwrap();
    let commit = |message: &str| git(&["-c", "user.name=B", "-c", "user.email=b@example.com", "-c", "commit.gpgsign=false", "commit", "--quiet", "--allow-empty", message]);
    git(&["switch", "--quiet", "--create", "topic"]);
    commit("--message=second");
    let topic = head(&other);
    commit("--message=third");
    git(&["push", "--quiet", "origin", "topic"]);
    let refs = || lab.git(&["for-each-ref"]);
    let before = refs();
    assert!(ensure_pr_head(&lab.repo, &topic[..12], "main").unwrap_err().contains("is unavailable"));
    assert!(ensure_pr_head(&lab.repo, &topic[..12], "gone").unwrap_err().contains("Could not fetch"));
    assert_eq!(ensure_pr_head(&lab.repo, &topic[..12], "topic").unwrap(), topic);
    assert_eq!((refs(), head(&lab.repo)), (before, here.clone()), "neither the checkout nor a ref moves");
    for (head, branch) in [(&topic[..6], "topic"), (&topic[..12], "a:b"), ("oid7", "topic"), ("", "topic")] {
        assert!(ensure_pr_head(&lab.repo, head, branch).unwrap_err().contains("did not report"), "{head} {branch}");
    }
    // Git takes a branch for the commit it is named like: that one is never used.
    lab.git(&["branch", &topic[..12], &here]);
    assert!(ensure_pr_head(&lab.repo, &topic[..12], "topic").unwrap_err().contains("is unavailable"));
}

#[test]
fn a_shortened_commit_is_the_same_commit_and_a_few_letters_are_not() {
    let whole = "0d4e5f939f3a1b2c3d4e5f60718293a4b5c6d7e8";
    let same = pr::same_commit;
    assert!(same(whole, &whole[..12]) && same(&whole[..12], whole) && same(&whole.to_uppercase(), &whole[..7]) && same("oid7", "oid7"));
    assert!(!same(whole, &whole[..6]) && !same(whole, "") && !same(&whole[..12], "0d4e5f939f3b") && !same("oid7", "oid71234") && !same("żółw żółw", "żółw żółw!"));
}
