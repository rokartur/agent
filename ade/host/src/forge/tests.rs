//! Each test builds a throwaway repository and fake `gh`, `glab` and `curl` in a temp folder: no real host, sign-in
//! or profile is touched. A fake answers by the start of its arguments and logs every call beside itself.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Value, json};

use super::git::{self, ForgeGitAction};
use super::host::{self, Provider};
use super::pr::{self, ForgeCiAction};
use super::run::{Cli, Program};
use super::settings::{self, ForgeHostSetting, ForgeJira, ForgeLinear, ForgeSettings};
use super::tracker::{self, ForgeTrackerRequest};
use super::{ForgeAction, ForgeKind, Reach};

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
    pub(super) fn script(&self, path: &Path, text: &str) {
        let from = self.bin.join("script");
        std::fs::write(&from, format!("#!/bin/sh\n{text}\n")).unwrap();
        std::fs::set_permissions(&from, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        assert!(std::process::Command::new("cp").args([&from, path]).status().unwrap().success());
    }

    pub(super) fn calls(&self, program: &str) -> Vec<String> {
        std::fs::read_to_string(self.bin.join(format!("{program}.log"))).unwrap_or_default().lines().map(String::from).collect()
    }

    pub(super) fn stdin(&self, program: &str) -> String {
        std::fs::read_to_string(self.bin.join(format!("{program}.log.stdin"))).unwrap_or_default()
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

fn outcome_token(outcome: &super::ForgeOutcome) -> Option<String> {
    outcome.confirm.as_ref().map(|confirm| confirm.token.clone())
}

// --- T3-123: hosts, accounts, tokens ---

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

// --- T3-125: Git actions ---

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

// --- T3-126, T3-127: lists, details, actions ---

fn pr_json(number: u64, head: &str, base: &str) -> Value {
    json!({"number": number, "title": format!("PR {number}"), "state": "OPEN", "isDraft": false, "headRefName": head, "baseRefName": base, "headRefOid": format!("oid{number}"),
        "mergeStateStatus": "CLEAN", "mergeable": "MERGEABLE", "reviewDecision": "APPROVED", "statusCheckRollup": [{"name": "build", "conclusion": "SUCCESS"}]})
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

/// `pr::act` in the lab's checkout, as the host the test names.
fn act_in(lab: &Lab, provider: Provider, settings: &ForgeSettings, kind: ForgeKind, number: u64, action: ForgeAction, confirm: Option<&str>) -> Result<super::ForgeOutcome, String> {
    pr::act(pr::Site { cli: &lab.cli(), dir: &lab.repo, provider, settings }, kind, number, action, confirm)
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

// --- confirmation and the fixed program list ---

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
