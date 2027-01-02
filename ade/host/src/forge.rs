//! The pull requests and issues page's commands (#509) and what grew around them (T3-123…131): the hosts and their
//! sign-ins, the commit and pull request settings, Git actions with confirmation, pull request and issue reads and
//! writes through each host's own tool, CI logs and reruns, stacks, linked and watched pull requests, Linear and
//! Jira. Contract: `plans/ade-t3-evidence/forge.md`.

pub(crate) mod agent;
pub(crate) mod agent_issues;
mod azure;
mod azure_boards;
mod bitbucket;
mod bitbucket_data_center;
#[cfg(all(test, unix))]
mod bitbucket_data_center_tests;
mod ci;
mod confirm;
mod forgejo;
mod git;
mod github_app;
mod gitlab;
mod guide;
mod history;
pub mod host;
pub(crate) mod issue_links;
mod people;
mod pr;
mod push_hooks;
mod run;
mod settings;
pub mod settle;
pub(crate) use settings::remove_onepassword;
#[cfg(all(test, unix))]
mod host_tests;
mod stack;
#[cfg(all(test, unix))]
mod tests;
pub mod text;
mod tracker;
mod watch;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::automations::model::{PullRequestEvent, Trigger};
use crate::shell::State;
use ade_core::forge::{self, Outcome, Stop};
use ade_core::store::{SessionMeta, Store};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub use confirm::{ForgeConfirm, ForgeOutcome};
pub use git::{ForgeGitAction, ForgeGitFile, ForgeGitStatus};
pub use host::{ForgeAccount, ForgeHostStatus, ForgeHostsView, ForgeRepo, Provider};
pub use pr::{ForgeCiAction, ForgeEvent, ForgeIssueInput, ForgeIssueTemplate, ForgeLineComment, ForgeQuery};
use run::{Cli, Program};
pub use settings::{ForgeHostSetting, ForgeJira, ForgeLinear, ForgeSettings, ForgeView, WritingStyle};
pub use stack::{ForgeStackAction, ForgeStackLayer, ForgeStackOutcome};
pub use tracker::ForgeTrackerRequest;
pub(crate) use watch::invisible;
pub use watch::{ForgeWatchEvent, ForgeWatchState, resume};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum ForgeKind {
    PullRequests,
    Issues,
}

/// The folder a command works in: a session's, or a project the user added. No other path is taken.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum ForgeScope {
    Session(String),
    Project(String),
}

/// A row of the list, with what it shows worked out here.
#[derive(Clone, Debug, Default, PartialEq, Serialize, specta::Type)]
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
    /// `OPEN`, `CLOSED` or `MERGED`.
    pub state: String,
    pub url: String,
    /// When it last changed, as the host wrote it.
    pub updated: String,
    /// The branch a pull request comes from.
    pub head: String,
    pub draft: bool,
    /// Who an issue is assigned to.
    pub assignees: Vec<String>,
    /// The author's shown name, when it is not the login.
    pub author_name: String,
    /// Where the author's picture is, for `forge_picture`; empty when the host gives none.
    pub picture: String,
    /// The same of each of `assignees`.
    pub assignee_pictures: Vec<String>,
    /// The colour of each of `labels` as `#rrggbb`; empty when the host gives none.
    pub label_colors: Vec<String>,
    pub created: String,
    pub conflicting: bool,
    /// The review of whoever is signed in is asked for.
    pub review_requested: bool,
    /// How many comments an issue has.
    pub comments: u32,
    /// Its repository is private.
    pub private: bool,
    /// Who is signed in there; empty when the host does not say.
    pub viewer: String,
    /// The checks `checks` sums up.
    pub check_list: Vec<ForgeCheck>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, specta::Type)]
pub struct ForgeCheck {
    pub name: String,
    /// `passed`, `failed` or `running`.
    pub outcome: String,
    /// Empty unless a web page.
    pub url: String,
    /// Agent can read its log and run it again: it ran on GitHub Actions, GitLab CI or Bitbucket Pipelines.
    pub actions: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, specta::Type)]
pub struct ForgePart {
    pub kind: String,
    pub files: u32,
    pub added: u64,
    pub removed: u64,
}

/// A pull request or issue as `gh` gave it, and what the page works out from it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, specta::Type)]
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
    /// The commit the page read. A merge or a review names it, so one of an older head is refused.
    pub head: String,
    /// `OPEN`, `CLOSED` or `MERGED`.
    pub state: String,
    /// The host's id, `github` or `gitlab`, and what it calls a pull request.
    pub provider: String,
    pub term: String,
    /// What Agent can do on this host; the page hides the rest.
    pub can: Vec<String>,
    pub timeline: Vec<ForgeEvent>,
    /// The files the viewer marked viewed on the host.
    pub viewed: Vec<String>,
    /// The Markdown and HTML files of the pull request, for the Artifacts tab.
    pub artifacts: Vec<String>,
    /// The merge method the menu starts on.
    pub method: String,
    /// It merges on its own once its requirements pass, or sits in the merge queue.
    pub auto_merge: bool,
    /// Whether a watch of this session reads it.
    pub watching: bool,
    /// Who is signed in there; empty when the host does not say.
    pub viewer: String,
    pub private: bool,
    /// Where the picture of each person it names is, by login, for `forge_picture`.
    pub pictures: BTreeMap<String, String>,
}

/// A write the page asks the host for, on the pull request or issue shown.
#[derive(Clone, Debug, PartialEq, Deserialize, specta::Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ForgeAction {
    /// `method` is `squash`, `merge` or `rebase`; with `auto`, once the requirements pass. `head` is the commit the
    /// page read: when new commits were pushed since, nothing merges.
    Merge {
        method: String,
        auto: bool,
        #[serde(default)]
        head: String,
    },
    /// Leaves the merge queue, or turns auto-merge off.
    DisableAutoMerge,
    UpdateBranch,
    Comment {
        body: String,
    },
    /// `verdict` is `approve`, `request-changes` or `comment`; `comments` are the line comments drafted on the page.
    Review {
        verdict: String,
        body: String,
        #[serde(default)]
        comments: Vec<ForgeLineComment>,
        #[serde(default)]
        head: String,
    },
    Rename {
        title: String,
    },
    SetBody {
        body: String,
    },
    SetBase {
        base: String,
    },
    AddReviewer {
        login: String,
    },
    RemoveReviewer {
        login: String,
    },
    AddLabel {
        name: String,
    },
    RemoveLabel {
        name: String,
    },
    /// `content` is `+1` (the default), `-1`, `laugh`, `hooray`, `confused`, `heart`, `rocket` or `eyes`. With `remove`
    /// the viewer's own is taken back.
    React {
        comment: String,
        #[serde(default)]
        content: String,
        #[serde(default)]
        remove: bool,
    },
    /// Replaces the text of a comment the viewer wrote; `inline` when it is in a review thread.
    EditComment {
        comment: String,
        body: String,
        #[serde(default)]
        inline: bool,
    },
    Resolve {
        thread: String,
    },
    Unresolve {
        thread: String,
    },
    Reply {
        thread: String,
        body: String,
    },
    /// Marks a file of the pull request viewed, or not, on the host.
    Viewed {
        path: String,
        viewed: bool,
    },
    /// An issue's `reason` is `completed` or `not planned`.
    Close {
        #[serde(default)]
        reason: String,
    },
    Reopen,
    Draft,
    Ready,
    MaintainerEdits {
        allow: bool,
    },
    /// Deletes the head branch of a merged or closed pull request on the host.
    DeleteBranch,
    /// Opens a pull request that reverts this merged one.
    Revert,
    /// Lets the workflows of a fork's pull request run.
    ApproveWorkflows,
    /// Of an issue.
    AddAssignee {
        login: String,
    },
    RemoveAssignee {
        login: String,
    },
    /// Moves an Azure Boards work item to a state of its type.
    SetState {
        name: String,
    },
}

