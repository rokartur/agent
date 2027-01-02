//! Azure DevOps pull requests through `az` and its azure-devops extension, in the fields `gh` prints; its work items are
//! in `azure_boards.rs`. The extension writes no comments on a pull request, so the page shows them and leads to the host to write one. The diff comes from Git: `az` has none.

use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};

use super::bitbucket::joined;
use super::confirm::ForgeOutcome;
use super::git::NewPull;
use super::host::remote_of;
use super::pr::{self, ForgeQuery, flag};
use super::run::{Cli, Program, READ, WRITE};
use super::{ForgeAction, Reach, ensure_pr_head};

/// `az` starts Python on every call and signs in again: slower than the other hosts' tools.
const SLOW: Duration = Duration::from_secs(60);

const QUIET: [&str; 3] = ["--only-show-errors", "--output", "json"];

/// Where a repository of Azure DevOps is on the web.
pub(super) struct Site {
    /// `https://dev.azure.com/<organization>`, or the older `https://<organization>.visualstudio.com`.
    pub organization: String,
    pub project: String,
    pub name: String,
}

impl Site {
    /// From `host/organization/project/repository` of a remote.
    pub(super) fn of(repo: &str) -> Result<Site, String> {
        let parts: Vec<&str> = repo.split('/').collect();
        let (organization, rest) = match parts.as_slice() {
            ["dev.azure.com" | "ssh.dev.azure.com", organization, rest @ ..] => (format!("https://dev.azure.com/{}", pr::encoded(organization, b"-_.~")), rest),
            ["vs-ssh.visualstudio.com", organization, rest @ ..] => (format!("https://{}.visualstudio.com", pr::encoded(organization, b"-")), rest),
            // `https://org.visualstudio.com/DefaultCollection/project/_git/repo` is one of the forms.
            [host, rest @ ..] => (format!("https://{host}"), &rest[rest.len().saturating_sub(2)..]),
            [] => (String::new(), &[][..]),
        };
        match rest {
            [project, name] if !project.is_empty() && !name.is_empty() => Ok(Site { organization, project: project.to_string(), name: name.to_string() }),
            _ => Err("This folder's remote names no Azure DevOps repository.".to_string()),
        }
    }

    fn page(&self, rest: &str) -> String {
        format!("{}/{}/{rest}", self.organization, pr::encoded(&self.project, b"-_.~"))
    }

    pub(super) fn pulls(&self) -> String {
        self.page(&format!("_git/{}/pullrequest/", pr::encoded(&self.name, b"-_.~")))
    }

    /// Work items belong to the project, whichever of its repositories the folder is of.
    pub(super) fn work_items(&self) -> String {
        self.page("_workitems/edit/")
    }
}

fn parsed(text: &str) -> Result<Value, String> {
    if text.trim().is_empty() {
        return Ok(Value::Null);
    }
    serde_json::from_str(text).map_err(|error| format!("az printed no JSON: {error}"))
}

pub(super) fn az(cli: &Cli, dir: &Path, args: &[&str]) -> Result<Value, String> {
    parsed(&cli.text(Program::Az, dir, &[args, &QUIET].concat(), SLOW)?)
}

/// `az` with `text` on stdin, which an argument of it takes as `@-`: `az` reads a value that starts with `@` as a file.
pub(super) fn az_with(cli: &Cli, dir: &Path, args: &[&str], text: &str) -> Result<Value, String> {
    let args = [args, &QUIET].concat();
    let output = cli.run(Program::Az, dir, &args, Some(text.as_bytes()), WRITE)?;
    if !output.status.success() {
        return Err(cli.failed(Program::Az, &args, &output));
    }
    parsed(&String::from_utf8_lossy(&output.stdout))
}

/// `az repos pr update` of `number`.
fn update(cli: &Cli, dir: &Path, number: u64, args: &[&str], text: Option<&str>) -> Result<Value, String> {
    let id = number.to_string();
    az_with(cli, dir, &[&["repos", "pr", "update", "--detect", "true", "--id", &id], args].concat(), text.unwrap_or_default())
}

