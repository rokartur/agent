//! Linear and Jira issues in one form, read from what each service answers (`forge-tracker.tsx`).

use ade_host::forge::ForgeTrackerRequest;
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tracker {
    /// By the workspace's name.
    Linear(String),
    /// By the site, a bare host name.
    Jira(String),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrackerIssue {
    pub id: String,
    pub title: String,
    pub state: String,
    pub assignee: String,
    pub labels: Vec<String>,
    pub url: String,
    pub body: String,
    /// Each with its author.
    pub comments: Vec<(String, String)>,
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().into()
}

fn list(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

/// The text of Jira's document format: its paragraphs, one per block.
pub fn adf_text(node: &Value) -> String {
    if let Some(text) = node["text"].as_str() {
        return text.into();
    }
    let parts: Vec<String> = list(&node["content"]).map(adf_text).collect();
    let blocks = parts.len() > 1 && list(&node["content"]).all(|child| child["content"].is_array());
    parts.join(if blocks { "\n\n" } else { "" })
}

impl Tracker {
    pub fn name(&self) -> &str {
        let (Tracker::Linear(name) | Tracker::Jira(name)) = self;
        name
    }

    /// `linear` or `jira`, for the keys of its answers.
    pub fn id(&self) -> &'static str {
        match self {
            Tracker::Linear(_) => "linear",
            Tracker::Jira(_) => "jira",
        }
    }

    pub fn issue(&self, raw: &Value) -> TrackerIssue {
        match self {
            Tracker::Linear(_) => TrackerIssue {
                id: text(&raw["identifier"]),
                title: text(&raw["title"]),
                state: text(&raw["state"]["name"]),
                assignee: text(&raw["assignee"]["name"]),
                labels: list(&raw["labels"]["nodes"]).map(|label| text(&label["name"])).collect(),
                url: text(&raw["url"]),
                body: text(&raw["description"]),
                comments: list(&raw["comments"]["nodes"]).map(|comment| (text(&comment["user"]["name"]), text(&comment["body"]))).collect(),
            },
            Tracker::Jira(site) => {
                let fields = &raw["fields"];
                TrackerIssue {
                    id: text(&raw["key"]),
                    title: text(&fields["summary"]),
                    state: text(&fields["status"]["name"]),
                    assignee: text(&fields["assignee"]["displayName"]),
                    labels: list(&fields["labels"]).map(text).collect(),
                    url: raw["key"].as_str().filter(|key| !key.is_empty()).map(|key| format!("https://{site}/browse/{key}")).unwrap_or_default(),
                    body: adf_text(&fields["description"]),
                    comments: list(&fields["comment"]["comments"]).map(|comment| (text(&comment["author"]["displayName"]), adf_text(&comment["body"]))).collect(),
                }
            }
        }
    }

    pub fn list(&self, project: &str, search: &str) -> ForgeTrackerRequest {
        let (project, search) = (project.into(), search.into());
        match self.clone() {
            Tracker::Linear(account) => ForgeTrackerRequest::LinearIssues { account, project, search },
            Tracker::Jira(site) => ForgeTrackerRequest::JiraIssues { site, project, search },
        }
    }

    pub fn read(&self, id: &str) -> ForgeTrackerRequest {
        match self.clone() {
            Tracker::Linear(account) => ForgeTrackerRequest::LinearIssue { account, id: id.into() },
            Tracker::Jira(site) => ForgeTrackerRequest::JiraIssue { site, key: id.into() },
        }
    }

    pub fn states(&self, id: &str) -> ForgeTrackerRequest {
        match self.clone() {
            Tracker::Linear(account) => ForgeTrackerRequest::LinearStates { account, id: id.into() },
            Tracker::Jira(site) => ForgeTrackerRequest::JiraTransitions { site, key: id.into() },
        }
    }

    pub fn move_to(&self, id: &str, to: &str) -> ForgeTrackerRequest {
        match self.clone() {
            Tracker::Linear(account) => ForgeTrackerRequest::LinearSetState { account, id: id.into(), state: to.into() },
            Tracker::Jira(site) => ForgeTrackerRequest::JiraTransition { site, key: id.into(), transition: to.into() },
        }
    }

    pub fn comment(&self, id: &str, body: &str, internal: bool) -> ForgeTrackerRequest {
        match self.clone() {
            Tracker::Linear(account) => ForgeTrackerRequest::LinearComment { account, id: id.into(), body: body.into() },
            Tracker::Jira(site) => ForgeTrackerRequest::JiraComment { site, key: id.into(), body: body.into(), internal },
        }
    }

    pub fn create(&self, project: &str, title: &str, body: &str) -> ForgeTrackerRequest {
        let (project, title, body) = (project.into(), title.into(), body.into());
        match self.clone() {
            Tracker::Linear(account) => ForgeTrackerRequest::LinearCreate { account, project, team: String::new(), title, body },
            Tracker::Jira(site) => ForgeTrackerRequest::JiraCreate { site, project, key: String::new(), title, body },
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn reads_a_linear_issue() {
        let raw = json!({
            "identifier": "ENG-1", "title": "Crash", "description": "It crashes.", "url": "https://linear.app/acme/issue/ENG-1",
            "state": { "name": "Todo" }, "assignee": null, "labels": { "nodes": [{ "name": "bug" }] },
            "comments": { "nodes": [{ "body": "Seen it.", "user": { "name": "Ann" } }] },
        });
        let issue = TrackerIssue {
            id: "ENG-1".into(),
            title: "Crash".into(),
            state: "Todo".into(),
            assignee: String::new(),
            labels: vec!["bug".into()],
            url: "https://linear.app/acme/issue/ENG-1".into(),
            body: "It crashes.".into(),
            comments: vec![("Ann".into(), "Seen it.".into())],
        };
        assert_eq!(Tracker::Linear("acme".into()).issue(&raw), issue);
    }

    #[test]
    fn reads_a_jira_issue_its_document_text_and_its_browse_link() {
        let doc =
            |paragraphs: &[&str]| json!({ "type": "doc", "content": paragraphs.iter().map(|text| json!({ "type": "paragraph", "content": [{ "type": "text", "text": text }] })).collect::<Vec<_>>() });
        let raw = json!({ "key": "SUP-3", "fields": {
            "summary": "Refund", "description": doc(&["First.", "Second."]), "status": { "name": "Waiting for support" },
            "assignee": { "displayName": "Bo" }, "labels": ["billing"],
            "comment": { "comments": [{ "author": { "displayName": "Ann" }, "body": doc(&["On it."]) }] },
        } });
        let issue = Tracker::Jira("acme.atlassian.net".into()).issue(&raw);
        assert_eq!((issue.body.as_str(), issue.url.as_str(), issue.state.as_str()), ("First.\n\nSecond.", "https://acme.atlassian.net/browse/SUP-3", "Waiting for support"));
        assert_eq!(issue.comments, [("Ann".to_string(), "On it.".to_string())]);
    }

    #[test]
    fn gives_empty_text_for_what_is_missing() {
        assert_eq!(adf_text(&Value::Null), "");
        assert_eq!(Tracker::Jira("acme.atlassian.net".into()).issue(&json!({})).url, "");
        assert_eq!(Tracker::Linear("acme".into()).issue(&Value::Null), TrackerIssue::default());
    }
}
