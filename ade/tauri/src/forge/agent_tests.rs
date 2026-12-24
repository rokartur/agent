//! The agent's pull request tools against a throwaway repository and a fake `gh`.
use std::cell::{Cell, RefCell};

use serde_json::{Value, json};

use super::tests::Lab;
use super::{Desk, HOOKS_CHANGING, HOOKS_DECLINED, HOOKS_SKIPPED, HOOKS_UNANSWERED, PAGE, ThreadList, parse, tools};
use crate::forge::ci::last_lines;
use crate::forge::settings::ForgeSettings;
use crate::forge::{Place, Provider, Reach};
use crate::ipc::app_approval::Reply;

fn desk(lab: &Lab) -> Desk {
    Desk {
        place: Place { dir: lab.repo.clone(), root: lab.root.clone() },
        reach: Reach { cli: lab.cli(), provider: Provider::Github, settings: ForgeSettings::default(), repo: "github.com/me/api".into() },
    }
}

fn detail(more: Value) -> String {
    let mut item = json!({
        "number": 7, "title": "Add API", "body": "Why", "url": "https://github.com/me/api/pull/7", "author": {"login": "ann"}, "state": "OPEN", "isDraft": false,
        "headRefName": "api", "baseRefName": "main", "headRefOid": "oid7", "mergeable": "MERGEABLE", "mergeStateStatus": "CLEAN", "autoMergeRequest": null, "updatedAt": "2026-01-03T00:00:00Z",
        "statusCheckRollup": [
            {"name": "build", "conclusion": "SUCCESS", "detailsUrl": "https://github.com/me/api/actions/runs/5/job/50"},
            {"name": "test", "conclusion": "FAILURE", "detailsUrl": "https://github.com/me/api/actions/runs/5/job/51"},
            {"name": "e2e", "conclusion": "FAILURE", "detailsUrl": "https://github.com/me/api/actions/runs/5/job/52"},
            {"context": "deploy", "state": "PENDING"}, {"name": "docs", "conclusion": "SKIPPED"}],
        "comments": [{"id": "c1", "author": {"login": "bob"}, "body": "Later", "createdAt": "2026-01-02T00:00:00Z"}],
        "reviews": [{"id": "r1", "author": {"login": "eve"}, "body": "First", "state": "COMMENTED", "submittedAt": "2026-01-01T00:00:00Z"}, {"id": "r2", "body": "", "state": "COMMENTED"}],
        "files": [{"path": "README.md", "additions": 1, "deletions": 0}, {"path": "src/a.rs", "additions": 1, "deletions": 0}],
    });
    item.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    item.to_string()
}

const THREADS: &str = r#"{"data":{"repository":{"pullRequest":{"reviewThreads":{"nodes":[
    {"id":"T1","isResolved":false,"path":"src/a.rs","line":3,"comments":{"nodes":[{"id":"x","author":{"login":"eve"},"body":"Why?","createdAt":"2026-01-01T00:00:00Z"}]}},
    {"id":"T2","isResolved":true,"path":"src/a.rs","line":1,"comments":{"nodes":[]}}]},"files":{"nodes":[]}}}}}"#;

#[test]
fn the_tools_have_t3_codes_names_and_say_what_they_change() {
    let all = tools();
    let names: Vec<&str> = all.iter().map(|tool| tool["name"].as_str().unwrap()).collect();
    assert_eq!(
        names,
        [
            "link_pull_request",
            "link_pull_requests",
            "unlink_pull_request",
            "unlink_pull_requests",
            "list_thread_pull_requests",
            "write_pull_request_guides",
            "read_pull_request_guide",
            "pull_request_read",
            "pull_request_list",
            "pull_request_create",
            "pull_request_update",
            "pull_request_respond",
            "pull_request_review",
            "pull_request_merge",
            "ci_logs",
            "ci_rerun"
        ]
    );
    let hinted = |hint: &str| all.iter().filter(|tool| tool["annotations"][hint] == true).map(|tool| tool["name"].as_str().unwrap()).collect::<Vec<_>>();
    assert_eq!(hinted("readOnlyHint"), ["list_thread_pull_requests", "read_pull_request_guide", "pull_request_read", "pull_request_list", "ci_logs"]);
    assert_eq!(hinted("destructiveHint"), ["unlink_pull_request", "unlink_pull_requests", "pull_request_merge"]);
}

