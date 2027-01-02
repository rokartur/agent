//! What Agent changes on a GitLab merge request or issue, and the conversation it shows, through `glab`. Text the user
//! typed goes in on stdin or as `--flag=value`, never as an argument of its own.

use std::path::Path;

use ade_core::forge::{self, Outcome};
use ring::digest::{SHA1_FOR_LEGACY_USE_ONLY, digest};
use serde_json::{Value, json};

use super::ci::from_gitlab_job;
use super::confirm::{ForgeOutcome, ask};
use super::host::Provider;
use super::pr::{self, ForgeLineComment, flag};
use super::run::{Cli, Program, WRITE};
use super::{ForgeAction, ForgeKind};

/// Who is signed in and every note's reactions; GitLab's REST notes carry neither.
const AWARDS: &str = "query($path:ID!,$iid:String!){currentUser{username} project(fullPath:$path){item:NOUN(iid:$iid){notes(last:100){nodes{id awardEmoji{nodes{name user{username}}}}}}}}";

fn path(kind: ForgeKind, number: u64) -> String {
    format!("projects/:id/{}/{number}", if matches!(kind, ForgeKind::PullRequests) { "merge_requests" } else { "issues" })
}

fn send(cli: &Cli, dir: &Path, method: &str, path: &str, body: Option<&Value>) -> Result<Value, String> {
    let mut args = vec!["api", path, "--method", method];
    let input = body.map(Value::to_string);
    if input.is_some() {
        args.extend(["--header", "Content-Type: application/json", "--input", "-"]);
    }
    let output = cli.run(Program::Glab, dir, &args, input.as_deref().map(str::as_bytes), WRITE)?;
    if !output.status.success() {
        return Err(cli.failed(Program::Glab, &["api"], &output));
    }
    Ok(serde_json::from_slice(&output.stdout).unwrap_or(Value::Null))
}

fn graphql(cli: &Cli, dir: &Path, query: &str, variables: Value) -> Result<Value, String> {
    let reply = send(cli, dir, "POST", "graphql", Some(&json!({"query": query, "variables": variables})))?;
    match reply["errors"][0]["message"].as_str() {
        Some(error) => Err(format!("GitLab refused it: {error}")),
        None => Ok(reply["data"].clone()),
    }
}

/// `group/project` of `references.full`: `group/project!7` or `group/project#7`.
fn project(item: &Value) -> &str {
    item["references"]["full"].as_str().and_then(|full| full.rsplit_once(['!', '#'])).map_or("", |(project, _)| project)
}

