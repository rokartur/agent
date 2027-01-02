//! Bitbucket Data Center pull requests over its REST API, in the fields `gh` prints. It shares no route with Bitbucket
//! Cloud. A call goes to the address saved in Settings and nowhere else: the token never follows a redirect.
//! Ported from T3 Code (packages/source-control-bitbucket-data-center). Copyright (c) 2026 T3 Tools Inc. MIT license in
//! public/licenses/t3-code-MIT.txt.

use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};

use super::bitbucket::joined;
use super::confirm::ForgeOutcome;
use super::git::NewPull;
use super::host::{Provider, Remote};
use super::pr::{self, ForgeLineComment, ForgeQuery};
use super::run::{Cli, Program};
use super::settings::{ForgeHostSetting, ForgeSettings, secret};
use super::tracker::quoted;
use super::{ForgeAction, ForgeKind, Reach};

pub(super) const NOT_CONNECTED: &str = "Bitbucket Data Center isn't connected. Add your server URL and an HTTP access token in Settings → Source control & issues.";
const REPLY_BYTES: &str = "33554432";
const PAGE: usize = 100;
const MOST_PAGES: usize = 20;
/// The first version with draft pull requests.
const DRAFTS: (u64, u64) = (8, 18);

/// Bitbucket's strategies for each method, the plainest first.
const STRATEGIES: [(&str, &[&str]); 3] = [("merge", &["no-ff", "ff", "ff-only"]), ("squash", &["squash", "squash-ff-only"]), ("rebase", &["rebase-ff-only", "rebase-no-ff"])];

/// The address of a saved server, without a slash at its end. It must be of the host the entry names, since that name
/// decides which remotes the token is for.
pub(super) fn address(setting: &ForgeHostSetting) -> Result<String, String> {
    let wrong = || "The Bitbucket server URL must be the http or https address you open Bitbucket at, with any path below the host and no user name.".to_string();
    let url = url::Url::parse(setting.url.trim()).map_err(|_| wrong())?;
    let plain = matches!(url.scheme(), "http" | "https") && url.username().is_empty() && url.password().is_none() && url.query().is_none() && url.fragment().is_none();
    if !plain || !url.host_str().is_some_and(|host| host.eq_ignore_ascii_case(&setting.host)) {
        return Err(wrong());
    }
    Ok(url.as_str().trim_end_matches('/').to_string())
}

/// `PROJECT/repository` of a clone address: over HTTP it stands behind `scm`, under the path the server is at.
pub(super) fn remote(found: Remote) -> Remote {
    let parts: Vec<&str> = found.owner.split('/').collect();
    match parts.as_slice() {
        [.., "scm", project] => Remote { owner: project.to_string(), ..found },
        _ => found,
    }
}

/// The saved server behind `host`. SSH may answer under a name of its own: added as a host of this kind without an
/// address, it stands for the one server that has an address.
fn saved<'a>(settings: &'a ForgeSettings, host: &str) -> Result<&'a ForgeHostSetting, String> {
    let named = |entry: &&ForgeHostSetting| entry.host.eq_ignore_ascii_case(host);
    let ours: Vec<&ForgeHostSetting> = settings.hosts.iter().filter(|entry| entry.provider == Provider::BitbucketDataCenter && !entry.disabled).collect();
    let servers: Vec<&ForgeHostSetting> = ours.iter().copied().filter(|entry| !entry.url.trim().is_empty()).collect();
    if let Some(found) = servers.iter().copied().find(named) {
        return Ok(found);
    }
    match servers.as_slice() {
        [only] if ours.iter().any(named) => Ok(only),
        _ => Err(NOT_CONNECTED.to_string()),
    }
}

/// A refused call. `stale`: the write named a version the pull request no longer has.
struct Fault {
    stale: bool,
    said: String,
}

impl From<Fault> for String {
    fn from(fault: Fault) -> String {
        fault.said
    }
}

struct Reply {
    /// Whose token it is, by the name Bitbucket puts on every answer.
    viewer: String,
    text: String,
}

/// A saved server and the sign-in its calls carry.
struct Server<'a> {
    cli: &'a Cli,
    base: String,
    token: String,
}

