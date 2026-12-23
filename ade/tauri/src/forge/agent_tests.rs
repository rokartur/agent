//! The agent's pull request tools against a throwaway repository and a fake `gh`.
use std::cell::{Cell, RefCell};

use serde_json::{Value, json};

use super::tests::Lab;
use super::{Desk, HOOKS_CHANGING, HOOKS_DECLINED, HOOKS_SKIPPED, HOOKS_UNANSWERED, last_lines, parse, tools};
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
    assert!(desk.call("ci_logs", json!({"number": 7, "check": "nope"})).unwrap_err().contains("Its checks: build, test"));
    assert_eq!(last_lines("a\nb", 5), ("a\nb".to_string(), false));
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
