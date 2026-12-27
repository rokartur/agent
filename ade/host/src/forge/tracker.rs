//! Linear and Jira Cloud (T3-131) over their HTTP APIs, through `curl`. The request, with the token, goes to `curl`
//! as a config file on stdin: no token is in an argument, a log or what the page gets back.

use serde::Deserialize;
use serde_json::{Value, json};

use super::run::{Cli, Program, WRITE};
use super::settings::{ForgeSettings, secret};

/// What the issues page asks a tracker for. `account` is a Linear workspace's name; `site` a Jira site.
#[derive(Clone, Debug, PartialEq, Deserialize, specta::Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ForgeTrackerRequest {
    /// The open issues of the teams bound to `project`, or of every team when none is bound.
    LinearIssues {
        account: String,
        project: String,
        search: String,
    },
    /// One issue, by its identifier (`ENG-12`) or full URL; a URL needs no team binding.
    LinearIssue {
        account: String,
        id: String,
    },
    LinearComment {
        account: String,
        id: String,
        body: String,
    },
    /// The workflow states the issue's team has.
    LinearStates {
        account: String,
        id: String,
    },
    LinearSetState {
        account: String,
        id: String,
        state: String,
    },
    /// Files in `team`, or in the first team bound to `project`.
    LinearCreate {
        account: String,
        project: String,
        team: String,
        title: String,
        body: String,
    },
    JiraIssues {
        site: String,
        project: String,
        search: String,
    },
    JiraIssue {
        site: String,
        key: String,
    },
    /// On a Jira Service Management issue `internal` makes an Internal note; the page starts on it and the user
    /// switches to Reply to customer.
    JiraComment {
        site: String,
        key: String,
        body: String,
        internal: bool,
    },
    /// The transitions the issue's workflow allows from where it is.
    JiraTransitions {
        site: String,
        key: String,
    },
    JiraTransition {
        site: String,
        key: String,
        transition: String,
    },
    /// Filed as a Task in `key`, or in the first Jira project bound to `project`.
    JiraCreate {
        site: String,
        project: String,
        key: String,
        title: String,
        body: String,
    },
}

/// `text` inside a curl config's double quotes.
pub(super) fn quoted(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n").replace('\r', "\\r").replace('\t', "\\t")
}

pub(super) fn http(cli: &Cli, method: &str, url: &str, authorization: &str, body: Option<&Value>) -> Result<Value, String> {
    let text = fetch(cli, method, url, authorization, body)?;
    if text.trim().is_empty() {
        return Ok(Value::Null);
    }
    serde_json::from_str(&text).map_err(|error| format!("The reply was not JSON: {error}"))
}

/// The reply's text. A read follows a redirect, as Bitbucket answers with one to a diff; `curl` leaves the token out
/// when it leads to another host.
pub(super) fn fetch(cli: &Cli, method: &str, url: &str, authorization: &str, body: Option<&Value>) -> Result<String, String> {
    let mut config = format!("url = \"{}\"\nrequest = \"{method}\"\nheader = \"Authorization: {}\"\nheader = \"Accept: application/json\"\n", quoted(url), quoted(authorization));
    if let Some(body) = body {
        config.push_str(&format!("header = \"Content-Type: application/json\"\ndata = \"{}\"\n", quoted(&body.to_string())));
    } else if method == "POST" {
        config.push_str("header = \"Content-Length: 0\"\n");
    } else if method == "GET" {
        config.push_str("location\n");
    }
    let args = ["--silent", "--show-error", "--fail-with-body", "--max-time", "30", "--proto", "=https", "--proto-redir", "=https", "--config", "-"];
    let output = cli.run(Program::Curl, &std::env::temp_dir(), &args, Some(config.as_bytes()), WRITE)?;
    let text = String::from_utf8_lossy(&output.stdout);
    if !output.status.success() {
        let said: String = text.chars().take(400).collect();
        let host = url.split('/').nth(2).unwrap_or("the tracker");
        return Err(format!("{host} refused the request: {} {}", String::from_utf8_lossy(&output.stderr).trim(), said.replace(authorization, "[secret]")).trim().to_string());
    }
    Ok(text.into_owned())
}

fn linear(cli: &Cli, settings: &ForgeSettings, account: &str, query: &str, variables: Value) -> Result<Value, String> {
    let found = settings.linear.iter().find(|linear| linear.name == account).ok_or_else(|| format!("No Linear workspace {account} is connected. Add it in Settings → Source control & issues."))?;
    let key = secret(cli, &found.key)?;
    let reply = http(cli, "POST", "https://api.linear.app/graphql", &key, Some(&json!({"query": query, "variables": variables})))?;
    match reply["errors"][0]["message"].as_str() {
        Some(error) => Err(format!("Linear refused it: {error}")),
        None => Ok(reply["data"].clone()),
    }
}