/// Commit or pull request text a side turn wrote.
#[derive(Clone, Debug, Default, PartialEq, Serialize, specta::Type)]
pub struct ForgeDraft {
    pub title: String,
    pub body: String,
}

#[derive(Clone, Copy, Debug, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum ForgeWriteKind {
    Commit,
    PullRequest,
}

/// A pull request or issue a session links to, with what is known of it now.
#[derive(Clone, Debug, Default, PartialEq, Serialize, specta::Type)]
pub struct ForgeLink {
    /// `pr` or `issue`.
    pub kind: String,
    pub number: u64,
    pub title: String,
    pub state: String,
    pub url: String,
    pub checks: String,
    pub watching: bool,
    /// Why its status is unknown; the link itself is kept.
    pub error: String,
    /// The host's id, for its mark: `github`, `gitlab`.
    pub provider: String,
    /// An issue's assignees, by login.
    pub assignees: Vec<String>,
    /// How many comments an issue has.
    pub comments: u32,
    pub author: String,
    /// Where the author's picture is, for `forge_picture`.
    pub picture: String,
    /// When it last changed, as the host wrote it.
    pub updated: String,
    /// What a pull request adds to that, once its host was read.
    pub pull: Option<ForgeLinkPull>,
}

/// A linked pull request as the thread details card shows it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, specta::Type)]
pub struct ForgeLinkPull {
    pub draft: bool,
    /// `Approved`, `Changes`, `Review` or `No review`, as in a list's row.
    pub review: String,
    pub conflicting: bool,
    /// Whether the host would merge it now.
    pub mergeable: bool,
    pub base: String,
    pub branch: String,
    /// The commit that was read; a merge names it.
    pub head: String,
    pub additions: u32,
    pub deletions: u32,
    pub changed_files: u32,
    pub breakdown: Vec<ForgePart>,
    pub checks: Vec<ForgeCheck>,
    /// The merge method used last in this repository.
    pub method: String,
}

fn parts(files: &Value) -> Vec<ForgePart> {
    forge::breakdown(files).into_iter().map(|(kind, files, added, removed)| ForgePart { kind: kind.to_string(), files: files as u32, added, removed }).collect()
}

fn linked_pull(reach: &Reach, item: &Value, method: &str) -> ForgeLinkPull {
    let text = |value: &Value| value.as_str().unwrap_or("").to_string();
    let count = |value: &Value| value.as_u64().unwrap_or(0) as u32;
    ForgeLinkPull {
        draft: item["isDraft"] == true,
        review: review_word(item).to_string(),
        conflicting: conflicting(item),
        mergeable: forge::blocked_reason(item).is_none(),
        base: text(&item["baseRefName"]),
        branch: text(&item["headRefName"]),
        head: text(&item["headRefOid"]),
        additions: count(&item["additions"]),
        deletions: count(&item["deletions"]),
        changed_files: count(&item["changedFiles"]),
        breakdown: parts(&item["files"]),
        checks: checks_of(reach, item),
        method: method.to_string(),
    }
}

#[tauri::command]
pub async fn forge_list(store: State<'_, Mutex<Store>>, id: String, kind: ForgeKind) -> Result<Vec<ForgeRow>, String> {
    let place = place(&store, &ForgeScope::Session(id))?;
    blocking(move || query(&place, kind, &ForgeQuery::default())).await
}

#[tauri::command]
pub async fn forge_query(store: State<'_, Mutex<Store>>, scope: ForgeScope, kind: ForgeKind, query: ForgeQuery) -> Result<Vec<ForgeRow>, String> {
    let place = place(&store, &scope)?;
    blocking(move || self::query(&place, kind, &query)).await
}

fn query(place: &Place, kind: ForgeKind, query: &ForgeQuery) -> Result<Vec<ForgeRow>, String> {
    let reach = place.reach().map_err(Blocked::message)?;
    let (known, listed) = beside(&reach, place, || reach.list(&place.dir, kind, query));
    let mut listed = listed?;
    if kind == ForgeKind::Issues && reach.provider == Provider::Github {
        history::count_comments(&reach, &place.dir, &mut listed);
    }
    Ok(listed.iter().map(|item| row(item, &listed, kind, &reach, &known)).collect())
}

/// Runs `read` while the host is asked, the first time only, who reads the repository.
fn beside<T>(reach: &Reach, place: &Place, read: impl FnOnce() -> T) -> (people::Known, T) {
    std::thread::scope(|scope| {
        let known = scope.spawn(|| people::known(reach, &place.dir));
        let read = read();
        (known.join().unwrap(), read)
    })
}

#[tauri::command]
pub async fn forge_item(store: State<'_, Mutex<Store>>, id: String, kind: ForgeKind, number: u64) -> Result<ForgeItem, String> {
    item(store, ForgeScope::Session(id), kind, number).await
}

/// `forge_item` of a project no session is open for: nothing links to it and no watch reads it.
#[tauri::command]
pub async fn forge_project_item(store: State<'_, Mutex<Store>>, project: String, kind: ForgeKind, number: u64) -> Result<ForgeItem, String> {
    item(store, ForgeScope::Project(project), kind, number).await
}

async fn item(store: State<'_, Mutex<Store>>, scope: ForgeScope, kind: ForgeKind, number: u64) -> Result<ForgeItem, String> {
    let place = place(&store, &scope)?;
    let session = match &scope {
        ForgeScope::Session(id) => store.lock().unwrap().session(id),
        ForgeScope::Project(_) => None,
    };
    blocking(move || {
        let reach = place.reach().map_err(Blocked::message)?;
        let linked = session.as_ref().is_some_and(|meta| {
            meta.links.contains(&(link_kind(kind).to_string(), number))
                && (kind != ForgeKind::Issues || issue_links::saved(meta, number).is_none_or(|entry| issue_links::matches_remote(entry, &reach.repo)))
        });
        let watching = session.is_some_and(|meta| watch::states(&place.root).iter().any(|state| state.session == meta.id && state.number == number));
        let (known, read) = beside(&reach, &place, || reach.read(&place.dir, kind, number));
        let (item, patch) = read?;
        let checks = checks_of(&reach, &item);
        let pictures = people::pictures(&reach, &item);
        let Reach { cli, provider, settings, .. } = reach;
        let breakdown = parts(&item["files"]);
        let blocked = match kind {
            ForgeKind::PullRequests => forge::blocked_reason(&item),
            ForgeKind::Issues => None,
        };
        let text = |value: &Value| value.as_str().unwrap_or("").to_string();
        let repo = host::repository_of(&cli, &place.dir, &settings).map(|remote| format!("{}/{}", remote.host, remote.slug())).unwrap_or_default();
        Ok(ForgeItem {
            patch,
            blocked,
            checks,
            breakdown,
            linked,
            head: text(&item["headRefOid"]),
            state: text(&item["state"]),
            provider: provider.id().to_string(),
            term: provider.review_term().to_string(),
            can: provider.can_on(kind).into_iter().filter(|name| !item["cannot"].as_array().into_iter().flatten().any(|lacks| lacks == name)).map(String::from).collect(),
            timeline: pr::timeline(&item),
            viewed: item["viewed"].as_array().into_iter().flatten().map(text).collect(),
            // Agent reads the files themselves from GitHub alone.
            artifacts: if provider == Provider::Github { pr::artifacts(&item) } else { Vec::new() },
            method: settings::merge_method(&settings, &repo),
            auto_merge: !item["autoMergeRequest"].is_null() || item["isInMergeQueue"] == true,
            watching,
            viewer: known.login,
            private: known.private,
            pictures,
            item,
        })
    })
    .await
}

