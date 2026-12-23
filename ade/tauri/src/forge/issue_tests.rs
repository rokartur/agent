//! Issues on each host: what the page and the agent's tools ask of `gh`, `glab`, `gt` and `az`, against recorded
//! answers. No host, account or profile is touched.

use ade_core::store::SessionMeta;
use serde_json::{Value, json};

use super::agent::Desk;
use super::host::Provider;
use super::issue_links::{Target, Tracker, number};
use super::pr::ForgeQuery;
use super::settings::ForgeSettings;
use super::tests::Lab;
use super::{ForgeAction, ForgeIssueInput, ForgeKind, ForgeOutcome, Place, Reach, agent_issues};

const ISSUES: ForgeKind = ForgeKind::Issues;
const BOARD: &str = "https://dev.azure.com/org/my%20project/_workitems/edit/";

fn desk(lab: &Lab, provider: Provider, repo: &str) -> Desk {
    Desk { place: Place { dir: lab.repo.clone(), root: lab.root.clone() }, reach: Reach { cli: lab.cli(), provider, settings: ForgeSettings::default(), repo: repo.into() } }
}

fn azure(lab: &Lab) -> Desk {
    desk(lab, Provider::AzureDevops, "dev.azure.com/org/my project/my api")
}

/// Does what `action` makes, with a yes when it is asked.
fn act(lab: &Lab, reach: &Reach, number: u64, action: impl Fn() -> ForgeAction) -> Result<ForgeOutcome, String> {
    let asked = reach.act(&lab.repo, ISSUES, number, action(), None)?;
    match &asked.confirm {
        Some(confirm) => reach.act(&lab.repo, ISSUES, number, action(), Some(&confirm.token)),
        None => Ok(asked),
    }
}

fn work_item(id: u64, state: &str, more: Value) -> Value {
    let mut fields = json!({
        "System.TeamProject": "My Project", "System.WorkItemType": "Bug", "System.State": state, "System.Title": format!("Item {id}"), "System.Tags": "ui; urgent",
        "System.CreatedBy": {"displayName": "Ann", "uniqueName": "ann@example.com"}, "System.AssignedTo": {"displayName": "Bob", "uniqueName": "bob@example.com"},
        "System.CreatedDate": "2026-01-01T00:00:00Z", "System.ChangedDate": "2026-01-02T00:00:00Z", "System.CommentCount": 1, "Microsoft.VSTS.TCM.ReproSteps": "<div>Tap twice</div>",
    });
    fields.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    json!({"id": id, "rev": 4, "fields": fields})
}

