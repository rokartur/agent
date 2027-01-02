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
use super::{ForgeAction, ForgeKind, Reach, history, people};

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

// --- the page's lists: people, pictures, what the tools leave out ---

fn github(lab: &Lab) -> Reach {
    Reach { cli: lab.cli(), provider: Provider::Github, settings: ForgeSettings::default(), repo: "github.com/acme/api".into() }
}

#[test]
fn a_row_says_whose_it_is_what_blocks_it_and_whether_my_review_is_asked_for() {
    let lab = Lab::new();
    let mut pull = pr_json(7, "api", "main");
    pull["createdAt"] = json!("2026-01-01T00:00:00Z");
    pull["mergeable"] = json!("CONFLICTING");
    pull["author"] = json!({"login": "ann", "name": "Ann Lee", "is_bot": false});
    pull["labels"] = json!([{"name": "bug", "color": "D73A4A"}, {"name": "odd", "color": "red\"><script>"}]);
    pull["reviewRequests"] = json!([{"__typename": "Team", "name": "Core", "slug": "acme/core"}, {"__typename": "User", "login": "Me"}]);
    pull["assignees"] = json!([{"login": "bob"}, {"login": ""}]);
    let known = people::Known { login: "me".into(), private: true };
    let row = |pull: &Value, known: &people::Known| super::row(pull, std::slice::from_ref(pull), ForgeKind::PullRequests, &github(&lab), known);
    let shown = row(&pull, &known);
    assert_eq!((shown.author_name.as_str(), shown.picture.as_str()), ("Ann Lee", "https://avatars.githubusercontent.com/ann?s=80"));
    assert_eq!((shown.assignees, shown.assignee_pictures), (vec!["bob".to_string()], vec!["https://avatars.githubusercontent.com/bob?s=80".to_string()]));
    assert_eq!(shown.label_colors, ["#d73a4a", ""], "only a colour comes out as one");
    assert!(shown.conflicting && shown.review_requested && shown.private);
    assert_eq!((shown.created.as_str(), shown.viewer.as_str()), ("2026-01-01T00:00:00Z", "me"));
    assert_eq!((shown.check_list[0].name.as_str(), shown.check_list[0].outcome.as_str()), ("build", "passed"));
    // Nobody is asked where the host does not say who reads, nor once it is merged.
    assert!(!row(&pull, &people::Known::default()).review_requested);
    pull["state"] = json!("MERGED");
    let merged = row(&pull, &known);
    assert!(!merged.review_requested && !merged.conflicting);
}

