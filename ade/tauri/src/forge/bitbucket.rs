//! Bitbucket Cloud pull requests over its HTTP API, in the fields `gh` prints. `curl` sends the calls, as it does for
//! the issue trackers, with the token in its config on stdin.

use std::path::Path;

use base64::Engine;
use serde_json::{Value, json};

use super::confirm::ForgeOutcome;
use super::pr::{self, ForgeLineComment, ForgeQuery};
use super::run::Cli;
use super::settings::secret;
use super::tracker::{fetch, http};
use super::{ForgeAction, ForgeKind, Reach};

const API: &str = "https://api.bitbucket.org/2.0";

/// One repository on Bitbucket and the sign-in its calls carry.
struct Repo<'a> {
    cli: &'a Cli,
    /// `https://api.bitbucket.org/2.0/repositories/<workspace>/<name>`
    root: String,
    workspace: String,
    authorization: String,
}

/// An access token wins over an Atlassian API token with its email; what Settings hold wins over the environment.
fn authorization(reach: &Reach) -> Result<String, String> {
    let host = reach.settings.hosts.iter().find(|host| host.host.eq_ignore_ascii_case(reach.repo.split('/').next().unwrap_or("")));
    let saved = |pick: fn(&super::settings::ForgeHostSetting) -> &String| host.map(pick).filter(|value| !value.trim().is_empty());
    let token = |reference: Option<&String>, name: &str| match reference {
        Some(reference) => secret(&reach.cli, reference).map(Some),
        None => Ok(reach.cli.var(name)),
    };
    let access = token(saved(|host| &host.token), "AGENT_BITBUCKET_ACCESS_TOKEN")?;
    // A saved API token is a choice made in Settings; an access token that only the environment holds does not undo it.
    if let Some(access) = access.filter(|_| saved(|host| &host.token).is_some() || saved(|host| &host.api_token).is_none()) {
        return Ok(format!("Bearer {}", access.trim()));
    }
    let api = token(saved(|host| &host.api_token), "AGENT_BITBUCKET_API_TOKEN")?;
    let email = saved(|host| &host.email).cloned().or_else(|| reach.cli.var("AGENT_BITBUCKET_EMAIL"));
    match (api, email) {
        (Some(api), Some(email)) => Ok(format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(format!("{}:{}", email.trim(), api.trim())))),
        _ => Err("Bitbucket is not signed in. Save an access token, or your Atlassian email and an API token, in Settings → Source control & issues.".to_string()),
    }
}