#[tauri::command]
pub async fn forge_act(store: State<'_, Mutex<Store>>, id: String, kind: ForgeKind, number: u64, action: ForgeAction, confirm: Option<String>) -> Result<ForgeOutcome, String> {
    act(place(&store, &ForgeScope::Session(id))?, kind, number, action, confirm).await
}

/// `forge_act` in a project no session is open for, with the same checks and the same questions.
#[tauri::command]
pub async fn forge_project_act(store: State<'_, Mutex<Store>>, project: String, kind: ForgeKind, number: u64, action: ForgeAction, confirm: Option<String>) -> Result<ForgeOutcome, String> {
    act(place(&store, &ForgeScope::Project(project))?, kind, number, action, confirm).await
}

async fn act(place: Place, kind: ForgeKind, number: u64, action: ForgeAction, confirm: Option<String>) -> Result<ForgeOutcome, String> {
    blocking(move || {
        let reach = place.reach().map_err(Blocked::message)?;
        let merged = match &action {
            ForgeAction::Merge { method, .. } => Some(method.clone()),
            _ => None,
        };
        let outcome = reach.act(&place.dir, kind, number, action, confirm.as_deref())?;
        let Reach { cli, mut settings, .. } = reach;
        // The method last used in the repository is what its menu starts on next time.
        if let (true, Some(method), Some(remote)) = (outcome.done, merged, host::repository_of(&cli, &place.dir, &settings)) {
            settings.merge_methods.insert(format!("{}/{}", remote.host, remote.slug()).to_lowercase(), method);
            _ = settings::save(&place.root, &settings);
        }
        Ok(outcome)
    })
    .await
}

/// Links pull request or issue `number` to session `id`, kept in its index record.
#[tauri::command]
pub fn link_session(store: State<Mutex<Store>>, id: String, kind: ForgeKind, number: u64) -> Result<(), String> {
    link(&mut store.lock().unwrap(), &id, kind, number)
}

pub(crate) fn link(store: &mut Store, id: &str, kind: ForgeKind, number: u64) -> Result<(), String> {
    let mut meta = store.session(id).ok_or_else(|| format!("no thread {id}"))?;
    let link = (link_kind(kind).to_string(), number);
    if meta.links.contains(&link) {
        return Ok(());
    }
    meta.links.push(link);
    store.save_session(meta)
}

#[tauri::command]
pub fn unlink_session(store: State<Mutex<Store>>, id: String, kind: ForgeKind, number: u64) -> Result<(), String> {
    let mut store = store.lock().unwrap();
    let mut meta = store.session(&id).ok_or_else(|| format!("no thread {id}"))?;
    let link = (link_kind(kind).to_string(), number);
    meta.links.retain(|each| *each != link);
    if kind == ForgeKind::Issues {
        issue_links::forget(&mut meta, number);
    }
    // The link goes either way: a watch that could not be forgotten from its file is stopped in this run, and the error
    // says what the file may do after a restart.
    let stopped = if matches!(kind, ForgeKind::PullRequests) { watch::stop(&store.root, &id, number).map(drop) } else { Ok(()) };
    store.save_session(meta)?;
    stopped
}

/// The session's linked pull requests and issues with their state now. A link whose host cannot be read is still
/// listed, with why.
#[tauri::command]
pub async fn forge_links(store: State<'_, Mutex<Store>>, id: String) -> Result<Vec<ForgeLink>, String> {
    let mut meta = store.lock().unwrap().session(&id).ok_or_else(|| format!("no thread {id}"))?;
    let links = std::mem::take(&mut meta.links);
    let place = place(&store, &ForgeScope::Session(id.clone()))?;
    blocking(move || {
        let host = place.reach().map_err(Blocked::message);
        let watched = watch::states(&place.root);
        let provider = host.as_ref().map(|reach| reach.provider.id().to_string()).unwrap_or_default();
        let method = host
            .as_ref()
            .ok()
            .and_then(|reach| host::repository_of(&reach.cli, &place.dir, &reach.settings).map(|remote| settings::merge_method(&reach.settings, &format!("{}/{}", remote.host, remote.slug()))))
            .unwrap_or_else(|| "squash".into());
        Ok(links
            .into_iter()
            .map(|(kind, number)| {
                let watching = kind == "pr" && watched.iter().any(|state| state.session == id && state.number == number);
                let mut link = ForgeLink {
                    kind: kind.clone(),
                    number,
                    title: String::new(),
                    state: String::new(),
                    url: String::new(),
                    checks: String::new(),
                    watching,
                    error: String::new(),
                    provider: provider.clone(),
                    assignees: Vec::new(),
                    comments: 0,
                    author: String::new(),
                    picture: String::new(),
                    updated: String::new(),
                    pull: None,
                };
                if kind == "issue"
                    && let Some(entry) = issue_links::saved(&meta, number)
                {
                    link.title = entry["title"].as_str().unwrap_or_default().into();
                    if let Ok(reach) = &host
                        && !issue_links::matches_remote(entry, &reach.repo)
                    {
                        link.error = "This issue belongs to a different remote. Restore the original remote or unlink the issue.".into();
                        return link;
                    }
                }
                let read = host.as_ref().map_err(Clone::clone).and_then(|reach| {
                    let kind = if kind == "pr" { ForgeKind::PullRequests } else { ForgeKind::Issues };
                    reach.link(&place.dir, kind, number).map(|item| (reach, item))
                });
                match read {
                    Ok((reach, item)) => {
                        let text = |value: &Value| value.as_str().unwrap_or("").to_string();
                        (link.title, link.state, link.url) = (text(&item["title"]), text(&item["state"]), text(&item["url"]));
                        link.url = Some(link.url).filter(|url| forge::is_web(url)).unwrap_or_default();
                        (link.author, link.picture, link.updated) = (text(&item["author"]["login"]), people::picture(reach, &item["author"]), text(&item["updatedAt"]));
                        if kind == "pr" {
                            link.checks = pr::checks_word(&item);
                            link.pull = Some(linked_pull(reach, &item, &method));
                        } else {
                            link.assignees = item["assignees"].as_array().into_iter().flatten().map(|user| text(&user["login"])).filter(|login| !login.is_empty()).collect();
                            link.comments = item["comments"].as_array().map_or(0, Vec::len) as u32;
                        }
                    }
                    Err(error) => link.error = format!("The link is kept, but its status cannot be read: {error}"),
                }
                link
            })
            .collect())
    })
    .await
}

#[tauri::command]
pub async fn forge_github_app(action: String) -> Result<Value, String> {
    blocking(move || github_app::update(&action)).await
}