#[test]
fn a_read_gives_counts_and_only_the_sections_asked_for() {
    let lab = Lab::new();
    lab.fake("gh", &[("pr view 7", &detail(json!({})), 0), ("api graphql", THREADS, 0), ("pr diff 7", "diff --git a/a b/a\n", 0)]);
    let desk = desk(&lab);
    let read = |input: Value| desk.call("pull_request_read", input);
    let plain = read(json!({"number": 7})).unwrap();
    assert_eq!(plain["checks"], json!({"passed": 1, "skipped": 1, "neutral": 0, "pending": 1, "failed": ["test", "e2e"]}));
    assert_eq!((&plain["headSha"], &plain["mergeability"], &plain["unresolvedThreads"], &plain["repository"]), (&json!("oid7"), &json!("mergeable"), &json!(1), &json!("me/api")));
    for part in ["body", "checkRuns", "conversation", "diff", "artifacts"] {
        assert!(plain.get(part).is_none(), "{part}");
    }
    let whole = read(json!({"number": 7, "include": ["body", "checks", "threads", "comments", "diff", "artifacts"]})).unwrap();
    assert_eq!(whole["checkRuns"][3], json!({"name": "deploy", "status": "pending", "description": null, "url": null}));
    let talk = &whole["conversation"];
    assert_eq!(talk["reviewThreads"].as_array().unwrap().len(), 1, "the resolved one is left out");
    assert_eq!(talk["comments"].as_array().unwrap().iter().map(|said| said["id"].as_str().unwrap()).collect::<Vec<_>>(), ["r1", "c1"], "oldest first, no empty review");
    assert_eq!(whole["diff"], json!({"patch": "diff --git a/a b/a\n", "truncated": false, "nextCursor": null}));
    assert_eq!(whole["artifacts"]["items"].as_array().unwrap().len(), 1);
    let resolved = read(json!({"number": 7, "include": ["threads"], "includeResolved": true})).unwrap();
    assert_eq!(resolved["conversation"]["reviewThreads"].as_array().unwrap().len(), 2);
    assert!(read(json!({"number": 7, "repository": "me/other"})).unwrap_err().contains("this thread's repository"));
    assert!(read(json!({"number": 7, "dir": "/"})).unwrap_err().contains("Invalid input"));
}

#[test]
fn a_long_diff_comes_in_pages_of_one_head() {
    let lab = Lab::new();
    let patch: String = (0..9000).map(|line| format!("+żółw {line}\n")).collect();
    lab.fake("gh", &[("pr view 7", &detail(json!({})), 0), ("api graphql", "{}", 0), ("pr diff 7", &patch, 0)]);
    let desk = desk(&lab);
    let (mut whole, mut cursor) = (String::new(), Value::Null);
    for _ in 0..9 {
        let input = if cursor.is_null() { json!({"number": 7, "include": ["diff"]}) } else { json!({"number": 7, "cursor": cursor}) };
        let page = desk.call("pull_request_read", input).unwrap();
        let part = page["diff"]["patch"].as_str().unwrap();
        assert!(part.len() <= super::PAGE && part.ends_with('\n'));
        whole.push_str(part);
        cursor = page["diff"]["nextCursor"].clone();
        if cursor.is_null() {
            break;
        }
    }
    assert_eq!(whole, patch);
    for bad in ["diff:0:older", "diff:3:oid7x"] {
        assert!(desk.call("pull_request_read", json!({"number": 7, "cursor": bad})).unwrap_err().contains("changed since"));
    }
    assert!(desk.call("pull_request_read", json!({"number": 7, "cursor": "page 2"})).unwrap_err().contains("not from this tool"));
}

#[test]
fn a_merge_names_the_commit_that_was_read_and_refuses_another() {
    let lab = Lab::new();
    lab.fake("gh", &[("pr view 7", &detail(json!({})), 0), ("pr merge 7", "", 0)]);
    let desk = desk(&lab);
    let error = desk.call("pull_request_merge", json!({"number": 7, "expectedHeadSha": "older"})).unwrap_err();
    assert!(error.contains("moved from older to oid7") && error.contains("Nothing was merged."), "{error}");
    assert!(desk.call("pull_request_merge", json!({"number": 7})).unwrap_err().contains("expectedHeadSha"));
    assert!(!lab.calls("gh").iter().any(|call| call.starts_with("pr merge")));
    desk.call("pull_request_merge", json!({"number": 7, "expectedHeadSha": "oid7", "method": "squash"})).unwrap();
    assert!(lab.calls("gh").contains(&"pr merge 7 --squash --match-head-commit=oid7".to_string()), "{:?}", lab.calls("gh"));
}

#[test]
fn a_review_checks_its_head_and_carries_comments_on_several_lines() {
    let lab = Lab::new();
    lab.fake("gh", &[("pr view 7", &detail(json!({})), 0), ("api --method=POST repos/{owner}/{repo}/pulls/7/reviews", "{}", 0)]);
    let desk = desk(&lab);
    let review = |input: Value| desk.call("pull_request_review", input);
    assert!(review(json!({"number": 7, "verdict": "approve"})).unwrap_err().contains("expectedHeadSha"));
    assert!(review(json!({"number": 7, "verdict": "comment"})).unwrap_err().contains("body"));
    assert!(review(json!({"number": 7, "verdict": "approve", "expectedHeadSha": "older"})).unwrap_err().contains("No review was sent."));
    assert!(review(json!({"number": 7, "verdict": "comment", "comments": [{"path": "a", "line": 2, "startLine": 3, "body": "x"}]})).unwrap_err().contains("startLine"));
    assert!(lab.stdin("gh").is_empty());
    review(json!({"number": 7, "verdict": "approve", "expectedHeadSha": "oid7", "comments": [{"path": "src/a.rs", "line": 4, "startLine": 2, "side": "old", "body": "Why?"}]})).unwrap();
    let sent: Value = serde_json::from_str(&lab.stdin("gh")).unwrap();
    assert_eq!((&sent["event"], &sent["commit_id"]), (&json!("APPROVE"), &json!("oid7")));
    assert_eq!(sent["comments"][0], json!({"path": "src/a.rs", "line": 4, "side": "LEFT", "start_line": 2, "start_side": "LEFT", "body": "Why?"}));
}