/// A person as the page names them: the sign-in name, or the shown name of a team, whose sign-in name is an address.
fn login(person: &Value) -> &str {
    let text = |field: &str| person[field].as_str().unwrap_or("").trim();
    Some(text("uniqueName")).filter(|name| !name.is_empty() && !name.starts_with("vstfs:")).unwrap_or(text("displayName"))
}

pub(super) fn person(raw: &Value) -> Value {
    json!({"login": login(raw), "name": raw["displayName"]})
}

/// The pull request's page: the link `az` gives, or one made from its repository, or from the address of its API.
fn page(raw: &Value) -> String {
    if let Some(link) = raw["_links"]["web"]["href"].as_str() {
        return link.to_string();
    }
    let number = &raw["pullRequestId"];
    let repository = &raw["repository"];
    if let Some(web) = repository["webUrl"].as_str() {
        return format!("{}/pullrequest/{number}", web.trim_end_matches('/'));
    }
    let named = |value: &Value| pr::encoded(value.as_str().unwrap_or(""), b"-_.~");
    let (project, name) = (named(&repository["project"]["name"]), named(&repository["name"]));
    // `https://dev.azure.com/org/<project id>/_apis/git/...`
    match raw["url"].as_str().and_then(|url| url.split_once("/_apis/")).and_then(|(base, _)| base.rsplit_once('/')) {
        Some((organization, _)) if !project.is_empty() && !name.is_empty() => format!("{organization}/{project}/_git/{name}/pullrequest/{number}"),
        _ => String::new(),
    }
}

pub(super) fn from_azure(raw: &Value) -> Value {
    let text = |value: &Value| value.as_str().unwrap_or("").to_string();
    let branch = |value: &Value| value.as_str().map_or("", |name| name.strip_prefix("refs/heads/").unwrap_or(name)).to_string();
    let is = |value: &Value, name: &str| value.as_str().is_some_and(|value| value.eq_ignore_ascii_case(name));
    let state = if is(&raw["status"], "completed") {
        "MERGED"
    } else if is(&raw["status"], "abandoned") {
        "CLOSED"
    } else {
        "OPEN"
    };
    let merge = match text(&raw["mergeStatus"]).to_lowercase().as_str() {
        "succeeded" => "CLEAN",
        "conflicts" | "failure" => "DIRTY",
        "rejectedbypolicy" => "BLOCKED",
        _ => "UNKNOWN",
    };
    let reviewers = || raw["reviewers"].as_array().into_iter().flatten();
    let votes: Vec<i64> = reviewers().filter_map(|reviewer| reviewer["vote"].as_i64()).collect();
    let review = if votes.iter().any(|vote| *vote < 0) {
        "CHANGES_REQUESTED"
    } else if votes.iter().any(|vote| *vote > 0) {
        "APPROVED"
    } else {
        ""
    };
    let closed = text(&raw["closedDate"]);
    let of = |wanted: &str| if state == wanted { closed.clone() } else { String::new() };
    json!({
        "number": raw["pullRequestId"], "title": text(&raw["title"]), "body": text(&raw["description"]), "url": page(raw), "author": person(&raw["createdBy"]),
        "state": state, "isDraft": raw["isDraft"] == true, "headRefName": branch(&raw["sourceRefName"]), "baseRefName": branch(&raw["targetRefName"]), "headRefOid": "",
        "mergeStateStatus": merge, "mergeable": if merge == "DIRTY" { "CONFLICTING" } else { "UNKNOWN" }, "reviewDecision": review, "statusCheckRollup": [],
        "labels": raw["labels"].as_array().into_iter().flatten().map(|label| json!({"name": label["name"]})).collect::<Vec<_>>(),
        "reviewRequests": reviewers().map(person).collect::<Vec<_>>(), "assignees": [], "comments": [], "reviews": [], "commits": [],
        "createdAt": text(&raw["creationDate"]), "updatedAt": if closed.is_empty() { text(&raw["creationDate"]) } else { closed.clone() }, "mergedAt": of("MERGED"), "closedAt": of("CLOSED"),
        "isCrossRepository": raw["forkSource"].is_object(), "autoMergeRequest": if raw["autoCompleteSetBy"].is_object() { json!({}) } else { Value::Null },
    })
}