impl<'a> Repo<'a> {
    fn new(reach: &'a Reach, kind: ForgeKind) -> Result<Repo<'a>, String> {
        if matches!(kind, ForgeKind::Issues) {
            return Err("Agent cannot read Bitbucket issues yet. Open them on the host.".to_string());
        }
        let mut parts = reach.repo.split('/').skip(1).map(|part| pr::encoded(part, b"-_."));
        let (Some(workspace), Some(name), None) = (parts.next(), parts.next(), parts.next()) else {
            return Err("This folder's remote names no Bitbucket repository.".to_string());
        };
        Ok(Repo { cli: &reach.cli, root: format!("{API}/repositories/{workspace}/{name}"), workspace, authorization: authorization(reach)? })
    }

    fn get(&self, url: &str) -> Result<Value, String> {
        http(self.cli, "GET", url, &self.authorization, None)
    }

    fn send(&self, method: &str, url: &str, body: Option<Value>) -> Result<Value, String> {
        http(self.cli, method, url, &self.authorization, body.as_ref())
    }

    /// Every value of a paged answer, ten pages at most. The next page is taken only from the API itself: the sign-in
    /// goes with it.
    fn all(&self, url: String) -> Result<Vec<Value>, String> {
        let (mut values, mut next) = (Vec::new(), Some(url));
        for _ in 0..10 {
            let Some(url) = next.take() else { break };
            let mut page = self.get(&url)?;
            values.extend(page["values"].as_array_mut().map(std::mem::take).unwrap_or_default());
            next = page["next"].as_str().filter(|url| url.starts_with(&format!("{API}/"))).map(String::from);
        }
        Ok(values)
    }

    fn pull(&self, number: u64) -> String {
        format!("{}/pullrequests/{number}", self.root)
    }

    fn show(&self, number: u64) -> Result<Value, String> {
        self.get(&format!("{}?fields=%2Bclosed_on", self.pull(number)))
    }
}

fn login(user: &Value) -> &str {
    ["nickname", "display_name"].iter().find_map(|field| user[field].as_str().filter(|name| !name.trim().is_empty())).unwrap_or("")
}

fn person(user: &Value) -> Value {
    json!({"login": login(user)})
}

fn time(value: &Value) -> String {
    // `2026-01-02T03:04:05.678901+00:00` as the other hosts write it, so times sort as text.
    let text = value.as_str().unwrap_or("");
    text.strip_suffix("+00:00").map_or_else(|| text.to_string(), |time| format!("{}Z", time.split('.').next().unwrap_or(time)))
}

pub(super) fn from_bitbucket(raw: &Value) -> Value {
    let text = |value: &Value| value.as_str().unwrap_or("").to_string();
    let state = match raw["state"].as_str().unwrap_or("") {
        "MERGED" => "MERGED",
        "DECLINED" | "SUPERSEDED" => "CLOSED",
        _ => "OPEN",
    };
    let participants = || raw["participants"].as_array().into_iter().flatten();
    let verdict = |participant: &Value| match participant["state"].as_str() {
        Some("changes_requested") => "CHANGES_REQUESTED",
        Some("approved") => "APPROVED",
        None if participant["approved"] == true => "APPROVED",
        _ => "",
    };
    let reviews: Vec<Value> = participants()
        .filter(|participant| !verdict(participant).is_empty())
        .map(|participant| json!({"author": person(&participant["user"]), "state": verdict(participant), "body": "", "submittedAt": time(&participant["participated_on"])}))
        .collect();
    let review = ["CHANGES_REQUESTED", "APPROVED"].into_iter().find(|wanted| participants().any(|participant| verdict(participant) == *wanted)).unwrap_or("");
    let closed = Some(time(&raw["closed_on"])).filter(|time| !time.is_empty()).unwrap_or_else(|| time(&raw["updated_on"]));
    let of = |wanted: &str| if state == wanted { closed.clone() } else { String::new() };
    json!({
        "number": raw["id"], "title": text(&raw["title"]), "body": text(&raw["description"]), "url": text(&raw["links"]["html"]["href"]), "author": person(&raw["author"]),
        "state": state, "isDraft": raw["draft"] == true, "headRefName": text(&raw["source"]["branch"]["name"]), "baseRefName": text(&raw["destination"]["branch"]["name"]),
        "headRefOid": text(&raw["source"]["commit"]["hash"]), "mergeStateStatus": "UNKNOWN", "mergeable": "UNKNOWN", "reviewDecision": review, "statusCheckRollup": [], "labels": [], "assignees": [],
        "reviewRequests": raw["reviewers"].as_array().into_iter().flatten().map(person).collect::<Vec<_>>(), "comments": [], "reviews": reviews, "commits": [],
        "createdAt": time(&raw["created_on"]), "updatedAt": time(&raw["updated_on"]), "mergedAt": of("MERGED"), "closedAt": of("CLOSED"),
        "isCrossRepository": raw["source"]["repository"]["full_name"] != raw["destination"]["repository"]["full_name"], "autoMergeRequest": null,
    })
}

pub(super) fn list(reach: &Reach, kind: ForgeKind, query: &ForgeQuery) -> Result<Vec<Value>, String> {
    let repo = Repo::new(reach, kind)?;
    let states: &[&str] = match query.state.as_str() {
        "" | "open" => &["OPEN"],
        "closed" => &["DECLINED", "SUPERSEDED"],
        "merged" => &["MERGED"],
        "all" => &["OPEN", "MERGED", "DECLINED", "SUPERSEDED"],
        other => return Err(format!("No state {other}: it is open, closed, merged or all.")),
    };
    let states: Vec<String> = states.iter().map(|state| format!("state={state}")).collect();
    let limit = if query.limit == 0 { 100 } else { query.limit.min(500) } as usize;
    let mut rows: Vec<Value> = repo
        .all(format!("{}/pullrequests?{}&pagelen=50&sort=-updated_on&fields=%2Bvalues.reviewers", repo.root, states.join("&")))?
        .iter()
        .map(from_bitbucket)
        .filter(|item| pr::matches(item, query))
        .collect();
    rows.truncate(limit);
    Ok(rows)
}

fn check(status: &Value) -> Value {
    let state = match status["state"].as_str().unwrap_or("") {
        "SUCCESSFUL" => "SUCCESS",
        "FAILED" => "FAILURE",
        "STOPPED" => "CANCELLED",
        _ => "PENDING",
    };
    let name = ["name", "key"].iter().find_map(|field| status[field].as_str().filter(|name| !name.trim().is_empty())).unwrap_or("build");
    json!({"name": name, "state": state, "targetUrl": status["url"]})
}

/// The conversation: a comment on a line starts a thread that its replies join.
fn converse(entries: &[Value], me: &str, item: &mut Value) {
    let shown = |entry: &Value| {
        json!({"id": entry["id"].to_string(), "author": person(&entry["user"]), "body": entry["content"]["raw"], "createdAt": time(&entry["created_on"]),
            "viewerCanUpdate": me.is_empty() || entry["user"]["uuid"] == me})
    };
    let live: Vec<&Value> = entries.iter().filter(|entry| entry["pending"] != true).collect();
    let root = |entry: &Value| {
        let mut at = entry;
        for _ in 0..live.len() {
            match live.iter().find(|each| each["id"].is_u64() && each["id"] == at["parent"]["id"]) {
                Some(parent) => at = parent,
                None => break,
            }
        }
        at["id"].clone()
    };
    let (mut comments, mut threads) = (Vec::new(), Vec::new());
    for first in live.iter().filter(|entry| entry["parent"]["id"].is_null() && entry["inline"]["path"].is_string()) {
        let nodes: Vec<Value> = live.iter().filter(|entry| entry["deleted"] != true && root(entry) == first["id"]).map(|entry| shown(entry)).collect();
        if !nodes.is_empty() {
            let at = &first["inline"];
            let line = if at["to"].is_u64() { &at["to"] } else { &at["from"] };
            threads.push(json!({"id": first["id"].to_string(), "isResolved": first["resolution"].is_object(), "path": at["path"], "line": line, "comments": {"nodes": nodes}}));
        }
    }
    for entry in live.iter().filter(|entry| entry["deleted"] != true) {
        let of = root(entry);
        if !threads.iter().any(|thread| thread["id"] == of.to_string().as_str()) {
            comments.push(shown(entry));
        }
    }
    (item["comments"], item["threads"]) = (json!(comments), json!(threads));
}

pub(super) fn read(reach: &Reach, kind: ForgeKind, number: u64) -> Result<(Value, String), String> {
    let repo = Repo::new(reach, kind)?;
    let of = repo.pull(number);
    let raw = repo.show(number)?;
    let mut item = from_bitbucket(&raw);
    let open = item["state"] == "OPEN";
    let (patch, comments, commits, statuses, conflicts, me) = std::thread::scope(|scope| {
        let patch = scope.spawn(|| fetch(repo.cli, "GET", &format!("{of}/diff"), &repo.authorization, None));
        let comments = scope.spawn(|| repo.all(format!("{of}/comments?pagelen=100")));
        let commits = scope.spawn(|| repo.all(format!("{of}/commits?pagelen=100")));
        let statuses = scope.spawn(|| repo.all(format!("{of}/statuses?pagelen=100")));
        let conflicts = scope.spawn(|| if open { repo.get(&format!("{of}/conflicts")) } else { Ok(Value::Null) });
        // An access token belongs to a repository, not to a person: then nobody is the viewer.
        let me = scope.spawn(|| repo.get(&format!("{API}/user")));
        (joined(patch.join()), joined(comments.join()), joined(commits.join()), joined(statuses.join()), joined(conflicts.join()), joined(me.join()))
    });
    item["statusCheckRollup"] = statuses?.iter().map(check).collect();
    if let Some(rows) = conflicts.ok().filter(|_| open).and_then(|read| read["values"].as_array().map(Vec::len)) {
        let clean = rows == 0;
        (item["mergeStateStatus"], item["mergeable"]) = if clean { (json!("CLEAN"), json!("MERGEABLE")) } else { (json!("DIRTY"), json!("CONFLICTING")) };
    }
    item["commits"] = commits
        .unwrap_or_default()
        .iter()
        .map(|commit| {
            let headline = commit["message"].as_str().unwrap_or("").lines().next().unwrap_or("");
            json!({"oid": commit["hash"], "messageHeadline": headline, "committedDate": time(&commit["date"]), "authors": [person(&commit["author"]["user"])]})
        })
        .collect();
    match comments {
        Ok(entries) => converse(&entries, me.unwrap_or_default()["uuid"].as_str().unwrap_or(""), &mut item),
        Err(error) => item["commentsError"] = json!(format!("The comments could not be read: {error}")),
    }
    let patch = patch.unwrap_or_else(|error| {
        item["patchError"] = json!(error);
        String::new()
    });
    item["files"] = pr::patch_files(&patch);
    Ok((item, patch))
}

/// What a thread that read a part of a pull request brought back.
pub(super) fn joined<T>(part: std::thread::Result<Result<T, String>>) -> Result<T, String> {
    part.unwrap_or_else(|_| Err("Agent stopped while it read the host.".to_string()))
}

pub(super) fn one(reach: &Reach, kind: ForgeKind, number: u64) -> Result<Value, String> {
    Ok(from_bitbucket(&Repo::new(reach, kind)?.show(number)?))
}

/// The reviewer the user named, as Bitbucket knows members: by id.
fn member(repo: &Repo, name: &str, known: &[Value]) -> Result<Value, String> {
    let is = |user: &Value| ["nickname", "display_name", "uuid", "account_id"].iter().any(|field| user[field].as_str().is_some_and(|value| value.eq_ignore_ascii_case(name)));
    if let Some(user) = known.iter().find(|user| is(user)) {
        return Ok(user["uuid"].clone());
    }
    let members = repo.all(format!("{API}/workspaces/{}/members?pagelen=100", repo.workspace))?;
    let found: Vec<&Value> = members.iter().map(|member| &member["user"]).filter(|user| is(user)).collect();
    match found.as_slice() {
        [only] => Ok(only["uuid"].clone()),
        [] => Err(format!("{name} is not a member of the workspace {}.", repo.workspace)),
        // Nicknames are not unique.
        _ => Err(format!("Several members of {} are called {name}. Give the Atlassian account id.", repo.workspace)),
    }
}

fn review(repo: &Repo, number: u64, verdict: &str, body: &str, comments: &[ForgeLineComment], head: &str) -> Result<ForgeOutcome, String> {
    pr::unmoved(from_bitbucket(&repo.show(number)?), number, head, "send the review")?;
    let text = !body.trim().is_empty();
    if verdict != "approve" && !text && comments.is_empty() {
        return Err("Write the review's text first.".to_string());
    }
    let of = repo.pull(number);
    // Bitbucket takes a review one comment at a time. The verdict goes last, so none stands without its comments.
    let mut parts: Vec<Value> = comments
        .iter()
        .map(|comment| {
            let mut inline = json!({"path": comment.path});
            let (line, start) = if comment.side == "old" { ("from", "start_from") } else { ("to", "start_to") };
            inline[line] = json!(comment.line);
            if let Some(first) = comment.start_line.filter(|first| *first < comment.line) {
                inline[start] = json!(first);
            }
            json!({"content": {"raw": comment.body}, "inline": inline})
        })
        .collect();
    if text {
        parts.push(json!({"content": {"raw": body}}));
    }
    let written = parts.len() as u32;
    let total = written + u32::from(matches!(verdict, "approve" | "request-changes"));
    for (posted, part) in parts.into_iter().enumerate() {
        if let Err(error) = repo.send("POST", &format!("{of}/comments"), Some(part)) {
            return pr::review_sent(posted as u32, total, Some(error));
        }
    }
    let said = match verdict {
        "approve" => repo.send("POST", &format!("{of}/approve"), None).err(),
        "request-changes" => repo.send("POST", &format!("{of}/request-changes"), None).err(),
        _ => None,
    };
    pr::review_sent(written, total, said)
}

/// A comment's id as part of a path.
fn id(given: &str) -> Result<u64, String> {
    given.parse().map_err(|_| "Bitbucket has no such comment.".to_string())
}

pub(super) fn act(reach: &Reach, dir: &Path, number: u64, action: ForgeAction, confirm: Option<&str>) -> Result<ForgeOutcome, String> {
    let repo = Repo::new(reach, ForgeKind::PullRequests)?;
    let of = repo.pull(number);
    let done = |message: String| Ok(ForgeOutcome::done(message));
    match action {
        ForgeAction::Merge { method, head, .. } => {
            let now = pr::unmoved(from_bitbucket(&repo.show(number)?), number, &head, "merge")?;
            if let Some(asked) = pr::ask_merge(confirm, dir, number, (&method, false), &now) {
                return Ok(asked);
            }
            let strategy = match method.as_str() {
                "squash" => "squash",
                "rebase" => "rebase_fast_forward",
                _ => "merge_commit",
            };
            let after = repo.send("POST", &format!("{of}/merge"), Some(json!({"merge_strategy": strategy})))?;
            // A merge that runs long is answered with a task instead of the pull request.
            if after["state"] != "MERGED" {
                return done(format!("Bitbucket took the merge of #{number} and is still working on it."));
            }
            Ok(pr::merged(number, false))
        }
        ForgeAction::Close { .. } => {
            if let Some(asked) = pr::ask_close(confirm, dir, number, "Bitbucket does not reopen a declined pull request: you would open a new one.") {
                return Ok(asked);
            }
            repo.send("POST", &format!("{of}/decline"), None)?;
            done(format!("Declined #{number}."))
        }
        ForgeAction::Comment { body } => {
            repo.send("POST", &format!("{of}/comments"), Some(json!({"content": {"raw": body}})))?;
            done("Commented.".to_string())
        }
        ForgeAction::EditComment { comment, body, .. } => {
            repo.send("PUT", &format!("{of}/comments/{}", id(&comment)?), Some(json!({"content": {"raw": body}})))?;
            done("Saved the comment.".to_string())
        }
        ForgeAction::Reply { thread, body } => {
            repo.send("POST", &format!("{of}/comments"), Some(json!({"content": {"raw": body}, "parent": {"id": id(&thread)?}})))?;
            done("Replied.".to_string())
        }
        ForgeAction::Resolve { thread } => {
            repo.send("POST", &format!("{of}/comments/{}/resolve", id(&thread)?), None)?;
            done("Resolved the thread.".to_string())
        }
        ForgeAction::Unresolve { thread } => {
            repo.send("DELETE", &format!("{of}/comments/{}/resolve", id(&thread)?), None)?;
            done("Reopened the thread.".to_string())
        }
        ForgeAction::Review { verdict, body, comments, head } => review(&repo, number, &verdict, &body, &comments, &head),
        ForgeAction::Rename { title } => {
            repo.send("PUT", &of, Some(json!({"title": title.trim()})))?;
            done("Renamed.".to_string())
        }
        ForgeAction::SetBody { body } => {
            repo.send("PUT", &of, Some(json!({"description": body})))?;
            done("Saved the description.".to_string())
        }
        ForgeAction::AddReviewer { ref login } | ForgeAction::RemoveReviewer { ref login } => {
            let adds = matches!(action, ForgeAction::AddReviewer { .. });
            // Bitbucket takes the whole list, so the change is made on the one it has now.
            let now = repo.get(&of)?["reviewers"].as_array().cloned().unwrap_or_default();
            let uuid = member(&repo, login.trim(), &now)?;
            let mut list: Vec<Value> = now.iter().map(|user| user["uuid"].clone()).filter(|each| *each != uuid).collect();
            if adds {
                list.push(uuid);
            }
            repo.send("PUT", &of, Some(json!({"reviewers": list.iter().map(|uuid| json!({"uuid": uuid})).collect::<Vec<_>>()})))?;
            done(if adds { format!("Asked {login} for a review.") } else { format!("{login} is no longer asked for a review.") })
        }
        _ => Err("Do it on Bitbucket: Agent cannot from here.".to_string()),
    }
}