#[test]
fn a_review_that_stops_halfway_tells_the_agent_not_to_post_it_all_again() {
    let lab = Lab::new();
    let patch = "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1 +1 @@\n-old\n+new\n";
    let mr = json!({"iid": 7, "state": "opened", "sha": "abc", "diff_refs": {"base_sha": "b", "head_sha": "abc", "start_sha": "s"}});
    let of = "api projects/:id/merge_requests/7";
    lab.fake("glab", &[(&format!("{of}/discussions --method"), "{}", 0), (&format!("{of}/notes --method"), "500 oops", 1), (of, &mr.to_string(), 0), ("mr diff 7", patch, 0)]);
    let mut desk = desk(&lab);
    (desk.reach.provider, desk.reach.repo) = (Provider::Gitlab, "gitlab.com/me/api".into());
    let error = desk.call("pull_request_review", json!({"number": 7, "verdict": "comment", "body": "See", "comments": [{"path": "a.rs", "line": 1, "body": "Why?"}]})).unwrap_err();
    assert!(error.contains("500 oops") && error.contains("1 of 2 parts") && error.contains("Send only what is missing"), "{error}");
    assert!(!error.contains("send it again"), "an agent has no draft that keeps the rest: {error}");
}

#[test]
fn a_reply_goes_only_to_a_thread_of_that_pull_request() {
    let lab = Lab::new();
    lab.fake("gh", &[("pr view 7", &detail(json!({})), 0), ("api graphql -F", THREADS, 0), ("api graphql -f", "{}", 0), ("pr diff 7", "", 0), ("pr comment 7 --body=Done", "", 0)]);
    let desk = desk(&lab);
    let respond = |input: Value| desk.call("pull_request_respond", input);
    assert!(respond(json!({"number": 7, "reviewThreadId": "elsewhere", "body": "Hi"})).unwrap_err().contains("no review thread"));
    assert!(respond(json!({"number": 7, "reviewThreadId": "T1"})).unwrap_err().contains("Pass a body"));
    assert!(respond(json!({"number": 7, "resolved": true})).unwrap_err().contains("reviewThreadId"));
    assert!(!lab.calls("gh").iter().any(|call| call.contains("mutation")));
    let both = respond(json!({"number": 7, "reviewThreadId": "T1", "body": "Fixed", "resolved": true})).unwrap();
    assert_eq!((&both["replied"], &both["resolved"]), (&json!(true), &json!(true)));
    assert_eq!(lab.calls("gh").iter().filter(|call| call.contains("mutation")).count(), 2);
    assert_eq!(respond(json!({"number": 7, "body": "Done"})).unwrap()["resolved"], Value::Null);
}

#[test]
fn an_update_does_each_change_and_says_what_was_done_when_one_fails() {
    let lab = Lab::new();
    lab.fake("gh", &[("pr edit 7 --title=New", "", 0), ("pr edit 7 --add-label=bug", "", 0), ("pr edit 7 --add-reviewer=me/core", "no such team", 1)]);
    let desk = desk(&lab);
    assert!(desk.call("pull_request_update", json!({"number": 7})).unwrap_err().contains("Nothing to change"));
    assert_eq!(desk.call("pull_request_update", json!({"number": 7, "title": "New", "addLabels": ["bug"]})).unwrap()["url"], "https://github.com/me/api/pull/7");
    let error = desk.call("pull_request_update", json!({"number": 7, "title": "New", "requestReviewers": ["me/core"]})).unwrap_err();
    assert!(error.contains("no such team") && error.contains("Already done: Renamed."), "{error}");
}

#[test]
fn failing_jobs_of_one_run_start_again_once_and_a_log_is_its_tail() {
    let lab = Lab::new();
    let log: String = (1..=300).map(|line| format!("line {line}\n")).collect();
    lab.fake(
        "gh",
        &[("pr view 7", &detail(json!({})), 0), ("run rerun", "", 0), ("run view --job=51 --log-failed", &log, 0), ("run view --job=50 --log", "ok\n", 0), ("run view --job=52", "gone", 1)],
    );
    let desk = desk(&lab);
    let again = desk.call("ci_rerun", json!({"number": 7})).unwrap();
    assert_eq!(again["checks"], json!([{"name": "test", "rerun": true, "detail": null}, {"name": "e2e", "rerun": true, "detail": null}]));
    assert_eq!(lab.calls("gh").iter().filter(|call| call.starts_with("run rerun")).collect::<Vec<_>>(), ["run rerun 5 --failed"]);
    desk.call("ci_rerun", json!({"number": 7, "check": "test"})).unwrap();
    assert_eq!(lab.calls("gh").last().unwrap(), "run rerun --job=51");
    let logs = desk.call("ci_logs", json!({"number": 7, "tailLines": 2})).unwrap();
    assert_eq!((&logs["checks"][0]["log"], &logs["checks"][0]["truncated"]), (&json!("line 299\nline 300"), &json!(true)));
    assert!(logs["checks"][1]["detail"].as_str().unwrap().contains("gone"));
    assert_eq!(desk.call("ci_logs", json!({"number": 7, "check": "build"})).unwrap()["checks"][0]["log"], "ok");
    assert!(desk.call("ci_logs", json!({"number": 7, "check": "deploy"})).unwrap()["checks"][0]["detail"].as_str().unwrap().contains("GitHub Actions"));
    assert_eq!(desk.call("ci_logs", json!({"number": 7, "check": "Build"})).unwrap()["checks"][0]["name"], "build", "a check is named in any case");
    assert!(desk.call("ci_logs", json!({"number": 7, "check": "nope"})).unwrap_err().contains("Its checks: build, test"));
    assert_eq!(last_lines("a\nb", 5, PAGE), ("a\nb".to_string(), false));
}