pub(super) fn list(reach: &Reach, dir: &Path, query: &ForgeQuery) -> Result<Vec<Value>, String> {
    let status = match query.state.as_str() {
        "" | "open" => "active",
        "closed" => "abandoned",
        "merged" => "completed",
        "all" => "all",
        other => return Err(format!("No state {other}: it is open, closed, merged or all.")),
    };
    let name = remote_of(&reach.cli, dir).map(|remote| remote.name).ok_or("This folder has no Azure DevOps remote.")?;
    let (name, creator, reviewer) = (flag("repository", &name), flag("creator", query.author.trim()), flag("reviewer", query.reviewer.trim()));
    let limit = if query.limit == 0 { 100 } else { query.limit.min(500) } as usize;
    // `az` knows neither text nor labels here, so what they leave is counted, not what was read.
    let narrowed = ForgeQuery { author: String::new(), reviewer: String::new(), ..query.clone() };
    let mut rows = Vec::new();
    for page in 0..10 {
        let skip = (page * 100).to_string();
        let mut args = vec!["repos", "pr", "list", "--detect", "true", &name, "--status", status, "--include-links", "--top", "100", "--skip", &skip];
        if !query.author.trim().is_empty() {
            args.push(&creator);
        }
        if !query.reviewer.trim().is_empty() {
            args.push(&reviewer);
        }
        let listed = az(&reach.cli, dir, &args)?;
        let read = listed.as_array().ok_or("az printed no list of pull requests.")?;
        rows.extend(read.iter().map(from_azure).filter(|item| pr::matches(item, &narrowed)));
        if read.len() < 100 || rows.len() >= limit {
            break;
        }
    }
    rows.truncate(limit);
    Ok(rows)
}

fn show(cli: &Cli, dir: &Path, number: u64) -> Result<Value, String> {
    let raw = az(cli, dir, &["repos", "pr", "show", "--detect", "true", "--id", &number.to_string()])?;
    if raw["pullRequestId"].as_u64() == Some(number) { Ok(raw) } else { Err(format!("Azure DevOps did not return pull request #{number}.")) }
}

/// What `az repos pr show` leaves out, from the REST resource `az devops invoke` names.
fn part(cli: &Cli, dir: &Path, raw: &Value, resource: &str) -> Result<Vec<Value>, String> {
    let text = |value: &Value| value.as_str().map(String::from).ok_or("Azure DevOps did not name the repository of the pull request.");
    let (project, repository) = (format!("project={}", text(&raw["repository"]["project"]["name"])?), format!("repositoryId={}", text(&raw["repository"]["name"])?));
    let id = format!("pullRequestId={}", raw["pullRequestId"]);
    let args = ["devops", "invoke", "--detect", "true", "--area", "git", "--resource", resource, "--api-version", "7.1", "--route-parameters", &project, &repository, &id];
    Ok(az(cli, dir, &args)?["value"].as_array().cloned().unwrap_or_default())
}

/// The head of the pull request and the commit it left its base at: those of its newest push.
fn revisions(cli: &Cli, dir: &Path, raw: &Value) -> Result<(String, String), String> {
    let pushes = part(cli, dir, raw, "pullRequestIterations")?;
    let last = pushes.last().ok_or("Azure DevOps names no push of the pull request.")?;
    let commit = |name: &str| last[name]["commitId"].as_str().unwrap_or("").to_string();
    Ok((commit("sourceRefCommit"), commit("commonRefCommit")))
}