/// Adds the review threads of merge request `item`, and to each comment its reactions and whether the viewer wrote it.
/// A part GitLab does not answer is left out: the merge request itself was read.
pub(super) fn converse(cli: &Cli, dir: &Path, kind: ForgeKind, number: u64, item: &Value, read: &mut Value) {
    let noun = if matches!(kind, ForgeKind::PullRequests) { "mergeRequest" } else { "issue" };
    let known = graphql(cli, dir, &AWARDS.replace("NOUN", noun), json!({"path": project(item), "iid": number.to_string()})).unwrap_or_default();
    let me = known["currentUser"]["username"].as_str().unwrap_or("").to_string();
    let notes = known["project"]["item"]["notes"]["nodes"].as_array().cloned().unwrap_or_default();
    let add = |comment: &mut Value| {
        let id = format!("/{}", comment["id"].as_str().unwrap_or(""));
        let awards: Vec<(&str, &str)> = notes
            .iter()
            .filter(|note| note["id"].as_str().is_some_and(|gid| gid.ends_with(&id)))
            .flat_map(|note| note["awardEmoji"]["nodes"].as_array().into_iter().flatten())
            .filter_map(|award| {
                let (_, content, _) = pr::REACTIONS.into_iter().find(|(.., name)| award["name"] == *name)?;
                Some((content, award["user"]["username"].as_str().unwrap_or("")))
            })
            .collect();
        comment["reactionGroups"] = pr::reaction_groups(&awards, &me);
        if !me.is_empty() {
            comment["viewerCanUpdate"] = json!(comment["author"]["login"] == me.as_str());
        }
    };
    if matches!(kind, ForgeKind::PullRequests)
        && let Ok(discussions) = cli.json(Program::Glab, dir, &["api", &format!("{}/discussions?per_page=100", path(kind, number))])
    {
        let mut inline: Vec<String> = Vec::new();
        let threads: Vec<Value> = discussions
            .as_array()
            .into_iter()
            .flatten()
            .filter(|discussion| discussion["notes"][0]["position"].is_object())
            .map(|discussion| {
                let notes = discussion["notes"].as_array().cloned().unwrap_or_default();
                let position = &notes[0]["position"];
                let new = position["new_line"].is_u64();
                let comments: Vec<Value> = notes
                    .iter()
                    .filter(|note| note["system"] != true)
                    .map(|note| {
                        let id = note["id"].to_string();
                        inline.push(id.clone());
                        let mut comment =
                            json!({"id": id, "author": {"login": note["author"]["username"], "avatarUrl": note["author"]["avatar_url"]}, "body": note["body"], "createdAt": note["created_at"]});
                        add(&mut comment);
                        comment
                    })
                    .collect();
                json!({"id": discussion["id"], "isResolved": notes[0]["resolved"] == true, "path": position[if new { "new_path" } else { "old_path" }],
                    "line": position[if new { "new_line" } else { "old_line" }], "comments": {"nodes": comments}})
            })
            .collect();
        read["threads"] = json!(threads);
        if let Some(comments) = read["comments"].as_array_mut() {
            comments.retain(|comment| !inline.iter().any(|id| comment["id"] == id.as_str()));
        }
    }
    read["comments"].as_array_mut().into_iter().flatten().for_each(add);
}

/// The jobs of merge request `item`'s pipeline as checks. The pipeline itself is the one check where GitLab does not
/// list them, and stays beside them where they do not explain how it stands, as when another service failed it.
pub(super) fn jobs(cli: &Cli, dir: &Path, item: &Value) -> Vec<Value> {
    let whole = pr::from_gitlab(item, &Value::Null)["statusCheckRollup"].as_array().cloned().unwrap_or_default();
    let pipeline = &item["head_pipeline"];
    let (Some(id), Some(project)) = (pipeline["id"].as_u64(), pipeline["project_id"].as_u64()) else { return whole };
    let mut all = Vec::new();
    for part in ["jobs", "bridges"] {
        for page in 1..=5 {
            let read = cli.json(Program::Glab, dir, &["api", &format!("projects/{project}/pipelines/{id}/{part}?per_page=100&page={page}")]);
            // Half a list would show a pipeline as passed that is not.
            let Ok(Value::Array(rows)) = read else { return whole };
            all.extend(rows.iter().map(|job| from_gitlab_job(job, project)));
            if rows.len() < 100 {
                break;
            }
        }
    }
    let stands = |checks: &[Value]| {
        let outcomes: Vec<Outcome> = checks.iter().map(forge::outcome).collect();
        [Outcome::Failed, Outcome::Running].into_iter().find(|outcome| outcomes.contains(outcome))
    };
    if all.is_empty() || (stands(&whole).is_some() && stands(&whole) != stands(&all)) {
        all.extend(whole);
    }
    all
}

pub(super) fn checks(cli: &Cli, dir: &Path, number: u64) -> Result<Vec<Value>, String> {
    let item = cli.json(Program::Glab, dir, &["api", &path(ForgeKind::PullRequests, number)])?;
    Ok(jobs(cli, dir, &item))
}

/// A note's or a discussion's id as part of a path: GitLab's are numbers and hex digits.
fn id(given: &str) -> Result<&str, String> {
    if !given.is_empty() && given.bytes().all(|byte| byte.is_ascii_alphanumeric()) { Ok(given) } else { Err("GitLab has no such comment.".to_string()) }
}