#[test]
fn a_token_that_may_not_read_teams_still_lists_pull_requests() {
    let lab = Lab::new();
    let refused = "GraphQL: Your token has not been granted the required scopes to execute this query. The 'login' field requires one of the following scopes: ['read:org']";
    lab.fake("gh", &[("pr list '*'reviewRequests", refused, 1), ("pr list", r#"[{"number":7}]"#, 0)]);
    let rows = pr::list(&lab.cli(), &lab.repo, Provider::Github, ForgeKind::PullRequests, &pr::ForgeQuery::default()).unwrap();
    assert_eq!(rows, [json!({"number": 7})]);
}

#[test]
fn pictures_name_people_and_no_app() {
    let lab = Lab::new();
    let item = json!({"author": {"login": "ann"}, "commits": [{"authors": [{"login": "bob"}, {"login": ""}]}],
        "comments": [{"isBot": true, "author": {"login": "dependabot"}}, {"isBot": false, "author": {"login": "cleo"}}],
        "events": [{"actor": {"__typename": "Bot", "login": "github-actions"}}], "assignees": [{"login": "app/renovate"}]});
    assert_eq!(people::pictures(&github(&lab), &item).into_keys().collect::<Vec<_>>(), ["ann", "bob", "cleo"]);
    let gitlab = Reach { provider: Provider::Gitlab, repo: "gitlab.com/acme/api".into(), ..github(&lab) };
    let read = pr::from_gitlab(&json!({"author": {"username": "ann", "name": "Ann", "avatar_url": "https://gitlab.com/uploads/ann.png"}, "assignees": [{"username": "bob"}]}), &Value::Null);
    assert_eq!(people::pictures(&gitlab, &read).into_iter().collect::<Vec<_>>(), [("ann".to_string(), "https://gitlab.com/uploads/ann.png".to_string())]);
}

#[test]
fn the_host_is_asked_once_who_reads_a_repository() {
    let lab = Lab::new();
    lab.fake("gh", &[("api graphql", r#"{"data":{"viewer":{"login":"me"},"repository":{"isPrivate":true}}}"#, 0)]);
    let reach = github(&lab);
    let me = people::Known { login: "me".into(), private: true };
    assert_eq!((people::known(&reach, &lab.repo), people::known(&reach, &lab.repo)), (me.clone(), me));
    assert_eq!(lab.calls("gh").len(), 1);
    // Another token is another reader.
    people::known(&Reach { cli: lab.cli().with_env("GH_TOKEN", "ghp_another".into()), ..github(&lab) }, &lab.repo);
    assert_eq!(lab.calls("gh").len(), 2);
    // A host that did not answer is asked again.
    let lab = Lab::new();
    lab.fake("gh", &[]);
    let reach = github(&lab);
    assert_eq!((people::known(&reach, &lab.repo), people::known(&reach, &lab.repo)), Default::default());
    assert_eq!(lab.calls("gh").len(), 2);
}

#[test]
fn a_list_of_issues_counts_their_comments_in_one_call() {
    let lab = Lab::new();
    lab.fake("gh", &[("api graphql", r#"{"data":{"part0":[{"id":"I_1","comments":{"totalCount":4}},null]}}"#, 0)]);
    let mut issues = vec![json!({"id": "I_1", "number": 1}), json!({"id": "I_2", "number": 2}), json!({"id": "x\"]){evil", "number": 3})];
    history::count_comments(&github(&lab), &lab.repo, &mut issues);
    assert_eq!((&issues[0]["commentCount"], &issues[1]["commentCount"]), (&json!(4), &Value::Null));
    let calls = lab.calls("gh");
    assert!(calls.len() == 1 && calls[0].contains(r#"nodes(ids:["I_1","I_2"])"#) && !calls[0].contains("evil"), "{calls:?}");
}

#[test]
fn a_picture_comes_only_from_the_repositorys_host_and_only_as_an_image() {
    let lab = Lab::new();
    lab.init();
    lab.git(&["remote", "add", "origin", "git@github.com:acme/api.git"]);
    let place = super::Place { dir: lab.repo.clone(), root: lab.root.clone() };
    let curl = |kind: &str, bytes: usize| {
        lab.fake("curl", &[]);
        let log = lab.bin.join("curl.log").display().to_string();
        lab.script(&lab.bin.join("curl"), &format!("echo \"$*\" >> '{log}'\ncat >> '{log}.stdin'\nhead -c {bytes} /dev/zero | tr '\\0' 'a'\nprintf '{kind}' >&2"));
    };
    let ask = |url: &str| super::picture_of(&lab.cli(), &place, url);
    curl("image/png", 3);
    for refused in [
        "http://avatars.githubusercontent.com/ann",
        "https://avatars.githubusercontent.com.evil.example/ann",
        "https://avatars.githubusercontent.com:8443/ann",
        "https://me:pass@avatars.githubusercontent.com/ann",
        "https://169.254.169.254/latest",
        "file:///etc/passwd",
    ] {
        assert!(ask(refused).unwrap_err().contains("not on the repository's host"), "{refused}");
    }
    assert!(lab.calls("curl").is_empty(), "nothing was asked for");
    let first = "https://avatars.githubusercontent.com/one-of-the-picture-test?s=80";
    assert_eq!((ask(first).unwrap(), ask(first).unwrap()), ("data:image/png;base64,YWFh".to_string(), "data:image/png;base64,YWFh".to_string()));
    let calls = lab.calls("curl");
    assert!(calls.len() == 1 && calls[0].starts_with("--disable") && !calls[0].contains("location"), "{calls:?}");
    assert!(lab.stdin("curl").contains(&format!("url = \"{first}\"")) && !lab.stdin("curl").contains("Authorization"));
    curl("image/svg+xml", 3);
    assert!(ask("https://avatars.githubusercontent.com/two-of-the-picture-test").unwrap_err().contains("not a picture"));
    curl("image/png", (1 << 20) + 1);
    assert!(ask("https://avatars.githubusercontent.com/three-of-the-picture-test").unwrap_err().contains("larger than 1 MB"));
}

#[test]
fn a_project_is_worked_from_only_when_the_app_knows_it() {
    let lab = Lab::new();
    let mut store = ade_core::store::Store::open(&lab.root).unwrap();
    let known = lab.repo.to_string_lossy().into_owned();
    store.save_session(ade_core::store::SessionMeta { id: "s1".into(), cwd: known.clone(), ..Default::default() }).unwrap();
    let place = |path: &str| super::place_of(&store, &super::ForgeScope::Project(path.into())).map(|place| place.dir);
    assert_eq!(place(&known).unwrap(), lab.repo);
    for other in ["/", "/etc", &format!("{known}/../repo"), &format!("{known}/"), ""] {
        assert!(place(other).unwrap_err().contains("is not a project"), "{other}");
    }
}

#[test]
fn an_issue_says_what_happened_to_it_and_what_closes_it() {
    let lab = Lab::new();
    let pull = |number: u64| json!({"__typename": "PullRequest", "number": number, "title": "Fix", "url": format!("https://github.com/acme/api/pull/{number}"), "state": "OPEN", "isDraft": false, "repository": {"nameWithOwner": "acme/api"}});
    let at = "2026-01-02T00:00:00Z";
    let more = json!({"data": {"repository": {"issue": {
    "comments": {"nodes": [{"id": "C1", "author": {"__typename": "Bot"}, "viewerCanUpdate": true, "reactionGroups": []}]},
    "closedByPullRequestsReferences": {"nodes": [pull(8)]},
    "timelineItems": {"nodes": [
        {"__typename": "LabeledEvent", "id": "E1", "createdAt": at, "actor": {"login": "ann"}, "label": {"name": "bug"}},
        {"__typename": "RenamedTitleEvent", "id": "E2", "createdAt": at, "actor": {"login": "ann"}, "currentTitle": "New name"},
        {"__typename": "CrossReferencedEvent", "id": "E3", "createdAt": at, "actor": {"login": "bob"}, "source": pull(8)},
        {"__typename": "CrossReferencedEvent", "id": "E4", "createdAt": at, "actor": {"login": "bob"}, "source": pull(9)},
        {"__typename": "CrossReferencedEvent", "id": "E5", "createdAt": at, "actor": null, "source": {"__typename": "Issue", "number": 3, "url": "javascript:alert(1)", "repository": {"nameWithOwner": "acme/api"}}},
        {"__typename": "ClosedEvent", "id": "E7", "createdAt": at, "actor": {"login": "ann"}, "stateReason": "NOT_PLANNED"},
        {"__typename": "PinnedEvent", "id": "E6"}
    ]}}}}});
    lab.fake("gh", &[("issue view 5 --json", r#"{"number":5,"comments":[{"id":"C1","author":{"login":"a-bot"}}]}"#, 0), ("api graphql", &more.to_string(), 0)]);
    let (issue, _) = pr::read(&lab.cli(), &lab.repo, Provider::Github, ForgeKind::Issues, 5).unwrap();
    assert_eq!((&issue["comments"][0]["isBot"], &issue["comments"][0]["viewerCanUpdate"]), (&json!(true), &json!(true)));
    let events: Vec<(&str, &Value, &Value)> = issue["events"].as_array().unwrap().iter().map(|event| (event["kind"].as_str().unwrap(), &event["detail"], &event["source"]["number"])).collect();
    let none = &Value::Null;
    assert_eq!(
        events,
        [
            ("labeled", &json!("bug"), none),
            ("renamed", &json!("New name"), none),
            ("referenced", none, &json!(8)),
            ("referenced", none, &json!(9)),
            ("referenced", none, none),
            ("closed", &json!("NOT_PLANNED"), none)
        ]
    );
    let linked: Vec<(&Value, &Value)> = issue["linkedPullRequests"].as_array().unwrap().iter().map(|pull| (&pull["number"], &pull["closes"])).collect();
    assert_eq!(linked, [(&json!(8), &json!(true)), (&json!(9), &json!(false))]);
    assert_eq!(lab.calls("gh").len(), 2);
}

#[test]
fn a_long_gitlab_issue_shows_every_comment() {
    let lab = Lab::new();
    let notes = |from: u64, to: u64| (from..=to).map(|id| json!({"id": id, "body": "Hi", "author": {"username": "ann"}, "created_at": "2026-01-01T00:00:00Z"})).collect::<Value>().to_string();
    lab.fake(
        "glab",
        &[
            ("api projects/:id/issues/5/notes?sort=asc&per_page=100&page=1", &notes(1, 100), 0),
            ("api projects/:id/issues/5/notes?sort=asc&per_page=100&page=2", &notes(101, 120), 0),
            ("api projects/:id/issues/5", r#"{"iid":5,"title":"Long","state":"opened"}"#, 0),
        ],
    );
    let (issue, _) = pr::read(&lab.cli(), &lab.repo, Provider::Gitlab, ForgeKind::Issues, 5).unwrap();
    assert_eq!(issue["comments"].as_array().unwrap().len(), 120);
}

#[test]
fn a_commit_is_read_by_its_hash_alone() {
    let lab = Lab::new();
    lab.fake("gh", &[("api -H Accept: application/vnd.github.diff repos/{owner}/{repo}/commits/abcdef1234", "diff --git a/a b/a\n", 0)]);
    let commit = |oid: &str| pr::ci(&github(&lab), &lab.repo, 7, ForgeCiAction::Commit { oid: oid.into() });
    assert_eq!(commit("abcdef1234").unwrap(), "diff --git a/a b/a\n");
    for refused in ["main", "abc", "abcdef1/../../issues", "--help", ""] {
        assert!(commit(refused).unwrap_err().contains("Choose a commit"), "{refused}");
    }
    assert_eq!(lab.calls("gh").len(), 1);
    let gitlab = Reach { provider: Provider::Gitlab, ..github(&lab) };
    assert!(pr::ci(&gitlab, &lab.repo, 7, ForgeCiAction::Commit { oid: "abcdef1234".into() }).unwrap_err().contains("merge request on GitLab"));
}