/// Build and status policies are checks. The other policies wait for people or limit who may push.
fn checks(cli: &Cli, dir: &Path, number: u64, draft: bool) -> Result<Vec<Value>, String> {
    let mut all = Vec::new();
    let id = number.to_string();
    for page in 0..10 {
        let skip = (page * 100).to_string();
        let args = ["repos", "pr", "policy", "list", "--detect", "true", "--id", &id, "--top", "100", "--skip", &skip];
        let read = az(cli, dir, &args)?.as_array().cloned().unwrap_or_default();
        let full = read.len() == 100;
        all.extend(read);
        if !full {
            break;
        }
    }
    let shown = all.iter().filter_map(|policy| {
        let (configuration, context) = (&policy["configuration"], &policy["context"]);
        let (settings, kind) = (&configuration["settings"], configuration["type"]["id"].as_str().unwrap_or(""));
        let known = ["0609b952-1397-4640-95ec-e00a01b2c241", "cbdc66da-9728-4af8-aada-9a5a32e4a226"].contains(&kind);
        if !known || configuration["isEnabled"] == false || configuration["isDeleted"] == true {
            return None;
        }
        let status = policy["status"].as_str().unwrap_or("").to_lowercase();
        // No build starts for a draft on its own.
        if draft && status == "queued" && context["buildId"].is_null() {
            return None;
        }
        let required = configuration["isBlocking"] == true;
        let state = match status.as_str() {
            "approved" => "SUCCESS",
            "rejected" | "broken" => "FAILURE",
            "notapplicable" => "SKIPPED",
            // An expired build, or one queued by hand, never starts on its own.
            "queued" if context["isExpired"] == true || settings["manualQueueOnly"] == true => {
                if required {
                    "ACTION_REQUIRED"
                } else {
                    "SKIPPED"
                }
            }
            _ => "PENDING",
        };
        let name = [&settings["displayName"], &settings["defaultDisplayName"], &context["buildDefinitionName"], &settings["statusName"], &configuration["type"]["displayName"]]
            .into_iter()
            .find_map(|name| name.as_str().filter(|name| !name.trim().is_empty()))
            .unwrap_or("Policy");
        let url = match (configuration["url"].as_str().and_then(|url| url.split_once("/_apis/")), context["buildId"].as_u64()) {
            (Some((base, _)), Some(build)) => format!("{base}/_build/results?buildId={build}"),
            _ => String::new(),
        };
        let conclusion = if state == "PENDING" { "" } else { state };
        Some(json!({"name": name, "state": state, "conclusion": conclusion, "targetUrl": url, "isRequired": required}))
    });
    Ok(shown.collect())
}

/// The conversation: threads on a line apart from the comments on the whole pull request.
fn converse(threads: &[Value], item: &mut Value) {
    let (mut comments, mut inline) = (Vec::new(), Vec::new());
    for thread in threads.iter().filter(|thread| thread["isDeleted"] != true) {
        let written: Vec<Value> = thread["comments"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|comment| comment["isDeleted"] != true && !comment["commentType"].as_str().unwrap_or("").eq_ignore_ascii_case("system"))
            .filter(|comment| comment["content"].as_str().is_some_and(|text| !text.trim().is_empty()))
            .map(|comment| {
                json!({"id": format!("{}:{}", thread["id"], comment["id"]), "author": person(&comment["author"]), "body": comment["content"], "createdAt": comment["publishedDate"], "viewerCanUpdate": false})
            })
            .collect();
        if written.is_empty() {
            continue;
        }
        let at = &thread["threadContext"];
        let Some(path) = at["filePath"].as_str() else {
            comments.extend(written);
            continue;
        };
        let line = [&at["rightFileStart"]["line"], &at["leftFileStart"]["line"]].into_iter().find(|line| line.is_u64()).cloned().unwrap_or_default();
        let settled = ["fixed", "closed", "wontFix", "byDesign"].iter().any(|status| thread["status"].as_str().is_some_and(|now| now.eq_ignore_ascii_case(status)));
        inline.push(json!({"id": thread["id"].to_string(), "isResolved": settled, "path": path.trim_start_matches('/'), "line": line, "comments": {"nodes": written}}));
    }
    comments.sort_by_key(|comment| comment["createdAt"].as_str().unwrap_or("").to_string());
    (item["comments"], item["threads"]) = (json!(comments), json!(inline));
}