#[test]
fn a_list_is_sorted_by_change_and_pages() {
    let lab = Lab::new();
    let row = |number: u64| json!({"number": number, "title": "x", "state": "OPEN", "reviewDecision": "CHANGES_REQUESTED", "statusCheckRollup": [{"name": "a", "conclusion": "FAILURE"}]});
    lab.fake("gh", &[("pr list", &json!([row(1), row(2), row(3)]).to_string(), 0)]);
    let desk = desk(&lab);
    let first = desk.call("pull_request_list", json!({"limit": 2, "involvement": "reviewing"})).unwrap();
    assert!(lab.calls("gh")[0].contains("--limit 3") && lab.calls("gh")[0].ends_with("--search=review-requested:@me sort:updated-desc"), "{:?}", lab.calls("gh"));
    assert_eq!((&first["pullRequests"][0]["reviewDecision"], &first["pullRequests"][0]["checksState"], &first["truncated"]), (&json!("changes-requested"), &json!("failing"), &json!(true)));
    let next = desk.call("pull_request_list", json!({"limit": 2, "cursor": first["nextCursor"]})).unwrap();
    assert_eq!((next["pullRequests"][0]["number"].as_u64(), &next["nextCursor"]), (Some(3), &Value::Null));
}

/// A branch with one commit to push, and a hook that leaves a mark.
fn branch(lab: &Lab) {
    lab.init();
    lab.origin();
    lab.git(&["switch", "--quiet", "-c", "topic"]);
    lab.git(&["commit", "--quiet", "--allow-empty", "--message=second"]);
    hook(lab, "echo first >> ran.txt");
    lab.git(&["config", "hook.audit.command", "check it"]);
    lab.git(&["config", "hook.x.command.command", "check more"]);
    lab.fake("gh", &[("pr list", "[]", 0), ("pr create", "https://github.com/me/api/pull/9\n", 0), ("pr edit 9 --add-label=bug", "", 0)]);
}

fn hook(lab: &Lab, line: &str) {
    let path = lab.repo.join(".git/hooks/pre-push");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, format!("#!/bin/sh\n{line}\n")).unwrap();
    std::fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
}

fn create(lab: &Lab, full: bool, ask: impl Fn(Value) -> Reply) -> Result<Value, String> {
    desk(lab).create(parse(json!({"title": "Add", "body": "", "labels": ["bug"]})).unwrap(), full, ask, |_, _| {})
}

#[test]
fn below_full_access_a_push_with_hooks_waits_for_a_yes() {
    let lab = Lab::new();
    branch(&lab);
    for (reply, says) in [(Reply::Declined, HOOKS_DECLINED), (Reply::Unanswered, HOOKS_UNANSWERED)] {
        assert_eq!(create(&lab, false, |_| reply).unwrap_err(), says);
    }
    assert!(!lab.repo.join("ran.txt").exists() && lab.git(&["branch", "-r", "--list", "origin/topic"]).is_empty());
    assert!(lab.calls("gh").is_empty());
    let shown = RefCell::new(Vec::new());
    let opened = create(&lab, false, |hooks| {
        shown.borrow_mut().push(hooks);
        Reply::Allowed
    })
    .unwrap();
    assert_eq!(*shown.borrow(), [json!({"branch": "topic", "files": [".git/hooks/pre-push"], "commands": [{"name": "audit", "command": "check it"}, {"name": "x.command", "command": "check more"}]})]);
    assert_eq!((&opened["number"], &opened["created"], &opened["headBranch"]), (&json!(9), &json!(true), &json!("topic")));
    assert_eq!(std::fs::read_to_string(lab.repo.join("ran.txt")).unwrap(), "first\n");
}