/// `az` of a project with two types. `found` is what a query finds; `more` answers come first.
fn board(lab: &Lab, found: &[Value], more: &[(&str, &str, i32)]) {
    let kinds = json!({"value": [
        {"name": "Epic", "isDisabled": true, "states": []},
        {"name": "Bug", "states": [{"name": "New", "category": "Proposed"}, {"name": "Active", "category": "InProgress"}, {"name": "Shipped", "category": "Resolved"}, {"name": "Closed", "category": "Completed"}]},
        {"name": "Task", "states": [{"name": "To Do", "category": "Proposed"}, {"name": "Done", "category": "Completed"}]}]});
    // Azure gives the batch in an order of its own.
    let batch: Vec<Value> = found.iter().rev().cloned().collect();
    let ids: Vec<Value> = found.iter().map(|item| json!({"id": item["id"]})).collect();
    let comments = json!({"comments": [
        {"id": 12, "text": "Second", "createdBy": {"uniqueName": "bob@example.com"}, "createdDate": "2026-01-03T00:00:00Z", "reactions": [{"type": "heart", "count": 2, "isCurrentUserEngaged": true}, {"type": "unknown", "count": 1}]},
        {"id": 11, "text": "First", "createdBy": {"uniqueName": "ann@example.com"}, "createdDate": "2026-01-02T00:00:00Z"},
        {"id": 10, "text": "Gone", "isDeleted": true}]});
    let invoke = |resource: &str| format!("devops invoke --area wit --resource {resource} ");
    let first = found.first().cloned().unwrap_or_default().to_string();
    let answers = [
        (invoke("workitemtypes"), kinds.to_string()),
        (invoke("wiql"), json!({"workItems": ids}).to_string()),
        (invoke("workitemsbatch"), json!({"value": batch}).to_string()),
        (invoke("commentsReactions"), "{}".to_string()),
        (invoke("comments"), comments.to_string()),
        ("boards work-item show".to_string(), first.clone()),
        ("boards work-item update".to_string(), first),
        ("boards work-item create".to_string(), r#"{"id": 31}"#.to_string()),
    ];
    lab.fake("az", &more.iter().copied().chain(answers.iter().map(|(call, reply)| (call.as_str(), reply.as_str(), 0))).collect::<Vec<_>>());
}

/// What `az` was asked, without what every call of the board says.
fn asked(lab: &Lab) -> Vec<String> {
    const EVERY: &str = " --detect false --organization https://dev.azure.com/org --only-show-errors --output json";
    lab.calls("az").iter().map(|call| call.strip_suffix(EVERY).unwrap_or_else(|| panic!("{call} names the organization")).to_string()).collect()
}

fn login(of: &Value) -> &str {
    of["login"].as_str().unwrap()
}

#[test]
fn azure_work_items_are_listed_in_the_order_of_the_query_with_the_state_of_their_type() {
    let lab = Lab::new();
    let reach = azure(&lab).reach;
    board(&lab, &[work_item(8, "Shipped", json!({})), work_item(5, "New", json!({"System.AssignedTo": null, "System.Tags": null}))], &[]);
    let rows = reach.list(&lab.repo, ISSUES, &ForgeQuery { state: "all".into(), ..ForgeQuery::default() }).unwrap();
    let shown: Vec<_> = rows.iter().map(|row| (row["number"].as_u64().unwrap(), row["state"].as_str().unwrap(), row["stateName"].as_str().unwrap())).collect();
    assert_eq!(shown, [(8, "CLOSED", "Shipped"), (5, "OPEN", "New")]);
    assert_eq!((login(&rows[0]["author"]), login(&rows[0]["assignees"][0]), &rows[0]["labels"]), ("ann@example.com", "bob@example.com", &json!([{"name": "ui"}, {"name": "urgent"}])));
    assert_eq!((&rows[0]["url"], &rows[1]["assignees"], &rows[1]["labels"]), (&json!(format!("{BOARD}8")), &json!([]), &json!([])));
    assert_eq!(lab.bodies("az")[1]["ids"], json!([8, 5]));

    // What the filters say is in the query, with its quotes kept inside their text.
    let lab = Lab::new();
    let reach = azure(&lab).reach;
    board(&lab, &[], &[]);
    let query = ForgeQuery { search: "Ann's tap".into(), label: "ui".into(), assignee: "bob@example.com".into(), author: "ann@example.com".into(), ..ForgeQuery::default() };
    assert_eq!(reach.list(&lab.repo, ISSUES, &query).unwrap(), Vec::<Value>::new());
    let sent = lab.bodies("az")[0]["query"].as_str().unwrap().to_string();
    for part in [
        "[System.TeamProject] = 'my project'",
        "[System.State] NOT IN ('Closed', 'Done', 'Shipped')",
        "[System.Title] CONTAINS 'Ann''s tap'",
        "[System.Tags] CONTAINS 'ui'",
        "[System.AssignedTo] = 'bob@example.com'",
        "[System.CreatedBy] = 'ann@example.com'",
        "ORDER BY [System.ChangedDate] DESC",
    ] {
        assert!(sent.contains(part), "{part} in {sent}");
    }
    reach.list(&lab.repo, ISSUES, &ForgeQuery { state: "closed".into(), search: "#8".into(), ..ForgeQuery::default() }).unwrap();
    let sent = lab.bodies("az")[1]["query"].as_str().unwrap().to_string();
    assert!(sent.contains("[System.State] IN ('Closed'") && sent.contains("[System.Id] = 8"), "{sent}");
    assert!(reach.list(&lab.repo, ISSUES, &ForgeQuery { state: "merged".into(), ..ForgeQuery::default() }).is_err());
}

#[test]
fn an_azure_work_item_reads_with_its_comments_reactions_and_the_states_of_its_type() {
    let lab = Lab::new();
    let reach = azure(&lab).reach;
    board(&lab, &[work_item(8, "Active", json!({}))], &[]);
    let (item, patch) = reach.read(&lab.repo, ISSUES, 8).unwrap();
    assert_eq!((patch.as_str(), &item["title"], &item["body"], &item["state"]), ("", &json!("Item 8"), &json!("<div>Tap twice</div>"), &json!("OPEN")));
    assert_eq!(
        item["states"],
        json!([{"category": "open", "name": "New"}, {"category": "open", "name": "Active"}, {"category": "closed", "name": "Shipped"}, {"category": "closed", "name": "Closed"}])
    );
    let comments = item["comments"].as_array().unwrap();
    assert_eq!(comments.iter().map(|comment| comment["body"].as_str().unwrap()).collect::<Vec<_>>(), ["First", "Second"], "oldest first, and none that was deleted");
    assert_eq!(comments[1]["reactionGroups"], json!([{"content": "HEART", "users": {"totalCount": 2}, "viewerHasReacted": true}]));

    // Comments that cannot be read leave the rest, and say so.
    let lab = Lab::new();
    let reach = azure(&lab).reach;
    board(&lab, &[work_item(8, "Active", json!({}))], &[("devops invoke --area wit --resource comments ", "TF401027: no permission", 1)]);
    let (item, _) = reach.read(&lab.repo, ISSUES, 8).unwrap();
    assert!(item["commentsError"].as_str().unwrap().contains("no permission"), "{item}");

    // `az` finds a work item by its number in the whole organization.
    let lab = Lab::new();
    let reach = azure(&lab).reach;
    board(&lab, &[work_item(8, "Active", json!({"System.TeamProject": "Payroll"}))], &[]);
    assert_eq!(reach.read(&lab.repo, ISSUES, 8).unwrap_err(), "my project has no work item #8.");
    assert_eq!(reach.one(&lab.repo, ISSUES, 8).unwrap_err(), "my project has no work item #8.");
    assert!(reach.act(&lab.repo, ISSUES, 8, ForgeAction::Comment { body: "Hi".into() }, None).unwrap_err().contains("no work item"));
    assert!(lab.bodies("az").is_empty(), "nothing is written to another project");
}

#[test]
fn changes_of_an_azure_work_item_go_through_its_fields_and_the_comments_api() {
    let lab = Lab::new();
    let reach = azure(&lab).reach;
    board(&lab, &[work_item(8, "Active", json!({}))], &[]);
    let last = || asked(&lab).pop().unwrap();
    let update = |rest: &str| format!("boards work-item update --id 8 {rest}");
    let changes: [(fn() -> ForgeAction, String); 9] = [
        (|| ForgeAction::Rename { title: "@home".into() }, update("--title=@-")),
        (|| ForgeAction::SetBody { body: "New".into() }, update("--fields Microsoft.VSTS.TCM.ReproSteps=New")),
        (|| ForgeAction::AddLabel { name: "api".into() }, update("--fields System.Tags=ui; urgent; api")),
        (|| ForgeAction::RemoveLabel { name: "UI".into() }, update("--fields System.Tags=urgent")),
        (|| ForgeAction::AddAssignee { login: "cat@example.com".into() }, update("--fields System.AssignedTo=cat@example.com")),
        (|| ForgeAction::RemoveAssignee { login: "bob@example.com".into() }, update("--fields System.AssignedTo=")),
        (|| ForgeAction::Close { reason: String::new() }, update("--state Closed")),
        (|| ForgeAction::Reopen, update("--state New")),
        (|| ForgeAction::SetState { name: "shipped".into() }, update("--state Shipped")),
    ];
    for (action, call) in changes {
        assert!(act(&lab, &reach, 8, action).unwrap().done);
        assert_eq!(last(), call);
    }
    assert_eq!(lab.stdin("az"), "@home", "text az would read as a file's name goes on stdin");
    let asks = reach.act(&lab.repo, ISSUES, 8, ForgeAction::Close { reason: String::new() }, None).unwrap();
    assert!(asks.confirm.is_some_and(|confirm| confirm.title == "Close #8?") && last().starts_with("devops invoke"), "closing asks first");

    let invoke =
        |resource: &str, version: &str, route: &str| format!("devops invoke --area wit --resource {resource} --api-version {version} --route-parameters project=my project workItemId=8{route}");
    act(&lab, &reach, 8, || ForgeAction::Comment { body: "@bob \"seen\"\n".into() }).unwrap();
    assert!(last().starts_with(&invoke("comments", "7.1-preview", "")) && last().contains("--http-method POST"), "{}", last());
    act(&lab, &reach, 8, || ForgeAction::EditComment { comment: "11".into(), body: "Edited".into(), inline: false }).unwrap();
    assert!(last().starts_with(&invoke("comments", "7.1-preview", " commentId=11")) && last().contains("--http-method PATCH"), "{}", last());
    assert_eq!(lab.bodies("az"), [json!({"text": "@bob \"seen\"\n"}), json!({"text": "Edited"})]);
    for (remove, method) in [(false, "PUT"), (true, "DELETE")] {
        act(&lab, &reach, 8, || ForgeAction::React { comment: "11".into(), content: "laugh".into(), remove }).unwrap();
        assert!(last().contains(" commentId=11 reactionType=smile ") && last().ends_with(&format!("--http-method {method}")), "{}", last());
    }

    let writes = || lab.calls("az").iter().filter(|call| call.contains(" update ") || call.contains("--http-method")).count();
    let before = writes();
    let refused: [(ForgeAction, &str); 9] = [
        (ForgeAction::React { comment: "11".into(), content: "rocket".into(), remove: false }, "no reaction rocket"),
        (ForgeAction::EditComment { comment: "11/x".into(), body: "x".into(), inline: false }, "no such comment"),
        (ForgeAction::AddLabel { name: "a; b".into() }, "is not a tag"),
        (ForgeAction::AddLabel { name: "@/etc/passwd".into() }, "starts with @"),
        (ForgeAction::AddAssignee { login: "@/etc/passwd".into() }, "starts with @"),
        (ForgeAction::RemoveAssignee { login: "cat@example.com".into() }, "is not assigned"),
        (ForgeAction::SetBody { body: "@/etc/passwd".into() }, "start with @"),
        (ForgeAction::SetState { name: "Done".into() }, "A Bug has no state Done. Its states: New, Active, Shipped, Closed."),
        (ForgeAction::Draft, "An issue has no draft state."),
    ];
    for (action, why) in refused {
        let error = reach.act(&lab.repo, ISSUES, 8, action, None).unwrap_err();
        assert!(error.contains(why), "{error}");
    }
    assert_eq!(writes(), before, "a refused change writes nothing");

    // Someone else's tag that `az` would read as a file's name never starts the value.
    board(&lab, &[work_item(8, "Active", json!({"System.Tags": "@/etc/passwd; ui"}))], &[]);
    act(&lab, &reach, 8, || ForgeAction::AddLabel { name: "api".into() }).unwrap();
    assert_eq!(last(), update("--fields System.Tags=ui; api; @/etc/passwd"));
    let error = act(&lab, &reach, 8, || ForgeAction::RemoveLabel { name: "ui".into() }).unwrap_err();
    assert!(error.contains("starts with @"), "{error}");
}

#[test]
fn an_azure_issue_is_filed_as_the_first_type_the_project_has() {
    let lab = Lab::new();
    let reach = azure(&lab).reach;
    board(&lab, &[], &[]);
    let input = ForgeIssueInput { title: "@tap".into(), body: "Twice".into(), labels: vec!["ui".into(), "urgent".into()], assignees: vec!["bob@example.com".into()] };
    let made = reach.create_issue(&lab.repo, &input).unwrap();
    assert_eq!(made.url, format!("{BOARD}31"));
    let calls = asked(&lab);
    assert_eq!(calls[1], "boards work-item create --project my project --type Bug --title=@- --fields System.Tags=ui; urgent System.AssignedTo=bob@example.com");
    assert_eq!(calls[2], "boards work-item update --id 31 --fields Microsoft.VSTS.TCM.ReproSteps=Twice", "a bug keeps its text in its steps to reproduce");
    assert_eq!(lab.stdin("az"), "@tap");

    // Filed without its text: said, with the page, so it is not filed twice.
    board(&lab, &[], &[("boards work-item update", "TF401320: rule error", 1)]);
    let made = reach.create_issue(&lab.repo, &input).unwrap();
    assert!(made.done && made.url.ends_with("/31") && made.message.contains("its description was not saved"), "{}", made.message);
    let many = ForgeIssueInput { assignees: vec!["a".into(), "b".into()], ..input };
    assert!(reach.create_issue(&lab.repo, &many).unwrap_err().contains("one assignee at most"));
}

#[test]
fn an_issues_assignees_change_on_each_host_the_way_it_takes_them() {
    let lab = Lab::new();
    lab.fake("gh", &[("issue edit 9", "", 0)]);
    let github = desk(&lab, Provider::Github, "github.com/me/api").reach;
    act(&lab, &github, 9, || ForgeAction::AddAssignee { login: "bob".into() }).unwrap();
    act(&lab, &github, 9, || ForgeAction::RemoveAssignee { login: "ann".into() }).unwrap();
    assert_eq!(lab.calls("gh"), ["issue edit 9 --add-assignee=bob", "issue edit 9 --remove-assignee=ann"]);
    lab.fake("glab", &[("issue update 9", "", 0)]);
    let gitlab = desk(&lab, Provider::Gitlab, "gitlab.com/group/api").reach;
    act(&lab, &gitlab, 9, || ForgeAction::AddAssignee { login: "bob".into() }).unwrap();
    act(&lab, &gitlab, 9, || ForgeAction::RemoveAssignee { login: "ann".into() }).unwrap();
    assert_eq!(lab.calls("glab"), ["issue update 9 --assignee=+bob", "issue update 9 --assignee=-ann"]);
    let issue = json!({"number": 9, "title": "Tap", "state": "open", "assignees": [{"login": "ann"}], "labels": []}).to_string();
    lab.fake("gt", &[("api ", &issue, 0)]);
    let forgejo = desk(&lab, Provider::Forgejo, "codeberg.org/me/api").reach;
    act(&lab, &forgejo, 9, || ForgeAction::AddAssignee { login: "bob".into() }).unwrap();
    act(&lab, &forgejo, 9, || ForgeAction::RemoveAssignee { login: "Ann".into() }).unwrap();
    let sent: Vec<Value> = serde_json::Deserializer::from_str(&lab.stdin("gt")).into_iter::<Value>().map(Result::unwrap).collect();
    assert_eq!(sent, [json!({"assignees": ["ann", "bob"]}), json!({"assignees": []})]);
    for reach in [&github, &gitlab, &forgejo] {
        assert!(reach.act(&lab.repo, ISSUES, 9, ForgeAction::AddAssignee { login: "--body=x".into() }, None).unwrap_err().contains("is not a login"));
        assert!(reach.act(&lab.repo, ISSUES, 9, ForgeAction::SetState { name: "Done".into() }, None).is_err());
        // A pull request has reviewers here, not assignees.
        assert!(reach.act(&lab.repo, ForgeKind::PullRequests, 9, ForgeAction::AddAssignee { login: "bob".into() }, None).unwrap_err().contains("cannot change the assignees"));
    }
}

#[test]
fn a_reaction_on_a_gitlab_issue_comment_goes_to_that_issue() {
    let lab = Lab::new();
    lab.fake("glab", &[("api ", "{}", 0)]);
    let gitlab = desk(&lab, Provider::Gitlab, "gitlab.com/group/api").reach;
    act(&lab, &gitlab, 9, || ForgeAction::React { comment: "31".into(), content: "heart".into(), remove: false }).unwrap();
    let call = lab.calls("glab").pop().unwrap();
    assert!(call.contains("projects/:id/issues/9/notes/31/award_emoji"), "{call}");
}

// --- The agent's tools ---

fn thread() -> SessionMeta {
    SessionMeta { id: "s1".into(), project: "/work/api".into(), ..SessionMeta::default() }
}

#[test]
fn the_issue_tools_have_t3_codes_names_and_say_what_they_change() {
    let all = agent_issues::tools();
    let said: Vec<_> = all
        .iter()
        .map(|tool| {
            let notes = &tool["annotations"];
            (tool["name"].as_str().unwrap(), notes["readOnlyHint"] == true, notes["destructiveHint"] == true, notes["idempotentHint"] == true)
        })
        .collect();
    assert_eq!(
        said,
        [
            ("list_issues", true, false, true),
            ("read_issue", true, false, true),
            ("create_issue", false, false, false),
            ("comment_on_issue", false, false, false),
            ("set_issue_state", false, false, true)
        ]
    );
    assert!(all.iter().all(|tool| tool["inputSchema"]["additionalProperties"] == false));
}

#[test]
fn an_agent_lists_reads_and_changes_github_issues_of_its_own_project_only() {
    let lab = Lab::new();
    let issue = |number: u64| json!({"number": number, "title": format!("Issue {number}"), "state": "OPEN", "stateReason": "", "author": {"login": "ann"}, "assignees": [{"login": "bob"}], "labels": [{"name": "bug"}], "updatedAt": "2026-01-02T00:00:00Z", "url": format!("https://github.com/me/api/issues/{number}")});
    let mut one = issue(9);
    one.as_object_mut().unwrap().extend(
        json!({"body": "Why", "createdAt": "2026-01-01T00:00:00Z", "closedAt": null, "comments": [{"id": "c1", "author": {"login": "eve"}, "body": "Same here", "createdAt": "2026-01-02T00:00:00Z"}]})
            .as_object()
            .unwrap()
            .clone(),
    );
    let rows: Vec<Value> = (1..=3).map(issue).collect();
    lab.fake(
        "gh",
        &[
            ("issue list", &json!(rows).to_string(), 0),
            ("issue view 9", &one.to_string(), 0),
            ("api graphql", r#"{"data":{}}"#, 0),
            ("issue create", "https://github.com/me/api/issues/12\n", 0),
            ("issue comment 9", "", 0),
            ("issue close 9", "", 0),
        ],
    );
    let (desk, meta) = (desk(&lab, Provider::Github, "github.com/me/api"), thread());
    let call = |tool: &str, input: Value| desk.issues(&meta, tool, input);
    let first = call("list_issues", json!({"limit": 2, "query": "tap"})).unwrap();
    assert_eq!(
        first["issues"][0],
        json!({"projectId": "/work/api", "tracker": "github", "host": "github.com", "scope": "me/api", "key": "1", "url": "https://github.com/me/api/issues/1", "displayKey": "#1", "title": "Issue 1",
            "state": {"category": "open", "name": "Open"}, "author": "ann", "assignees": ["bob"], "labels": ["bug"], "updatedAt": "2026-01-02T00:00:00Z"})
    );
    let next = call("list_issues", json!({"limit": 2, "query": "tap", "cursors": first["nextCursors"]})).unwrap();
    assert_eq!((next["issues"].as_array().unwrap().len(), &next["issues"][0]["key"], &next["nextCursors"]), (1, &json!("3"), &json!({})));
    let listed = lab.calls("gh").remove(0);
    assert!(listed.contains("tap sort:updated-desc") && listed.contains("assignees"), "{listed}");

    let read = call("read_issue", json!({"url": "https://github.com/me/api/issues/9"})).unwrap();
    assert_eq!((&read["body"], &read["comments"][0]["author"], &read["writable"], &read["commentsTruncated"]), (&json!("Why"), &json!("eve"), &json!(true), &json!(false)));
    assert_eq!(read["states"], json!([{"category": "open", "name": "Open"}, {"category": "closed", "name": "Completed"}, {"category": "closed", "name": "Not planned"}]));
    let made = call("create_issue", json!({"title": "New", "body": "Text", "labels": ["bug"], "assignees": ["bob"]})).unwrap();
    assert_eq!((&made["key"], &made["url"]), (&json!("12"), &json!("https://github.com/me/api/issues/12")));
    assert_eq!(call("comment_on_issue", json!({"key": "9", "body": "Seen"})).unwrap()["key"], "9");
    assert_eq!(call("set_issue_state", json!({"key": "9", "state": "not planned"})).unwrap()["key"], "9");
    let closed = lab.calls("gh").pop().unwrap();
    assert!(closed.starts_with("issue close 9") && closed.contains("not planned"), "{closed}");

    let before = lab.calls("gh").len();
    call("set_issue_state", json!({"key": "9", "state": "Open"})).unwrap();
    assert!(lab.calls("gh")[before..].iter().all(|call| !call.starts_with("issue reopen")), "it is open already");
    let writes = || lab.calls("gh").iter().filter(|call| ["issue create", "issue comment", "issue close", "issue reopen"].iter().any(|write| call.starts_with(write))).count();
    let before = writes();
    for (tool, input, why) in [
        ("read_issue", json!({"url": "https://github.com/me/other/issues/9"}), "this session's repository"),
        ("read_issue", json!({}), "URL or key"),
        ("comment_on_issue", json!({"key": "9", "body": " "}), "Pass body"),
        ("comment_on_issue", json!({"key": "9", "body": "x", "projectId": "/work/other"}), "its own project"),
        ("comment_on_issue", json!({"key": "9; rm", "body": "x"}), "positive issue number"),
        ("set_issue_state", json!({"key": "9", "state": "Done"}), "Its states: Open, Completed, Not planned."),
        ("create_issue", json!({"title": " "}), "needs a title"),
        ("create_issue", json!({"title": "x", "projectId": "/work/other"}), "its own project"),
        ("list_issues", json!({"cursors": {"me/other": "x"}}), "cursor"),
        ("delete_issue", json!({"key": "9"}), "Unknown issue tool"),
    ] {
        let error = call(tool, input.clone()).unwrap_err();
        assert!(error.contains(why), "{tool} {input}: {error}");
    }
    assert_eq!(writes(), before, "a refused call writes nothing");
}

#[test]
fn an_agent_moves_an_azure_work_item_to_a_state_read_issue_names() {
    let lab = Lab::new();
    board(&lab, &[work_item(8, "Active", json!({}))], &[]);
    let (desk, meta) = (azure(&lab), thread());
    let read = desk.issues(&meta, "read_issue", json!({"url": format!("{BOARD}8")})).unwrap();
    assert_eq!(
        (&read["state"], &read["states"][2], &read["scope"]),
        (&json!({"category": "open", "name": "Active"}), &json!({"category": "closed", "name": "Shipped"}), &json!("org/my project/my api"))
    );
    desk.issues(&meta, "set_issue_state", json!({"key": "8", "state": "Shipped"})).unwrap();
    assert_eq!(asked(&lab).pop().unwrap(), "boards work-item update --id 8 --state Shipped");
}

#[test]
fn a_linked_issue_is_known_by_its_page_on_every_tracker() {
    let lab = Lab::new();
    for (provider, repo, prefix) in [
        (Provider::Github, "github.com/me/api", "https://github.com/me/api/issues/"),
        (Provider::Gitlab, "gitlab.com/group/sub/api", "https://gitlab.com/group/sub/api/-/issues/"),
        (Provider::Forgejo, "codeberg.org/me/api", "https://codeberg.org/me/api/issues/"),
        (Provider::AzureDevops, "dev.azure.com/org/my project/my api", BOARD),
    ] {
        let tracker = Tracker::of(&desk(&lab, provider, repo).reach).unwrap();
        assert_eq!(tracker.prefix, prefix);
        let named = |url: &str| number(&Target { url: Some(url.into()), ..Target::default() }, &tracker.prefix);
        // Azure and GitHub write the names of a page as they were typed when it was made.
        assert_eq!((named(&format!("{prefix}8")), named(&format!("{}8/", prefix.replace("my%20project", "My%20Project")))), (Ok(8), Ok(8)));
        assert!(named("https://example.com/issues/8").is_err());
        assert_eq!(tracker.identity(&thread(), 8)["url"], format!("{prefix}8"));
    }
    assert!(Tracker::of(&desk(&lab, Provider::Bitbucket, "bitbucket.org/me/api").reach).is_err());
}
