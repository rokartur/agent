//! GitHub through the `gh` command line: pull requests, their checks, reviews and merge, and issues. Each call runs
//! `gh` once and hands back its JSON as `gh` printed it; the views read the fields they show.

use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};

use crate::workspace::{gh_command, run};

/// A read: a slow network fails the call instead of holding the view.
const READ_LIMIT: Duration = Duration::from_secs(20);
/// A merge, a review or a comment: `gh` may wait on GitHub's merge queue.
const WRITE_LIMIT: Duration = Duration::from_secs(120);

pub const LIST_FIELDS: &str = "number,title,author,headRefName,baseRefName,isDraft,reviewDecision,statusCheckRollup,mergeStateStatus,additions,deletions,updatedAt";
const DETAIL_FIELDS: &str =
    "number,title,body,url,author,state,isDraft,headRefName,baseRefName,reviewDecision,mergeStateStatus,mergeable,statusCheckRollup,reviews,comments,labels,reviewRequests,files,additions,deletions";
const STATE_FIELDS: &str = "number,url,headRefName,headRefOid,statusCheckRollup,reviews,state,mergeable";
const ISSUE_FIELDS: &str = "number,title,author,state,labels,updatedAt,comments";

/// Runs `gh` with `args` in `dir`; its stdout, or its stderr as the error.
pub fn gh(gh: &str, dir: &Path, args: &[&str], limit: Duration) -> Result<String, String> {
    let mut command = gh_command(gh, dir);
    command.args(args);
    let output = run(command, None, limit)?;
    if !output.status.success() {
        return Err(format!("gh {} failed: {}", args.iter().take(2).copied().collect::<Vec<_>>().join(" "), String::from_utf8_lossy(&output.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn read_json(program: &str, dir: &Path, args: &[&str]) -> Result<Value, String> {
    let text = gh(program, dir, args, READ_LIMIT)?;
    serde_json::from_str(&text).map_err(|error| format!("gh {} printed no JSON: {error}", args[..2].join(" ")))
}

/// The open pull requests of the repository of `dir`, newest first.
pub fn pull_requests(program: &str, dir: &Path) -> Result<Vec<Value>, String> {
    let listed = read_json(program, dir, &["pr", "list", "--state", "open", "--limit", "100", "--json", LIST_FIELDS])?;
    Ok(listed.as_array().cloned().unwrap_or_default())
}

/// Pull request `number`, with its review threads from GraphQL as `threads`: `gh pr view` has no field for them.
pub fn pull_request(program: &str, dir: &Path, number: u64) -> Result<Value, String> {
    let mut pr = read_json(program, dir, &["pr", "view", &number.to_string(), "--json", DETAIL_FIELDS])?;
    pr["threads"] = review_threads(program, dir, number).unwrap_or_default();
    Ok(pr)
}

const THREADS_QUERY: &str = "query($owner:String!,$repo:String!,$number:Int!){repository(owner:$owner,name:$repo){pullRequest(number:$number){reviewThreads(first:50){nodes{id isResolved path line comments(first:20){nodes{author{login} body}}}}}}}";

fn review_threads(program: &str, dir: &Path, number: u64) -> Result<Value, String> {
    let number = format!("number={number}");
    let query = format!("query={THREADS_QUERY}");
    let reply = read_json(program, dir, &["api", "graphql", "-F", "owner={owner}", "-F", "repo={repo}", "-F", &number, "-f", &query])?;
    Ok(reply["data"]["repository"]["pullRequest"]["reviewThreads"]["nodes"].clone())
}

/// What a watch reads each poll: the pull request open from `branch`, or from the branch checked out in `dir` when
/// empty, with its head, checks, reviews and state.
pub fn pull_request_state(program: &str, dir: &Path, branch: &str) -> Result<Value, String> {
    let mut args = vec!["pr", "view"];
    if !branch.is_empty() {
        args.push(branch);
    }
    args.extend(["--json", STATE_FIELDS]);
    read_json(program, dir, &args)
}

pub fn diff(program: &str, dir: &Path, number: u64) -> Result<String, String> {
    gh(program, dir, &["pr", "diff", &number.to_string()], READ_LIMIT)
}

/// `gh pr merge` with `method` (`squash`, `merge` or `rebase`); with `auto`, once the requirements pass.
pub fn merge(program: &str, dir: &Path, number: u64, method: &str, auto: bool) -> Result<(), String> {
    let (number, method) = (number.to_string(), format!("--{method}"));
    let mut args = vec!["pr", "merge", &number, &method];
    if auto {
        args.push("--auto");
    }
    gh(program, dir, &args, WRITE_LIMIT).map(drop)
}

pub fn update_branch(program: &str, dir: &Path, number: u64) -> Result<(), String> {
    gh(program, dir, &["pr", "update-branch", &number.to_string()], WRITE_LIMIT).map(drop)
}

/// `kind` is `pr` or `issue`. The body goes as `--body=`, so text that starts with `-` stays text.
pub fn comment(program: &str, dir: &Path, kind: &str, number: u64, body: &str) -> Result<(), String> {
    gh(program, dir, &[kind, "comment", &number.to_string(), &format!("--body={body}")], WRITE_LIMIT).map(drop)
}

/// `verdict` is `approve`, `request-changes` or `comment`.
pub fn review(program: &str, dir: &Path, number: u64, verdict: &str, body: &str) -> Result<(), String> {
    gh(program, dir, &["pr", "review", &number.to_string(), &format!("--{verdict}"), &format!("--body={body}")], WRITE_LIMIT).map(drop)
}

/// `gh pr edit` with one `--flag=value`: `title`, `add-reviewer` or `add-label`.
pub fn edit(program: &str, dir: &Path, number: u64, flag: &str, value: &str) -> Result<(), String> {
    gh(program, dir, &["pr", "edit", &number.to_string(), &format!("--{flag}={value}")], WRITE_LIMIT).map(drop)
}

/// Adds `content` (`+1`, `heart`, ...) to a comment, by the comment's GraphQL id as `gh pr view` lists it.
pub fn react(program: &str, dir: &Path, comment: &str, content: &str) -> Result<(), String> {
    let query = format!("query=mutation{{addReaction(input:{{subjectId:{},content:{}}}){{reaction{{content}}}}}}", json!(comment), reaction_enum(content));
    gh(program, dir, &["api", "graphql", "-f", &query], WRITE_LIMIT).map(drop)
}

fn reaction_enum(content: &str) -> &'static str {
    match content {
        "-1" => "THUMBS_DOWN",
        "laugh" => "LAUGH",
        "hooray" => "HOORAY",
        "confused" => "CONFUSED",
        "heart" => "HEART",
        "rocket" => "ROCKET",
        "eyes" => "EYES",
        _ => "THUMBS_UP",
    }
}

pub fn resolve_thread(program: &str, dir: &Path, thread: &str) -> Result<(), String> {
    let query = format!("query=mutation{{resolveReviewThread(input:{{threadId:{}}}){{thread{{isResolved}}}}}}", json!(thread));
    gh(program, dir, &["api", "graphql", "-f", &query], WRITE_LIMIT).map(drop)
}

pub fn issues(program: &str, dir: &Path) -> Result<Vec<Value>, String> {
    let listed = read_json(program, dir, &["issue", "list", "--state", "open", "--limit", "100", "--json", "number,title,author,labels,updatedAt"])?;
    Ok(listed.as_array().cloned().unwrap_or_default())
}

pub fn issue(program: &str, dir: &Path, number: u64) -> Result<Value, String> {
    read_json(program, dir, &["issue", "view", &number.to_string(), "--json", &format!("{ISSUE_FIELDS},body,url")])
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Passed,
    Failed,
    Running,
}

/// One entry of `statusCheckRollup`: check runs carry a `conclusion`, commit statuses a `state`.
pub fn outcome(check: &Value) -> Outcome {
    let outcome = check["conclusion"].as_str().filter(|conclusion| !conclusion.is_empty()).or(check["state"].as_str()).unwrap_or("");
    match outcome {
        "SUCCESS" | "NEUTRAL" | "SKIPPED" => Outcome::Passed,
        "FAILURE" | "ERROR" | "CANCELLED" | "TIMED_OUT" | "ACTION_REQUIRED" | "STARTUP_FAILURE" => Outcome::Failed,
        _ => Outcome::Running,
    }
}

/// A check's name: a check run's `name`, a commit status's `context`.
pub fn check_name(check: &Value) -> &str {
    check["name"].as_str().or(check["context"].as_str()).unwrap_or("check")
}

/// A check's page: a check run's `detailsUrl`, a commit status's `targetUrl`.
pub fn check_url(check: &Value) -> &str {
    let url = check["detailsUrl"].as_str().or(check["targetUrl"].as_str()).unwrap_or("");
    if is_web(url) { url } else { "" }
}

/// Whether a link someone else wrote opens: whoever posts a status or writes a pull request picks its links, and a
/// custom scheme or a file URL opened on a click can run code.
pub fn is_web(url: &str) -> bool {
    ["https://", "http://", "mailto:"].iter().any(|scheme| url.starts_with(scheme))
}

/// The checks of a rollup that are still running, passed and failed.
pub fn tally(rollup: &Value) -> (usize, usize, usize) {
    let (mut running, mut passed, mut failed) = (0, 0, 0);
    for check in rollup.as_array().into_iter().flatten() {
        match outcome(check) {
            Outcome::Running => running += 1,
            Outcome::Passed => passed += 1,
            Outcome::Failed => failed += 1,
        }
    }
    (running, passed, failed)
}

/// Why the merge button would fail, from `mergeStateStatus`, `reviewDecision` and the checks; None when it can merge.
pub fn blocked_reason(pr: &Value) -> Option<String> {
    if pr["isDraft"] == true {
        return Some("The pull request is a draft.".into());
    }
    let (running, _, failed) = tally(&pr["statusCheckRollup"]);
    match pr["mergeStateStatus"].as_str().unwrap_or("") {
        "CLEAN" | "HAS_HOOKS" | "UNSTABLE" => None,
        "DIRTY" => Some(format!("It conflicts with {}; update the branch or resolve the conflicts.", pr["baseRefName"].as_str().unwrap_or("the base branch"))),
        "BEHIND" => Some(format!("The branch is behind {}; update the branch.", pr["baseRefName"].as_str().unwrap_or("the base branch"))),
        "DRAFT" => Some("The pull request is a draft.".into()),
        _ if failed > 0 => Some(format!("{failed} required check{} failed.", if failed == 1 { "" } else { "s" })),
        _ if pr["reviewDecision"] == "CHANGES_REQUESTED" => Some("A reviewer requested changes.".into()),
        _ if pr["reviewDecision"] == "REVIEW_REQUIRED" => Some("It needs an approving review.".into()),
        _ if running > 0 => Some(format!("{running} check{} still running.", if running == 1 { " is" } else { "s are" })),
        "BLOCKED" => Some("A branch protection rule blocks the merge.".into()),
        _ => Some("The host is still working out whether it can merge.".into()),
    }
}

/// The changed files by kind, each with its file count, additions and deletions, in a fixed order.
pub fn breakdown(files: &Value) -> Vec<(&'static str, usize, u64, u64)> {
    let mut kinds: Vec<(&'static str, usize, u64, u64)> = ["Code", "Tests", "Docs", "Config"].into_iter().map(|kind| (kind, 0, 0, 0)).collect();
    for file in files.as_array().into_iter().flatten() {
        let at = match file_kind(file["path"].as_str().unwrap_or("")) {
            "Tests" => 1,
            "Docs" => 2,
            "Config" => 3,
            _ => 0,
        };
        kinds[at].1 += 1;
        kinds[at].2 += file["additions"].as_u64().unwrap_or(0);
        kinds[at].3 += file["deletions"].as_u64().unwrap_or(0);
    }
    kinds.retain(|kind| kind.1 > 0);
    kinds
}

fn file_kind(path: &str) -> &'static str {
    let name = path.rsplit('/').next().unwrap_or(path);
    let extension = name.rsplit_once('.').map_or("", |(_, extension)| extension);
    if path.split('/').any(|part| matches!(part, "test" | "tests" | "__tests__" | "spec")) || name.contains(".test.") || name.contains(".spec.") || name.ends_with("_test.go") {
        "Tests"
    } else if matches!(extension, "md" | "mdx" | "txt" | "rst") || path.starts_with("docs/") {
        "Docs"
    } else if matches!(extension, "json" | "toml" | "yaml" | "yml" | "lock" | "ini" | "cfg") || name.starts_with('.') {
        "Config"
    } else {
        "Code"
    }
}

/// The stack `number` sits in, bottom first: each layer's base branch is the head of the layer under it. A pull
/// request alone is a stack of one.
pub fn stack(prs: &[Value], number: u64) -> Vec<u64> {
    let by_number = |n: u64| prs.iter().find(|pr| pr["number"].as_u64() == Some(n));
    let by_head = |head: &str| prs.iter().find(|pr| pr["headRefName"].as_str() == Some(head));
    let by_base = |base: &str| prs.iter().find(|pr| pr["baseRefName"].as_str() == Some(base));
    let Some(mut bottom) = by_number(number) else { return vec![number] };
    let mut seen = vec![number];
    while let Some(under) = by_head(bottom["baseRefName"].as_str().unwrap_or("")).filter(|pr| !seen.contains(&pr["number"].as_u64().unwrap_or(0))) {
        seen.push(under["number"].as_u64().unwrap_or(0));
        bottom = under;
    }
    let mut layers = vec![bottom["number"].as_u64().unwrap_or(0)];
    let mut top = bottom;
    while let Some(over) = by_base(top["headRefName"].as_str().unwrap_or("")).filter(|pr| !layers.contains(&pr["number"].as_u64().unwrap_or(0))) {
        layers.push(over["number"].as_u64().unwrap_or(0));
        top = over;
    }
    layers
}

/// One stop of the guide: a line of a file in the new version, and what to look at there.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Stop {
    pub path: String,
    pub line: usize,
    pub note: String,
}

/// The guide's stops from the side turn's reply: each line `path:line: note`, maybe in a list or backticks; other
/// lines are left out.
pub fn stops(reply: &str) -> Vec<Stop> {
    let mut stops = Vec::new();
    for line in reply.lines() {
        let mut line = line.trim().trim_start_matches(['-', '*']).trim();
        if let Some((marker, rest)) = line.split_once(". ")
            && marker.chars().all(|c| c.is_ascii_digit())
        {
            line = rest;
        }
        let line = line.replace('`', "");
        let mut parts = line.splitn(3, ':');
        let (Some(path), Some(number), note) = (parts.next(), parts.next(), parts.next()) else { continue };
        let Ok(number) = number.trim().parse::<usize>() else { continue };
        stops.push(Stop { path: path.trim().to_string(), line: number, note: note.unwrap_or("").trim().to_string() });
    }
    stops
}

/// A fake `gh` the window's tests use too.
#[cfg(any(test, feature = "test-support"))]
pub mod test_support {
    use super::*;

    /// A `gh` that answers each command from `answers`, (the start of its arguments, its stdout), first match wins, and
    /// appends each call's arguments to `gh.log` beside it.
    pub fn fake_gh(dir: &Path, answers: &[(&str, &str)]) -> std::path::PathBuf {
        std::fs::create_dir_all(dir).unwrap();
        let mut script = format!("#!/bin/sh\necho \"$*\" >> '{}'\n", dir.join("gh.log").display());
        for (args, reply) in answers {
            let file = dir.join(format!("answer-{}", script.len()));
            std::fs::write(&file, reply).unwrap();
            script.push_str(&format!("case \"$*\" in '{args}'*) cat '{}'; exit 0;; esac\n", file.display()));
        }
        script.push_str("echo \"no answer for $*\" >&2; exit 1\n");
        let gh = dir.join("gh");
        std::fs::write(&gh, script).unwrap();
        #[cfg(unix)]
        std::fs::set_permissions(&gh, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        // Windows starts no script by its first line.
        #[cfg(windows)]
        let gh = {
            let shim = dir.join("gh.cmd");
            std::fs::write(&shim, "@sh \"%~dp0gh\" %*\r\n").unwrap();
            shim
        };
        gh
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::*;
    use super::*;

    #[test]
    fn a_check_opens_only_a_web_url() {
        assert_eq!(check_url(&json!({"detailsUrl": "https://ci/1"})), "https://ci/1");
        assert_eq!(check_url(&json!({"targetUrl": "file:///Applications/Calculator.app"})), "");
        assert_eq!(check_url(&json!({"detailsUrl": "x-apple.systempreferences:"})), "");
    }

    #[test]
    fn the_merge_menu_names_why_a_pull_request_cannot_merge() {
        let pr = |state: &str, review: &str, checks: Value| json!({"mergeStateStatus": state, "reviewDecision": review, "statusCheckRollup": checks, "baseRefName": "main"});
        assert_eq!(blocked_reason(&pr("CLEAN", "APPROVED", json!([]))), None);
        assert_eq!(blocked_reason(&pr("DIRTY", "", json!([]))).unwrap(), "It conflicts with main; update the branch or resolve the conflicts.");
        assert_eq!(blocked_reason(&pr("BLOCKED", "", json!([{"name": "test", "conclusion": "FAILURE"}]))).unwrap(), "1 required check failed.");
        assert_eq!(blocked_reason(&pr("BLOCKED", "REVIEW_REQUIRED", json!([{"state": "SUCCESS"}]))).unwrap(), "It needs an approving review.");
        assert_eq!(blocked_reason(&json!({"isDraft": true, "mergeStateStatus": "CLEAN"})).unwrap(), "The pull request is a draft.");
    }

    #[test]
    fn a_stack_runs_from_the_layer_on_main_to_the_top() {
        let pr = |number: u64, head: &str, base: &str| json!({"number": number, "headRefName": head, "baseRefName": base});
        let prs = vec![pr(3, "c", "b"), pr(1, "a", "main"), pr(2, "b", "a"), pr(9, "z", "main")];
        assert_eq!(stack(&prs, 2), [1, 2, 3]);
        assert_eq!(stack(&prs, 9), [9]);
    }

    #[test]
    fn changes_break_down_by_kind() {
        let files = json!([
            {"path": "src/a.rs", "additions": 10, "deletions": 2},
            {"path": "tests/a.rs", "additions": 5, "deletions": 0},
            {"path": "README.md", "additions": 1, "deletions": 1},
            {"path": "Cargo.toml", "additions": 1, "deletions": 0},
            {"path": "src/b.rs", "additions": 3, "deletions": 4},
        ]);
        assert_eq!(breakdown(&files), [("Code", 2, 13, 6), ("Tests", 1, 5, 0), ("Docs", 1, 1, 1), ("Config", 1, 1, 0)]);
    }

    #[test]
    fn a_fake_gh_lists_the_checks_and_the_blocking_reason() {
        let dir = std::env::temp_dir().join(format!("ade-m10-forge-{}", std::process::id()));
        let pr = json!({"number": 7, "title": "Add API", "mergeStateStatus": "BLOCKED", "reviewDecision": "", "baseRefName": "main",
            "statusCheckRollup": [{"name": "build", "conclusion": "SUCCESS"}, {"name": "test", "conclusion": "FAILURE", "detailsUrl": "https://ci/test"}]});
        let gh = fake_gh(&dir, &[("pr view 7", &pr.to_string()), ("api graphql", r#"{"data":{"repository":{"pullRequest":{"reviewThreads":{"nodes":[]}}}}}"#)]);
        let read = pull_request(&gh.to_string_lossy(), &dir, 7).unwrap();
        let checks: Vec<(&str, Outcome)> = read["statusCheckRollup"].as_array().unwrap().iter().map(|check| (check_name(check), outcome(check))).collect();
        assert_eq!(checks, [("build", Outcome::Passed), ("test", Outcome::Failed)]);
        assert_eq!(blocked_reason(&read).unwrap(), "1 required check failed.");
    }
}