/// Git runs this one for every ref it moves, the remote's as well, so declining has to come before any of them.
#[test]
fn a_reference_transaction_hook_is_named_too_and_runs_only_after_a_yes() {
    for (reply, runs) in [(Reply::Unavailable, false), (Reply::Allowed, true)] {
        let lab = Lab::new();
        branch(&lab);
        let (hook, ran) = (lab.repo.join(".git/hooks/reference-transaction"), lab.root.join("moved.txt"));
        std::fs::write(&hook, format!("#!/bin/sh\necho moved >> '{}'\n", ran.display())).unwrap();
        std::fs::set_permissions(hook, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let shown = RefCell::new(Value::Null);
        let declined = create(&lab, false, |hooks| {
            *shown.borrow_mut() = hooks["files"].clone();
            Reply::Declined
        });
        assert_eq!(declined.unwrap_err(), HOOKS_DECLINED);
        assert_eq!(*shown.borrow(), json!([".git/hooks/pre-push", ".git/hooks/reference-transaction"]));
        assert!(!ran.exists() && lab.calls("gh").is_empty());
        assert_eq!(create(&lab, false, |_| reply).unwrap()["created"], json!(true));
        assert_eq!(ran.exists(), runs);
    }
}

#[test]
fn where_nobody_can_be_asked_the_push_runs_no_hook_and_says_so() {
    let lab = Lab::new();
    branch(&lab);
    lab.git(&["config", "hook.audit.command", "echo configured >> ran.txt"]);
    lab.git(&["config", "hook.audit.event", "pre-push"]);
    // This hook's own name ends as its key does.
    lab.git(&["config", "hook.x.command.command", "echo named >> ran.txt"]);
    lab.git(&["config", "hook.x.command.event", "pre-push"]);
    let opened = create(&lab, false, |_| Reply::Unavailable).unwrap();
    assert_eq!((&opened["created"], &opened["note"]), (&json!(true), &json!(HOOKS_SKIPPED)));
    assert!(!lab.repo.join("ran.txt").exists() && lab.git(&["branch", "-r", "--list", "origin/topic"]).contains("topic"));
    assert_eq!(lab.git(&["config", "--get", "hook.audit.command"]).trim(), "echo configured >> ran.txt", "off for that push alone");

    // `git -c` cannot name this one, so it could not be kept from running.
    let lab = Lab::new();
    branch(&lab);
    lab.git(&["config", "hook.a=b.command", "echo configured >> ran.txt"]);
    lab.git(&["config", "hook.a=b.event", "pre-push"]);
    assert!(create(&lab, false, |_| Reply::Unavailable).unwrap_err().contains("Nothing was pushed"));
    assert!(!lab.repo.join("ran.txt").exists() && lab.git(&["branch", "-r", "--list", "origin/topic"]).is_empty());
}

#[test]
fn hooks_edited_while_the_person_reads_are_asked_about_again_and_not_for_ever() {
    let lab = Lab::new();
    branch(&lab);
    let asked = Cell::new(0);
    create(&lab, false, |_| {
        asked.set(asked.get() + 1);
        if asked.get() == 1 {
            hook(&lab, "echo second >> ran.txt");
        }
        Reply::Allowed
    })
    .unwrap();
    assert_eq!((asked.get(), std::fs::read_to_string(lab.repo.join("ran.txt")).unwrap()), (2, "second\n".to_string()));

    let lab = Lab::new();
    branch(&lab);
    let asked = Cell::new(0);
    let error = create(&lab, false, |_| {
        asked.set(asked.get() + 1);
        hook(&lab, &format!("echo {} >> ran.txt", asked.get()));
        Reply::Allowed
    })
    .unwrap_err();
    assert_eq!((asked.get(), error.as_str()), (3, HOOKS_CHANGING));
    assert!(!lab.repo.join("ran.txt").exists());
}

#[test]
fn full_access_asks_nothing_and_an_open_pull_request_is_returned() {
    let lab = Lab::new();
    branch(&lab);
    let never = |_: Value| -> Reply { panic!("full access does not ask") };
    create(&lab, true, never).unwrap();
    lab.fake(
        "gh",
        &[("pr list", r#"[{"number": 4, "state": "OPEN", "url": "https://github.com/me/api/pull/4", "headRefName": "topic", "isCrossRepository": false}]"#, 0), ("pr edit 4", "refused", 1)],
    );
    let found = create(&lab, true, never).unwrap();
    assert_eq!((&found["number"], &found["created"]), (&json!(4), &json!(false)));
    assert!(found["note"].as_str().unwrap().contains("1 of its labels"));
    assert!(!lab.calls("gh").last().unwrap().starts_with("pr create"));
}

#[test]
fn another_worktrees_branch_is_pushed_from_that_worktree() {
    let lab = Lab::new();
    branch(&lab);
    lab.git(&["switch", "--quiet", "main"]);
    let other = lab.root.join("other");
    lab.git(&["worktree", "add", "--quiet", &other.to_string_lossy(), "topic"]);
    let open = |head: &str| desk(&lab).create(parse(json!({"title": "Add", "body": "", "head": head})).unwrap(), true, |_| Reply::Declined, |_, _| {});
    assert!(open("missing").unwrap_err().contains("No worktree"));
    assert_eq!(open("topic").unwrap()["headBranch"], "topic");
    assert!(other.join("ran.txt").exists() && !lab.repo.join("ran.txt").exists());
    assert!(create(&lab, true, |_| Reply::Allowed).unwrap_err().contains("the default branch"));
}

#[test]
fn a_pull_request_of_every_host_has_its_page() {
    use crate::forge::WatchTarget;
    let at = |provider: Provider, repo: &str, input: Value| parse::<WatchTarget>(input).unwrap().resolve("t", repo, provider);
    for (provider, repo, url) in [
        (Provider::Bitbucket, "bitbucket.org/me/api", "https://bitbucket.org/me/api/pull-requests/7"),
        (Provider::AzureDevops, "dev.azure.com/org/my project/my api", "https://dev.azure.com/org/my%20project/_git/my%20api/pullrequest/7"),
        (Provider::AzureDevops, "ssh.dev.azure.com/org/p/api", "https://dev.azure.com/org/p/_git/api/pullrequest/7"),
        (Provider::AzureDevops, "org.visualstudio.com/defaultcollection/p/api", "https://org.visualstudio.com/p/_git/api/pullrequest/7"),
        (Provider::AzureDevops, "vs-ssh.visualstudio.com/org/p/api", "https://org.visualstudio.com/p/_git/api/pullrequest/7"),
    ] {
        assert_eq!(at(provider, repo, json!({"number": 7})).unwrap(), (7, url.to_string()));
        assert_eq!(at(provider, repo, json!({"url": url.replace("/api", "/API")})).unwrap().0, 7);
        assert!(at(provider, repo, json!({"url": url.replace("/api", "/other").replace("%20api", "%20other")})).is_err());
    }
    assert!(at(Provider::AzureDevops, "dev.azure.com/org", json!({"number": 7})).unwrap_err().contains("names no Azure DevOps repository"));
}

/// A desk on `provider`, with a saved sign-in where it needs one.
fn desk_on(lab: &Lab, provider: Provider, repo: &str) -> Desk {
    let mut settings = ForgeSettings::default();
    if provider == Provider::Bitbucket {
        lab.fake("security", &[("find-generic-password -s bb -w", "secret\n", 0)]);
        settings.hosts.push(crate::forge::settings::ForgeHostSetting { host: "bitbucket.org".into(), provider, token: "keychain:bb".into(), ..Default::default() });
    }
    Desk { place: Place { dir: lab.repo.clone(), root: lab.root.clone() }, reach: Reach { cli: lab.cli(), provider, settings, repo: repo.into() } }
}

#[test]
fn a_change_on_azure_answers_with_its_page() {
    let lab = Lab::new();
    lab.fake("az", &[("repos pr update --detect true --id 7", "{}", 0)]);
    let desk = desk_on(&lab, Provider::AzureDevops, "dev.azure.com/org/p/api");
    let done = desk.call("pull_request_update", json!({"number": 7, "title": "New"})).unwrap();
    assert_eq!(done["url"], "https://dev.azure.com/org/p/_git/api/pullrequest/7");
    let calls = lab.calls("az").len();
    for tool in ["ci_logs", "ci_rerun"] {
        assert_eq!(desk.call(tool, json!({"number": 7})).unwrap_err(), "Agent cannot read or rerun Azure DevOps checks. Open the check's page.");
    }
    assert_eq!(lab.calls("az").len(), calls, "nothing was asked of the host");
}

#[test]
fn a_gitlab_job_shows_its_log_and_starts_again() {
    let lab = Lab::new();
    let request = json!({"iid": 7, "title": "x", "state": "opened", "head_pipeline": {"id": 5, "project_id": 42, "status": "failed", "web_url": "https://gitlab.com/me/api/-/pipelines/5"}});
    let job = |id: u64, name: &str, status: &str, allowed: bool| json!({"id": id, "name": name, "stage": "test", "status": status, "allow_failure": allowed, "web_url": format!("https://gitlab.com/me/api/-/jobs/{id}")});
    let jobs = json!([job(1, "unit", "failed", false), job(2, "lint", "success", false), job(3, "flaky", "failed", true)]);
    let bridges = json!([{"id": 4, "name": "deploy", "stage": "ship", "status": "success", "downstream_pipeline": {"status": "failed", "web_url": "https://gitlab.com/me/ship/-/pipelines/9"}}]);
    lab.fake(
        "glab",
        &[
            ("api projects/42/pipelines/5/jobs?per_page=100&page=1", &jobs.to_string(), 0),
            ("api projects/42/pipelines/5/bridges?per_page=100&page=1", &bridges.to_string(), 0),
            ("api projects/42/jobs/1/trace", "one\ntwo\nassertion failed\n", 0),
            ("api projects/42/jobs/2/trace", "", 0),
            ("api projects/42/jobs/1/retry --method POST", "{}", 0),
            ("api projects/42/jobs/2/retry --method POST", "403 Forbidden", 1),
            ("api projects/:id/merge_requests/7", &request.to_string(), 0),
        ],
    );
    let desk = desk_on(&lab, Provider::Gitlab, "gitlab.com/me/api");
    let logs = desk.call("ci_logs", json!({"number": 7, "tailLines": 2})).unwrap();
    let checks = logs["checks"].as_array().unwrap();
    assert_eq!(checks.iter().map(|check| check["name"].as_str().unwrap()).collect::<Vec<_>>(), ["test / unit", "ship / deploy"], "a failure GitLab allows is not one");
    assert_eq!((&checks[0]["log"], &checks[0]["truncated"], &checks[0]["url"]), (&json!("two\nassertion failed"), &json!(true), &json!("https://gitlab.com/me/api/-/jobs/1")));
    assert!(checks[1]["detail"].as_str().unwrap().contains("not a job of the merge request"));
    assert!(desk.call("ci_logs", json!({"number": 7, "check": "test / lint"})).unwrap()["checks"][0]["detail"].as_str().unwrap().contains("no log yet"));
    let again = desk.call("ci_rerun", json!({"number": 7})).unwrap();
    assert_eq!((&again["checks"][0]["rerun"], &again["checks"][1]["rerun"]), (&json!(true), &json!(false)));
    assert_eq!(lab.calls("glab").iter().filter(|call| call.contains("/retry")).count(), 1);
    let refused = desk.call("ci_rerun", json!({"number": 7, "check": "test / lint"})).unwrap();
    assert!(refused["checks"][0]["detail"].as_str().unwrap().contains("403 Forbidden") && refused["checks"][0]["rerun"] == false, "{refused}");
}

#[test]
fn a_bitbucket_pipeline_shows_its_failed_steps_and_runs_again_whole() {
    let lab = Lab::new();
    const API: &str = "https://api.bitbucket.org/2.0/repositories/me/api";
    let status = |key: &str, build: u32, commit: &str, state: &str| json!({"key": key, "state": state, "url": format!("https://bitbucket.org/me/api/addon/pipelines/home#!/results/{build}"), "commit": {"hash": commit}});
    let statuses = json!({"values": [status("build", 12, "abc", "FAILED"), status("build again", 12, "abc", "FAILED"), status("forged", 12, "def", "FAILED"), status("running", 13, "abc", "INPROGRESS"),
        {"key": "elsewhere", "state": "FAILED", "url": "https://bitbucket.org/you/api/pipelines/results/12", "commit": {"hash": "abc"}}]});
    let pipeline = |state: &str| {
        json!({"uuid": "{p}", "state": {"name": state}, "target": {"type": "pipeline_ref_target", "ref_type": "branch", "ref_name": "topic", "commit": {"hash": "abc"}, "selector": {"type": "branches", "pattern": "**"}}}).to_string()
    };
    let step = |uuid: &str, name: &str, result: &str| json!({"uuid": uuid, "name": name, "started_on": "2026-01-01T00:00:00Z", "state": {"result": {"name": result}}});
    let steps = json!({"values": [step("{1}", "Lint", "SUCCESSFUL"), step("{2}", "Test", "FAILED"), step("{3}", "Deploy", "NOT_RUN")]});
    let on = |path: &str| format!("GET {API}/{path}");
    lab.curl(&[
        (&on("pullrequests/7/statuses"), &statuses.to_string(), 0),
        (&on("pipelines/12"), &pipeline("COMPLETED"), 0),
        (&on("pipelines/13"), &pipeline("IN_PROGRESS"), 0),
        (&on("pipelines/%7Bp%7D/steps/%7B2%7D/log"), "one\ntwo\nassertion failed\n\n", 0),
        (&on("pipelines/%7Bp%7D/steps"), &steps.to_string(), 0),
        (&format!("POST {API}/pipelines/"), "{}", 0),
    ]);
    let desk = desk_on(&lab, Provider::Bitbucket, "bitbucket.org/me/api");
    let logs = desk.call("ci_logs", json!({"number": 7, "tailLines": 2})).unwrap();
    let checks = logs["checks"].as_array().unwrap();
    assert_eq!((checks.len(), &checks[0]["log"], &checks[0]["truncated"]), (4, &json!("Step: Test\ntwo\nassertion failed"), &json!(true)));
    assert!(checks[2]["detail"].as_str().unwrap().contains("built another commit"), "a status is its poster's word");
    assert!(checks[3]["detail"].as_str().unwrap().contains("Bitbucket Pipelines run of this repository"));
    let again = desk.call("ci_rerun", json!({"number": 7})).unwrap();
    assert_eq!(again["checks"].as_array().unwrap().iter().map(|check| check["rerun"] == true).collect::<Vec<_>>(), [true, true, false, false]);
    assert_eq!(
        lab.sent(),
        [json!({"target": {"type": "pipeline_ref_target", "ref_type": "branch", "ref_name": "topic", "commit": {"type": "commit", "hash": "abc"}}})],
        "two checks of one pipeline start it once"
    );
    assert!(desk.call("ci_rerun", json!({"number": 7, "check": "running"})).unwrap()["checks"][0]["detail"].as_str().unwrap().contains("has not finished"));
}

#[test]
fn whose_pull_requests_a_list_shows_is_asked_of_each_host() {
    let lab = Lab::new();
    lab.fake("glab", &[("api user", r#"{"username":"ann"}"#, 0), ("mr list", "[]", 0)]);
    let desk = desk_on(&lab, Provider::Gitlab, "gitlab.com/me/api");
    desk.call("pull_request_list", json!({"involvement": "reviewing"})).unwrap();
    assert!(lab.calls("glab").last().unwrap().ends_with("--reviewer=ann"), "{:?}", lab.calls("glab"));
    desk.call("pull_request_list", json!({"involvement": "authored"})).unwrap();
    assert!(lab.calls("glab").last().unwrap().ends_with("--author=ann"));
    lab.curl(&[
        ("GET https://api.bitbucket.org/2.0/user", r#"{"nickname":"ann"}"#, 0),
        ("GET https://api.bitbucket.org/2.0/repositories/me/api/pullrequests?", r#"{"values":[{"id":1,"reviewers":[{"nickname":"ann"}]},{"id":2,"reviewers":[],"author":{"nickname":"ann"}}]}"#, 0),
    ]);
    let desk = desk_on(&lab, Provider::Bitbucket, "bitbucket.org/me/api");
    for (involvement, number) in [("reviewing", 1), ("authored", 2)] {
        let listed = desk.call("pull_request_list", json!({"involvement": involvement})).unwrap();
        assert_eq!((listed["pullRequests"].as_array().unwrap().len(), &listed["pullRequests"][0]["number"]), (1, &json!(number)));
    }
    assert!(desk.call("pull_request_list", json!({"involvement": "mine"})).unwrap_err().contains("No involvement mine"));
}

#[test]
fn a_long_list_of_linked_pull_requests_comes_in_pages() {
    let lab = Lab::new();
    lab.fake("gh", &[("pr view", r#"{"state":"OPEN","title":"x"}"#, 0)]);
    let desk = desk(&lab);
    let meta = ade_core::store::SessionMeta { links: (1..=60).map(|number| ("pr".to_string(), number)).collect(), ..Default::default() };
    let page = |cursor: Value| desk.thread_list(&meta, &parse::<ThreadList>(json!({"cursor": cursor})).unwrap(), |_| false).unwrap();
    let first = page(Value::Null);
    let next = page(first["nextCursor"].clone());
    assert_eq!((first["pullRequests"].as_array().unwrap().len(), next["pullRequests"].as_array().unwrap().len()), (50, 10));
    assert_eq!((&next["pullRequests"][0]["number"], &next["nextCursor"]), (&json!(51), &Value::Null));
    assert!(desk.thread_list(&meta, &parse::<ThreadList>(json!({"cursor": "list:1:"})).unwrap(), |_| false).is_err());
}

#[test]
fn a_pull_request_opens_on_the_hosts_without_a_tool_for_it() {
    for provider in [Provider::Forgejo, Provider::Bitbucket, Provider::AzureDevops] {
        let lab = Lab::new();
        branch(&lab);
        lab.git(&["config", "--unset", "hook.audit.command"]);
        std::fs::remove_file(lab.repo.join(".git/hooks/pre-push")).unwrap();
        // The remote is read for its name and pushed to as the folder beside it.
        let (url, repo) = match provider {
            Provider::Forgejo => ("https://codeberg.org/me/api", "codeberg.org/me/api"),
            Provider::Bitbucket => ("https://bitbucket.org/me/api", "bitbucket.org/me/api"),
            _ => ("https://dev.azure.com/org/p/_git/api", "dev.azure.com/org/p/api"),
        };
        lab.git(&["push", "--quiet", "--set-upstream", "origin", "topic"]);
        lab.git(&["remote", "set-url", "origin", url]);
        lab.fake("gt", &[("api --host https://codeberg.org --method GET", "[]", 0), ("api --host https://codeberg.org --method POST", r#"{"number":9}"#, 0)]);
        lab.curl(&[
            ("GET https://api.bitbucket.org/2.0/repositories/me/api/pullrequests?", r#"{"values":[]}"#, 0),
            ("POST https://api.bitbucket.org/2.0/repositories/me/api/pullrequests", r#"{"links":{"html":{"href":"https://bitbucket.org/me/api/pull-requests/9"}}}"#, 0),
        ]);
        lab.fake("az", &[("repos pr list", "[]", 0), ("repos pr create", r#"{"pullRequestId":9}"#, 0), ("repos pr update --detect true --id 9 --description=@-", "{}", 0)]);
        let mut desk = desk_on(&lab, provider, repo);
        desk.reach.cli.vars = Some(vec![]);
        let made = desk.create(parse(json!({"title": "@Add", "body": "Why", "base": "main", "draft": true})).unwrap(), true, |_| Reply::Declined, |_, _| {}).unwrap();
        assert_eq!((&made["number"], &made["created"], &made["headBranch"]), (&json!(9), &json!(true), &json!("topic")), "{provider:?}");
        let sent = match provider {
            Provider::Forgejo => lab.stdin("gt"),
            Provider::Bitbucket => lab.sent()[0].to_string(),
            _ => format!("{}{}", lab.calls("az").join("\n"), lab.stdin("az")),
        };
        let expected: &[&str] = match provider {
            Provider::Forgejo => &[r#""title":"WIP: @Add""#, r#""head":"topic""#, r#""base":"main""#],
            Provider::Bitbucket => &[r#""title":"@Add""#, r#""draft":true"#, r#""description":"Why""#],
            _ => &["--source-branch=topic --target-branch=main --draft true --title=@-", "@AddWhy"],
        };
        assert!(expected.iter().all(|part| sent.contains(part)), "{provider:?} {sent}");
    }
}

#[test]
fn a_head_that_bitbucket_shortens_is_the_commit_the_agent_names_whole() {
    let lab = Lab::new();
    const PULL: &str = "https://api.bitbucket.org/2.0/repositories/me/api/pullrequests/7";
    let whole = "0d4e5f939f3a1b2c3d4e5f60718293a4b5c6d7e8";
    let pull = json!({"id": 7, "title": "Add", "state": "OPEN", "source": {"commit": {"hash": &whole[..12]}}}).to_string();
    let (get, approve, merge) = (format!("GET {PULL}"), format!("POST {PULL}/approve"), format!("POST {PULL}/merge"));
    lab.curl(&[(&get, &pull, 0), (&approve, "{}", 0), (&merge, r#"{"state":"MERGED"}"#, 0)]);
    let desk = desk_on(&lab, Provider::Bitbucket, "bitbucket.org/me/api");
    let written = || lab.calls("curl").into_iter().filter(|call| call.starts_with("POST")).collect::<Vec<_>>();
    let other = whole.replace('a', "b");
    assert!(desk.call("pull_request_merge", json!({"number": 7, "expectedHeadSha": other})).unwrap_err().contains("Nothing was merged."));
    assert!(written().is_empty());
    for head in [whole, &whole[..12]] {
        desk.call("pull_request_review", json!({"number": 7, "verdict": "approve", "expectedHeadSha": head})).unwrap();
        desk.call("pull_request_merge", json!({"number": 7, "expectedHeadSha": head})).unwrap();
    }
    assert_eq!(written(), [approve.clone(), merge.clone(), approve, merge]);
}
