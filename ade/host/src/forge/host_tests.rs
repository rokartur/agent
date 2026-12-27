//! What each host is asked for by the pull request page: the calls and their bodies, against recorded answers. No
//! host, account or profile is touched.

use serde_json::{Value, json};

use super::host::Provider;
use super::pr::{self, ForgeLineComment, ForgeQuery, Spot};
use super::settings::{ForgeHostSetting, ForgeSettings};
use super::tests::Lab;
use super::{ForgeAction, ForgeKind, ForgeOutcome, Reach};

const PULL: ForgeKind = ForgeKind::PullRequests;
const PATCH: &str = "diff --git a/src/a.rs b/src/a.rs\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -10,4 +10,5 @@ fn main() {\n keep\n-old\n+new\n+more\n tail\n end\n";

fn reach(lab: &Lab, provider: Provider, repo: &str) -> Reach {
    let mut settings = ForgeSettings::default();
    if provider == Provider::Bitbucket {
        settings.hosts.push(ForgeHostSetting { host: "bitbucket.org".into(), provider, email: "ann@example.com".into(), api_token: "keychain:bb".into(), ..ForgeHostSetting::default() });
    }
    Reach { cli: lab.cli(), provider, settings, repo: repo.into() }
}

/// Does what `action` makes, with a yes when it is asked.
fn act(lab: &Lab, reach: &Reach, number: u64, action: impl Fn() -> ForgeAction) -> Result<ForgeOutcome, String> {
    let asked = reach.act(&lab.repo, PULL, number, action(), None)?;
    match &asked.confirm {
        Some(confirm) => reach.act(&lab.repo, PULL, number, action(), Some(&confirm.token)),
        None => Ok(asked),
    }
}

fn line(path: &str, line: u32, side: &str) -> ForgeLineComment {
    ForgeLineComment { path: path.into(), line, start_line: None, side: side.into(), body: format!("On {side} {line}") }
}

fn merge(method: &str, auto: bool, head: &str) -> impl Fn() -> ForgeAction {
    let (method, head) = (method.to_string(), head.to_string());
    move || ForgeAction::Merge { method: method.clone(), auto, head: head.clone() }
}

fn review(verdict: &str, comments: Vec<ForgeLineComment>, head: &str) -> impl Fn() -> ForgeAction {
    let (verdict, head) = (verdict.to_string(), head.to_string());
    move || ForgeAction::Review { verdict: verdict.clone(), body: "See lines".into(), comments: comments.clone(), head: head.clone() }
}

#[test]
fn a_line_of_a_diff_is_found_on_either_side_with_both_its_numbers() {
    let spot = |path: &str, line, old| pr::spot(PATCH, path, line, old);
    let at = |old, new, kind| Some(Spot { old_path: "src/a.rs".into(), new_path: "src/a.rs".into(), old, new, kind });
    assert_eq!(spot("src/a.rs", 10, false), at(10, 10, ' '));
    assert_eq!(spot("src/a.rs", 11, true), at(11, 11, '-'));
    assert_eq!(spot("src/a.rs", 12, false), at(12, 12, '+'));
    assert_eq!(spot("src/a.rs", 13, false), at(12, 13, ' '));
    assert_eq!(spot("src/a.rs", 40, false), None);
    assert_eq!(spot("src/b.rs", 10, false), None);
    let made = "diff --git a/n.txt b/n.txt\nnew file mode 100644\n--- /dev/null\n+++ b/n.txt\n@@ -0,0 +1 @@\n+--- not a header\n";
    assert_eq!(pr::spot(made, "n.txt", 1, false), Some(Spot { old_path: "n.txt".into(), new_path: "n.txt".into(), old: 0, new: 1, kind: '+' }));
}

// --- GitHub ---