#[tauri::command]
pub async fn forge_hosts(store: State<'_, Mutex<Store>>, rescan: bool) -> Result<ForgeHostsView, String> {
    static LAST: Mutex<Option<ForgeHostsView>> = Mutex::new(None);
    if !rescan && let Some(last) = LAST.lock().unwrap().clone() {
        return Ok(last);
    }
    if rescan {
        people::forget();
    }
    let root = store.lock().unwrap().root.clone();
    blocking(move || {
        let scanned = host::scan(&Cli::default(), &std::env::temp_dir(), &settings::load(&root)?);
        *LAST.lock().unwrap() = Some(scanned.clone());
        Ok(scanned)
    })
    .await
}

#[tauri::command]
pub fn forge_settings(store: State<Mutex<Store>>) -> Result<ForgeSettings, String> {
    settings::load(&store.lock().unwrap().root)
}

#[tauri::command]
pub fn forge_settings_save(store: State<Mutex<Store>>, settings: ForgeSettings) -> Result<ForgeSettings, String> {
    let root = store.lock().unwrap().root.clone();
    settings::save(&root, &settings)?;
    settings::load(&root)
}

#[tauri::command]
pub async fn forge_repo(store: State<'_, Mutex<Store>>, scope: ForgeScope) -> Result<ForgeRepo, String> {
    let place = place(&store, &scope)?;
    blocking(move || Ok(host::repo(&Cli::default(), &place.dir, &settings::load(&place.root)?))).await
}

/// The picture at `url`, one a row or an item of this repository named, as a data URL: the page may load none from the
/// network itself.
#[tauri::command]
pub async fn forge_picture(store: State<'_, Mutex<Store>>, scope: ForgeScope, url: String) -> Result<String, String> {
    let place = place(&store, &scope)?;
    blocking(move || picture_of(&Cli::default(), &place, &url)).await
}

fn picture_of(cli: &Cli, place: &Place, url: &str) -> Result<String, String> {
    let settings = settings::load(&place.root)?;
    let remote = host::remote_of(cli, &place.dir).ok_or("This folder has no Git remote.")?;
    if settings.hosts.iter().any(|host| host.disabled && host.host.eq_ignore_ascii_case(&remote.host)) {
        return Err(format!("{} is turned off in Settings → Source control & issues.", remote.host));
    }
    let provider = host::provider_of(&remote.host, &settings).ok_or("Agent does not know this repository's host.")?;
    people::fetch(cli, provider, &remote, url)
}

#[tauri::command]
pub async fn forge_git_status(store: State<'_, Mutex<Store>>, scope: ForgeScope) -> Result<ForgeGitStatus, String> {
    let place = place(&store, &scope)?;
    blocking(move || Ok(git::status(&Cli::default(), &place.dir, &settings::load(&place.root)?))).await
}

/// Notes that session `id` pushed `branch` from `dir`, which is how a later watch knows whose pull request it is.
fn record_push(app: &crate::shell::AppHandle, id: &str, dir: &Path, branch: &str) {
    let Some(remote) = host::remote_of(&Cli::default(), dir) else { return };
    let repo = format!("{}/{}", remote.host, remote.slug()).to_lowercase();
    let state = app.state::<Mutex<Store>>();
    let mut store = state.lock().unwrap();
    let Some(mut meta) = store.session(id) else { return };
    if branch.is_empty() || watch::revoked(&meta, &dir.to_string_lossy()).is_some() {
        return;
    }
    let last = store.sessions().iter().map(|session| session.pushed).max().unwrap_or_default();
    meta.pushed = watch::now_ms().max(last.saturating_add(1));
    meta.pushed_ref = Some((repo, branch.to_string()));
    if let Err(error) = store.save_session(meta) {
        eprintln!("ade: could not record pull request ownership: {error}");
    }
}

#[tauri::command]
pub async fn forge_git(app: crate::shell::AppHandle, store: State<'_, Mutex<Store>>, scope: ForgeScope, action: ForgeGitAction, confirm: Option<String>) -> Result<ForgeOutcome, String> {
    let place = place(&store, &scope)?;
    let opens = matches!(action, ForgeGitAction::CreatePr { .. });
    let target = scope.clone();
    let desktop = app.clone();
    let outcome = blocking(move || {
        let cli = Cli::default();
        let on_push = |branch: &str| {
            if let ForgeScope::Session(id) = &target {
                record_push(&desktop, id, &place.dir, branch);
            }
        };
        git::act_for_session(&cli, &place.dir, &settings::load(&place.root)?, action, confirm.as_deref(), &on_push)
    })
    .await?;
    // A pull request opened from a session is linked to it, as one opened with `gh pr create` in its terminal is.
    if let (true, ForgeScope::Session(id), Some(number)) = (opens && outcome.done, &scope, outcome.url.rsplit('/').next().and_then(|tail| tail.parse::<u64>().ok())) {
        _ = link(&mut app.state::<Mutex<Store>>().lock().unwrap(), id, ForgeKind::PullRequests, number);
    }
    Ok(outcome)
}

#[tauri::command]
pub fn forge_git_cancel(store: State<Mutex<Store>>, scope: ForgeScope) -> Result<bool, String> {
    Ok(git::cancel(&place(&store, &scope)?.dir))
}

/// A side turn of session `id`'s agent writes the commit message for `paths` (every change when empty) or the pull
/// request's title and body, in the style Settings ask for.
#[tauri::command]
pub async fn forge_write(store: State<'_, Mutex<Store>>, id: String, kind: ForgeWriteKind, paths: Vec<String>) -> Result<ForgeDraft, String> {
    let (meta, agent, root, generator) = {
        let store = store.lock().unwrap();
        let meta = store.session(&id).ok_or_else(|| format!("no thread {id}"))?;
        let agent = crate::ipc::launch_of(&store, &meta);
        let generator = if meta.private || meta.remote_host().is_some() { None } else { text::selected(&store, "vcs") };
        if generator.is_none()
            && agent.1.antigravity_auth.is_some()
            && (!agent.1.mcp_servers.is_empty() || !agent.1.mcp_templates.is_empty() || crate::providers::antigravity_auth::context::configured())
        {
            return Err("Antigravity has global MCP servers. Choose another agent to write a commit or pull request.".into());
        }
        (meta, agent, store.root.clone(), generator)
    };
    let dir = PathBuf::from(&meta.cwd);
    let (ask, model) = blocking(move || {
        let (cli, settings) = (Cli::default(), settings::load(&root)?);
        let brief = git::writing_brief(&settings, git::template(&dir).as_deref().filter(|_| matches!(kind, ForgeWriteKind::PullRequest)));
        let changes = match kind {
            ForgeWriteKind::Commit => {
                let mut args = vec!["--literal-pathspecs", "diff", "--no-ext-diff", "--no-textconv", "HEAD", "--"];
                args.extend(paths.iter().map(String::as_str));
                let diff = run::git(&cli, &dir, &args).or_else(|_| {
                    let mut status = vec!["--literal-pathspecs", "status", "--short", "--"];
                    status.extend(paths.iter().map(String::as_str));
                    run::git(&cli, &dir, &status)
                })?;
                let untracked: Vec<String> =
                    git::changed(&cli, &dir).into_iter().filter(|file| file.status == "??" && (paths.is_empty() || paths.contains(&file.path))).map(|file| file.path).collect();
                format!("{diff}\n\nNew files: {}", untracked.join(", "))
            }
            ForgeWriteKind::PullRequest => {
                let base = git::default_branch(&cli, &dir);
                let range = format!("{}...HEAD", if base.is_empty() { "HEAD~1" } else { &base });
                format!("{}\n\n{}", run::git(&cli, &dir, &["log", "--format=%s%n%b", &range]).unwrap_or_default(), run::git(&cli, &dir, &["diff", &range]).unwrap_or_default())
            }
        };
        let changes: String = changes.chars().take(64_000).collect();
        let what = match kind {
            ForgeWriteKind::Commit => "a commit message for these changes: the summary on the first line, then a blank line and a body only when the change needs one",
            ForgeWriteKind::PullRequest => "a pull request for these commits: the title on the first line, then the body",
        };
        Ok((format!("Write {what}. Reply with only that text.\n{brief}\n\n{changes}"), settings.writer_model))
    })
    .await?;
    let reply = if let Some(g) = generator { text::generate(g, ask).await } else { side_turn(&agent, &meta.cwd, ask, &model).await }
        .map_err(|error| format!("Agent could not write it: {error} Write the text yourself, or try again."))?;
    let (title, body) = ade_core::workspace::pr_text(&reply)?;
    Ok(ForgeDraft { title, body })
}

