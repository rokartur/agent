//! The pull requests and issues page's commands (#509): `gh` reads and writes through `ade_core::forge` in the chat
//! session's folder, the guide's side turn, and a link from the session to a pull request or issue.

use std::path::PathBuf;
use std::sync::Mutex;

use ade_core::forge::{self, Outcome, Stop};
use ade_core::store::Store;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::State;

const GH: &str = "gh";

#[derive(Clone, Copy, Debug, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum ForgeKind {
    PullRequests,
    Issues,
}

/// A row of the list, with what the gpui ADE's row shows worked out here.
#[derive(Debug, Serialize, specta::Type)]
pub struct ForgeRow {
    pub number: u64,
    pub title: String,
    pub author: String,
    /// The pull request's list group; empty for an issue.
    pub group: String,
    /// The checks in words: "2 failed", "1 running", "Passed" or "No checks".
    pub checks: String,
    pub review: String,
    /// Whether the merge menu would merge now.
    pub ready: bool,
    pub additions: u64,
    pub deletions: u64,
    /// The stack it sits in, bottom first; one number when alone.
    pub stack: Vec<u64>,
    pub base: String,
    pub labels: Vec<String>,
}

#[derive(Debug, Serialize, specta::Type)]
pub struct ForgeCheck {
    pub name: String,
    /// `passed`, `failed` or `running`.
    pub outcome: String,
    /// Empty unless a web page.
    pub url: String,
}

#[derive(Debug, Serialize, specta::Type)]
pub struct ForgePart {
    pub kind: String,
    pub files: u32,
    pub added: u64,
    pub removed: u64,
}

/// A pull request or issue as `gh` gave it, and what the page works out from it.
#[derive(Debug, Serialize, specta::Type)]
pub struct ForgeItem {
    pub item: Value,
    /// A pull request's unified diff.
    pub patch: String,
    /// Why the merge menu cannot merge it.
    pub blocked: Option<String>,
    pub checks: Vec<ForgeCheck>,
    pub breakdown: Vec<ForgePart>,
    /// Whether the chat session links to it.
    pub linked: bool,
}

/// A write the page asks `gh` for, on the pull request or issue shown.
#[derive(Debug, Deserialize, specta::Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ForgeAction {
    /// `method` is `squash`, `merge` or `rebase`; with `auto`, once the requirements pass.
    Merge {
        method: String,
        auto: bool,
    },
    UpdateBranch,
    Comment {
        body: String,
    },
    /// `verdict` is `approve` or `request-changes`.
    Review {
        verdict: String,
        body: String,
    },
    Rename {
        title: String,
    },
    AddReviewer {
        login: String,
    },
    AddLabel {
        name: String,
    },
    React {
        comment: String,
    },
    Resolve {
        thread: String,
    },
}

#[tauri::command]
pub async fn forge_list(store: State<'_, Mutex<Store>>, id: String, kind: ForgeKind) -> Result<Vec<ForgeRow>, String> {
    let dir = cwd_of(&store, &id)?;
    blocking(move || {
        let listed = match kind {
            ForgeKind::PullRequests => forge::pull_requests(GH, &dir)?,
            ForgeKind::Issues => forge::issues(GH, &dir)?,
        };
        Ok(listed.iter().map(|item| row(item, &listed, kind)).collect())
    })
    .await
}

#[tauri::command]
pub async fn forge_item(store: State<'_, Mutex<Store>>, id: String, kind: ForgeKind, number: u64) -> Result<ForgeItem, String> {
    let meta = store.lock().unwrap().session(&id).ok_or_else(|| format!("no session {id}"))?;
    let linked = meta.links.contains(&(link_kind(kind).to_string(), number));
    let dir = PathBuf::from(meta.cwd);
    blocking(move || {
        let (item, patch) = match kind {
            ForgeKind::PullRequests => (forge::pull_request(GH, &dir, number)?, forge::diff(GH, &dir, number).unwrap_or_default()),
            ForgeKind::Issues => (forge::issue(GH, &dir, number)?, String::new()),
        };
        let checks = item["statusCheckRollup"].as_array().into_iter().flatten().map(check).collect();
        let breakdown = forge::breakdown(&item["files"]).into_iter().map(|(kind, files, added, removed)| ForgePart { kind: kind.to_string(), files: files as u32, added, removed }).collect();
        let blocked = match kind {
            ForgeKind::PullRequests => forge::blocked_reason(&item),
            ForgeKind::Issues => None,
        };
        Ok(ForgeItem { item, patch, blocked, checks, breakdown, linked })
    })
    .await
}

#[tauri::command]
pub async fn forge_act(store: State<'_, Mutex<Store>>, id: String, kind: ForgeKind, number: u64, action: ForgeAction) -> Result<(), String> {
    let dir = cwd_of(&store, &id)?;
    blocking(move || match action {
        ForgeAction::Merge { method, auto } => {
            if !["squash", "merge", "rebase"].contains(&method.as_str()) {
                return Err(format!("No merge method {method}"));
            }
            forge::merge(GH, &dir, number, &method, auto)
        }
        ForgeAction::UpdateBranch => forge::update_branch(GH, &dir, number),
        ForgeAction::Comment { body } => forge::comment(GH, &dir, link_kind(kind), number, &body),
        ForgeAction::Review { verdict, body } => {
            if !["approve", "request-changes"].contains(&verdict.as_str()) {
                return Err(format!("No review verdict {verdict}"));
            }
            forge::review(GH, &dir, number, &verdict, &body)
        }
        ForgeAction::Rename { title } => forge::edit(GH, &dir, number, "title", &title),
        ForgeAction::AddReviewer { login } => forge::edit(GH, &dir, number, "add-reviewer", &login),
        ForgeAction::AddLabel { name } => forge::edit(GH, &dir, number, "add-label", &name),
        ForgeAction::React { comment } => forge::react(GH, &dir, &comment, "+1"),
        ForgeAction::Resolve { thread } => forge::resolve_thread(GH, &dir, &thread),
    })
    .await
}