impl<'a> Server<'a> {
    fn of(cli: &'a Cli, setting: &ForgeHostSetting) -> Result<Server<'a>, String> {
        let base = address(setting)?;
        if setting.token.trim().is_empty() {
            return Err(NOT_CONNECTED.to_string());
        }
        let token = secret(cli, &setting.token)?;
        if !token.bytes().all(|byte| (0x21..=0x7e).contains(&byte)) {
            return Err("The saved HTTP access token holds a space or another character Bitbucket's tokens do not have. Nothing was sent.".to_string());
        }
        Ok(Server { cli, base, token })
    }

    /// Sends one request to `path` under the saved address. `curl` follows no redirect here.
    fn call(&self, method: &str, path: &str, body: Option<&Value>, accept: &str) -> Result<Reply, Fault> {
        let fault = |said| Fault { stale: false, said };
        let mut config = format!(
            "url = \"{}\"\nrequest = \"{method}\"\nheader = \"Authorization: Bearer {}\"\nheader = \"X-Atlassian-Token: no-check\"\nheader = \"Accept: {accept}\"\n",
            quoted(&format!("{}{path}", self.base)),
            quoted(&self.token)
        );
        if let Some(body) = body {
            config.push_str(&format!("header = \"Content-Type: application/json\"\ndata-raw = \"{}\"\n", quoted(&body.to_string())));
        }
        let scheme = if self.base.starts_with("https:") { "=https" } else { "=http" };
        // The first argument keeps the user's own `.curlrc` out: it may follow redirects.
        let args = [
            "--disable",
            "--silent",
            "--globoff",
            "--include",
            "--suppress-connect-headers",
            "--connect-timeout",
            "10",
            "--max-time",
            "30",
            "--max-filesize",
            REPLY_BYTES,
            "--proto",
            scheme,
            "--config",
            "-",
        ];
        let output = self.cli.run(Program::Curl, &std::env::temp_dir(), &args, Some(config.as_bytes()), Duration::from_secs(40)).map_err(|error| fault(self.clean(&error)))?;
        let host = self.base.split('/').nth(2).unwrap_or_default();
        match output.status.code() {
            Some(0) => {}
            Some(28) => return Err(fault(format!("Bitbucket at {host} did not answer in time."))),
            Some(63) => return Err(fault("Bitbucket's answer is larger than Agent reads. Open it on the host.".to_string())),
            _ => return Err(fault(format!("Could not reach Bitbucket at {host}."))),
        }
        let (status, viewer, text) = parts(&output.stdout).ok_or_else(|| fault(format!("Could not read the answer of Bitbucket at {host}.")))?;
        if (200..300).contains(&status) { Ok(Reply { viewer, text }) } else { Err(self.refused(status, &text)) }
    }

    fn json(&self, method: &str, path: &str, body: Option<&Value>) -> Result<Value, Fault> {
        let reply = self.call(method, path, body, "application/json")?;
        read_json(&reply.text)
    }

    fn get(&self, path: &str) -> Result<Value, Fault> {
        self.json("GET", path, None)
    }

    /// A unified diff, with Git's own names for the two sides.
    fn diff(&self, path: &str) -> Result<String, Fault> {
        self.call("GET", &format!("{path}/diff?contextLines=3"), None, "text/plain").map(|reply| git_prefixes(&reply.text))
    }

    /// The first `most` values of a paged answer, and whose token read them.
    fn pages(&self, path: &str, most: usize) -> Result<(Vec<Value>, String), Fault> {
        let (mut values, mut viewer, mut start) = (Vec::new(), String::new(), 0);
        let joint = if path.contains('?') { '&' } else { '?' };
        for _ in 0..MOST_PAGES {
            let reply = self.call("GET", &format!("{path}{joint}start={start}&limit={}", PAGE.min(most - values.len())), None, "application/json")?;
            let mut page = read_json(&reply.text)?;
            values.extend(page["values"].as_array_mut().map(std::mem::take).unwrap_or_default());
            viewer = reply.viewer;
            match page["nextPageStart"].as_u64() {
                Some(next) if page["isLastPage"] != true && next > start && values.len() < most => start = next,
                _ => break,
            }
        }
        Ok((values, viewer))
    }

    /// The name of the token's account. Every answer carries it, and this read needs no permission.
    fn viewer(&self) -> Result<(String, Value), Fault> {
        let reply = self.call("GET", "/rest/api/latest/application-properties", None, "application/json")?;
        Ok((reply.viewer, read_json(&reply.text)?))
    }

    fn clean(&self, text: &str) -> String {
        text.replace(&self.token, "[secret]")
    }

    fn refused(&self, status: u16, text: &str) -> Fault {
        let (said, exception) = problem(text);
        let or = |none: &str| if said.is_empty() { none.to_string() } else { self.clean(&said) };
        let said = match status {
            300..=399 => "The server redirected the request to another address, which Agent does not follow. Check the server URL in Settings → Source control & issues.".to_string(),
            401 if !exception.ends_with(".AuthorisationException") => {
                "Bitbucket rejected the HTTP access token. It may have expired or been revoked. Save a new one in Settings → Source control & issues.".to_string()
            }
            401 | 403 => or("Your Bitbucket account can't access this."),
            404 => or("Bitbucket did not find this."),
            409 => or("Bitbucket refused this change."),
            429 => "Bitbucket's rate limit was reached. Try again later.".to_string(),
            _ => or(&format!("Bitbucket returned HTTP {status}.")),
        };
        Fault { stale: exception.ends_with("OutOfDateException"), said }
    }

    fn person(&self, user: &Value) -> Value {
        let picture = user["avatarUrl"].as_str().and_then(|address| url::Url::parse(&format!("{}/", self.base)).ok()?.join(address).ok());
        json!({"login": user["name"].as_str().unwrap_or(""), "name": user["displayName"], "avatarUrl": picture.map(String::from)})
    }
}

/// The status, the viewer's name and the body of what `curl --include` printed.
fn parts(mut bytes: &[u8]) -> Option<(u16, String, String)> {
    loop {
        let end = bytes.windows(4).position(|four| four == b"\r\n\r\n")?;
        let head = String::from_utf8_lossy(&bytes[..end]).into_owned();
        bytes = &bytes[end + 4..];
        let status: u16 = head.lines().next()?.split_whitespace().nth(1)?.parse().ok()?;
        // `100 Continue` comes before the answer to a large body.
        if status < 200 {
            continue;
        }
        let viewer = head.lines().filter_map(|line| line.split_once(':')).find(|(name, _)| name.eq_ignore_ascii_case("x-ausername")).map_or("", |(_, value)| value.trim());
        let viewer = crate::client_access::http::percent_decode(viewer).unwrap_or_else(|| viewer.to_string());
        return Some((status, viewer, String::from_utf8_lossy(bytes).into_owned()));
    }
}

fn read_json(text: &str) -> Result<Value, Fault> {
    if text.trim().is_empty() {
        return Ok(Value::Null);
    }
    let said = "Bitbucket sent a response Agent could not read. Check that the server URL in Settings is the address of Bitbucket itself.";
    serde_json::from_str(text).map_err(|_| Fault { stale: false, said: said.to_string() })
}

/// What Bitbucket says went wrong, and the exception's name. A refused merge names every check that refused it.
fn problem(text: &str) -> (String, String) {
    let read: Value = serde_json::from_str(text).unwrap_or_default();
    let errors = read["errors"].as_array().cloned().unwrap_or_default();
    let mut said: Vec<String> = Vec::new();
    let mut say = |text: Option<&str>| {
        let line = text.unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" ");
        if !line.is_empty() && !said.contains(&line) {
            said.push(line);
        }
    };
    for error in &errors {
        let vetoes = error["vetoes"].as_array().into_iter().flatten().filter_map(|veto| veto["detailedMessage"].as_str().or(veto["summaryMessage"].as_str()));
        let reasons: Vec<&str> = vetoes.chain(error["reviewerErrors"].as_array().into_iter().flatten().filter_map(|each| each["message"].as_str())).collect();
        if reasons.is_empty() {
            say(error["message"].as_str());
        }
        reasons.into_iter().for_each(|reason| say(Some(reason)));
    }
    if errors.is_empty() {
        say(read["message"].as_str());
    }
    let exception = errors.iter().find_map(|error| error["exceptionName"].as_str()).unwrap_or("").to_string();
    (said.join(" ").chars().take(1000).collect(), exception)
}

