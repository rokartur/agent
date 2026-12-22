//! The pull requests and issues page's commands (#509) and what grew around them (T3-123…131): the hosts and their
//! sign-ins, the commit and pull request settings, Git actions with confirmation, pull request and issue reads and
//! writes through each host's own tool, CI logs and reruns, stacks, linked and watched pull requests, Linear and
//! Jira. Contract: `plans/ade-t3-evidence/forge.md`.

mod confirm;
mod git;
mod host;
mod pr;
mod run;
mod settings;
mod stack;
#[cfg(all(test, unix))]
mod tests;
mod tracker;
mod watch;

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use ade_core::forge::{self, Outcome, Stop};
use ade_core::store::Store;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::State;

#[cfg(test)]
pub use confirm::ForgeConfirm;
pub use confirm::ForgeOutcome;
pub use git::{ForgeGitAction, ForgeGitStatus};
pub use host::{ForgeHostsView, ForgeRepo, Provider};
pub use pr::{ForgeCiAction, ForgeEvent, ForgeIssueInput, ForgeIssueTemplate, ForgeLineComment, ForgeQuery};
use run::{Cli, Program};
pub use settings::ForgeSettings;
pub use stack::{ForgeStackAction, ForgeStackOutcome};
pub use tracker::ForgeTrackerRequest;
#[cfg(test)]
pub use watch::ForgeWatchEvent;
pub use watch::{ForgeWatchState, resume};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum ForgeKind {
    PullRequests,
    Issues,
}

/// The folder a command works in: a session's, or a project the user added. No other path is taken.
#[derive(Clone, Debug, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum ForgeScope {
    Session(String),
    Project(String),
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
    /// `OPEN`, `CLOSED` or `MERGED`.
    pub state: String,
    pub url: String,
    /// When it last changed, as the host wrote it.
    pub updated: String,
    /// The branch a pull request comes from.
    pub head: String,
    pub draft: bool,
}

#[derive(Debug, Serialize, specta::Type)]
pub struct ForgeCheck {
    pub name: String,
    /// `passed`, `failed` or `running`.
    pub outcome: String,
    /// Empty unless a web page.
    pub url: String,
    /// Agent can read its failed log and run it again: it ran on GitHub Actions.
    pub actions: bool,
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
}

/// A write the page asks the host for, on the pull request or issue shown.
#[derive(Debug, Deserialize, specta::Type)]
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
    /// `content` is `+1` (the default), `-1`, `laugh`, `hooray`, `confused`, `heart`, `rocket` or `eyes`.
    React {
        comment: String,
        #[serde(default)]
        content: String,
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
}

/// Commit or pull request text a side turn wrote.
#[derive(Debug, Serialize, specta::Type)]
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
#[derive(Debug, Serialize, specta::Type)]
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
    let (cli, provider, _) = place.host()?;
    let listed = pr::list(&cli, &place.dir, provider, kind, query)?;
    Ok(listed.iter().map(|item| row(item, &listed, kind)).collect())
}

#[tauri::command]
pub async fn forge_item(store: State<'_, Mutex<Store>>, id: String, kind: ForgeKind, number: u64) -> Result<ForgeItem, String> {
    let meta = store.lock().unwrap().session(&id).ok_or_else(|| format!("no session {id}"))?;
    let linked = meta.links.contains(&(link_kind(kind).to_string(), number));
    let place = place(&store, &ForgeScope::Session(id.clone()))?;
    blocking(move || {
        let (cli, provider, settings) = place.host()?;
        let (item, patch) = pr::read(&cli, &place.dir, provider, kind, number)?;
        let checks = item["statusCheckRollup"].as_array().into_iter().flatten().map(check).collect();
        let breakdown = forge::breakdown(&item["files"]).into_iter().map(|(kind, files, added, removed)| ForgePart { kind: kind.to_string(), files: files as u32, added, removed }).collect();
        let blocked = match kind {
            ForgeKind::PullRequests => forge::blocked_reason(&item),
            ForgeKind::Issues => None,
        };
        let text = |value: &Value| value.as_str().unwrap_or("").to_string();
        let repo = host::remote_of(&cli, &place.dir).map(|remote| format!("{}/{}", remote.host, remote.slug())).unwrap_or_default();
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
            can: provider.can().into_iter().map(String::from).collect(),
            timeline: pr::timeline(&item),
            viewed: item["viewed"].as_array().into_iter().flatten().map(text).collect(),
            artifacts: pr::artifacts(&item),
            method: settings::merge_method(&settings, &repo),
            auto_merge: !item["autoMergeRequest"].is_null(),
            watching: watch::states(&place.root).iter().any(|state| state.session == id && state.number == number),
            item,
        })
    })
    .await
}