pub(crate) async fn side_turn(agent: &(Vec<String>, ade_core::agents::Launch), cwd: &str, ask: String, model: &str) -> Result<String, String> {
    let (ended, deadline) = async_channel::bounded::<()>(1);
    std::thread::spawn(move || {
        std::thread::sleep(ade_core::agents::SIDE_TURN_LIMIT);
        drop(ended);
    });
    ade_core::agents::side_turn_with_model(agent, cwd, ask, model, async move { _ = deadline.recv().await }).await
}

#[tauri::command]
pub async fn forge_ci(store: State<'_, Mutex<Store>>, scope: ForgeScope, number: u64, action: ForgeCiAction) -> Result<String, String> {
    let place = place(&store, &scope)?;
    blocking(move || pr::ci(&place.reach().map_err(Blocked::message)?, &place.dir, number, action)).await
}

#[tauri::command]
pub async fn forge_stack(store: State<'_, Mutex<Store>>, scope: ForgeScope, number: u64, action: ForgeStackAction, confirm: Option<String>) -> Result<ForgeStackOutcome, String> {
    let place = place(&store, &scope)?;
    blocking(move || {
        let (cli, provider, settings) = place.host()?;
        if provider != Provider::Github {
            return Err(format!("Stacks are a GitHub feature; {} has none in Agent.", provider.label()));
        }
        let repo = host::remote_of(&cli, &place.dir).map(|remote| format!("{}/{}", remote.host, remote.slug())).unwrap_or_default();
        stack::run(&cli, &place.dir, number, action, &settings::merge_method(&settings, &repo), confirm.as_deref())
    })
    .await
}

#[tauri::command]
pub async fn forge_issue_templates(store: State<'_, Mutex<Store>>, scope: ForgeScope) -> Result<Vec<ForgeIssueTemplate>, String> {
    let place = place(&store, &scope)?;
    blocking(move || {
        let root = run::git_ok(&Cli::default(), &place.dir, &["rev-parse", "--show-toplevel"]).map(PathBuf::from).unwrap_or(place.dir);
        Ok(pr::issue_templates(&root))
    })
    .await
}

#[tauri::command]
pub async fn forge_issue_create(store: State<'_, Mutex<Store>>, scope: ForgeScope, input: ForgeIssueInput) -> Result<ForgeOutcome, String> {
    let place = place(&store, &scope)?;
    blocking(move || place.reach().map_err(Blocked::message)?.create_issue(&place.dir, &input)).await
}

/// Starts or stops session `id`'s watch of pull request `number`. The watch's own thread in Rust reads the pull request
/// and wakes the session (`watch.rs`); the page only hears a `forge-watch` event for each change and refreshes.
#[tauri::command]
pub async fn forge_watch(app: crate::shell::AppHandle, store: State<'_, Mutex<Store>>, id: String, number: u64, on: bool) -> Result<ForgeWatchState, String> {
    if !on {
        // Stopping needs no session: the one a watch was made for may be gone.
        let root = store.lock().unwrap().root.clone();
        return blocking(move || watch::stop(&root, &id, number).map(|_| ForgeWatchState { session: id, number, watching: false, status: "Stopped.".to_string() })).await;
    }
    let place = place(&store, &ForgeScope::Session(id.clone()))?;
    blocking(move || watch::start(app, place, &id, number, None)).await
}

/// The watches running now. The saved ones come back once per run, at start (`resume`, called from `setup`); this call
/// does the same for an app that did not make it, and does nothing the second time.
#[tauri::command]
pub async fn forge_watches(app: crate::shell::AppHandle, store: State<'_, Mutex<Store>>) -> Result<Vec<ForgeWatchState>, String> {
    watch::resume(&app);
    let root = store.lock().unwrap().root.clone();
    Ok(watch::states(&root))
}

#[tauri::command]
pub async fn forge_tracker(store: State<'_, Mutex<Store>>, request: ForgeTrackerRequest) -> Result<Value, String> {
    let root = store.lock().unwrap().root.clone();
    blocking(move || tracker::call(&Cli::default(), &settings::load(&root)?, request)).await
}

#[tauri::command]
pub async fn forge_guide(store: State<'_, Mutex<Store>>, id: String, number: u64, head: Option<String>) -> Result<Vec<Stop>, String> {
    guide(place(&store, &ForgeScope::Session(id))?, number, head).await
}

#[tauri::command]
pub async fn forge_project_guide(store: State<'_, Mutex<Store>>, project: String, number: u64, head: Option<String>) -> Result<Vec<Stop>, String> {
    guide(place(&store, &ForgeScope::Project(project))?, number, head).await
}

/// Review an immutable copy of the exact host revision. Never start the session's general-purpose adapter here.
async fn guide(place: Place, number: u64, head: Option<String>) -> Result<Vec<Stop>, String> {
    blocking(move || {
        let written = guide::write(&place, number, head.as_deref());
        // The session's agent reads the guide the page wrote.
        if let (Ok(stops), Some(head), Ok(reach)) = (&written, &head, place.reach()) {
            agent::keep_guide(&place, &reach.repo, number, head, Ok(stops.clone()));
        }
        written
    })
    .await
}

/// What an agent started in `cwd` gets added to its environment: the chosen `gh` login's token as `GH_TOKEN`.
pub fn agent_env(store_root: &Path, cwd: &Path) -> Vec<(String, String)> {
    settings::load(store_root).map(|settings| host::agent_env(&Cli::default(), cwd, &settings)).unwrap_or_default()
}

/// Whether a pull request watch still wakes `session`: one that runs, or one the start of the app has yet to bring back.
pub fn watching(store_root: &Path, session: &str) -> bool {
    watch::states(store_root).iter().any(|state| state.session == session && state.watching) || watch::kept(store_root, session)
}

/// Stops the watches of a session that was stopped, settled or archived, and says which they were.
pub fn stop_watches(store_root: &Path, session: &str) -> Vec<(u64, String)> {
    watch::stop_session(store_root, session)
}