/// Bitbucket writes `src://` and `dst://` where Git writes `a/` and `b/`. Only headers change: a removed line
/// `-- src://x` reads like one, so the lines of each hunk are counted off.
pub(super) fn git_prefixes(patch: &str) -> String {
    let counts = |line: &str| {
        let (old, new) = line.strip_prefix("@@ -")?.split_once(" @@")?.0.split_once(" +")?;
        let count = |range: &str| range.split_once(',').map_or(Some(1), |(_, count)| count.parse::<u32>().ok());
        Some((count(old)?, count(new)?))
    };
    let (mut old, mut new) = (0u32, 0u32);
    let mut lines = Vec::new();
    for line in patch.split('\n') {
        if old > 0 || new > 0 {
            old = old.saturating_sub(u32::from(!line.starts_with(['+', '\\'])));
            new = new.saturating_sub(u32::from(!line.starts_with(['-', '\\'])));
            lines.push(line.to_string());
            continue;
        }
        if let Some(found) = counts(line) {
            (old, new) = found;
        }
        let header = ["diff --git ", "--- ", "+++ ", "Binary files "].iter().any(|start| line.starts_with(start));
        // No path in Git holds `//`, so both marks are Bitbucket's own.
        lines.push(if header { line.replace("src://", "a/").replace("dst://", "b/") } else { line.to_string() });
    }
    lines.join("\n")
}

/// One repository on a saved server.
struct Repo<'a> {
    server: Server<'a>,
    /// Upper-case, or a person's own `~name`.
    project: String,
    slug: String,
}

/// The project and the repository of `host/project/name`, as parts of a path.
fn names(repo: &str) -> Result<(String, String), String> {
    let mut parts = repo.split('/').skip(1).filter(|part| !matches!(*part, "" | "." | ".."));
    let (Some(project), Some(slug), None) = (parts.next(), parts.next(), parts.next()) else {
        return Err("This folder's remote names no Bitbucket repository.".to_string());
    };
    let project = if project.starts_with('~') { project.to_string() } else { project.to_uppercase() };
    Ok((pr::encoded(&project, b"-_.~"), pr::encoded(slug, b"-_.~")))
}

/// The repository's page. A person's own repositories are under `users`.
fn home(base: &str, project: &str, slug: &str) -> String {
    match project.strip_prefix('~') {
        Some(name) => format!("{base}/users/{name}/repos/{slug}"),
        None => format!("{base}/projects/{project}/repos/{slug}"),
    }
}

/// The page of `repo` (`host/project/name`), which needs no sign-in to be told.
pub(super) fn page(settings: &ForgeSettings, repo: &str) -> Result<String, String> {
    let (project, slug) = names(repo)?;
    Ok(home(&address(saved(settings, repo.split('/').next().unwrap_or(""))?)?, &project, &slug))
}

fn time(value: &Value) -> String {
    value.as_u64().map(crate::diagnostics::time::iso).unwrap_or_default()
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or("")
}

/// Whether the two users are one: Bitbucket compares names without their case.
fn is(user: &Value, name: &str) -> bool {
    !name.is_empty() && text(&user["name"]).eq_ignore_ascii_case(name)
}

/// The strategy the repository allows for `method`.
fn strategy(method: &str, enabled: &[String]) -> Option<&'static str> {
    let (_, ids) = STRATEGIES.iter().find(|(name, _)| *name == method)?;
    ids.iter().copied().find(|id| enabled.iter().any(|each| each == id))
}