/// Where a line comment goes. GitLab wants both numbers of a line that did not change and one of a line that did.
fn position(refs: &Value, patch: &str, comment: &ForgeLineComment) -> Result<Value, String> {
    let at = |line: u32| pr::spot(patch, &comment.path, line, comment.side == "old").ok_or_else(|| format!("{}:{line} is not in the diff.", comment.path));
    let spot = at(comment.line)?;
    let mut position =
        json!({"position_type": "text", "base_sha": refs["base_sha"], "head_sha": refs["head_sha"], "start_sha": refs["start_sha"], "old_path": spot.old_path, "new_path": spot.new_path});
    let numbers = |spot: &pr::Spot, on: &mut Value| {
        if spot.kind != '+' {
            on["old_line"] = json!(spot.old);
        }
        if spot.kind != '-' {
            on["new_line"] = json!(spot.new);
        }
    };
    numbers(&spot, &mut position);
    if let Some(first) = comment.start_line.filter(|first| *first < comment.line) {
        let file: String = digest(&SHA1_FOR_LEGACY_USE_ONLY, spot.new_path.as_bytes()).as_ref().iter().map(|byte| format!("{byte:02x}")).collect();
        let end = |spot: pr::Spot| {
            let changed = match spot.kind {
                '+' => json!("new"),
                '-' => json!("old"),
                _ => Value::Null,
            };
            let mut end = json!({"line_code": format!("{file}_{}_{}", spot.old, spot.new), "type": changed});
            numbers(&spot, &mut end);
            end
        };
        position["line_range"] = json!({"start": end(at(first)?), "end": end(spot)});
    }
    Ok(position)
}

/// The review in GitLab's parts: asking for changes first, since it fails where the plan lacks it and then nothing was
/// posted, the line comments, the text, and the approval last, of the head the page read.
fn review(cli: &Cli, dir: &Path, number: u64, verdict: &str, body: &str, comments: &[ForgeLineComment], head: &str) -> Result<ForgeOutcome, String> {
    let of = path(ForgeKind::PullRequests, number);
    let item = cli.json(Program::Glab, dir, &["api", &of])?;
    let now = pr::unmoved(pr::from_gitlab(&item, &Value::Null), number, head, "send the review")?;
    if verdict != "approve" && body.trim().is_empty() && comments.is_empty() {
        return Err("Write the review's text first.".to_string());
    }
    let positions = if comments.is_empty() {
        Vec::new()
    } else {
        let patch = cli.text(Program::Glab, dir, &["mr", "diff", &number.to_string()], super::run::READ)?;
        comments.iter().map(|comment| position(&item["diff_refs"], &patch, comment)).collect::<Result<Vec<_>, _>>()?
    };
    if verdict == "request-changes" {
        let target = json!({"projectPath": project(&item), "iid": number.to_string()});
        let me = graphql(cli, dir, "query{currentUser{username}}", json!({}))?["currentUser"]["username"].clone();
        let mut asked = target.clone();
        (asked["reviewerUsernames"], asked["operationMode"]) = (json!([me]), json!("APPEND"));
        for (mutation, kind, input) in [("mergeRequestSetReviewers", "MergeRequestSetReviewersInput", asked), ("mergeRequestRequestChanges", "MergeRequestRequestChangesInput", target)] {
            let reply = graphql(cli, dir, &format!("mutation($input:{kind}!){{{mutation}(input:$input){{errors}}}}"), json!({"input": input}))?;
            if let Some(error) = reply[mutation]["errors"][0].as_str() {
                return Err(format!("GitLab refused it: {error}\nYour draft comments are kept."));
            }
        }
    }
    let text = !body.trim().is_empty();
    let (parts, mut posted) = (comments.len() as u32 + u32::from(text) + u32::from(verdict == "approve"), 0);
    for (comment, position) in comments.iter().zip(positions) {
        if let Err(error) = send(cli, dir, "POST", &format!("{of}/discussions"), Some(&json!({"body": comment.body, "position": position}))) {
            return pr::review_sent(posted, parts, Some(error));
        }
        posted += 1;
    }
    if text {
        if let Err(error) = send(cli, dir, "POST", &format!("{of}/notes"), Some(&json!({"body": body}))) {
            return pr::review_sent(posted, parts, Some(error));
        }
        posted += 1;
    }
    let approved = if verdict == "approve" { send(cli, dir, "POST", &format!("{of}/approve"), Some(&json!({"sha": now["headRefOid"]}))).err() } else { None };
    pr::review_sent(posted, parts, approved)
}