/// What the next prompt of a stopped session tells its agent about the watches that went with the Stop.
pub(crate) fn stopped_note(watches: &[(u64, String)]) -> String {
    let list: Vec<String> = watches.iter().map(|(number, repo)| format!("- #{number} ({})", watch::tidy(repo, 200))).collect();
    format!("Stop on this thread also stopped watching these pull requests. Agent will not wake you on their changes unless you call watch_pull_request again:\n{}", list.join("\n"))
}

fn review_word(item: &Value) -> &'static str {
    match item["reviewDecision"].as_str().unwrap_or("") {
        "APPROVED" => "Approved",
        "CHANGES_REQUESTED" => "Changes",
        "REVIEW_REQUIRED" => "Review",
        _ => "No review",
    }
}

fn conflicting(item: &Value) -> bool {
    item["mergeable"] == "CONFLICTING" || item["mergeStateStatus"] == "DIRTY"
}

fn checks_of(reach: &Reach, item: &Value) -> Vec<ForgeCheck> {
    item["statusCheckRollup"].as_array().into_iter().flatten().map(|each| check(reach, each)).collect()
}

fn row(item: &Value, listed: &[Value], kind: ForgeKind, reach: &Reach, known: &people::Known) -> ForgeRow {
    let number = item["number"].as_u64().unwrap_or(0);
    let group = match kind {
        ForgeKind::Issues => "",
        ForgeKind::PullRequests if item["state"] == "MERGED" => "Merged",
        ForgeKind::PullRequests if item["state"] == "CLOSED" => "Closed",
        ForgeKind::PullRequests if item["isDraft"] == true => "Draft",
        ForgeKind::PullRequests => match item["reviewDecision"].as_str().unwrap_or("") {
            "CHANGES_REQUESTED" => "Changes requested",
            "APPROVED" => "Approved",
            _ => "Waiting for review",
        },
    };
    let text = |value: &Value| value.as_str().unwrap_or("").to_string();
    let author = &item["author"];
    let name = ["name", "full_name"].iter().find_map(|field| author[*field].as_str().filter(|name| !name.trim().is_empty())).unwrap_or_default();
    let labels = || item["labels"].as_array().into_iter().flatten();
    let assignees = || item["assignees"].as_array().into_iter().flatten().filter(|user| user["login"].as_str().is_some_and(|login| !login.is_empty()));
    ForgeRow {
        number,
        title: text(&item["title"]),
        author: text(&author["login"]),
        group: group.to_string(),
        checks: pr::checks_word(item),
        review: review_word(item).to_string(),
        ready: forge::blocked_reason(item).is_none(),
        additions: item["additions"].as_u64().unwrap_or(0),
        deletions: item["deletions"].as_u64().unwrap_or(0),
        stack: forge::stack(listed, number),
        base: text(&item["baseRefName"]),
        labels: labels().map(|label| text(&label["name"])).collect(),
        state: Some(text(&item["state"])).filter(|state| !state.is_empty()).unwrap_or_else(|| "OPEN".to_string()),
        url: Some(text(&item["url"])).filter(|url| forge::is_web(url)).unwrap_or_default(),
        updated: text(&item["updatedAt"]),
        head: text(&item["headRefName"]),
        draft: item["isDraft"] == true,
        assignees: assignees().map(|user| text(&user["login"])).collect(),
        author_name: if author["login"] == name { String::new() } else { name.to_string() },
        picture: people::picture(reach, author),
        assignee_pictures: assignees().map(|user| people::picture(reach, user)).collect(),
        label_colors: labels().map(people::label_color).collect(),
        created: text(&item["createdAt"]),
        conflicting: item["state"] != "MERGED" && item["state"] != "CLOSED" && conflicting(item),
        review_requested: item["state"] == "OPEN" && people::asks_review_of(item, &known.login),
        comments: item["commentCount"].as_u64().unwrap_or(0) as u32,
        private: known.private,
        viewer: known.login.clone(),
        check_list: checks_of(reach, item),
    }
}

fn check(reach: &Reach, check: &Value) -> ForgeCheck {
    let outcome = match forge::outcome(check) {
        Outcome::Passed => "passed",
        Outcome::Failed => "failed",
        Outcome::Running => "running",
    };
    let url = forge::check_url(check).to_string();
    ForgeCheck { name: forge::check_name(check).to_string(), outcome: outcome.to_string(), actions: ci::Run::of(reach, check).is_some(), url }
}

fn link_kind(kind: ForgeKind) -> &'static str {
    match kind {
        ForgeKind::PullRequests => "pr",
        ForgeKind::Issues => "issue",
    }
}

/// A folder a command may work in, and the store root its settings are under.
#[derive(Clone)]
struct Place {
    dir: PathBuf,
    root: PathBuf,
}

/// What a command needs to reach the folder's host.
struct Reach {
    cli: Cli,
    provider: Provider,
    settings: ForgeSettings,
    /// `host/owner/name` of the folder's remote in lower case; empty when it has none Agent can read.
    repo: String,
}

/// Why a folder's host cannot be reached.
enum Blocked {
    /// The user turned the host off in Settings: a choice, not a failure.
    Off(String),
    Failed(String),
}

impl Blocked {
    fn message(self) -> String {
        match self {
            Blocked::Off(why) | Blocked::Failed(why) => why,
        }
    }
}

impl Reach {
    fn list(&self, dir: &Path, kind: ForgeKind, query: &ForgeQuery) -> Result<Vec<Value>, String> {
        match self.provider {
            Provider::Forgejo => forgejo::list(self, dir, kind, query),
            Provider::Bitbucket => bitbucket::list(self, kind, query),
            Provider::BitbucketDataCenter => bitbucket_data_center::list(self, kind, query),
            Provider::AzureDevops if kind == ForgeKind::Issues => azure_boards::list(self, dir, query),
            Provider::AzureDevops => azure::list(self, dir, query),
            provider => pr::list(&self.cli, dir, provider, kind, query),
        }
    }

    /// The pull request or issue with everything the page shows, and its unified diff.
    fn read(&self, dir: &Path, kind: ForgeKind, number: u64) -> Result<(Value, String), String> {
        match self.provider {
            Provider::Forgejo => forgejo::page(self, dir, kind, number),
            Provider::Bitbucket => bitbucket::read(self, kind, number),
            Provider::BitbucketDataCenter => bitbucket_data_center::read(self, kind, number),
            Provider::AzureDevops if kind == ForgeKind::Issues => azure_boards::read(self, dir, number).map(|item| (item, String::new())),
            Provider::AzureDevops => azure::read(self, dir, number),
            provider => pr::read(&self.cli, dir, provider, kind, number),
        }
    }

    /// Its title, state, page and, where the host gives them at once, its checks.
    fn one(&self, dir: &Path, kind: ForgeKind, number: u64) -> Result<Value, String> {
        match self.provider {
            Provider::Forgejo => forgejo::item(self, dir, kind, number),
            Provider::Bitbucket => bitbucket::one(self, kind, number),
            Provider::BitbucketDataCenter => bitbucket_data_center::one(self, kind, number),
            Provider::AzureDevops if kind == ForgeKind::Issues => azure_boards::one(self, dir, number),
            Provider::AzureDevops => azure::one(&self.cli, dir, number),
            provider => pr::list_one(&self.cli, dir, provider, kind, number),
        }
    }