#[test]
fn a_queued_pull_request_is_dequeued_and_one_that_waits_for_checks_stops_waiting() {
    let lab = Lab::new();
    let github = reach(&lab, Provider::Github, "github.com/me/api");
    let state = |queued: bool| json!({"data": {"repository": {"pullRequest": {"id": "PR_7", "isInMergeQueue": queued}}}}).to_string();
    let answers = |queued: bool| lab.fake("gh", &[("api graphql -F owner={owner}", &state(queued), 0), ("api graphql -f query=mutation", r#"{"data":{}}"#, 0), ("pr merge 7 --disable-auto", "", 0)]);
    answers(true);
    assert_eq!(act(&lab, &github, 7, || ForgeAction::DisableAutoMerge).unwrap().message, "#7 left the merge queue.");
    let sent = lab.calls("gh").pop().unwrap();
    assert!(sent.contains("dequeuePullRequest") && sent.ends_with("-f id=PR_7"), "{sent}");
    answers(false);
    act(&lab, &github, 7, || ForgeAction::DisableAutoMerge).unwrap();
    assert_eq!(lab.calls("gh").pop().unwrap(), "pr merge 7 --disable-auto");
}

#[test]
fn a_github_comment_is_edited_where_it_is_and_a_reaction_is_taken_back() {
    let lab = Lab::new();
    let github = reach(&lab, Provider::Github, "github.com/me/api");
    lab.fake("gh", &[("api graphql", r#"{"data":{}}"#, 0)]);
    for (action, name) in [
        (ForgeAction::EditComment { comment: "IC_1".into(), body: "-new".into(), inline: false }, "updateIssueComment("),
        (ForgeAction::EditComment { comment: "PRRC_1".into(), body: "-new".into(), inline: true }, "updatePullRequestReviewComment("),
        (ForgeAction::React { comment: "IC_1".into(), content: "heart".into(), remove: true }, "removeReaction(input:{subjectId:$id,content:HEART}"),
    ] {
        assert!(github.act(&lab.repo, PULL, 7, action, None).unwrap().done);
        let sent = lab.calls("gh").pop().unwrap();
        assert!(sent.contains(name), "{sent}");
    }
    assert!(github.act(&lab.repo, PULL, 7, ForgeAction::EditComment { comment: "IC_1".into(), body: " ".into(), inline: false }, None).unwrap_err().contains("Write the comment first"));
}

#[test]
fn a_github_page_knows_the_queue_and_which_comments_and_reactions_are_the_viewers() {
    let lab = Lab::new();
    let more = json!({"data": {"repository": {"pullRequest": {"isInMergeQueue": true, "comments": {"nodes": [{"id": "IC_1", "viewerCanUpdate": true, "reactionGroups": [{"content": "HEART", "viewerHasReacted": true, "users": {"totalCount": 2}}]}]},
        "reviewThreads": {"nodes": []}, "files": {"nodes": []}}}}});
    lab.fake("gh", &[("pr view 7 --json", r#"{"number":7,"comments":[{"id":"IC_1","body":"Hi"},{"id":"IC_2","body":"Ho"}]}"#, 0), ("api graphql", &more.to_string(), 0), ("pr diff 7", PATCH, 0)]);
    let (item, _) = reach(&lab, Provider::Github, "github.com/me/api").read(&lab.repo, PULL, 7).unwrap();
    assert_eq!(item["isInMergeQueue"], true);
    assert_eq!((&item["comments"][0]["viewerCanUpdate"], &item["comments"][0]["reactionGroups"][0]["viewerHasReacted"]), (&json!(true), &json!(true)));
    assert!(item["comments"][1]["viewerCanUpdate"].is_null());
}

// --- GitLab ---

fn merge_request(state: &str) -> Value {
    json!({"iid": 7, "title": "Add API", "state": state, "sha": "abc", "source_branch": "topic", "target_branch": "main", "source_project_id": 1, "target_project_id": 1, "detailed_merge_status": "mergeable",
        "references": {"full": "group/api!7"}, "diff_refs": {"base_sha": "b", "head_sha": "abc", "start_sha": "s"}, "merge_commit_sha": "0123456789abcdef"})
}

#[test]
fn a_gitlab_review_posts_each_line_comment_where_it_was_drafted_and_approves_last() {
    let lab = Lab::new();
    let gitlab = reach(&lab, Provider::Gitlab, "gitlab.com/group/api");
    lab.fake("glab", &[("api projects/:id/merge_requests/7", &merge_request("opened").to_string(), 0), ("mr diff 7", PATCH, 0)]);
    let mut many = line("src/a.rs", 12, "new");
    many.start_line = Some(10);
    let comments = vec![line("src/a.rs", 11, "old"), line("src/a.rs", 13, "new"), many];
    assert!(act(&lab, &gitlab, 7, review("approve", comments.clone(), "older")).unwrap_err().contains("Load new commits"));
    assert!(lab.stdin("glab").is_empty(), "nothing is sent for an older head");
    assert!(act(&lab, &gitlab, 7, review("approve", vec![line("src/a.rs", 99, "new")], "abc")).unwrap_err().contains("src/a.rs:99 is not in the diff"));
    assert!(lab.stdin("glab").is_empty(), "a comment that fits nowhere stops the review before any is posted");
    act(&lab, &gitlab, 7, review("approve", comments, "abc")).unwrap();
    let writes: Vec<String> = lab.calls("glab").into_iter().filter(|call| call.contains("--method")).map(|call| call.split(" --header").next().unwrap().to_string()).collect();
    let of = "api projects/:id/merge_requests/7";
    assert_eq!(
        writes,
        [
            format!("{of}/discussions --method POST"),
            format!("{of}/discussions --method POST"),
            format!("{of}/discussions --method POST"),
            format!("{of}/notes --method POST"),
            format!("{of}/approve --method POST")
        ]
    );
    let sent: Vec<Value> = serde_json::Deserializer::from_str(&lab.stdin("glab")).into_iter::<Value>().map(Result::unwrap).collect();
    let position = |more: Value| {
        let mut all = json!({"position_type": "text", "base_sha": "b", "head_sha": "abc", "start_sha": "s", "old_path": "src/a.rs", "new_path": "src/a.rs"});
        all.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        all
    };
    assert_eq!(sent[0], json!({"body": "On old 11", "position": position(json!({"old_line": 11}))}));
    assert_eq!(sent[1], json!({"body": "On new 13", "position": position(json!({"old_line": 12, "new_line": 13}))}), "an unchanged line needs both numbers");
    // The start is sha1("src/a.rs").
    let code = |old: u32, new: u32| json!(format!("c46b6f3386ba91fc8fcb5f960fd24012ff3c1460_{old}_{new}"));
    let range = &sent[2]["position"]["line_range"];
    assert_eq!((&range["start"]["line_code"], &range["end"]["line_code"]), (&code(10, 10), &code(12, 12)));
    assert_eq!((&range["start"]["type"], &range["end"]["type"]), (&Value::Null, &json!("new")));
    assert_eq!((&sent[3], &sent[4]), (&json!({"body": "See lines"}), &json!({"sha": "abc"})));
}

#[test]
fn a_gitlab_review_that_stops_halfway_says_how_much_is_posted() {
    let lab = Lab::new();
    let gitlab = reach(&lab, Provider::Gitlab, "gitlab.com/group/api");
    lab.fake(
        "glab",
        &[
            ("api projects/:id/merge_requests/7/discussions", "{}", 0),
            ("api projects/:id/merge_requests/7/notes", "500 oops", 1),
            ("api projects/:id/merge_requests/7", &merge_request("opened").to_string(), 0),
            ("mr diff 7", PATCH, 0),
        ],
    );
    let outcome = act(&lab, &gitlab, 7, review("comment", vec![line("src/a.rs", 12, "new")], "abc")).unwrap();
    assert_eq!((outcome.done, outcome.posted), (false, 1));
    assert!(outcome.message.contains("500 oops") && outcome.message.contains("1 of 2 parts"), "{}", outcome.message);
    // The text and the approval are parts as well: with the text there, only the approval is left.
    lab.fake("glab", &[("api projects/:id/merge_requests/7/approve", "500 oops", 1), ("api projects/:id/merge_requests/7", &merge_request("opened").to_string(), 0)]);
    let outcome = act(&lab, &gitlab, 7, review("approve", vec![], "abc")).unwrap();
    assert!(outcome.posted == 1 && outcome.message.contains("1 of 2 parts"), "{}", outcome.message);
    lab.fake("glab", &[("api projects/:id/merge_requests/7/discussions", "500 oops", 1), ("api projects/:id/merge_requests/7", &merge_request("opened").to_string(), 0), ("mr diff 7", PATCH, 0)]);
    let error = act(&lab, &gitlab, 7, review("comment", vec![line("src/a.rs", 12, "new")], "abc")).unwrap_err();
    assert!(error.contains("Your draft comments are kept"), "{error}");
}

#[test]
fn asking_gitlab_for_changes_makes_the_viewer_a_reviewer_and_posts_nothing_when_refused() {
    let lab = Lab::new();
    let gitlab = reach(&lab, Provider::Gitlab, "gitlab.com/group/api");
    let refusal = json!({"data": {"currentUser": {"username": "ann"}, "mergeRequestSetReviewers": {"errors": []}, "mergeRequestRequestChanges": {"errors": ["Needs a paid plan"]}}});
    lab.fake("glab", &[("api graphql", &refusal.to_string(), 0), ("api projects/:id/merge_requests/7", &merge_request("opened").to_string(), 0)]);
    assert!(act(&lab, &gitlab, 7, review("request-changes", vec![], "abc")).unwrap_err().contains("Needs a paid plan"));
    let calls = lab.calls("glab");
    assert!(!calls.iter().any(|call| call.contains("/notes")), "{calls:?}");
    let sent = lab.stdin("glab");
    assert!(sent.contains(r#""reviewerUsernames":["ann"]"#) && sent.contains(r#""operationMode":"APPEND""#) && sent.contains(r#""projectPath":"group/api""#), "{sent}");
}

#[test]
fn gitlab_threads_comments_and_reactions_are_read_apart_and_changed_by_their_ids() {
    let lab = Lab::new();
    let gitlab = reach(&lab, Provider::Gitlab, "gitlab.com/group/api");
    let note = |id: u64, who: &str| json!({"id": id, "system": false, "author": {"username": who}, "body": format!("Note {id}"), "created_at": "2026-01-02T00:00:00Z"});
    let mut inline = note(5, "bob");
    (inline["position"], inline["resolved"]) = (json!({"new_path": "src/a.rs", "old_path": "src/a.rs", "new_line": 12}), json!(true));
    let awards = json!({"data": {"currentUser": {"username": "ann"}, "project": {"item": {"notes": {"nodes": [{"id": "gid://gitlab/Note/4", "awardEmoji": {"nodes": [{"name": "thumbsup", "user": {"username": "ann"}}, {"name": "thumbsup", "user": {"username": "bob"}}, {"name": "zzz", "user": {"username": "bob"}}]}}]}}}}});
    lab.fake(
        "glab",
        &[
            ("api projects/:id/merge_requests/7/notes?", &json!([note(4, "ann"), inline, note(6, "ann")]).to_string(), 0),
            ("api projects/:id/merge_requests/7/discussions?", &json!([{"id": "d1", "notes": [note(4, "ann")]}, {"id": "d2", "notes": [inline, note(6, "ann")]}]).to_string(), 0),
            (
                "api projects/:id/merge_requests/7/notes/4/award_emoji?per_page=100",
                r#"[{"id":90,"name":"thumbsup","user":{"username":"bob"}},{"id":91,"name":"thumbsup","user":{"username":"ann"}}]"#,
                0,
            ),
            ("api projects/:id/merge_requests/7", &merge_request("opened").to_string(), 0),
            ("api graphql", &awards.to_string(), 0),
            ("api user", r#"{"username":"ann"}"#, 0),
            ("mr diff 7", PATCH, 0),
        ],
    );
    let (item, _) = gitlab.read(&lab.repo, PULL, 7).unwrap();
    let ids = |list: &Value| list.as_array().unwrap().iter().map(|each| each["id"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    assert_eq!(ids(&item["comments"]), ["4"], "a line's notes are in its thread only");
    assert_eq!(item["comments"][0]["reactionGroups"], json!([{"content": "THUMBS_UP", "users": {"totalCount": 2}, "viewerHasReacted": true}]));
    assert_eq!((&item["comments"][0]["viewerCanUpdate"], &item["threads"][0]["comments"]["nodes"][0]["viewerCanUpdate"]), (&json!(true), &json!(false)));
    assert_eq!((&item["threads"][0]["id"], &item["threads"][0]["isResolved"], &item["threads"][0]["line"]), (&json!("d2"), &json!(true), &json!(12)));
    assert_eq!(ids(&item["threads"][0]["comments"]["nodes"]), ["5", "6"]);
    for (action, call) in [
        (ForgeAction::EditComment { comment: "4".into(), body: "Better".into(), inline: false }, "notes/4 --method PUT --header Content-Type: application/json --input -"),
        (ForgeAction::Reply { thread: "d2".into(), body: "Done".into() }, "discussions/d2/notes --method POST --header Content-Type: application/json --input -"),
        (ForgeAction::Resolve { thread: "d2".into() }, "discussions/d2 --method PUT --header Content-Type: application/json --input -"),
        (ForgeAction::Unresolve { thread: "d2".into() }, "discussions/d2 --method PUT --header Content-Type: application/json --input -"),
        (ForgeAction::React { comment: "4".into(), content: "hooray".into(), remove: false }, "notes/4/award_emoji?name=tada --method POST"),
        (ForgeAction::React { comment: "4".into(), content: "+1".into(), remove: true }, "notes/4/award_emoji/91 --method DELETE"),
    ] {
        gitlab.act(&lab.repo, PULL, 7, action, None).unwrap();
        assert_eq!(lab.calls("glab").pop().unwrap(), format!("api projects/:id/merge_requests/7/{call}"));
    }
    assert!(gitlab.act(&lab.repo, PULL, 7, ForgeAction::Resolve { thread: "../../9".into() }, None).is_err());
}

#[test]
fn gitlab_merges_now_or_later_and_reverts_deletes_and_opens_up_a_branch() {
    let lab = Lab::new();
    let gitlab = reach(&lab, Provider::Gitlab, "gitlab.com/group/api");
    let answers = |state: &str, commit: &str, picked: i32| {
        lab.fake(
            "glab",
            &[
                ("api projects/:id/merge_requests --method POST", r#"{"web_url":"https://gitlab.com/group/api/-/merge_requests/8"}"#, 0),
                ("api projects/:id/merge_requests/7", &merge_request(state).to_string(), 0),
                ("api projects/:id/repository/commits/", "conflict", picked),
                ("api projects/:id/repository/branches", &json!({"default": false, "commit": {"id": commit}}).to_string(), 0),
                ("mr ", "", 0),
            ],
        );
    };
    let last = || lab.calls("glab").pop().unwrap();
    answers("opened", "abc", 0);
    act(&lab, &gitlab, 7, merge("squash", false, "abc")).unwrap();
    assert_eq!(last(), "mr merge 7 --yes --auto-merge=false --squash --sha=abc", "glab waits for the pipeline unless told not to");
    act(&lab, &gitlab, 7, merge("rebase", false, "abc")).unwrap();
    let calls = lab.calls("glab");
    let tail: Vec<&str> = calls[calls.len() - 3..].iter().map(String::as_str).collect();
    assert_eq!(tail, ["mr rebase 7", "api projects/:id/merge_requests/7", "mr merge 7 --yes --auto-merge=false --sha=abc"]);
    act(&lab, &gitlab, 7, || ForgeAction::DisableAutoMerge).unwrap();
    assert_eq!(last(), "api projects/:id/merge_requests/7/cancel_merge_when_pipeline_succeeds --method POST");
    act(&lab, &gitlab, 7, || ForgeAction::MaintainerEdits { allow: true }).unwrap();
    assert!(lab.stdin("glab").ends_with(r#"{"allow_collaboration":true}"#));
    act(&lab, &gitlab, 7, || ForgeAction::AddReviewer { login: "bob".into() }).unwrap();
    assert_eq!(last(), "mr update 7 --reviewer=+bob", "the other reviewers stay");
    assert!(act(&lab, &gitlab, 7, || ForgeAction::DeleteBranch).unwrap_err().contains("still open"));
    assert!(act(&lab, &gitlab, 7, || ForgeAction::Revert).unwrap_err().contains("not merged"));

    answers("merged", "moved", 0);
    assert!(act(&lab, &gitlab, 7, || ForgeAction::DeleteBranch).unwrap_err().contains("commits that are not in #7"));
    answers("merged", "abc", 0);
    act(&lab, &gitlab, 7, || ForgeAction::DeleteBranch).unwrap();
    assert_eq!(last(), "api projects/:id/repository/branches/topic --method DELETE");
    let reverted = act(&lab, &gitlab, 7, || ForgeAction::Revert).unwrap();
    assert_eq!(reverted.url, "https://gitlab.com/group/api/-/merge_requests/8");
    assert!(lab.calls("glab").iter().any(|call| call.starts_with("api projects/:id/repository/commits/0123456789abcdef/revert --method POST")));
    answers("merged", "abc", 1);
    assert!(act(&lab, &gitlab, 7, || ForgeAction::Revert).unwrap_err().contains("No revert was opened"));
    assert_eq!(last(), "api projects/:id/repository/branches/revert-01234567 --method DELETE", "the branch of a failed revert is cleaned up");
}

#[test]
fn gitlab_reverts_the_only_commit_of_a_fast_forward_merge_and_refuses_several() {
    let lab = Lab::new();
    let gitlab = reach(&lab, Provider::Gitlab, "gitlab.com/group/api");
    let mut merged = merge_request("merged");
    merged["merge_commit_sha"] = Value::Null;
    let answers = |commits: Value| {
        lab.fake(
            "glab",
            &[
                ("api projects/:id/merge_requests --method POST", r#"{"web_url":"https://gitlab.com/group/api/-/merge_requests/8"}"#, 0),
                ("api projects/:id/merge_requests/7/commits?per_page=2", &commits.to_string(), 0),
                ("api projects/:id/merge_requests/7", &merged.to_string(), 0),
                ("api projects/:id/repository/", "{}", 0),
            ],
        );
    };
    answers(json!([{"id": "aaaaaaaaaa"}, {"id": "bbbbbbbbbb"}]));
    assert!(act(&lab, &gitlab, 7, || ForgeAction::Revert).unwrap_err().contains("names no merge commit of #7"));
    assert!(!lab.calls("glab").iter().any(|call| call.contains("--method")), "nothing is written for several commits");
    answers(json!([{"id": "aaaaaaaaaa"}]));
    assert!(act(&lab, &gitlab, 7, || ForgeAction::Revert).unwrap().url.ends_with("/8"));
    assert!(lab.calls("glab").iter().any(|call| call.starts_with("api projects/:id/repository/commits/aaaaaaaaaa/revert --method POST")));
}

#[test]
fn a_gitlab_description_is_sent_whole_and_can_be_cleared() {
    let lab = Lab::new();
    let gitlab = reach(&lab, Provider::Gitlab, "gitlab.com/group/api");
    lab.fake("glab", &[("api projects/:id/", "{}", 0)]);
    for (kind, of) in [(PULL, "merge_requests"), (ForgeKind::Issues, "issues")] {
        gitlab.act(&lab.repo, kind, 7, ForgeAction::SetBody { body: String::new() }, None).unwrap();
        assert_eq!(lab.calls("glab").pop().unwrap(), format!("api projects/:id/{of}/7 --method PUT --header Content-Type: application/json --input -"));
        assert!(lab.stdin("glab").ends_with(r#"{"description":""}"#), "glab itself drops an empty --description");
    }
}

#[test]
fn a_long_gitlab_list_is_read_in_pages_of_a_hundred() {
    let lab = Lab::new();
    let gitlab = reach(&lab, Provider::Gitlab, "gitlab.com/group/api");
    let rows = |from: u64, to: u64| json!((from..=to).map(|number| json!({"iid": number, "state": "opened"})).collect::<Vec<_>>()).to_string();
    let page = |number: u32| format!("issue list --output=json --per-page=100 --page={number} --label=bug");
    lab.fake("glab", &[(&page(1), &rows(1, 100), 0), (&page(2), &rows(101, 200), 0), (&page(3), &rows(201, 230), 0)]);
    let list = |limit: u32| gitlab.list(&lab.repo, ForgeKind::Issues, &ForgeQuery { label: "bug".into(), limit, ..ForgeQuery::default() }).unwrap();
    let all = list(500);
    assert_eq!((all.len(), &all[229]["number"], lab.calls("glab").len()), (230, &json!(230), 3), "a short page is the last");
    assert_eq!((list(150).len(), lab.calls("glab").len()), (150, 5));
}

// --- Bitbucket ---

const BITBUCKET: &str = "https://api.bitbucket.org/2.0/repositories/me/api/pullrequests/7";

fn bitbucket_pull(state: &str) -> Value {
    let side = |branch: &str, hash: &str| json!({"branch": {"name": branch}, "commit": {"hash": hash}, "repository": {"full_name": "me/api"}});
    json!({"id": 7, "title": "Add API", "description": "Body", "state": state, "draft": false, "author": {"nickname": "ann", "uuid": "{a}"}, "source": side("topic", "abc123"), "destination": side("main", "def456"),
        "created_on": "2026-01-01T00:00:00.123456+00:00", "updated_on": "2026-01-02T00:00:00.123456+00:00", "reviewers": [{"nickname": "bob", "uuid": "{b}"}],
        "participants": [{"user": {"nickname": "bob"}, "approved": true, "state": "approved", "participated_on": "2026-01-02T00:00:00.000000+00:00"}], "links": {"html": {"href": "https://bitbucket.org/me/api/pull-requests/7"}}})
}

fn bitbucket(lab: &Lab, state: &str, more: &[(&str, &str, i32)]) -> Reach {
    lab.fake("security", &[("find-generic-password -s bb -w", "bb_token_secret\n", 0)]);
    let pull = bitbucket_pull(state).to_string();
    let show = format!("GET {BITBUCKET}");
    lab.curl(&[more, &[(show.as_str(), pull.as_str(), 0)]].concat());
    reach(lab, Provider::Bitbucket, "bitbucket.org/me/api")
}

#[test]
fn a_bitbucket_pull_request_reads_as_the_fields_gh_prints() {
    let lab = Lab::new();
    let comments = json!({"values": [
        {"id": 1, "content": {"raw": "Nice"}, "user": {"nickname": "ann", "uuid": "{a}"}, "created_on": "2026-01-02T00:00:00.5+00:00"},
        {"id": 2, "content": {"raw": "Why?"}, "user": {"nickname": "bob", "uuid": "{b}"}, "created_on": "2026-01-02T00:00:00.5+00:00", "inline": {"path": "src/a.rs", "to": 12}, "resolution": {"type": "x"}},
        {"id": 3, "content": {"raw": "Because"}, "user": {"nickname": "ann", "uuid": "{a}"}, "created_on": "2026-01-02T00:00:01.5+00:00", "parent": {"id": 2}, "inline": {"path": "src/a.rs", "to": 12}},
        {"id": 4, "deleted": true, "content": {"raw": ""}, "user": {"nickname": "ann"}, "created_on": "2026-01-02T00:00:01.5+00:00"}
    ]});
    let (diff, asked) = (format!("GET {BITBUCKET}/diff"), ["comments", "commits", "statuses", "conflicts"].map(|part| format!("GET {BITBUCKET}/{part}")));
    let list = format!("GET {}?state=OPEN&pagelen=50", BITBUCKET.trim_end_matches("/7"));
    let listed = json!({"values": [bitbucket_pull("OPEN")]}).to_string();
    let host = bitbucket(
        &lab,
        "OPEN",
        &[
            (&list, &listed, 0),
            (&diff, PATCH, 0),
            (&asked[0], &comments.to_string(), 0),
            (&asked[1], r#"{"values":[{"hash":"abc123","message":"Add\n\nBody","date":"2026-01-01T00:00:00+00:00","author":{"user":{"nickname":"ann"}}}]}"#, 0),
            (&asked[2], r#"{"values":[{"key":"build","state":"INPROGRESS","url":"https://ci.example.com/1"}]}"#, 0),
            (&asked[3], r#"{"values":[]}"#, 0),
            ("GET https://api.bitbucket.org/2.0/user", r#"{"uuid":"{a}"}"#, 0),
        ],
    );
    let rows = host.list(&lab.repo, PULL, &ForgeQuery { search: "api".into(), ..ForgeQuery::default() }).unwrap();
    assert_eq!((rows.len(), &rows[0]["number"], &rows[0]["reviewDecision"]), (1, &json!(7), &json!("APPROVED")));
    assert!(host.list(&lab.repo, PULL, &ForgeQuery { search: "nothing".into(), ..ForgeQuery::default() }).unwrap().is_empty());
    let (item, patch) = host.read(&lab.repo, PULL, 7).unwrap();
    assert_eq!(patch, PATCH);
    assert_eq!((&item["headRefOid"], &item["createdAt"], &item["isCrossRepository"]), (&json!("abc123"), &json!("2026-01-01T00:00:00Z"), &json!(false)));
    assert_eq!(ade_core::forge::blocked_reason(&item), None);
    assert_eq!(item["comments"].as_array().unwrap().len(), 1);
    assert_eq!((&item["threads"][0]["id"], &item["threads"][0]["isResolved"], &item["threads"][0]["comments"]["nodes"][1]["body"]), (&json!("2"), &json!(true), &json!("Because")));
    assert_eq!((&item["comments"][0]["viewerCanUpdate"], &item["threads"][0]["comments"]["nodes"][0]["viewerCanUpdate"]), (&json!(true), &json!(false)));
    assert_eq!(item["statusCheckRollup"], json!([{"name": "build", "state": "PENDING", "targetUrl": "https://ci.example.com/1"}]));
    let config = lab.stdin("curl");
    assert!(config.contains("Authorization: Basic ") && !config.contains("bb_token_secret"), "the token is in the header only, encoded");
    assert!(host.list(&lab.repo, ForgeKind::Issues, &ForgeQuery::default()).unwrap_err().contains("Bitbucket issues"));
}

#[test]
fn bitbucket_merges_and_declines_but_does_not_reopen() {
    let lab = Lab::new();
    let (merges, declines) = (format!("POST {BITBUCKET}/merge"), format!("POST {BITBUCKET}/decline"));
    let merged = bitbucket_pull("MERGED").to_string();
    let host = bitbucket(&lab, "OPEN", &[(&merges, &merged, 0), (&declines, "{}", 0)]);
    assert!(act(&lab, &host, 7, merge("squash", false, "older")).unwrap_err().contains("Load new commits"));
    for (method, strategy) in [("squash", "squash"), ("merge", "merge_commit"), ("rebase", "rebase_fast_forward")] {
        assert_eq!(act(&lab, &host, 7, merge(method, false, "abc123")).unwrap().message, "Merged #7.");
        assert_eq!(lab.sent().pop().unwrap(), json!({"merge_strategy": strategy}));
    }
    let asked = host.act(&lab.repo, PULL, 7, ForgeAction::Close { reason: String::new() }, None).unwrap().confirm.unwrap();
    assert!(asked.detail.contains("does not reopen"), "{}", asked.detail);
    act(&lab, &host, 7, || ForgeAction::Close { reason: String::new() }).unwrap();
    assert_eq!(lab.calls("curl").pop().unwrap(), declines);
    let before = lab.calls("curl").len();
    let refused = act(&lab, &host, 7, || ForgeAction::Reopen).unwrap_err();
    assert_eq!(refused, "Bitbucket does not reopen a declined pull request. Open a new one from the same branch.");
    assert!(act(&lab, &host, 7, merge("squash", true, "abc123")).unwrap_err().contains("Agent cannot merge on its own once the requirements pass on Bitbucket"));
    assert_eq!(lab.calls("curl").len(), before, "a refused action asks the host nothing");
    assert!(!Provider::Bitbucket.can().contains(&"reopen"));
}

#[test]
fn a_bitbucket_conversation_and_review_go_through_its_comments() {
    let lab = Lab::new();
    let post = format!("POST {BITBUCKET}/");
    let (put, delete) = (format!("PUT {BITBUCKET}"), format!("DELETE {BITBUCKET}/"));
    let members = r#"{"values":[{"user":{"nickname":"cat","uuid":"{c}"}},{"user":{"nickname":"dan","uuid":"{d}"}},{"user":{"nickname":"dan","uuid":"{e}"}}]}"#;
    let host = bitbucket(&lab, "OPEN", &[(&post, "{}", 0), (&put, "{}", 0), (&delete, "", 0), ("GET https://api.bitbucket.org/2.0/workspaces/me/members", members, 0)]);
    let calls = |last: usize| lab.calls("curl").into_iter().rev().take(last).rev().map(|call| call.replace(BITBUCKET, "")).collect::<Vec<_>>();
    act(&lab, &host, 7, || ForgeAction::EditComment { comment: "2".into(), body: "New\n\"text\"".into(), inline: true }).unwrap();
    assert_eq!((calls(1), lab.sent().pop().unwrap()), (vec!["PUT /comments/2".to_string()], json!({"content": {"raw": "New\n\"text\""}})));
    act(&lab, &host, 7, || ForgeAction::Reply { thread: "2".into(), body: "Done".into() }).unwrap();
    assert_eq!(lab.sent().pop().unwrap(), json!({"content": {"raw": "Done"}, "parent": {"id": 2}}));
    act(&lab, &host, 7, || ForgeAction::Resolve { thread: "2".into() }).unwrap();
    act(&lab, &host, 7, || ForgeAction::Unresolve { thread: "2".into() }).unwrap();
    assert_eq!(calls(2), ["POST /comments/2/resolve", "DELETE /comments/2/resolve"]);
    act(&lab, &host, 7, review("request-changes", vec![line("src/a.rs", 11, "old"), line("src/a.rs", 12, "new")], "abc123")).unwrap();
    assert_eq!(calls(4), ["POST /comments", "POST /comments", "POST /comments", "POST /request-changes"]);
    // What an earlier try posted is not needed again: the verdict alone is a whole review.
    let alone = || ForgeAction::Review { verdict: "request-changes".into(), body: String::new(), comments: vec![], head: "abc123".into() };
    act(&lab, &host, 7, alone).unwrap();
    assert_eq!(calls(1), ["POST /request-changes"]);
    let empty = || ForgeAction::Review { verdict: "comment".into(), body: " ".into(), comments: vec![], head: "abc123".into() };
    assert!(act(&lab, &host, 7, empty).unwrap_err().contains("Write the review's text first"));
    let sent = lab.sent();
    assert_eq!((&sent[sent.len() - 3]["inline"], &sent[sent.len() - 2]["inline"]), (&json!({"path": "src/a.rs", "from": 11}), &json!({"path": "src/a.rs", "to": 12})));
    act(&lab, &host, 7, || ForgeAction::AddReviewer { login: "cat".into() }).unwrap();
    assert_eq!(lab.sent().pop().unwrap(), json!({"reviewers": [{"uuid": "{b}"}, {"uuid": "{c}"}]}), "the ones asked before stay");
    act(&lab, &host, 7, || ForgeAction::RemoveReviewer { login: "bob".into() }).unwrap();
    assert_eq!(lab.sent().pop().unwrap(), json!({"reviewers": []}));
    assert!(act(&lab, &host, 7, || ForgeAction::AddReviewer { login: "dan".into() }).unwrap_err().contains("Several members"));
}

// --- Azure DevOps ---

fn azure_pull(head: &str) -> Value {
    json!({"pullRequestId": 7, "title": "Add API", "description": "Body", "status": "active", "isDraft": false, "mergeStatus": "succeeded", "createdBy": {"displayName": "Ann", "uniqueName": "ann@example.com"},
        "reviewers": [{"displayName": "Bob", "uniqueName": "bob@example.com", "vote": 10}, {"displayName": "The Team", "uniqueName": "vstfs:///Classification/1", "vote": 0}], "labels": null,
        "sourceRefName": "refs/heads/topic", "targetRefName": "refs/heads/main", "creationDate": "2026-01-01T00:00:00Z", "lastMergeSourceCommit": {"commitId": head},
        "url": "https://dev.azure.com/org/3f1/_apis/git/repositories/9c2/pullRequests/7", "repository": {"name": "my api", "project": {"name": "My Project"}}})
}

/// A repository whose `topic` changes a file of `main`: its head and its base.
fn azure(lab: &Lab, policy: &str) -> (Reach, String, String) {
    lab.init();
    let base = lab.git(&["rev-parse", "HEAD"]);
    lab.git(&["switch", "--quiet", "-c", "topic"]);
    std::fs::write(lab.repo.join("a.txt"), "changed\n").unwrap();
    lab.git(&["commit", "--quiet", "--all", "--message=second"]);
    let head = lab.git(&["rev-parse", "HEAD"]);
    lab.git(&["remote", "add", "origin", "https://dev.azure.com/org/My%20Project/_git/my%20api"]);
    let policies = json!([
        {"status": policy, "context": {"buildId": 41}, "configuration": {"isBlocking": true, "url": "https://dev.azure.com/org/p/_apis/policy/1", "type": {"id": "0609b952-1397-4640-95ec-e00a01b2c241"}, "settings": {"displayName": "Build"}}},
        {"status": "queued", "context": null, "configuration": {"isBlocking": true, "type": {"id": "fa4e907d-c16b-4a4c-9dfa-4906e5d171dd", "displayName": "Minimum reviewers"}}}
    ]);
    let threads = json!({"value": [
        {"id": 1, "comments": [{"id": 1, "content": "Looks good", "commentType": "text", "author": {"displayName": "Bob", "uniqueName": "bob@example.com"}, "publishedDate": "2026-01-02T00:00:00Z"}]},
        {"id": 2, "status": "fixed", "threadContext": {"filePath": "/a.txt", "rightFileStart": {"line": 1}}, "comments": [{"id": 1, "content": "Why?", "commentType": "text", "author": {"displayName": "Bob"}, "publishedDate": "2026-01-02T00:00:00Z"}]},
        {"id": 3, "comments": [{"id": 1, "content": "voted", "commentType": "system", "publishedDate": "2026-01-02T00:00:00Z"}]}
    ]});
    let of = "devops invoke --detect true --area git --resource";
    lab.fake(
        "az",
        &[
            ("repos pr list --detect true --repository=my api --status active", &json!([azure_pull(&head)]).to_string(), 0),
            ("repos pr show --detect true --id 7", &azure_pull(&head).to_string(), 0),
            ("repos pr policy list --detect true --id 7", &policies.to_string(), 0),
            (
                &format!("{of} pullRequestIterations"),
                &json!({"value": [{"sourceRefCommit": {"commitId": "older"}}, {"sourceRefCommit": {"commitId": head}, "commonRefCommit": {"commitId": base}}]}).to_string(),
                0,
            ),
            (&format!("{of} pullRequestThreads"), &threads.to_string(), 0),
            (&format!("{of} pullRequestLabels"), r#"{"value":[{"name":"api"}]}"#, 0),
            ("repos pr update --detect true --id 7 --status completed", r#"{"status":"completed"}"#, 0),
            ("repos pr update --detect true --id 7", r#"{"status":"active"}"#, 0),
            ("repos pr reviewer", "[]", 0),
        ],
    );
    (reach(lab, Provider::AzureDevops, "dev.azure.com/org/my project/my api"), head, base)
}

#[test]
fn an_azure_pull_request_reads_with_its_policies_as_checks_and_its_diff_from_git() {
    let lab = Lab::new();
    let (host, head, _) = azure(&lab, "approved");
    let rows = host.list(&lab.repo, PULL, &ForgeQuery::default()).unwrap();
    assert_eq!((rows.len(), &rows[0]["author"]["login"], &rows[0]["headRefName"]), (1, &json!("ann@example.com"), &json!("topic")));
    let (item, patch) = host.read(&lab.repo, PULL, 7).unwrap();
    assert_eq!(item["url"], "https://dev.azure.com/org/My%20Project/_git/my%20api/pullrequest/7");
    assert_eq!((&item["headRefOid"], ade_core::forge::blocked_reason(&item)), (&json!(head), None));
    assert!(patch.contains("diff --git a/a.txt b/a.txt") && patch.contains("+changed"), "{patch}");
    assert_eq!(item["files"], json!([{"path": "a.txt", "additions": 1, "deletions": 1}]));
    assert_eq!(item["statusCheckRollup"].as_array().unwrap().len(), 1, "a policy that waits for people is no check");
    assert_eq!(item["statusCheckRollup"][0]["targetUrl"], "https://dev.azure.com/org/p/_build/results?buildId=41");
    assert_eq!((&item["reviewRequests"][1]["login"], &item["labels"][0]["name"]), (&json!("The Team"), &json!("api")));
    assert_eq!((item["comments"].as_array().unwrap().len(), &item["comments"][0]["viewerCanUpdate"]), (1, &json!(false)));
    assert_eq!((&item["threads"][0]["path"], &item["threads"][0]["line"], &item["threads"][0]["isResolved"]), (&json!("a.txt"), &json!(1), &json!(true)));

    let lab = Lab::new();
    let (host, ..) = azure(&lab, "running");
    let (item, _) = host.read(&lab.repo, PULL, 7).unwrap();
    assert_eq!(ade_core::forge::blocked_reason(&item).unwrap(), "1 check is still running.");
}

#[test]
fn azure_changes_go_through_az_and_comments_are_left_to_the_host() {
    let lab = Lab::new();
    let (host, head, _) = azure(&lab, "approved");
    let last = || lab.calls("az").pop().unwrap().trim_end_matches(" --only-show-errors --output json").to_string();
    let update = |rest: &str| format!("repos pr update --detect true --id 7 {rest}");
    assert!(act(&lab, &host, 7, merge("squash", false, "older")).unwrap_err().contains("Load new commits"));
    assert_eq!(act(&lab, &host, 7, merge("squash", false, &head)).unwrap().message, "Merged #7.");
    assert_eq!(last(), update("--status completed --squash true"));
    act(&lab, &host, 7, merge("merge", true, &head)).unwrap();
    assert_eq!(last(), update("--auto-complete true --squash false"));
    let changes: [(fn() -> ForgeAction, String); 8] = [
        (|| ForgeAction::DisableAutoMerge, update("--auto-complete false")),
        (|| ForgeAction::Draft, update("--draft true")),
        (|| ForgeAction::Ready, update("--draft false")),
        (|| ForgeAction::Close { reason: String::new() }, update("--status abandoned")),
        (|| ForgeAction::Reopen, update("--status active")),
        (|| ForgeAction::Rename { title: "@file".into() }, update("--title=@-")),
        (|| ForgeAction::AddReviewer { login: "bob@example.com".into() }, "repos pr reviewer add --detect true --id 7 --reviewers bob@example.com".into()),
        (|| ForgeAction::RemoveReviewer { login: "bob@example.com".into() }, "repos pr reviewer remove --detect true --id 7 --reviewers bob@example.com".into()),
    ];
    for (action, call) in changes {
        act(&lab, &host, 7, action).unwrap();
        assert_eq!(last(), call);
    }
    act(&lab, &host, 7, || ForgeAction::SetBody { body: "-- a\nb".into() }).unwrap();
    assert!(lab.stdin("az").ends_with("@file-- a\nb"), "what the user wrote is on stdin, where az reads it as text");
    let before = lab.calls("az").len();
    for action in [
        ForgeAction::Comment { body: "Hi".into() },
        ForgeAction::EditComment { comment: "1:1".into(), body: "Hi".into(), inline: false },
        ForgeAction::Review { verdict: "approve".into(), body: String::new(), comments: vec![], head: String::new() },
        ForgeAction::Merge { method: "rebase".into(), auto: false, head: String::new() },
    ] {
        let refused = host.act(&lab.repo, PULL, 7, action, None).unwrap_err();
        assert!(refused.ends_with("on Azure DevOps. Do it on the host."), "{refused}");
    }
    assert_eq!(lab.calls("az").len(), before);
}

// --- Forgejo ---

fn forgejo(lab: &Lab, state: &str, more: &[(&str, &str, i32)]) -> Reach {
    let pull = json!({"number": 7, "title": "Add API", "state": if state == "open" { "open" } else { "closed" }, "merged": state == "merged", "mergeable": true, "user": {"login": "ann"}, "head": {"sha": "abc", "ref": "topic", "repo": {"full_name": "me/api"}},
        "base": {"ref": "main", "repo": {"full_name": "me/api"}}, "labels": [{"id": 3, "name": "bug"}, {"id": 9, "name": "org"}], "requested_reviewers": [{"login": "bob"}]});
    let api = |method: &str, path: &str| format!("api --host https://codeberg.org --method {method} https://codeberg.org/api/v1/{path}");
    let of = |path: &str| api("GET", &format!("repos/me/api/{path}"));
    let pull = pull.to_string();
    let answers = [
        (of("pulls/7.diff"), PATCH),
        (of("pulls/7/reviews/5/comments"), r#"[{"id":32,"body":"Why?","user":{"login":"bob"},"path":"src/a.rs","position":0,"original_position":11,"resolver":null}]"#),
        (of("pulls/7/reviews?"), r#"[{"id":5,"state":"REQUEST_CHANGES","comments_count":1,"user":{"login":"bob"},"submitted_at":"2026-01-02T00:00:00Z"}]"#),
        (of("pulls/7/commits?"), r#"[{"sha":"abc","commit":{"message":"Add\n\nBody","committer":{"date":"2026-01-01T00:00:00Z"}},"author":{"login":"ann"}}]"#),
        (of("issues/7/timeline?"), r#"[{"type":"pull_scheduled_merge"},{"type":"comment"}]"#),
        (of("issues/7/comments"), r#"[{"id":31,"body":"Nice","user":{"login":"ann"},"created_at":"2026-01-02T00:00:00Z"}]"#),
        (of("issues/comments/31/reactions"), r#"[{"content":"heart","user":{"login":"ann"}}]"#),
        (of("issues/comments/32/reactions"), "null"),
        (of("statuses/abc?"), r#"[{"context":"lint","status":"skipped","target_url":"https://ci.example.com/1"}]"#),
        (of("labels?"), r#"[{"id":3,"name":"bug"}]"#),
        (api("GET", "orgs/me/labels?"), r#"[{"id":9,"name":"org"}]"#),
        (api("GET", "user"), r#"{"login":"ann"}"#),
        (of("pulls/7"), &pull),
        (api("GET", "repos/me/api"), r#"{"default_delete_branch_after_merge":true}"#),
        ("api ".to_string(), "{}"),
    ];
    let answers: Vec<(&str, &str, i32)> = more.iter().copied().chain(answers.iter().map(|(call, reply)| (call.as_str(), *reply, 0))).collect();
    lab.fake("gt", &answers);
    reach(lab, Provider::Forgejo, "codeberg.org/me/api")
}

#[test]
fn a_forgejo_pull_request_shows_its_diff_threads_reactions_and_scheduled_merge() {
    let lab = Lab::new();
    let (item, patch) = forgejo(&lab, "open", &[]).read(&lab.repo, PULL, 7).unwrap();
    assert_eq!(patch, PATCH);
    assert_eq!((&item["mergeStateStatus"], &item["autoMergeRequest"], &item["reviewRequests"][0]["login"]), (&json!("CLEAN"), &json!({}), &json!("bob")));
    assert_eq!(item["statusCheckRollup"], json!([{"context": "lint", "state": "SKIPPED", "targetUrl": "https://ci.example.com/1"}]));
    assert_eq!((&item["reviews"][0]["state"], &item["commits"][0]["messageHeadline"]), (&json!("CHANGES_REQUESTED"), &json!("Add")));
    assert_eq!((&item["threads"][0]["path"], &item["threads"][0]["line"], &item["threads"][0]["comments"]["nodes"][0]["viewerCanUpdate"]), (&json!("src/a.rs"), &json!(11), &json!(false)));
    assert_eq!((&item["comments"][0]["viewerCanUpdate"], &item["comments"][0]["reactionGroups"][0]["viewerHasReacted"]), (&json!(true), &json!(true)));
}

#[test]
fn forgejo_changes_name_their_endpoint_and_body() {
    let lab = Lab::new();
    let host = forgejo(&lab, "open", &[]);
    let sent = || {
        let call = lab.calls("gt").pop().unwrap();
        let (method, rest) = call.split_once("--method ").unwrap().1.split_once(' ').unwrap();
        let path = rest.split(' ').next().unwrap().trim_start_matches("https://codeberg.org/api/v1/repos/me/api").to_string();
        let body = if rest.contains("--input -") { serde_json::Deserializer::from_str(&lab.stdin("gt")).into_iter::<Value>().last().unwrap().unwrap() } else { Value::Null };
        (format!("{method} {path}"), body)
    };
    type Change = (fn() -> ForgeAction, &'static str, Value);
    let changes: Vec<Change> = vec![
        (|| ForgeAction::DisableAutoMerge, "DELETE /pulls/7/merge", Value::Null),
        (|| ForgeAction::UpdateBranch, "POST /pulls/7/update?style=merge", Value::Null),
        (|| ForgeAction::Rename { title: "New".into() }, "PATCH /pulls/7", json!({"title": "New"})),
        (|| ForgeAction::SetBody { body: "New".into() }, "PATCH /pulls/7", json!({"body": "New"})),
        (|| ForgeAction::Close { reason: String::new() }, "PATCH /pulls/7", json!({"state": "closed"})),
        (|| ForgeAction::Reopen, "PATCH /pulls/7", json!({"state": "open"})),
        (|| ForgeAction::AddReviewer { login: "cat".into() }, "POST /pulls/7/requested_reviewers", json!({"reviewers": ["cat"]})),
        (|| ForgeAction::RemoveReviewer { login: "bob".into() }, "DELETE /pulls/7/requested_reviewers", json!({"reviewers": ["bob"]})),
        (|| ForgeAction::Comment { body: "Hi".into() }, "POST /issues/7/comments", json!({"body": "Hi"})),
        (|| ForgeAction::EditComment { comment: "31".into(), body: "Ho".into(), inline: false }, "PATCH /issues/comments/31", json!({"body": "Ho"})),
        (|| ForgeAction::React { comment: "31".into(), content: "heart".into(), remove: true }, "DELETE /issues/comments/31/reactions", json!({"content": "heart"})),
        (|| ForgeAction::AddLabel { name: "org".into() }, "POST /issues/7/labels", json!({"labels": [9]})),
        (|| ForgeAction::RemoveLabel { name: "bug".into() }, "DELETE /issues/7/labels/3", Value::Null),
        (|| ForgeAction::RemoveLabel { name: "org".into() }, "PUT /issues/7/labels", json!({"labels": [3]})),
    ];
    for (action, call, body) in changes {
        act(&lab, &host, 7, action).unwrap();
        assert_eq!(sent(), (call.to_string(), body));
    }
    assert!(act(&lab, &host, 7, merge("squash", false, "older")).unwrap_err().contains("Load new commits"));
    act(&lab, &host, 7, merge("rebase", true, "abc")).unwrap();
    assert_eq!(sent(), ("POST /pulls/7/merge".into(), json!({"Do": "rebase", "delete_branch_after_merge": true, "head_commit_id": "abc", "merge_when_checks_succeed": true})));
    act(&lab, &host, 7, review("request-changes", vec![line("src/a.rs", 11, "old"), line("src/a.rs", 12, "new")], "abc")).unwrap();
    assert_eq!(
        sent(),
        (
            "POST /pulls/7/reviews".into(),
            json!({"event": "REQUEST_CHANGES", "body": "See lines", "commit_id": "abc", "comments": [{"path": "src/a.rs", "body": "On old 11", "old_position": 11, "new_position": 0}, {"path": "src/a.rs", "body": "On new 12", "old_position": 0, "new_position": 12}]})
        )
    );
    for action in [ForgeAction::Draft, ForgeAction::Resolve { thread: "32".into() }, ForgeAction::SetBase { base: "next".into() }] {
        assert!(host.act(&lab.repo, PULL, 7, action, None).unwrap_err().ends_with("on Forgejo / Gitea. Do it on the host."));
    }
}

#[test]
fn a_forgejo_merge_whose_branch_could_not_be_deleted_is_still_a_merge() {
    let lab = Lab::new();
    let post = "api --host https://codeberg.org --method POST https://codeberg.org/api/v1/repos/me/api/pulls/7/merge";
    let refused = act(&lab, &forgejo(&lab, "open", &[(post, r#"{"message":"checks failed"}"#, 1)]), 7, merge("squash", false, "abc")).unwrap_err();
    assert!(refused.contains("Forgejo rejected the change on codeberg.org."), "{refused}");
    // The state is read again after the refusal, and by then the merge is there.
    let host = forgejo(&lab, "merged", &[(post, r#"{"message":"branch is protected"}"#, 1)]);
    assert_eq!(act(&lab, &host, 7, merge("squash", false, "abc")).unwrap().message, "Merged #7.");
}