/// An identifier from `ENG-12` or `https://linear.app/team/issue/ENG-12/title`.
pub fn linear_id(given: &str) -> String {
    let given = given.trim();
    match given.split_once("/issue/") {
        Some((_, rest)) => rest.split('/').next().unwrap_or("").to_string(),
        None => given.to_string(),
    }
}

fn jira(cli: &Cli, settings: &ForgeSettings, site: &str, method: &str, path: &str, body: Option<&Value>) -> Result<Value, String> {
    let found = settings.jira.iter().find(|jira| jira.site == site).ok_or_else(|| format!("No Jira site {site} is connected. Add it in Settings → Source control & issues."))?;
    let token = secret(cli, &found.token)?;
    let basic = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, format!("{}:{token}", found.email));
    http(cli, method, &format!("https://{}/rest/api/3/{path}", found.site), &format!("Basic {basic}"), body)
}

/// Plain text as the document format Jira's comments and descriptions take.
pub fn jira_document(text: &str) -> Value {
    let paragraphs: Vec<Value> = text.split("\n\n").filter(|part| !part.trim().is_empty()).map(|part| json!({"type": "paragraph", "content": [{"type": "text", "text": part.trim()}]})).collect();
    json!({"type": "doc", "version": 1, "content": paragraphs})
}

fn jira_key(key: &str) -> Result<&str, String> {
    let key = key.trim();
    if key.is_empty() || !key.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return Err(format!("\"{key}\" is not a Jira key such as ENG-12."));
    }
    Ok(key)
}

const LINEAR_ISSUE: &str = "id identifier title description url state{name type} assignee{name} team{key name} labels{nodes{name}} comments{nodes{id body createdAt user{name}}} updatedAt";