    /// Whoever is signed in, as this host's `list` takes an author or a reviewer.
    fn me(&self, dir: &Path) -> Result<String, String> {
        let name = match self.provider {
            Provider::Gitlab => self.cli.json(Program::Glab, dir, &["api", "user"])?["username"].as_str().unwrap_or("").to_string(),
            Provider::Forgejo => forgejo::get(self, dir, "user")?["login"].as_str().unwrap_or("").to_string(),
            Provider::Bitbucket => bitbucket::me(self)?,
            Provider::BitbucketDataCenter => bitbucket_data_center::me(self)?,
            Provider::AzureDevops => "me".into(),
            _ => "@me".into(),
        };
        if name.trim().is_empty() { Err(format!("{} did not say who is signed in.", self.provider.label())) } else { Ok(name) }
    }

    /// `one` with what the thread details card adds.
    fn link(&self, dir: &Path, kind: ForgeKind, number: u64) -> Result<Value, String> {
        if self.provider == Provider::Github { pr::link_item(&self.cli, dir, self.provider, kind, number) } else { self.one(dir, kind, number) }
    }

    /// The pull request with its head now; refused when that is not `seen`, the one that was read.
    fn same_head(&self, dir: &Path, number: u64, seen: &str, what: &str) -> Result<Value, String> {
        match self.provider {
            Provider::Forgejo => forgejo::now(self, dir, number).and_then(|now| pr::unmoved(now, number, seen, what)),
            Provider::Bitbucket => bitbucket::one(self, ForgeKind::PullRequests, number).and_then(|now| pr::unmoved(now, number, seen, what)),
            Provider::BitbucketDataCenter => bitbucket_data_center::one(self, ForgeKind::PullRequests, number).and_then(|now| pr::unmoved(now, number, seen, what)),
            Provider::AzureDevops => azure::same_head(&self.cli, dir, number, seen, what),
            provider => pr::same_head(&self.cli, dir, provider, number, seen, what),
        }
    }

    fn act(&self, dir: &Path, kind: ForgeKind, number: u64, action: ForgeAction, confirm: Option<&str>) -> Result<ForgeOutcome, String> {
        pr::offered(self.provider, kind, &action)?;
        match self.provider {
            Provider::Forgejo if kind == ForgeKind::Issues => forgejo::edit_issue(self, dir, number, action, confirm),
            Provider::Forgejo => forgejo::act(self, dir, number, action, confirm),
            Provider::Bitbucket => bitbucket::act(self, dir, number, action, confirm),
            Provider::BitbucketDataCenter => bitbucket_data_center::act(self, dir, number, action, confirm),
            Provider::AzureDevops if kind == ForgeKind::Issues => azure_boards::act(self, dir, number, action, confirm),
            Provider::AzureDevops => azure::act(&self.cli, dir, number, action, confirm),
            provider => pr::act(pr::Site { cli: &self.cli, dir, provider, settings: &self.settings }, kind, number, action, confirm),
        }
    }
}

impl Reach {
    fn create_issue(&self, dir: &Path, input: &ForgeIssueInput) -> Result<ForgeOutcome, String> {
        match self.provider {
            Provider::Forgejo => forgejo::create_issue(self, dir, input),
            Provider::AzureDevops => azure_boards::create(self, dir, input),
            provider => pr::issue_create(&self.cli, dir, provider, input),
        }
    }
}

impl Place {
    /// The tool set up for this folder's host, the host, the settings and the repository's name. A folder with no
    /// remote, or on a host Agent does not know, is asked of `gh`, which knows the hosts it is signed in to.
    fn reach(&self) -> Result<Reach, Blocked> {
        let settings = settings::load(&self.root).map_err(Blocked::Failed)?;
        let cli = Cli::default();
        let remote = host::repository_of(&cli, &self.dir, &settings);
        if let Some(remote) = &remote
            && settings.hosts.iter().any(|host| host.disabled && host.host.eq_ignore_ascii_case(&remote.host))
        {
            return Err(Blocked::Off(format!("{} is turned off in Settings → Source control & issues.", remote.host)));
        }
        let repo = remote.as_ref().map(|remote| format!("{}/{}", remote.host, remote.slug()).to_lowercase()).unwrap_or_default();
        let provider = remote.and_then(|remote| host::provider_of(&remote.host, &settings)).unwrap_or(Provider::Github);
        let cli = host::cli_for(&cli, &self.dir, &settings).map_err(Blocked::Failed)?;
        Ok(Reach { cli, provider, settings, repo })
    }

    /// The tool, the host and the settings, for a command that works on what the host shows now.
    fn host(&self) -> Result<(Cli, Provider, ForgeSettings), String> {
        self.reach().map(|reach| (reach.cli, reach.provider, reach.settings)).map_err(Blocked::message)
    }
}

fn place(store: &State<'_, Mutex<Store>>, scope: &ForgeScope) -> Result<Place, String> {
    place_of(&store.lock().unwrap(), scope)
}

/// Only projects already admitted by the same scope check as the Forge panel.
/// Resolve the host outside the store lock. Never take a URL or command from a script.
pub(crate) fn watched_items(store: &State<'_, Mutex<Store>>, trigger: &Trigger) -> Result<Vec<Value>, String> {
    let (project, kind, state, search) = match trigger {
        Trigger::Opened { project, pull_requests: false, query, .. } => (project, ForgeKind::Issues, "open", query),
        Trigger::Opened { project, query, .. } => (project, ForgeKind::PullRequests, "open", query),
        Trigger::PullRequest { project, query, on: PullRequestEvent::Merged, .. } => (project, ForgeKind::PullRequests, "merged", query),
        Trigger::PullRequest { project, query, on: PullRequestEvent::Closed, .. } => (project, ForgeKind::PullRequests, "closed", query),
        Trigger::PullRequest { project, query, .. } => (project, ForgeKind::PullRequests, "open", query),
        _ => return Ok(Vec::new()),
    };
    let place = place(store, &ForgeScope::Project(project.to_owned()))?;
    let reach = place.reach().map_err(Blocked::message)?;
    let provider = reach.provider;
    if matches!(trigger, Trigger::PullRequest { on: PullRequestEvent::ChecksFailed | PullRequestEvent::ChecksPassed, .. }) && provider != Provider::Github {
        return Err(format!("Agent can wait for checks only on GitHub, not on {}.", provider.label()));
    }
    // GitHub lists the newest first, so an old pull request that was merged now would be past the limit.
    let (search, limit) = if state != "open" && provider == Provider::Github { (format!("{search} sort:updated-desc"), 100) } else { (search.clone(), 500) };
    let mut items = reach.list(&place.dir, kind, &ForgeQuery { state: state.into(), search, limit, ..Default::default() })?;
    for item in &mut items {
        if item.is_object() {
            item["host"] = Value::String(provider.id().into());
        }
    }
    Ok(items)
}