impl<'a> Repo<'a> {
    fn new(reach: &'a Reach, kind: ForgeKind) -> Result<Repo<'a>, String> {
        if matches!(kind, ForgeKind::Issues) {
            return Err("Bitbucket Data Center has no issues of its own. Open the tracker it is linked to.".to_string());
        }
        let (project, slug) = names(&reach.repo)?;
        let server = Server::of(&reach.cli, saved(&reach.settings, reach.repo.split('/').next().unwrap_or(""))?)?;
        Ok(Repo { server, project, slug })
    }

    /// The repository under one of Bitbucket's APIs: `api`, `git`, `branch-utils`, `default-reviewers` or `comment-likes`.
    fn of(&self, api: &str) -> String {
        format!("/rest/{api}/latest/projects/{}/repos/{}", self.project, self.slug)
    }

    fn at(&self, number: u64) -> String {
        format!("{}/pull-requests/{number}", self.of("api"))
    }

    fn pull(&self, number: u64) -> Result<Value, Fault> {
        self.server.get(&self.at(number))
    }

    fn item(&self, raw: &Value) -> Value {
        let server = &self.server;
        let state = match text(&raw["state"]) {
            "MERGED" => "MERGED",
            "OPEN" => "OPEN",
            _ => "CLOSED",
        };
        let reviewers = || raw["reviewers"].as_array().into_iter().flatten();
        let verdict = |reviewer: &Value| match text(&reviewer["status"]) {
            "NEEDS_WORK" => "CHANGES_REQUESTED",
            "APPROVED" => "APPROVED",
            _ => "",
        };
        let decision = if reviewers().any(|each| verdict(each) == "CHANGES_REQUESTED") {
            "CHANGES_REQUESTED"
        } else if reviewers().any(|each| verdict(each).is_empty()) {
            "REVIEW_REQUIRED"
        } else if reviewers().next().is_some() {
            "APPROVED"
        } else {
            ""
        };
        let reviews: Vec<Value> = reviewers()
            .filter(|each| !verdict(each).is_empty())
            .map(|each| json!({"author": server.person(&each["user"]), "state": verdict(each), "body": "", "submittedAt": time(&raw["updatedDate"])}))
            .collect();
        let tried = &raw["properties"]["mergeResult"];
        let (merge_state, mergeable) = match text(&tried["outcome"]) {
            "CONFLICTED" if tried["current"] == true => ("DIRTY", "CONFLICTING"),
            "CLEAN" if tried["current"] == true => ("UNKNOWN", "MERGEABLE"),
            _ => ("UNKNOWN", "UNKNOWN"),
        };
        let closed = |wanted: &str| if state == wanted { time(&raw["closedDate"]) } else { String::new() };
        let number = raw["id"].as_u64().unwrap_or_default();
        json!({
            "number": number, "title": text(&raw["title"]), "body": text(&raw["description"]), "url": format!("{}/pull-requests/{number}", home(&server.base, &self.project, &self.slug)),
            "author": server.person(&raw["author"]["user"]), "state": state, "isDraft": raw["draft"] == true, "headRefName": text(&raw["fromRef"]["displayId"]), "baseRefName": text(&raw["toRef"]["displayId"]),
            "headRefOid": text(&raw["fromRef"]["latestCommit"]), "mergeStateStatus": merge_state, "mergeable": mergeable, "reviewDecision": decision, "statusCheckRollup": [], "labels": [], "assignees": [],
            "reviewRequests": reviewers().filter(|each| verdict(each).is_empty()).map(|each| server.person(&each["user"])).collect::<Vec<_>>(), "comments": [], "reviews": reviews, "commits": [],
            "createdAt": time(&raw["createdDate"]), "updatedAt": time(&raw["updatedDate"]), "mergedAt": closed("MERGED"), "closedAt": closed("CLOSED"),
            "isCrossRepository": raw["fromRef"]["repository"]["id"] != raw["toRef"]["repository"]["id"], "autoMergeRequest": null,
        })
    }

    /// The pull request with its head now; refused when that is not `head`.
    fn unmoved(&self, number: u64, head: &str, what: &str) -> Result<Value, String> {
        let raw = self.pull(number)?;
        pr::unmoved(json!({"headRefOid": raw["fromRef"]["latestCommit"]}), number, head, what)?;
        Ok(raw)
    }

    /// Every write names the version it read. That moves with the target branch too, so a refused write is tried once
    /// more on the new version, unless the pull request's own commits moved.
    fn versioned(&self, number: u64, head: &str, what: &str, write: impl Fn(&Value) -> Result<Value, Fault>) -> Result<Value, String> {
        let first = self.unmoved(number, head, what)?;
        match write(&first) {
            Err(fault) if fault.stale => Ok(write(&self.unmoved(number, text(&first["fromRef"]["latestCommit"]), what)?)?),
            done => Ok(done?),
        }
    }

    fn post(&self, number: u64, head: &str, (route, what): (&str, &str), more: &Value) -> Result<Value, String> {
        self.versioned(number, head, what, |raw| {
            let mut body = more.clone();
            body["version"] = raw["version"].clone();
            self.server.json("POST", &format!("{}/{route}", self.at(number)), Some(&body))
        })
    }

    /// Bitbucket removes every reviewer an update leaves out, so the whole pull request goes with each change.
    fn update(&self, number: u64, change: impl Fn(&Value) -> Result<Value, String>) -> Result<Value, String> {
        self.versioned(number, "", "change it", |raw| {
            let change = change(raw).map_err(|said| Fault { stale: false, said })?;
            let mut body = json!({"version": raw["version"], "reviewers": reviewers(raw)});
            for field in ["title", "description", "draft"] {
                if !raw[field].is_null() {
                    body[field] = raw[field].clone();
                }
            }
            for (field, value) in change.as_object().into_iter().flatten() {
                body[field] = value.clone();
            }
            self.server.json("PUT", &self.at(number), Some(&body))
        })
    }

    /// Editing a comment needs its version, and resolving one needs to know whether it is a task.
    fn update_comment(&self, number: u64, comment: &str, change: impl Fn(&Value) -> Value) -> Result<(), String> {
        let path = format!("{}/comments/{}", self.at(number), id(comment)?);
        let now = self.server.get(&path)?;
        let mut body = change(&now);
        body["version"] = now["version"].clone();
        Ok(self.server.json("PUT", &path, Some(&body)).map(drop)?)
    }

    fn strategies(&self) -> Result<Vec<String>, Fault> {
        let read = self.server.get(&format!("{}/settings/pull-requests", self.of("api")))?;
        Ok(read["mergeConfig"]["strategies"].as_array().into_iter().flatten().filter(|each| each["enabled"] != false).map(|each| text(&each["id"]).to_string()).collect())
    }

    /// Whether the token's account may write to `repository`. The permission filter is the only way to ask; not knowing
    /// hides nothing, since Bitbucket still refuses what the account may not do.
    fn writes(&self, repository: &Value) -> bool {
        let name = repository["name"].as_str().unwrap_or(text(&repository["slug"]));
        let asked = format!("/rest/api/latest/repos?permission=REPO_WRITE&name={}&projectkey={}", pr::encoded(name, b"-_.~"), pr::encoded(text(&repository["project"]["key"]), b"-_.~"));
        self.server.pages(&asked, PAGE).map_or(true, |(found, _)| found.iter().any(|each| each["id"] == repository["id"]))
    }
}

fn reviewers(raw: &Value) -> Vec<Value> {
    raw["reviewers"].as_array().into_iter().flatten().map(|each| json!({"user": {"name": each["user"]["name"]}})).collect()
}

pub(super) fn list(reach: &Reach, kind: ForgeKind, query: &ForgeQuery) -> Result<Vec<Value>, String> {
    let repo = Repo::new(reach, kind)?;
    let state = match query.state.as_str() {
        "" | "open" => "OPEN",
        "closed" => "DECLINED",
        "merged" => "MERGED",
        "all" => "ALL",
        other => return Err(format!("No state {other}: it is open, closed, merged or all.")),
    };
    let mut asked = format!("{}/pull-requests?state={state}&order=NEWEST&avatarSize=64", repo.of("api"));
    let roles = [("AUTHOR", query.author.trim()), ("REVIEWER", query.reviewer.trim())];
    for (at, (role, name)) in roles.iter().filter(|(_, name)| !name.is_empty()).enumerate() {
        asked.push_str(&format!("&role.{0}={role}&username.{0}={1}", at + 1, pr::encoded(name, b"-_.~")));
    }
    // Bitbucket's own search does not find a pull request by its number.
    let search = query.search.trim();
    let by_number = search.trim_start_matches('#').parse::<u64>().is_ok();
    if !search.is_empty() && !by_number {
        asked.push_str(&format!("&filterText={}", pr::encoded(search, b"-_.~")));
    }
    let rest = ForgeQuery { search: if by_number { search.to_string() } else { String::new() }, label: query.label.clone(), assignee: query.assignee.clone(), ..ForgeQuery::default() };
    let limit = if query.limit == 0 { 100 } else { query.limit.min(500) } as usize;
    let (found, _) = repo.server.pages(&asked, if by_number { usize::MAX } else { limit })?;
    Ok(found.iter().map(|raw| repo.item(raw)).filter(|item| pr::matches(item, &rest)).take(limit).collect())
}

fn check(build: &Value) -> Value {
    let state = match text(&build["state"]) {
        "SUCCESSFUL" => "SUCCESS",
        "FAILED" => "FAILURE",
        "INPROGRESS" => "PENDING",
        "CANCELLED" => "CANCELLED",
        _ => "NEUTRAL",
    };
    let name = ["name", "key"].iter().find_map(|field| build[field].as_str().filter(|name| !name.trim().is_empty())).unwrap_or("build");
    json!({"name": name, "state": state, "targetUrl": build["url"], "description": build["description"]})
}

/// The conversation, out of the activities, newest first: a comment is there once for each time it was edited or
/// answered. A comment on the code and a task are threads, as both can be resolved; the rest is talk.
fn converse(server: &Server, activities: &[Value], viewer: &str, item: &mut Value) {
    fn with_replies<'a>(comment: &'a Value, all: &mut Vec<&'a Value>) {
        all.push(comment);
        comment["comments"].as_array().into_iter().flatten().for_each(|reply| with_replies(reply, all));
    }
    let shown = |entry: &Value| {
        let given: Vec<(&str, &str)> = entry["properties"]["reactions"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|reaction| Some((pr::REACTIONS.iter().find(|(_, _, shortcut)| reaction["emoticon"]["shortcut"] == *shortcut)?.1, reaction["users"].as_array()?)))
            .flat_map(|(name, users)| users.iter().map(move |user| (name, text(&user["name"]))))
            .collect();
        json!({"id": entry["id"].to_string(), "author": server.person(&entry["author"]), "body": entry["text"], "createdAt": time(&entry["createdDate"]), "isBot": entry["author"]["type"] == "SERVICE",
            "viewerCanUpdate": entry["permittedOperations"]["editable"].as_bool().unwrap_or_else(|| is(&entry["author"], viewer)), "reactionGroups": pr::reaction_groups(&given, viewer)})
    };
    let (mut comments, mut threads, mut reviews) = (Vec::new(), Vec::new(), Vec::new());
    let (mut seen, mut withdrawn) = (Vec::new(), Vec::new());
    for activity in activities {
        let user = text(&activity["user"]["name"]);
        let verdict = match text(&activity["action"]) {
            // A withdrawn verdict takes every older one of that person with it.
            "UNAPPROVED" => {
                withdrawn.push(user);
                continue;
            }
            "APPROVED" => "APPROVED",
            "REVIEWED" => "CHANGES_REQUESTED",
            _ => "",
        };
        if !verdict.is_empty() {
            if !withdrawn.contains(&user) {
                reviews.push(
                    json!({"id": format!("activity-{}", activity["id"]), "author": server.person(&activity["user"]), "state": verdict, "body": "", "submittedAt": time(&activity["createdDate"])}),
                );
            }
            continue;
        }
        let comment = &activity["comment"];
        if comment.is_null() || activity["commentAction"] == "DELETED" || seen.contains(&&comment["id"]) {
            continue;
        }
        seen.push(&comment["id"]);
        let mut all = Vec::new();
        with_replies(comment, &mut all);
        all.sort_by_key(|entry| entry["createdDate"].as_u64());
        let nodes: Vec<Value> = all.into_iter().map(shown).collect();
        // Older servers name the line on the activity alone.
        let anchor = if comment["anchor"].is_null() { &activity["commentAnchor"] } else { &comment["anchor"] };
        let task = comment["severity"] == "BLOCKER";
        if anchor.is_null() && !task {
            comments.extend(nodes);
            continue;
        }
        let resolved = if task { comment["state"] == "RESOLVED" } else { comment["threadResolved"] == true };
        threads.push(json!({"id": comment["id"].to_string(), "isResolved": resolved, "isOutdated": anchor["orphaned"] == true, "path": text(&anchor["path"]), "line": anchor["line"].as_u64().filter(|line| *line > 0), "comments": {"nodes": nodes}}));
    }
    comments.sort_by(|a, b| text(&a["createdAt"]).cmp(text(&b["createdAt"])));
    threads.sort_by(|a, b| text(&a["comments"]["nodes"][0]["createdAt"]).cmp(text(&b["comments"]["nodes"][0]["createdAt"])));
    reviews.reverse();
    (item["comments"], item["threads"], item["reviews"]) = (json!(comments), json!(threads), json!(reviews));
}