pub(super) fn read(reach: &Reach, dir: &Path, number: u64) -> Result<(Value, String), String> {
    let cli = &reach.cli;
    let raw = show(cli, dir, number)?;
    let mut item = from_azure(&raw);
    let open = item["state"] == "OPEN";
    // Each call takes a second or more, so they run side by side.
    let (revisions, threads, labels, checks) = std::thread::scope(|scope| {
        let revisions = scope.spawn(|| revisions(cli, dir, &raw));
        let threads = scope.spawn(|| part(cli, dir, &raw, "pullRequestThreads"));
        let labels = scope.spawn(|| part(cli, dir, &raw, "pullRequestLabels"));
        let checks = scope.spawn(|| if open { checks(cli, dir, number, raw["isDraft"] == true) } else { Ok(Vec::new()) });
        (joined(revisions.join()), joined(threads.join()), joined(labels.join()), joined(checks.join()))
    });
    // Without its head no merge could name what was looked at, and without its policies it would look ready.
    let (head, base) = revisions?;
    let checks = checks?;
    if item["mergeStateStatus"] == "CLEAN" && checks.iter().any(|check| check["isRequired"] == true && !["SUCCESS", "SKIPPED"].contains(&check["state"].as_str().unwrap_or(""))) {
        item["mergeStateStatus"] = json!("BLOCKED");
    }
    (item["headRefOid"], item["statusCheckRollup"]) = (json!(head), json!(checks));
    if let Ok(labels) = labels {
        item["labels"] = labels.iter().map(|label| json!({"name": label["name"]})).collect();
    }
    match threads {
        Ok(threads) => converse(&threads, &mut item),
        Err(error) => item["commentsError"] = json!(format!("The comments could not be read: {error}")),
    }
    let patch = match diff(cli, dir, &head, &base) {
        Ok(patch) => patch,
        Err(error) => {
            item["patchError"] = json!(error);
            String::new()
        }
    };
    item["files"] = pr::patch_files(&patch);
    Ok((item, patch))
}

fn diff(cli: &Cli, dir: &Path, head: &str, base: &str) -> Result<String, String> {
    let read = || {
        let (head, base) = (ensure_pr_head(dir, head, "")?, ensure_pr_head(dir, base, "")?);
        cli.text(Program::Git, dir, &["diff", "--no-color", "--no-ext-diff", "--no-textconv", "--find-renames", "--src-prefix=a/", "--dst-prefix=b/", &base, &head, "--"], READ)
    };
    read().map_err(|error| format!("The diff could not be read from Git: {error}"))
}

/// What a link or a merge needs of `number`: its state now, without the conversation, the checks or the diff.
pub(super) fn one(cli: &Cli, dir: &Path, number: u64) -> Result<Value, String> {
    Ok(from_azure(&show(cli, dir, number)?))
}

/// `one` with its head, refused when the page read an older one.
pub(super) fn same_head(cli: &Cli, dir: &Path, number: u64, seen: &str, what: &str) -> Result<Value, String> {
    let raw = show(cli, dir, number)?;
    let mut item = from_azure(&raw);
    item["headRefOid"] = json!(revisions(cli, dir, &raw)?.0);
    pr::unmoved(item, number, seen, what)
}