/// An issue or pull request tool of a session's agent, on the repository of a workflow's project.
pub(crate) fn workflow_tool(store: &State<'_, Mutex<Store>>, project: &str, tool: &str, mut input: Value) -> Result<Value, String> {
    let desk = agent::desk_at(place(store, &ForgeScope::Project(project.to_owned()))?)?;
    if tool.ends_with("_issue") || matches!(tool, "list_issues" | "set_issue_state") {
        let meta = SessionMeta { cwd: project.into(), project: project.into(), ..SessionMeta::default() };
        return desk.issues(&meta, tool, input);
    }
    // The pull request tools take a number. The URL is checked to be of this repository.
    if let Some(url) = input.as_object_mut().and_then(|fields| fields.remove("url")) {
        let url = url.as_str().ok_or("Pass the pull request's url.")?.to_string();
        input["number"] = json!(WatchTarget { url: Some(url), ..WatchTarget::default() }.resolve("", &desk.reach)?.0);
    } else if tool != "pull_request_list" {
        return Err("Pass the pull request's url.".into());
    }
    desk.call(tool, input)
}

fn place_of(store: &Store, scope: &ForgeScope) -> Result<Place, String> {
    let dir = match scope {
        ForgeScope::Session(id) => PathBuf::from(store.session(id).ok_or_else(|| format!("no thread {id}"))?.cwd),
        ForgeScope::Project(path) => {
            let known = store.project(path).is_some() || store.sessions().iter().any(|session| session.cwd == *path || session.project() == path);
            if !known {
                return Err(format!("{path} is not a project or a thread's folder of this app."));
            }
            PathBuf::from(path)
        }
    };
    Ok(Place { dir, root: store.root.clone() })
}

/// Work from the exact commit shown in a PR, even when a fork reuses a local branch name.
/// Fetching the object must not switch the user's checkout or update its tracking refs.
pub(crate) async fn prepare_pr_head(store: &State<'_, Mutex<Store>>, project: &str, head: String, branch: String) -> Result<String, String> {
    let dir = place(store, &ForgeScope::Project(project.to_owned()))?.dir;
    blocking(move || ensure_pr_head(&dir, &head, &branch).map_err(|error| format!("{error} No worktree was created."))).await
}

/// The whole hash of `head`, with its commit in the repository. Bitbucket names a commit by its first 12 characters,
/// which no host can be asked for, so such a commit is fetched with its `branch`.
fn ensure_pr_head(dir: &Path, head: &str, branch: &str) -> Result<String, String> {
    let cli = Cli::default();
    let wanted = head.to_ascii_lowercase();
    let full = matches!(wanted.len(), 40 | 64);
    let from = if full { wanted.clone() } else { format!("refs/heads/{branch}") };
    let short = || (7..40).contains(&wanted.len()) && run::git_ok(&cli, dir, &["check-ref-format", &from]).is_some();
    if !wanted.bytes().all(|byte| byte.is_ascii_hexdigit()) || !(full || short()) {
        return Err("The host did not report a full pull request commit. Reload the pull request.".into());
    }
    let revision = format!("{wanted}^{{commit}}");
    // A branch or a tag of that name comes before a shortened commit, so what Git found is compared.
    let find = || run::git_ok(&cli, dir, &["rev-parse", "--verify", "--quiet", "--end-of-options", &revision]).filter(|found| found.starts_with(&wanted));
    if let Some(found) = find() {
        return Ok(found);
    }
    cli.text(Program::Git, dir, &["fetch", "--no-tags", "--no-write-fetch-head", "--no-recurse-submodules", "--refmap=", "origin", &from], run::TRANSFER)
        .map_err(|error| format!("Could not fetch the pull request commit. {error}"))?;
    find().ok_or_else(|| "The pull request commit is unavailable. Reload the pull request.".into())
}

/// The hosts' tools wait on the network, so off the async runtime's threads.
async fn blocking<T: Send + 'static>(work: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    crate::shell::task::spawn_blocking(work).await.map_err(|error| error.to_string())?
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct WatchTarget {
    thread_id: Option<String>,
    repository: Option<String>,
    host: Option<String>,
    url: Option<String>,
    number: Option<u64>,
}

impl WatchTarget {
    fn resolve(&self, id: &str, reach: &Reach) -> Result<(u64, String), String> {
        let (repo, provider) = (&reach.repo, reach.provider);
        let (host, slug) = repo.split_once('/').ok_or("This folder has no repository remote.")?;
        let prefix = match provider {
            Provider::Github => format!("https://{repo}/pull/"),
            Provider::Gitlab => format!("https://{repo}/-/merge_requests/"),
            Provider::Forgejo => format!("https://{repo}/pulls/"),
            Provider::Bitbucket => format!("https://{repo}/pull-requests/"),
            Provider::BitbucketDataCenter => format!("{}/pull-requests/", bitbucket_data_center::page(&reach.settings, repo)?),
            Provider::AzureDevops => azure::Site::of(repo)?.pulls(),
            _ => return Err(format!("Agent cannot name a pull request on {} yet.", provider.label())),
        };
        let mismatch = "Use a pull request from this thread's repository.";
        if self.thread_id.as_deref().is_some_and(|s| s != id)
            || self.host.as_deref().is_some_and(|s| !s.eq_ignore_ascii_case(host))
            || self.repository.as_deref().is_some_and(|s| !s.eq_ignore_ascii_case(slug))
        {
            return Err(mismatch.into());
        }
        let number = if let Some(url) = &self.url {
            let lower = url.trim().trim_end_matches('/').to_ascii_lowercase();
            let rest = lower.strip_prefix(&prefix.to_ascii_lowercase()).ok_or(mismatch)?;
            // Bitbucket Data Center's own links name the tab of the page too.
            let rest = if provider == Provider::BitbucketDataCenter { rest.split('/').next().unwrap_or(rest) } else { rest };
            let parsed = rest.parse::<u64>().map_err(|_| mismatch)?;
            if self.number.is_some_and(|n| n != parsed) {
                return Err(mismatch.into());
            }
            parsed
        } else {
            self.number.unwrap_or_default()
        };
        if number == 0 {
            return Err("Provide a positive pull request number or its URL.".into());
        }
        Ok((number, format!("{prefix}{number}")))
    }
}

pub(crate) fn watch_from_agent(app: &crate::shell::AppHandle, meta: &ade_core::store::SessionMeta, input: Value, on: bool) -> Result<Value, String> {
    let target: WatchTarget = serde_json::from_value(input).map_err(|_| "Use a pull request number or URL from this thread.")?;
    let store = app.state::<Mutex<Store>>();
    let id = &meta.id;
    let place = place(&store, &ForgeScope::Session(id.clone()))?;
    if place.dir != Path::new(&meta.cwd) {
        return Err("The thread moved to a different folder.".into());
    }
    let reach = place.reach().map_err(Blocked::message)?;
    let (number, url) = target.resolve(id, &reach)?;
    let was = watch::states(&place.root).iter().any(|entry| entry.session == *id && entry.number == number);
    let mut result = serde_json::json!({"url":url,"number":number,"wasWatching":was,"watching":false});
    if let Some((host, slug)) = reach.repo.split_once('/') {
        result["host"] = Value::from(host);
        result["repository"] = Value::from(slug);
    }
    if on {
        let state = watch::start(app.clone(), place.clone(), id, number, Some(&reach.repo))?;
        result["watching"] = Value::from(state.watching);
        if state.watching {
            if let Err(error) = link(&mut store.lock().unwrap(), id, ForgeKind::PullRequests, number) {
                if !was {
                    watch::stop(&place.root, id, number)?;
                }
                return Err(error);
            }
        } else {
            result["state"] = Value::from(if state.status.contains("merged") { "merged" } else { "closed" });
        }
    } else {
        watch::stop(&place.root, id, number)?;
    }
    Ok(result)
}