/// The pull request with its conversation, checks and diff. `cannot` names what this server, this repository or the
/// token's account lacks of what Agent does on Bitbucket Data Center: the page hides it.
pub(super) fn read(reach: &Reach, kind: ForgeKind, number: u64) -> Result<(Value, String), String> {
    let repo = Repo::new(reach, kind)?;
    let server = &repo.server;
    let of = repo.at(number);
    let raw = repo.pull(number)?;
    let mut item = repo.item(&raw);
    let open = item["state"] == "OPEN";
    let (head, base) = (&raw["fromRef"], &raw["toRef"]);
    let fork = head["repository"]["id"] != base["repository"]["id"];
    let commit = pr::encoded(text(&head["latestCommit"]), b"");
    std::thread::scope(|scope| {
        let patch = scope.spawn(|| server.diff(&of).map_err(String::from));
        let activities = scope.spawn(|| server.pages(&format!("{of}/activities?avatarSize=64"), usize::MAX).map_err(String::from));
        let commits = scope.spawn(|| server.pages(&format!("{of}/commits?avatarSize=64"), usize::MAX).map_err(String::from));
        let builds = scope.spawn(|| server.pages(&format!("/rest/build-status/latest/commits/{commit}"), usize::MAX).map_err(String::from));
        let test = scope.spawn(|| if open { server.get(&format!("{of}/merge")).map_err(String::from) } else { Ok(Value::Null) });
        let strategies = scope.spawn(|| repo.strategies().map_err(String::from));
        // A server without auto-merge has no such setting.
        let auto = scope.spawn(|| server.get(&format!("{}/settings/auto-merge", repo.of("api"))).is_ok_and(|setting| setting["enabled"] == true));
        let armed = scope.spawn(|| if open { server.get(&format!("{of}/auto-merge")).unwrap_or_default() } else { Value::Null });
        let writes = scope.spawn(|| repo.writes(&base["repository"]));
        let writes_fork = scope.spawn(|| fork && repo.writes(&head["repository"]));

        match joined(builds.join()) {
            Ok((builds, _)) => item["statusCheckRollup"] = builds.iter().map(check).collect(),
            Err(error) => item["checksError"] = json!(format!("The checks could not be read: {error}")),
        }
        if let Ok(test) = joined(test.join())
            && test.is_object()
        {
            (item["mergeStateStatus"], item["mergeable"]) = match (test["conflicted"] == true, test["canMerge"] == true) {
                (true, _) => (json!("DIRTY"), json!("CONFLICTING")),
                (_, true) => (json!("CLEAN"), json!("MERGEABLE")),
                _ => (json!("BLOCKED"), json!("MERGEABLE")),
            };
        }
        item["commits"] = joined(commits.join())
            .unwrap_or_default()
            .0
            .iter()
            .rev()
            .map(|commit| {
                let when = if commit["committerTimestamp"].is_null() { &commit["authorTimestamp"] } else { &commit["committerTimestamp"] };
                json!({"oid": commit["id"], "messageHeadline": text(&commit["message"]).lines().next().unwrap_or(""), "committedDate": time(when), "authors": [server.person(&commit["author"])]})
            })
            .collect();
        let mut viewer = String::new();
        match joined(activities.join()) {
            Ok((found, name)) => {
                converse(server, &found, &name, &mut item);
                viewer = name;
            }
            Err(error) => item["commentsError"] = json!(format!("The comments could not be read: {error}")),
        }
        let armed = armed.join().unwrap_or_default();
        if armed.is_object() {
            item["autoMergeRequest"] = armed;
        }
        let writes = writes.join().unwrap_or(true);
        let allowed = Allowed {
            drafts: !raw["draft"].is_null(),
            auto_merge: auto.join().unwrap_or(false),
            strategies: joined(strategies.join()).ok(),
            writes,
            writes_head: if fork { writes_fork.join().unwrap_or(true) } else { writes },
            author: viewer.is_empty() || is(&raw["author"]["user"], &viewer),
        };
        item["cannot"] = json!(cannot(&allowed));
        let patch = joined(patch.join()).unwrap_or_else(|error| {
            item["patchError"] = json!(error);
            String::new()
        });
        item["files"] = pr::patch_files(&patch);
        Ok((item, patch))
    })
}