#[tauri::command]
pub async fn forge_act(store: State<'_, Mutex<Store>>, id: String, kind: ForgeKind, number: u64, action: ForgeAction, confirm: Option<String>) -> Result<ForgeOutcome, String> {
    let place = place(&store, &ForgeScope::Session(id))?;
    blocking(move || {
        let (cli, provider, mut settings) = place.host()?;
        let merged = match &action {
            ForgeAction::Merge { method, .. } => Some(method.clone()),
            _ => None,
        };
        let outcome = pr::act(pr::Site { cli: &cli, dir: &place.dir, provider, settings: &settings }, kind, number, action, confirm.as_deref())?;
        // The method last used in the repository is what its menu starts on next time.
        if let (true, Some(method), Some(remote)) = (outcome.done, merged, host::remote_of(&cli, &place.dir)) {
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

fn link(store: &mut Store, id: &str, kind: ForgeKind, number: u64) -> Result<(), String> {
    let mut meta = store.session(id).ok_or_else(|| format!("no session {id}"))?;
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
    let mut meta = store.session(&id).ok_or_else(|| format!("no session {id}"))?;
    let link = (link_kind(kind).to_string(), number);
    meta.links.retain(|each| *each != link);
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
    let links = store.lock().unwrap().session(&id).ok_or_else(|| format!("no session {id}"))?.links;
    let place = place(&store, &ForgeScope::Session(id.clone()))?;
    blocking(move || {
        let host = place.host();
        let watched = watch::states(&place.root);
        Ok(links
            .into_iter()
            .map(|(kind, number)| {
                let watching = kind == "pr" && watched.iter().any(|state| state.session == id && state.number == number);
                let mut link = ForgeLink { kind: kind.clone(), number, title: String::new(), state: String::new(), url: String::new(), checks: String::new(), watching, error: String::new() };
                let read = host.clone().and_then(|(cli, provider, _)| pr::list_one(&cli, &place.dir, provider, if kind == "pr" { ForgeKind::PullRequests } else { ForgeKind::Issues }, number));
                match read {
                    Ok(item) => {
                        let text = |value: &Value| value.as_str().unwrap_or("").to_string();
                        (link.title, link.state, link.url) = (text(&item["title"]), text(&item["state"]), text(&item["url"]));
                        link.url = Some(link.url).filter(|url| forge::is_web(url)).unwrap_or_default();
                        if kind == "pr" {
                            link.checks = pr::checks_word(&item);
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
pub async fn forge_hosts(store: State<'_, Mutex<Store>>, rescan: bool) -> Result<ForgeHostsView, String> {
    static LAST: Mutex<Option<ForgeHostsView>> = Mutex::new(None);
    if !rescan && let Some(last) = LAST.lock().unwrap().clone() {
        return Ok(last);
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

#[tauri::command]
pub async fn forge_git_status(store: State<'_, Mutex<Store>>, scope: ForgeScope) -> Result<ForgeGitStatus, String> {
    let place = place(&store, &scope)?;
    blocking(move || Ok(git::status(&Cli::default(), &place.dir, &settings::load(&place.root)?))).await
}

#[tauri::command]
pub async fn forge_git(app: tauri::AppHandle, store: State<'_, Mutex<Store>>, scope: ForgeScope, action: ForgeGitAction, confirm: Option<String>) -> Result<ForgeOutcome, String> {
    let place = place(&store, &scope)?;
    let opens = matches!(action, ForgeGitAction::CreatePr { .. });
    let outcome = blocking(move || git::act(&Cli::default(), &place.dir, &settings::load(&place.root)?, action, confirm.as_deref())).await?;
    // A pull request opened from a session is linked to it, as one opened with `gh pr create` in its terminal is.
    if let (true, ForgeScope::Session(id), Some(number)) = (opens && outcome.done, &scope, outcome.url.rsplit('/').next().and_then(|tail| tail.parse::<u64>().ok())) {
        use tauri::Manager;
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
    let (meta, agent, root) = {
        let store = store.lock().unwrap();
        let meta = store.session(&id).ok_or_else(|| format!("no session {id}"))?;
        let agent = crate::ipc::launch_of(&store, &meta);
        (meta, agent, store.root.clone())
    };
    let dir = PathBuf::from(&meta.cwd);
    let ask = blocking(move || {
        let (cli, settings) = (Cli::default(), settings::load(&root)?);
        let brief = git::writing_brief(&settings, git::template(&dir).as_deref().filter(|_| matches!(kind, ForgeWriteKind::PullRequest)));
        let changes = match kind {
            ForgeWriteKind::Commit => {
                let mut args = vec!["diff", "HEAD", "--"];
                args.extend(paths.iter().map(String::as_str));
                let diff = run::git(&cli, &dir, &args).or_else(|_| run::git(&cli, &dir, &["status", "--short"]))?;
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
        Ok(format!("Write {what}. Reply with only that text.\n{brief}\n\n{changes}"))
    })
    .await?;
    let reply = side_turn(&agent, &meta.cwd, ask).await.map_err(|error| format!("Agent could not write it: {error} Write the text yourself, or try again."))?;
    let (title, body) = ade_core::workspace::pr_text(&reply)?;
    Ok(ForgeDraft { title, body })
}

async fn side_turn(agent: &(Vec<String>, ade_core::agents::Launch), cwd: &str, ask: String) -> Result<String, String> {
    let (ended, deadline) = async_channel::bounded::<()>(1);
    std::thread::spawn(move || {
        std::thread::sleep(ade_core::agents::SIDE_TURN_LIMIT);
        drop(ended);
    });
    ade_core::agents::side_turn(agent, cwd, ask, async move { _ = deadline.recv().await }).await
}

#[tauri::command]
pub async fn forge_ci(store: State<'_, Mutex<Store>>, scope: ForgeScope, number: u64, action: ForgeCiAction) -> Result<String, String> {
    let place = place(&store, &scope)?;
    blocking(move || {
        let (cli, provider, _) = place.host()?;
        pr::ci(&cli, &place.dir, provider, number, action)
    })
    .await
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
    blocking(move || {
        let (cli, provider, _) = place.host()?;
        pr::issue_create(&cli, &place.dir, provider, &input)
    })
    .await
}

/// Starts or stops session `id`'s watch of pull request `number`. The watch's own thread in Rust reads the pull request
/// and wakes the session (`watch.rs`); the page only hears a `forge-watch` event for each change and refreshes.
#[tauri::command]
pub async fn forge_watch(app: tauri::AppHandle, store: State<'_, Mutex<Store>>, id: String, number: u64, on: bool) -> Result<ForgeWatchState, String> {
    if !on {
        // Stopping needs no session: the one a watch was made for may be gone.
        let root = store.lock().unwrap().root.clone();
        return blocking(move || watch::stop(&root, &id, number).map(|_| ForgeWatchState { session: id, number, watching: false, status: "Stopped.".to_string() })).await;
    }
    let place = place(&store, &ForgeScope::Session(id.clone()))?;
    blocking(move || watch::start(app, place, &id, number)).await
}

/// The watches running now. The saved ones come back once per run, at start (`resume`, called from `setup`); this call
/// does the same for an app that did not make it, and does nothing the second time.
#[tauri::command]
pub async fn forge_watches(app: tauri::AppHandle, store: State<'_, Mutex<Store>>) -> Result<Vec<ForgeWatchState>, String> {
    watch::resume(&app);
    let root = store.lock().unwrap().root.clone();
    Ok(watch::states(&root))
}

#[tauri::command]
pub async fn forge_tracker(store: State<'_, Mutex<Store>>, request: ForgeTrackerRequest) -> Result<Value, String> {
    let root = store.lock().unwrap().root.clone();
    blocking(move || tracker::call(&Cli::default(), &settings::load(&root)?, request)).await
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
    let place = place(&store, &ForgeScope::Session(id))?;
    let (patch, instructions) = blocking(move || {
        let (cli, provider, settings) = place.host()?;
        let patch = match provider {
            Provider::Gitlab => cli.text(Program::Glab, &place.dir, &["mr", "diff", &number.to_string()], run::READ)?,
            _ => cli.text(Program::Gh, &place.dir, &["pr", "diff", &number.to_string()], run::READ)?,
        };
        Ok((patch, settings.review_guide_instructions))
    })
    .await?;
    let patch: String = patch.chars().take(64_000).collect();
    let instructions = if instructions.trim().is_empty() { String::new() } else { format!(" {}", instructions.trim()) };
    let ask = format!(
        "Write a guided tour of this pull request for a reviewer: 3 to 8 stops in reading order. Reply with only the stops, one a line, as `path:line: what to look at`, where line is a line number in the new version of the file.{instructions}\n\n{patch}"
    );
    let reply = side_turn(&agent, &meta.cwd, ask).await.map_err(|error| format!("No guide: {error}"))?;
    Ok(forge::stops(&reply))
}

/// What an agent started in `cwd` gets added to its environment: the chosen `gh` login's token as `GH_TOKEN`.
pub fn agent_env(store_root: &Path, cwd: &Path) -> Vec<(String, String)> {
    settings::load(store_root).map(|settings| host::agent_env(&Cli::default(), cwd, &settings)).unwrap_or_default()
}

/// The value a `keychain:` or `op://` reference names, for the OpenBot connection.
pub fn secret(reference: &str) -> Result<String, String> {
    settings::secret(&Cli::default(), reference)
}

/// Runs curl on `config`, which it reads from stdin: a secret in it is in no argument list and no file.
pub fn curl(config: &str) -> Result<std::process::Output, String> {
    Cli::default().run(run::Program::Curl, &std::env::temp_dir(), &["--silent", "--show-error", "--max-time", "60", "--config", "-"], Some(config.as_bytes()), run::WRITE)
}

/// Whether a pull request watch still wakes `session`: one that runs, or one the start of the app has yet to bring back.
pub fn watching(store_root: &Path, session: &str) -> bool {
    watch::states(store_root).iter().any(|state| state.session == session && state.watching) || watch::kept(store_root, session)
}

/// Stops the watches of a session that was stopped, settled or archived.
pub fn stop_watches(store_root: &Path, session: &str) {
    watch::stop_session(store_root, session);
}

fn row(item: &Value, listed: &[Value], kind: ForgeKind) -> ForgeRow {
    let number = item["number"].as_u64().unwrap_or(0);
    let review = match item["reviewDecision"].as_str().unwrap_or("") {
        "APPROVED" => "Approved",
        "CHANGES_REQUESTED" => "Changes",
        "REVIEW_REQUIRED" => "Review",
        _ => "No review",
    };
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
    ForgeRow {
        number,
        title: text(&item["title"]),
        author: text(&item["author"]["login"]),
        group: group.to_string(),
        checks: pr::checks_word(item),
        review: review.to_string(),
        ready: forge::blocked_reason(item).is_none(),
        additions: item["additions"].as_u64().unwrap_or(0),
        deletions: item["deletions"].as_u64().unwrap_or(0),
        stack: forge::stack(listed, number),
        base: text(&item["baseRefName"]),
        labels: item["labels"].as_array().into_iter().flatten().map(|label| text(&label["name"])).collect(),
        state: Some(text(&item["state"])).filter(|state| !state.is_empty()).unwrap_or_else(|| "OPEN".to_string()),
        url: Some(text(&item["url"])).filter(|url| forge::is_web(url)).unwrap_or_default(),
        updated: text(&item["updatedAt"]),
        head: text(&item["headRefName"]),
        draft: item["isDraft"] == true,
    }
}

fn check(check: &Value) -> ForgeCheck {
    let outcome = match forge::outcome(check) {
        Outcome::Passed => "passed",
        Outcome::Failed => "failed",
        Outcome::Running => "running",
    };
    let url = forge::check_url(check).to_string();
    ForgeCheck { name: forge::check_name(check).to_string(), outcome: outcome.to_string(), actions: pr::run_of(&url).is_some(), url }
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

impl Place {
    /// The tool set up for this folder's host, the host, the settings and the repository's name. A folder with no
    /// remote, or on a host Agent does not know, is asked of `gh`, which knows the hosts it is signed in to.
    fn reach(&self) -> Result<Reach, Blocked> {
        let settings = settings::load(&self.root).map_err(Blocked::Failed)?;
        let cli = Cli::default();
        let remote = host::remote_of(&cli, &self.dir);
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

fn place_of(store: &Store, scope: &ForgeScope) -> Result<Place, String> {
    let dir = match scope {
        ForgeScope::Session(id) => PathBuf::from(store.session(id).ok_or_else(|| format!("no session {id}"))?.cwd),
        ForgeScope::Project(path) => {
            let known = store.project(path).is_some() || store.sessions().iter().any(|session| session.cwd == *path || session.project() == path);
            if !known {
                return Err(format!("{path} is not a project or a session's folder of this app."));
            }
            PathBuf::from(path)
        }
    };
    Ok(Place { dir, root: store.root.clone() })
}

/// The hosts' tools wait on the network, so off the async runtime's threads.
async fn blocking<T: Send + 'static>(work: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work).await.map_err(|error| error.to_string())?
}