/// GitLab makes a revert of a commit on a branch of its own, and a merge request from that branch.
fn revert(cli: &Cli, dir: &Path, number: u64, item: &Value) -> Result<ForgeOutcome, String> {
    let text = |field: &str| item[field].as_str().filter(|value| !value.is_empty());
    let mut commit = text("merge_commit_sha").or(text("squash_commit_sha")).map(str::to_string);
    if commit.is_none() {
        // A fast-forward merge makes no commit of its own; the only commit of the merge request then is what it brought.
        let own = cli.json(Program::Glab, dir, &["api", &format!("{}/commits?per_page=2", path(ForgeKind::PullRequests, number))])?;
        commit = own.as_array().filter(|own| own.len() == 1).and_then(|own| own[0]["id"].as_str()).map(str::to_string);
    }
    let Some(commit) = commit else {
        return Err(format!("GitLab names no merge commit of #{number} to revert. Do it on the host."));
    };
    let target = text("target_branch").unwrap_or("");
    let branch = format!("revert-{}", &commit[..commit.len().min(8)]);
    send(cli, dir, "POST", "projects/:id/repository/branches", Some(&json!({"branch": branch, "ref": target})))?;
    let made = send(cli, dir, "POST", &format!("projects/:id/repository/commits/{commit}/revert"), Some(&json!({"branch": branch}))).and_then(|_| {
        send(
            cli,
            dir,
            "POST",
            "projects/:id/merge_requests",
            Some(&json!({"source_branch": branch, "target_branch": target, "title": format!("Revert \"{}\"", text("title").unwrap_or("")), "description": format!("This reverts merge request !{number}"), "remove_source_branch": true})),
        )
    });
    match made {
        Ok(opened) => Ok(ForgeOutcome::made(format!("Opened a revert of #{number}."), opened["web_url"].as_str().unwrap_or(""))),
        Err(error) => {
            let left = send(cli, dir, "DELETE", &format!("projects/:id/repository/branches/{branch}"), None).err().map(|_| format!(" The branch {branch} is still on the host.")).unwrap_or_default();
            Err(format!("{error}\nNo revert was opened.{left}"))
        }
    }
}