struct Allowed {
    drafts: bool,
    auto_merge: bool,
    /// The repository's merge strategies, when they could be read.
    strategies: Option<Vec<String>>,
    writes: bool,
    writes_head: bool,
    author: bool,
}

fn cannot(allowed: &Allowed) -> Vec<&'static str> {
    let strategy = |method: &str| allowed.strategies.as_ref().map_or(method == "merge", |enabled| strategy(method, enabled).is_some());
    let edits = allowed.writes || allowed.author;
    let offered = [
        ("merge", allowed.writes),
        ("merge_commit", allowed.writes && strategy("merge")),
        ("squash", allowed.writes && strategy("squash")),
        ("rebase", allowed.writes && strategy("rebase")),
        ("auto_merge", allowed.writes && allowed.auto_merge),
        ("update_branch", allowed.writes_head),
        ("delete_branch", allowed.writes_head),
        ("draft", edits && allowed.drafts),
        ("edit", edits),
        ("reviewers", edits),
    ];
    offered.into_iter().filter(|(_, can)| !can).map(|(name, _)| name).collect()
}

pub(super) fn one(reach: &Reach, kind: ForgeKind, number: u64) -> Result<Value, String> {
    let repo = Repo::new(reach, kind)?;
    Ok(repo.item(&repo.pull(number)?))
}

/// The name of the token's account.
pub(super) fn me(reach: &Reach) -> Result<String, String> {
    Ok(Repo::new(reach, ForgeKind::PullRequests)?.server.viewer()?.0)
}

/// Who the token of a saved server is, for Settings.
pub(super) fn account(cli: &Cli, setting: &ForgeHostSetting) -> Result<String, String> {
    let (name, _) = Server::of(cli, setting)?.viewer()?;
    Some(name).filter(|name| !name.is_empty()).ok_or_else(|| "Bitbucket answered, but not as the token's account. Save a new HTTP access token.".to_string())
}