/// Opens the pull request and returns its page.
pub(super) fn create_pull(reach: &Reach, dir: &Path, new: &NewPull) -> Result<String, String> {
    let name = remote_of(&reach.cli, dir).map(|remote| remote.name).ok_or("This folder has no Azure DevOps remote.")?;
    let (name, head, base) = (flag("repository", &name), flag("source-branch", new.head), flag("target-branch", new.base));
    let draft = if new.draft { "true" } else { "false" };
    let args = ["repos", "pr", "create", "--detect", "true", &name, &head, &base, "--draft", draft, "--title=@-"];
    let made = az_with(&reach.cli, dir, &args, new.title)?;
    let number = made["pullRequestId"].as_u64().ok_or("Azure DevOps named no pull request. Look for it on the host.")?;
    let url = Some(page(&made)).filter(|url| !url.is_empty()).map_or_else(|| Site::of(&reach.repo).map(|site| format!("{}{number}", site.pulls())), Ok)?;
    // `az` reads one text from stdin, and only there is what the user wrote never taken for a file's name.
    if !new.body.trim().is_empty() {
        update(&reach.cli, dir, number, &["--description=@-"], Some(new.body)).map_err(|error| format!("{url} is open, but its description was not saved: {error}"))?;
    }
    Ok(url)
}

pub(super) fn act(cli: &Cli, dir: &Path, number: u64, action: ForgeAction, confirm: Option<&str>) -> Result<ForgeOutcome, String> {
    let done = |message: String| Ok(ForgeOutcome::done(message));
    match action {
        ForgeAction::Merge { method, auto, head } => {
            let now = same_head(cli, dir, number, &head, "merge")?;
            if let Some(asked) = pr::ask_merge(confirm, dir, number, (&method, auto), &now) {
                return Ok(asked);
            }
            let squash = if method == "squash" { "true" } else { "false" };
            let how: &[&str] = if auto { &["--auto-complete", "true"] } else { &["--status", "completed"] };
            let after = update(cli, dir, number, &[how, &["--squash", squash]].concat(), None)?;
            // Azure DevOps merges in the background, and stops where a policy is not met.
            if !auto && after["status"].as_str().is_some_and(|status| !status.eq_ignore_ascii_case("completed")) {
                return done(format!("Azure DevOps took the merge of #{number} and is still working on it."));
            }
            Ok(pr::merged(number, auto))
        }
        ForgeAction::DisableAutoMerge => {
            update(cli, dir, number, &["--auto-complete", "false"], None)?;
            done(format!("#{number} no longer merges on its own."))
        }
        ForgeAction::Rename { title } => {
            update(cli, dir, number, &["--title=@-"], Some(title.trim()))?;
            done("Renamed.".to_string())
        }
        ForgeAction::SetBody { body } => {
            update(cli, dir, number, &["--description=@-"], Some(&body))?;
            done("Saved the description.".to_string())
        }
        ForgeAction::AddReviewer { login } => {
            az(cli, dir, &["repos", "pr", "reviewer", "add", "--detect", "true", "--id", &number.to_string(), "--reviewers", login.trim_start_matches(['@', ' '])])?;
            done(format!("Asked {login} for a review."))
        }
        ForgeAction::RemoveReviewer { login } => {
            az(cli, dir, &["repos", "pr", "reviewer", "remove", "--detect", "true", "--id", &number.to_string(), "--reviewers", login.trim_start_matches(['@', ' '])])?;
            done(format!("{login} is no longer asked for a review."))
        }
        ForgeAction::Close { .. } => {
            if let Some(asked) = pr::ask_close(confirm, dir, number, "You can reopen it later.") {
                return Ok(asked);
            }
            update(cli, dir, number, &["--status", "abandoned"], None)?;
            done(format!("Closed #{number}."))
        }
        ForgeAction::Reopen => {
            update(cli, dir, number, &["--status", "active"], None)?;
            done(format!("Reopened #{number}."))
        }
        ForgeAction::Draft => {
            update(cli, dir, number, &["--draft", "true"], None)?;
            done(format!("#{number} is a draft."))
        }
        ForgeAction::Ready => {
            update(cli, dir, number, &["--draft", "false"], None)?;
            done(format!("#{number} is ready for review."))
        }
        _ => Err("Do it on Azure DevOps: Agent cannot from here.".to_string()),
    }
}