pub(super) fn act(cli: &Cli, dir: &Path, kind: ForgeKind, number: u64, action: ForgeAction, confirm: Option<&str>) -> Result<ForgeOutcome, String> {
    let (n, of, place) = (number.to_string(), path(kind, number), dir.to_string_lossy());
    let noun = if matches!(kind, ForgeKind::PullRequests) { "mr" } else { "issue" };
    let run = |args: &[&str]| cli.text(Program::Glab, dir, args, WRITE);
    let now = |seen: &str, what: &str| pr::same_head(cli, dir, Provider::Gitlab, number, seen, what);
    let done = |message: String| Ok(ForgeOutcome::done(message));
    match action {
        ForgeAction::Merge { method, auto, head } => {
            let mut read = now(&head, "merge")?;
            if let Some(asked) = pr::ask_merge(confirm, dir, number, (&method, auto), &read) {
                return Ok(asked);
            }
            if method == "rebase" {
                // GitLab rebases first, which makes a new head: the merge then names that one.
                run(&["mr", "rebase", &n])?;
                read = now("", "merge")?;
            }
            let sha = flag("sha", read["headRefOid"].as_str().unwrap_or(""));
            // Without a value `glab` merges once the pipeline passes, whatever the page asked.
            let mut args = vec!["mr", "merge", &n, "--yes", if auto { "--auto-merge=true" } else { "--auto-merge=false" }];
            if method == "squash" {
                args.push("--squash");
            }
            if sha != "--sha=" {
                args.push(&sha);
            }
            run(&args)?;
            Ok(pr::merged(number, auto))
        }
        ForgeAction::DisableAutoMerge => {
            send(cli, dir, "POST", &format!("{of}/cancel_merge_when_pipeline_succeeds"), None)?;
            done(format!("#{number} no longer merges on its own."))
        }
        ForgeAction::UpdateBranch => {
            run(&["mr", "rebase", &n])?;
            done(format!("Updated the branch of #{number}."))
        }
        ForgeAction::Comment { body } => {
            run(&[noun, "note", &n, &flag("message", &body)])?;
            done("Commented.".to_string())
        }
        ForgeAction::EditComment { comment, body, .. } => {
            send(cli, dir, "PUT", &format!("{of}/notes/{}", id(&comment)?), Some(&json!({"body": body})))?;
            done("Saved the comment.".to_string())
        }
        ForgeAction::Review { verdict, body, comments, head } => review(cli, dir, number, &verdict, &body, &comments, &head),
        ForgeAction::Rename { title } => {
            run(&[noun, "update", &n, &flag("title", &title)])?;
            done("Renamed.".to_string())
        }
        ForgeAction::SetBody { body } => {
            // `glab update` leaves an empty description out and keeps the old one.
            send(cli, dir, "PUT", &of, Some(&json!({"description": body})))?;
            done("Saved the description.".to_string())
        }
        ForgeAction::SetBase { base } => {
            run(&[noun, "update", &n, &flag("target-branch", base.trim())])?;
            done(format!("#{number} now merges into {}.", base.trim()))
        }
        ForgeAction::AddReviewer { login } => {
            // A bare login replaces every reviewer; `+` adds one.
            run(&[noun, "update", &n, &flag("reviewer", &format!("+{}", login.trim()))])?;
            done(format!("Asked {login} for a review."))
        }
        ForgeAction::RemoveReviewer { login } => {
            run(&[noun, "update", &n, &flag("reviewer", &format!("-{login}"))])?;
            done(format!("{login} is no longer asked for a review."))
        }
        ForgeAction::AddLabel { name } => {
            run(&[noun, "update", &n, &flag("label", &name)])?;
            done(format!("Added the label {name}."))
        }
        ForgeAction::RemoveLabel { name } => {
            run(&[noun, "update", &n, &flag("unlabel", &name)])?;
            done(format!("Removed the label {name}."))
        }
        ForgeAction::AddAssignee { login } => {
            run(&[noun, "update", &n, &flag("assignee", &format!("+{}", login.trim()))])?;
            done(format!("Assigned {login}."))
        }
        ForgeAction::RemoveAssignee { login } => {
            run(&[noun, "update", &n, &flag("assignee", &format!("-{}", login.trim()))])?;
            done(format!("{login} is no longer assigned."))
        }
        ForgeAction::SetState { .. } => Err("Close or reopen it: only Azure Boards has named states.".to_string()),
        ForgeAction::React { comment, content, remove } => {
            let (_, _, name) = pr::reaction(&content)?;
            let awards = format!("{of}/notes/{}/award_emoji", id(&comment)?);
            if !remove {
                send(cli, dir, "POST", &format!("{awards}?name={name}"), None)?;
                return done("Reacted.".to_string());
            }
            // GitLab removes a reaction by its id, so the viewer's own is looked up first.
            let me = cli.json(Program::Glab, dir, &["api", "user"])?["username"].clone();
            let given = cli.json(Program::Glab, dir, &["api", &format!("{awards}?per_page=100")])?;
            if let Some(own) = given.as_array().into_iter().flatten().find(|award| award["name"] == name && award["user"]["username"] == me) {
                send(cli, dir, "DELETE", &format!("{awards}/{}", own["id"]), None)?;
            }
            done("Removed the reaction.".to_string())
        }
        ForgeAction::Resolve { thread } => {
            send(cli, dir, "PUT", &format!("{of}/discussions/{}", id(&thread)?), Some(&json!({"resolved": true})))?;
            done("Resolved the thread.".to_string())
        }
        ForgeAction::Unresolve { thread } => {
            send(cli, dir, "PUT", &format!("{of}/discussions/{}", id(&thread)?), Some(&json!({"resolved": false})))?;
            done("Reopened the thread.".to_string())
        }
        ForgeAction::Reply { thread, body } => {
            send(cli, dir, "POST", &format!("{of}/discussions/{}/notes", id(&thread)?), Some(&json!({"body": body})))?;
            done("Replied.".to_string())
        }
        ForgeAction::Close { reason } => {
            if !reason.is_empty() {
                return Err(format!("No close reason {reason}."));
            }
            let term = if noun == "mr" { "merge request without merging" } else { "issue" };
            if let Some(asked) = ask(confirm, &["close", &place, noun, &n], format!("Close #{number}?"), format!("This closes the {term}. You can reopen it later.")) {
                return Ok(asked);
            }
            run(&[noun, "close", &n])?;
            done(format!("Closed #{number}."))
        }
        ForgeAction::Reopen => {
            run(&[noun, "reopen", &n])?;
            done(format!("Reopened #{number}."))
        }
        ForgeAction::Draft => {
            run(&["mr", "update", &n, "--draft"])?;
            done(format!("#{number} is a draft."))
        }
        ForgeAction::Ready => {
            run(&["mr", "update", &n, "--ready"])?;
            done(format!("#{number} is ready for review."))
        }
        ForgeAction::MaintainerEdits { allow } => {
            send(cli, dir, "PUT", &of, Some(&json!({"allow_collaboration": allow})))?;
            done(if allow { "Maintainers can edit the branch." } else { "Maintainers can no longer edit the branch." }.to_string())
        }
        ForgeAction::DeleteBranch => {
            let read = now("", "delete")?;
            let branch = pr::deletable(number, &read)?;
            let encoded = pr::encoded(&branch, b"-_.~");
            let at = cli.json(Program::Glab, dir, &["api", &format!("projects/:id/repository/branches/{encoded}")])?;
            if at["default"] == true {
                return Err(format!("{branch} is the repository's default branch."));
            }
            if at["commit"]["id"] != read["headRefOid"] {
                return Err(format!("{branch} has commits that are not in #{number}. Nothing was deleted."));
            }
            if let Some(asked) = pr::ask_delete(confirm, dir, number, &branch) {
                return Ok(asked);
            }
            send(cli, dir, "DELETE", &format!("projects/:id/repository/branches/{encoded}"), None)?;
            done(format!("Deleted {branch} on the host. Your local branch is kept."))
        }
        ForgeAction::Revert => {
            let item = cli.json(Program::Glab, dir, &["api", &of])?;
            if item["state"] != "merged" {
                return Err(format!("#{number} is not merged, so there is nothing to revert."));
            }
            if let Some(asked) = ask(confirm, &["revert", &place, &n], format!("Open a merge request that reverts #{number}?"), "This opens a new merge request; nothing is merged yet.") {
                return Ok(asked);
            }
            revert(cli, dir, number, &item)
        }
        ForgeAction::Viewed { .. } | ForgeAction::ApproveWorkflows => Err("GitLab has no such action.".to_string()),
    }
}