pub(super) fn private(reach: &Reach) -> Result<bool, String> {
    let repo = Repo::new(reach, ForgeKind::PullRequests)?;
    Ok(repo.server.get(&repo.of("api"))?["public"] != true)
}

pub(super) fn commit_diff(reach: &Reach, oid: &str) -> Result<String, String> {
    let repo = Repo::new(reach, ForgeKind::PullRequests)?;
    Ok(repo.server.diff(&format!("{}/commits/{oid}", repo.of("api")))?)
}

/// A comment's id as part of a path.
fn id(given: &str) -> Result<u64, String> {
    given.parse().map_err(|_| "Bitbucket has no such comment.".to_string())
}

/// Bitbucket counts a line in the file it belongs to, and says how that line changed.
fn anchor(patch: &str, comment: &ForgeLineComment) -> Result<Value, String> {
    let old = comment.side == "old";
    let spot = pr::spot(patch, &comment.path, comment.line, old).ok_or_else(|| format!("{}:{} is not in the diff.", comment.path, comment.line))?;
    let (line, kind, file) = match spot.kind {
        '+' => (spot.new, "ADDED", "TO"),
        '-' => (spot.old, "REMOVED", "FROM"),
        _ if old => (spot.old, "CONTEXT", "FROM"),
        _ => (spot.new, "CONTEXT", "TO"),
    };
    let mut anchor = json!({"path": spot.new_path, "line": line, "lineType": kind, "fileType": file, "diffType": "EFFECTIVE"});
    if spot.old_path != spot.new_path {
        anchor["srcPath"] = json!(spot.old_path);
    }
    Ok(anchor)
}

fn review(repo: &Repo, number: u64, verdict: &str, body: &str, comments: &[ForgeLineComment], head: &str) -> Result<ForgeOutcome, String> {
    let (server, of) = (&repo.server, repo.at(number));
    let raw = repo.unmoved(number, head, "send the review")?;
    let written = !body.trim().is_empty();
    if verdict == "comment" && !written && comments.is_empty() {
        return Err("Write the review's text first.".to_string());
    }
    let mut parts = Vec::new();
    if !comments.is_empty() {
        let patch = server.diff(&of)?;
        for comment in comments {
            parts.push(json!({"text": comment.body, "anchor": anchor(&patch, comment)?}));
        }
    }
    if written {
        parts.push(json!({"text": body}));
    }
    let count = parts.len() as u32;
    let total = count + u32::from(verdict != "comment");
    // Bitbucket takes a review one comment at a time. The verdict goes last, so none stands without its comments.
    for (posted, part) in parts.iter().enumerate() {
        if let Err(fault) = server.json("POST", &format!("{of}/comments"), Some(part)) {
            return pr::review_sent(posted as u32, total, Some(fault.said));
        }
    }
    if verdict == "comment" {
        return pr::review_sent(count, total, None);
    }
    let status = if verdict == "approve" { "APPROVED" } else { "NEEDS_WORK" };
    let given = viewer_slug(server).and_then(|slug| {
        let body = json!({"status": status, "lastReviewedCommit": raw["fromRef"]["latestCommit"]});
        server.json("PUT", &format!("{of}/participants/{}", pr::encoded(&slug, b"-_.~")), Some(&body))
    });
    pr::review_sent(count, total, given.err().map(String::from))
}

/// A verdict's address takes the account's slug, which can be spelled apart from its name.
fn viewer_slug(server: &Server) -> Result<String, Fault> {
    let (name, _) = server.viewer()?;
    let (found, _) = server.pages(&format!("/rest/api/latest/users?filter={}", pr::encoded(&name, b"-_.~")), PAGE)?;
    Ok(found.iter().find(|user| is(user, &name)).and_then(|user| user["slug"].as_str()).map_or_else(|| name.to_lowercase(), String::from))
}

/// Opens the pull request and returns its page.
pub(super) fn create_pull(reach: &Reach, new: &NewPull) -> Result<String, String> {
    let repo = Repo::new(reach, ForgeKind::PullRequests)?;
    let server = &repo.server;
    let (viewer, properties) = server.viewer()?;
    if new.draft {
        let version = text(&properties["version"]);
        let mut numbers = version.split('.').map(|part| part.parse::<u64>().unwrap_or(0));
        if (numbers.next().unwrap_or(0), numbers.next().unwrap_or(0)) < DRAFTS {
            return Err(format!("Bitbucket {version} has no draft pull requests."));
        }
    }
    let now = server.get(&repo.of("api"))?;
    let place = json!({"slug": now["slug"], "project": {"key": now["project"]["key"]}});
    let branch = |name: &str| json!({"id": format!("refs/heads/{name}"), "repository": place});
    let (from, to) = (branch(new.head), branch(new.base));
    let query = ["sourceRepoId", "targetRepoId"].map(|name| format!("{name}={}", now["id"])).join("&");
    let refs = [("sourceRefId", &from), ("targetRefId", &to)].map(|(name, side)| format!("{name}={}", pr::encoded(text(&side["id"]), b"-_.~"))).join("&");
    // The web form adds these for the author, the API leaves it to its caller. They can be added later, so a failed read
    // does not lose the pull request.
    let defaults = server.get(&format!("{}/reviewers?{query}&{refs}", repo.of("default-reviewers"))).unwrap_or_default();
    let reviewers: Vec<Value> = defaults.as_array().into_iter().flatten().filter(|user| !is(user, &viewer)).map(|user| json!({"user": {"name": user["name"]}})).collect();
    let mut body = json!({"title": new.title, "description": new.body, "fromRef": from, "toRef": to, "reviewers": reviewers});
    if new.draft {
        body["draft"] = json!(true);
    }
    let made = server.json("POST", &format!("{}/pull-requests", repo.of("api")), Some(&body))?;
    let number = made["id"].as_u64().ok_or("Bitbucket named no pull request. Look for it on the host.")?;
    Ok(format!("{}/pull-requests/{number}", home(&server.base, &repo.project, &repo.slug)))
}