pub fn call(cli: &Cli, settings: &ForgeSettings, request: ForgeTrackerRequest) -> Result<Value, String> {
    match request {
        ForgeTrackerRequest::LinearIssues { account, project, search } => {
            let teams = settings.linear.iter().find(|linear| linear.name == account).and_then(|linear| linear.teams.get(&project)).cloned().unwrap_or_default();
            let mut filter = json!({"state": {"type": {"nin": ["completed", "canceled"]}}});
            if !teams.is_empty() {
                filter["team"] = json!({"key": {"in": teams}});
            }
            if !search.trim().is_empty() {
                filter["title"] = json!({"containsIgnoreCase": search.trim()});
            }
            let query = "query($filter:IssueFilter){issues(first:100,filter:$filter,orderBy:updatedAt){nodes{id identifier title url state{name type} assignee{name} team{key} labels{nodes{name}} updatedAt}}}";
            Ok(linear(cli, settings, &account, query, json!({"filter": filter}))?["issues"]["nodes"].clone())
        }
        ForgeTrackerRequest::LinearIssue { account, id } => {
            let query = format!("query($id:String!){{issue(id:$id){{{LINEAR_ISSUE}}}}}");
            Ok(linear(cli, settings, &account, &query, json!({"id": linear_id(&id)}))?["issue"].clone())
        }
        ForgeTrackerRequest::LinearComment { account, id, body } => {
            if body.trim().is_empty() {
                return Err("The comment is empty. Nothing was sent.".to_string());
            }
            let issue = linear(cli, settings, &account, "query($id:String!){issue(id:$id){id}}", json!({"id": linear_id(&id)}))?["issue"]["id"].clone();
            linear(cli, settings, &account, "mutation($issue:String!,$body:String!){commentCreate(input:{issueId:$issue,body:$body}){success}}", json!({"issue": issue, "body": body}))
        }
        ForgeTrackerRequest::LinearStates { account, id } => {
            let reply = linear(cli, settings, &account, "query($id:String!){issue(id:$id){team{states{nodes{id name type}}}}}", json!({"id": linear_id(&id)}))?;
            Ok(reply["issue"]["team"]["states"]["nodes"].clone())
        }
        ForgeTrackerRequest::LinearSetState { account, id, state } => {
            let issue = linear(cli, settings, &account, "query($id:String!){issue(id:$id){id}}", json!({"id": linear_id(&id)}))?["issue"]["id"].clone();
            linear(cli, settings, &account, "mutation($issue:String!,$state:String!){issueUpdate(id:$issue,input:{stateId:$state}){success}}", json!({"issue": issue, "state": state}))
        }
        ForgeTrackerRequest::LinearCreate { account, project, team, title, body } => {
            let bound = settings.linear.iter().find(|linear| linear.name == account).and_then(|linear| linear.teams.get(&project)).and_then(|teams| teams.first()).cloned();
            let key = Some(team)
                .filter(|team| !team.trim().is_empty())
                .or(bound)
                .ok_or("No Linear team is bound to this project. Bind one in Settings → Source control & issues, or name the team. Nothing was filed.")?;
            if title.trim().is_empty() {
                return Err("The issue has no title. Nothing was filed.".to_string());
            }
            let teams = linear(cli, settings, &account, "query($key:String!){teams(filter:{key:{eq:$key}}){nodes{id}}}", json!({"key": key}))?;
            let team = teams["teams"]["nodes"][0]["id"].as_str().ok_or_else(|| format!("Linear has no team {key}. Nothing was filed."))?.to_string();
            let made = linear(
                cli,
                settings,
                &account,
                "mutation($team:String!,$title:String!,$body:String){issueCreate(input:{teamId:$team,title:$title,description:$body}){issue{identifier url}}}",
                json!({"team": team, "title": title.trim(), "body": body}),
            )?;
            Ok(made["issueCreate"]["issue"].clone())
        }
        ForgeTrackerRequest::JiraIssues { site, project, search } => {
            let keys = settings.jira.iter().find(|jira| jira.site == site).and_then(|jira| jira.projects.get(&project)).cloned().unwrap_or_default();
            if keys.is_empty() {
                return Err("No Jira project is bound to this project. Bind one in Settings → Source control & issues.".to_string());
            }
            for key in &keys {
                jira_key(key)?;
            }
            let mut jql = format!("project in ({}) AND statusCategory != Done", keys.join(","));
            if !search.trim().is_empty() {
                jql.push_str(&format!(" AND text ~ \"{}\"", search.trim().replace(['"', '\\'], " ")));
            }
            jql.push_str(" ORDER BY updated DESC");
            let reply = jira(cli, settings, &site, "POST", "search/jql", Some(&json!({"jql": jql, "maxResults": 100, "fields": ["summary", "status", "assignee", "labels", "updated", "issuetype"]})))?;
            Ok(reply["issues"].clone())
        }
        ForgeTrackerRequest::JiraIssue { site, key } => {
            jira(cli, settings, &site, "GET", &format!("issue/{}?fields=summary,description,status,assignee,labels,updated,comment,issuetype,project", jira_key(&key)?), None)
        }
        ForgeTrackerRequest::JiraComment { site, key, body, internal } => {
            if body.trim().is_empty() {
                return Err("The comment is empty. Nothing was sent.".to_string());
            }
            let mut comment = json!({"body": jira_document(&body)});
            if internal {
                comment["properties"] = json!([{"key": "sd.public.comment", "value": {"internal": true}}]);
            }
            jira(cli, settings, &site, "POST", &format!("issue/{}/comment", jira_key(&key)?), Some(&comment))
        }
        ForgeTrackerRequest::JiraTransitions { site, key } => Ok(jira(cli, settings, &site, "GET", &format!("issue/{}/transitions", jira_key(&key)?), None)?["transitions"].clone()),
        ForgeTrackerRequest::JiraTransition { site, key, transition } => {
            if !transition.chars().all(|c| c.is_ascii_digit()) || transition.is_empty() {
                return Err("Pick one of the issue's transitions.".to_string());
            }
            jira(cli, settings, &site, "POST", &format!("issue/{}/transitions", jira_key(&key)?), Some(&json!({"transition": {"id": transition}})))
        }
        ForgeTrackerRequest::JiraCreate { site, project, key, title, body } => {
            let bound = settings.jira.iter().find(|jira| jira.site == site).and_then(|jira| jira.projects.get(&project)).and_then(|keys| keys.first()).cloned();
            let key = Some(key).filter(|key| !key.trim().is_empty()).or(bound).ok_or("No Jira project is bound to this project. Bind one in Settings → Source control & issues. Nothing was filed.")?;
            if title.trim().is_empty() {
                return Err("The issue has no title. Nothing was filed.".to_string());
            }
            let fields = json!({"fields": {"project": {"key": jira_key(&key)?}, "summary": title.trim(), "description": jira_document(&body), "issuetype": {"name": "Task"}}});
            jira(cli, settings, &site, "POST", "issue", Some(&fields))
        }
    }
}