/// Links pull request or issue `number` to session `id`, kept in its index record.
#[tauri::command]
pub fn link_session(store: State<Mutex<Store>>, id: String, kind: ForgeKind, number: u64) -> Result<(), String> {
    let mut store = store.lock().unwrap();
    let mut meta = store.session(&id).ok_or_else(|| format!("no session {id}"))?;
    let link = (link_kind(kind).to_string(), number);
    if meta.links.contains(&link) {
        return Ok(());
    }
    meta.links.push(link);
    store.save_session(meta)
}

/// A side turn of session `id`'s agent writes a tour of pull request `number`: its stops in reading order.
#[tauri::command]
pub async fn forge_guide(store: State<'_, Mutex<Store>>, id: String, number: u64) -> Result<Vec<Stop>, String> {
    let (meta, agent) = {
        let store = store.lock().unwrap();
        let meta = store.session(&id).ok_or_else(|| format!("no session {id}"))?;
        let agent = crate::ipc::launch_of(&store, &meta);
        (meta, agent)
    };
    let dir = PathBuf::from(&meta.cwd);
    let patch = blocking(move || forge::diff(GH, &dir, number)).await?;
    let patch: String = patch.chars().take(64_000).collect();
    let ask = format!(
        "Write a guided tour of this pull request for a reviewer: 3 to 8 stops in reading order. Reply with only the stops, one a line, as `path:line: what to look at`, where line is a line number in the new version of the file.\n\n{patch}"
    );
    let (ended, deadline) = async_channel::bounded::<()>(1);
    std::thread::spawn(move || {
        std::thread::sleep(ade_core::agents::SIDE_TURN_LIMIT);
        drop(ended);
    });
    let reply = ade_core::agents::side_turn(&agent, &meta.cwd, ask, async move { _ = deadline.recv().await }).await.map_err(|error| format!("No guide: {error}"))?;
    Ok(forge::stops(&reply))
}

fn row(item: &Value, listed: &[Value], kind: ForgeKind) -> ForgeRow {
    let number = item["number"].as_u64().unwrap_or(0);
    let (running, passed, failed) = forge::tally(&item["statusCheckRollup"]);
    let checks = match (running, failed) {
        (_, failed) if failed > 0 => format!("{failed} failed"),
        (running, _) if running > 0 => format!("{running} running"),
        _ if passed > 0 => "Passed".to_string(),
        _ => "No checks".to_string(),
    };
    let review = match item["reviewDecision"].as_str().unwrap_or("") {
        "APPROVED" => "Approved",
        "CHANGES_REQUESTED" => "Changes",
        "REVIEW_REQUIRED" => "Review",
        _ => "No review",
    };
    let group = match kind {
        ForgeKind::Issues => "",
        ForgeKind::PullRequests if item["isDraft"] == true => "Draft",
        ForgeKind::PullRequests => match item["reviewDecision"].as_str().unwrap_or("") {
            "CHANGES_REQUESTED" => "Changes requested",
            "APPROVED" => "Approved",
            _ => "Waiting for review",
        },
    };
    let text = |value: &Value| value.as_str().unwrap_or("").to_string();
    ForgeRow {
        number,
        title: text(&item["title"]),
        author: text(&item["author"]["login"]),
        group: group.to_string(),
        checks,
        review: review.to_string(),
        ready: forge::blocked_reason(item).is_none(),
        additions: item["additions"].as_u64().unwrap_or(0),
        deletions: item["deletions"].as_u64().unwrap_or(0),
        stack: forge::stack(listed, number),
        base: text(&item["baseRefName"]),
        labels: item["labels"].as_array().into_iter().flatten().map(|label| text(&label["name"])).collect(),
    }
}

fn check(check: &Value) -> ForgeCheck {
    let outcome = match forge::outcome(check) {
        Outcome::Passed => "passed",
        Outcome::Failed => "failed",
        Outcome::Running => "running",
    };
    ForgeCheck { name: forge::check_name(check).to_string(), outcome: outcome.to_string(), url: forge::check_url(check).to_string() }
}

fn link_kind(kind: ForgeKind) -> &'static str {
    match kind {
        ForgeKind::PullRequests => "pr",
        ForgeKind::Issues => "issue",
    }
}

fn cwd_of(store: &State<'_, Mutex<Store>>, id: &str) -> Result<PathBuf, String> {
    Ok(PathBuf::from(store.lock().unwrap().session(id).ok_or_else(|| format!("no session {id}"))?.cwd))
}

/// `gh` waits on the network, so off the async runtime's threads.
async fn blocking<T: Send + 'static>(work: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work).await.map_err(|error| error.to_string())?
}