pub(super) fn act(reach: &Reach, dir: &Path, number: u64, action: ForgeAction, confirm: Option<&str>) -> Result<ForgeOutcome, String> {
    let repo = Repo::new(reach, ForgeKind::PullRequests)?;
    let server = &repo.server;
    let of = repo.at(number);
    let done = |message: &str| Ok(ForgeOutcome::done(message));
    match action {
        ForgeAction::Merge { method, auto, head } => {
            let now = repo.item(&repo.unmoved(number, &head, "merge")?);
            if let Some(asked) = pr::ask_merge(confirm, dir, number, (&method, auto), &now) {
                return Ok(asked);
            }
            let enabled = repo.strategies()?;
            let strategy = strategy(&method, &enabled).ok_or_else(|| format!("This repository does not allow that merge method. Bitbucket offers: {}.", enabled.join(", ")))?;
            let mut body = json!({"strategyId": strategy});
            if auto {
                body["autoMerge"] = json!(true);
            }
            let after = repo.post(number, text(&now["headRefOid"]), ("merge", "merge"), &body)?;
            Ok(pr::merged(number, auto && after["state"] != "MERGED"))
        }
        ForgeAction::DisableAutoMerge => {
            server.json("DELETE", &format!("{of}/auto-merge"), None)?;
            done(&format!("#{number} no longer merges on its own."))
        }
        ForgeAction::UpdateBranch => {
            repo.versioned(number, "", "update the branch", |raw| server.json("POST", &format!("{}/pull-requests/{number}/rebase", repo.of("git")), Some(&json!({"version": raw["version"]}))))?;
            done(&format!("Updated the branch of #{number}."))
        }
        ForgeAction::DeleteBranch => {
            let raw = repo.pull(number)?;
            let branch = pr::deletable(number, &repo.item(&raw))?;
            if let Some(asked) = pr::ask_delete(confirm, dir, number, &branch) {
                return Ok(asked);
            }
            // Bitbucket refuses when the branch has moved past this commit.
            let body = json!({"name": raw["fromRef"]["id"], "dryRun": false, "endPoint": raw["fromRef"]["latestCommit"]});
            server.json("DELETE", &format!("{}/branches", repo.of("branch-utils")), Some(&body))?;
            done(&format!("Deleted {branch}."))
        }
        ForgeAction::Close { .. } => {
            if let Some(asked) = pr::ask_close(confirm, dir, number, "You can reopen it later.") {
                return Ok(asked);
            }
            repo.post(number, "", ("decline", "close it"), &json!({}))?;
            done(&format!("Declined #{number}."))
        }
        ForgeAction::Reopen => {
            repo.post(number, "", ("reopen", "reopen it"), &json!({}))?;
            done(&format!("Reopened #{number}."))
        }
        ForgeAction::Draft | ForgeAction::Ready => {
            let draft = matches!(action, ForgeAction::Draft);
            repo.update(number, |raw| {
                if raw["draft"].is_null() {
                    return Err("This Bitbucket server has no draft pull requests. Nothing was changed.".to_string());
                }
                Ok(json!({"draft": draft}))
            })?;
            done(if draft { "Converted to a draft." } else { "Marked ready for review." })
        }
        ForgeAction::Rename { title } => {
            repo.update(number, |_| Ok(json!({"title": title.trim()})))?;
            done("Renamed.")
        }
        ForgeAction::SetBody { body } => {
            repo.update(number, |_| Ok(json!({"description": body})))?;
            done("Saved the description.")
        }
        ForgeAction::AddReviewer { ref login } | ForgeAction::RemoveReviewer { ref login } => {
            let adds = matches!(action, ForgeAction::AddReviewer { .. });
            repo.update(number, |raw| {
                let mut all: Vec<Value> = reviewers(raw).into_iter().filter(|each| !is(&each["user"], login.trim())).collect();
                if adds {
                    all.push(json!({"user": {"name": login.trim()}}));
                }
                Ok(json!({"reviewers": all}))
            })?;
            done(&if adds { format!("Asked {login} for a review.") } else { format!("{login} is no longer asked for a review.") })
        }
        ForgeAction::Comment { body } => {
            server.json("POST", &format!("{of}/comments"), Some(&json!({"text": body})))?;
            done("Commented.")
        }
        ForgeAction::Reply { thread, body } => {
            server.json("POST", &format!("{of}/comments"), Some(&json!({"text": body, "parent": {"id": id(&thread)?}})))?;
            done("Replied.")
        }
        ForgeAction::EditComment { comment, body, .. } => {
            repo.update_comment(number, &comment, |_| json!({"text": body}))?;
            done("Saved the comment.")
        }
        ForgeAction::Resolve { ref thread } | ForgeAction::Unresolve { ref thread } => {
            let resolves = matches!(action, ForgeAction::Resolve { .. });
            repo.update_comment(number, thread, |now| match now["severity"] == "BLOCKER" {
                true => json!({"state": if resolves { "RESOLVED" } else { "OPEN" }}),
                false => json!({"threadResolved": resolves}),
            })?;
            done(if resolves { "Resolved the thread." } else { "Reopened the thread." })
        }
        ForgeAction::React { comment, content, remove } => {
            let (_, _, emoticon) = pr::reaction(&content)?;
            let path = format!("{}/pull-requests/{number}/comments/{}/reactions/{emoticon}", repo.of("comment-likes"), id(&comment)?);
            server.json(if remove { "DELETE" } else { "PUT" }, &path, None)?;
            done(if remove { "Removed the reaction." } else { "Reacted." })
        }
        ForgeAction::Review { verdict, body, comments, head } => review(&repo, number, &verdict, &body, &comments, &head),
        _ => Err("Do it on Bitbucket: Agent cannot from here.".to_string()),
    }
}
