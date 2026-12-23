//! What ties a watch to the app: the session and the settings that say whether it may go on, the host's tool that reads
//! the pull request, `ipc::send_prompt` that wakes the session, and the restart that brings saved watches back.
//!
//! Nothing here widens what the user agreed to. A wake is a message to the session the user started the watch in; it
//! goes through `send_prompt`, so the permission mode, the policy, the account and the clone check that apply to a
//! message the user types apply to it, and what the host said is cleaned and framed as data (`watch::prompt`). The
//! event the page hears (`forge-watch`) wakes nobody: nothing in Rust listens to it.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use ade_core::store::{SessionMeta, Store};
use tauri::{AppHandle, Emitter, Manager};

use super::disk::{self, Record};
use super::life::{Backend, Fault, Gate, Key, Read, Spec, Ticket};
use super::{ForgeWatchEvent, ForgeWatchState, LEASE_MS, Timing, baseline, now_ms, registry, revoked};
use crate::forge::run::{Program, READ};
use crate::forge::{Blocked, Place, Provider, Reach, pr};

const WATCH_DETAILS: &str = r"
query($owner:String!,$repo:String!,$number:Int!) {
  repository(owner:$owner,name:$repo) {
    pullRequest(number:$number) {
      headRefOid
      isInMergeQueue
      commits(last:1) { nodes { commit { statusCheckRollup {
        contexts(first:100) {
          pageInfo { hasNextPage }
          nodes {
            ... on CheckRun { name conclusion isRequired(pullRequestNumber:$number) }
            ... on StatusContext { context state isRequired(pullRequestNumber:$number) }
          }
        }
      } } } }
    }
  }
}";

const WATCHED: &str = "number,url,state,headRefOid,headRefName,baseRefName,statusCheckRollup,reviews,comments,mergeable,mergeStateStatus,autoMergeRequest";

/// A watch over the app: reads through the host's tool, asks the store whether the user's choice stands, wakes the
/// session with `send_prompt`.
pub struct Forge {
    app: AppHandle,
    place: Place,
    /// `host/owner/name` in lower case, as the watch was made for it.
    repo: String,
    /// The login read last, for a read that cannot ask.
    me: Mutex<String>,
    branch: Mutex<String>,
}

impl Forge {
    fn new(app: AppHandle, place: Place, repo: String) -> Forge {
        Forge { app, place, repo, me: Mutex::new(String::new()), branch: Mutex::default() }
    }

    /// The pull request as the host shows it, through the settings, sign-in and tool of the folder's host as they are
    /// now, not as they were when the watch began.
    fn fetch(&self, number: u64) -> Result<(Read, Provider), Fault> {
        let reach = self.place.reach().map_err(|blocked| match blocked {
            Blocked::Off(why) => Fault::Revoked(why),
            Blocked::Failed(why) => Fault::Failed(why),
        })?;
        if reach.repo.is_empty() {
            return Err(Fault::Failed("Agent cannot tell which repository this folder belongs to.".to_string()));
        }
        if reach.repo != self.repo {
            return Err(Fault::Revoked(format!("This folder's remote is now {}, not {}, which the watch was made for.", reach.repo, self.repo)));
        }
        let dir = &self.place.dir;
        let pull = match reach.provider {
            Provider::Forgejo => crate::forge::forgejo::read(&reach.repo, number, |path| crate::forge::forgejo::get(&reach, dir, path)).map_err(Fault::Failed)?,
            Provider::Gitlab => {
                let item = reach.cli.json(Program::Glab, dir, &["api", &format!("projects/:id/merge_requests/{number}")]).map_err(Fault::Failed)?;
                // Without its notes the comments would count as none: a read that lost them is not a read.
                let notes = reach.cli.json(Program::Glab, dir, &["api", &format!("projects/:id/merge_requests/{number}/notes?sort=asc&per_page=100")]).map_err(Fault::Failed)?;
                pr::from_gitlab(&item, &notes)
            }
            Provider::Github => {
                let mut pull = reach.cli.json(Program::Gh, dir, &["pr", "view", &number.to_string(), "--json", WATCHED]).map_err(Fault::Failed)?;
                // gh pr view exposes auto-merge but does not report membership in a merge queue.
                if pull["state"] == "OPEN" {
                    let query = WATCH_DETAILS.split_whitespace().collect::<Vec<_>>().join(" ");
                    if let Ok(reply) =
                        reach.cli.json(Program::Gh, dir, &["api", "graphql", "-F", "owner={owner}", "-F", "repo={repo}", "-F", &format!("number={number}"), "-f", &format!("query={query}")])
                    {
                        let info = &reply["data"]["repository"]["pullRequest"];
                        if info["headRefOid"].is_string() && info["headRefOid"] == pull["headRefOid"] {
                            if info["isInMergeQueue"].is_boolean() {
                                pull["isInMergeQueue"] = info["isInMergeQueue"].clone();
                            }
                            // Do not infer success from a partial page or a response for a different commit.
                            let contexts = &info["commits"]["nodes"][0]["commit"]["statusCheckRollup"]["contexts"];
                            if contexts["pageInfo"]["hasNextPage"] == false
                                && contexts["nodes"].as_array().is_some_and(|rows| !rows.is_empty() && rows.iter().all(|row| row["isRequired"].is_boolean()))
                            {
                                pull["statusCheckRollup"] = contexts["nodes"].clone();
                            }
                        }
                    }
                }
                pull
            }
            other => return Err(Fault::Failed(format!("Agent cannot watch pull requests on {} yet.", other.label()))),
        };
        *self.branch.lock().unwrap() = pull["headRefName"].as_str().unwrap_or_default().into();
        let me = self.login(&reach)?;
        Ok((Read { pr: pull, me }, reach.provider))
    }

    /// Who is signed in to the host: their own comments wake nobody.
    fn login(&self, reach: &Reach) -> Result<String, Fault> {
        let asked = match reach.provider {
            Provider::Forgejo => crate::forge::forgejo::get(reach, &self.place.dir, "user").map(|user| user["login"].as_str().unwrap_or("").trim().to_string()),
            Provider::Gitlab => reach.cli.json(Program::Glab, &self.place.dir, &["api", "user"]).map(|user| user["username"].as_str().unwrap_or("").trim().to_string()),
            _ => reach.cli.text(Program::Gh, &self.place.dir, &["api", "user", "--jq", ".login"], READ).map(|login| login.trim().to_string()),
        };
        let mut known = self.me.lock().unwrap_or_else(PoisonError::into_inner);
        match asked {
            Ok(login) if !login.is_empty() => {
                known.clone_from(&login);
                Ok(login)
            }
            // A lookup that failed once is no reason to end a read that has a login from before.
            _ if !known.is_empty() => Ok(known.clone()),
            Ok(_) => Err(Fault::Failed("Agent cannot tell who is signed in to the host, so it cannot tell your own comments from the others'.".to_string())),
            Err(error) => Err(Fault::Failed(error)),
        }
    }
}

/// An explicit watch without a push keeps its own subscription. Never transfer
/// a wake to a session that did not itself opt in to watching this PR.
pub(super) fn later_pusher(meta: &SessionMeta, sessions: &[SessionMeta], repo: &str, branch: &str, watching: impl Fn(&str) -> bool) -> bool {
    if branch.is_empty() || !meta.pushed_ref.as_ref().is_some_and(|(r, b)| r == repo && b == branch) {
        return false;
    }
    sessions.iter().any(|other| {
        other.id != meta.id && other.project() == meta.project() && other.pushed > meta.pushed && other.pushed_ref == meta.pushed_ref && revoked(other, &other.cwd).is_none() && watching(&other.id)
    })
}

impl Backend for Forge {
    fn read(&self, key: &Key) -> Result<Read, Fault> {
        let (read, _) = self.fetch(key.number)?;
        // A second session can finish pushing while the host is answering.
        if let Gate::Revoked(why) = self.gate(key) {
            return Err(Fault::Revoked(why));
        }
        Ok(read)
    }

    fn gate(&self, key: &Key) -> Gate {
        let state = self.app.state::<Mutex<Store>>();
        let store = state.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(meta) = store.session(&key.session) else { return Gate::Revoked("The session no longer exists.".to_string()) };
        if let Some(why) = revoked(&meta, &self.place.dir.to_string_lossy()) {
            return Gate::Revoked(why);
        }
        if meta.pushed_ref.is_some() && later_pusher(&meta, &store.sessions(), &self.repo, &self.branch.lock().unwrap(), |session| registry::runs(&Key { session: session.into(), ..key.clone() })) {
            return Gate::Revoked("A session that pushed this branch later is watching the pull request.".into());
        }
        Gate::Open { reactions: store.settings(Some(meta.project())).wake, busy: store.running().contains(&key.session) }
    }

    fn note(&self, key: &Key, kind: ade_core::wake::Kind, text: String) -> Result<(), String> {
        let state = self.app.state::<Mutex<Store>>();
        let store = state.lock().unwrap_or_else(PoisonError::into_inner);
        let meta = store.session(&key.session).ok_or("Session closed.")?;
        if let Some(why) = revoked(&meta, &self.place.dir.to_string_lossy()) {
            return Err(why);
        }
        let reaction = ade_core::wake::Reaction::Context;
        if store.settings(Some(meta.project())).wake.of(kind) != reaction {
            return Ok(());
        }
        crate::ipc::wake_up(&self.app, &store, &key.session, &format!("{kind:?}").to_lowercase(), text, reaction)
    }

    fn wake(&self, key: &Key, text: String, ticket: Ticket) {
        let (app, session) = (self.app.clone(), key.session.clone());
        // `send_prompt` answers when the turn ends, so it runs on the async runtime and the watch's thread goes on.
        tauri::async_runtime::spawn(async move {
            if !ticket.live() {
                ticket.done(Err("The watch was stopped before it woke the session.".to_string()));
                return;
            }
            let sent = crate::ipc::send_prompt(app, session, text, Vec::new()).await;
            ticket.done(sent.map(drop));
        });
    }

    fn emit(&self, event: ForgeWatchEvent) {
        _ = self.app.emit("forge-watch", event);
    }
}

/// Starts watching pull request `number` for session `id`, with its first read as the baseline. A pull request that
/// cannot be read, a session that is not open, a host Agent cannot watch and a file that cannot be written are errors
/// now, so no watch starts that cannot go on. A pull request that already merged or closed starts none and says so.
///
/// `agent`: a call of the session's agent, for the repository it named. One of a turn the user stopped starts none.
pub fn start(app: AppHandle, place: Place, id: &str, number: u64, agent: Option<&str>) -> Result<ForgeWatchState, String> {
    let meta = {
        let state = app.state::<Mutex<Store>>();
        let store = state.lock().unwrap_or_else(PoisonError::into_inner);
        store.session(id).ok_or_else(|| format!("no session {id}"))?
    };
    if let Some(why) = revoked(&meta, &place.dir.to_string_lossy()) {
        return Err(format!("{why} A watch needs a session that is open. Nothing was started."));
    }
    let reach = place.reach().map_err(Blocked::message)?;
    if agent.is_some_and(|expected| expected != reach.repo) {
        return Err("The repository remote changed.".into());
    }
    if reach.repo.is_empty() {
        return Err("Agent cannot tell which repository this folder belongs to, so it cannot watch a pull request here. Nothing was started.".to_string());
    }
    if !matches!(reach.provider, Provider::Github | Provider::Gitlab | Provider::Forgejo) {
        return Err(format!("Agent cannot watch pull requests on {} yet. Nothing was started.", reach.provider.label()));
    }
    let timing = Timing::of_app();
    let forge = Forge::new(app.clone(), place.clone(), reach.repo.clone());
    let (read, provider) = forge.fetch(number).map_err(Fault::message)?;
    let seen = match baseline(&read.pr, &read.me) {
        Ok(seen) => seen,
        Err(ended) => return Ok(ForgeWatchState { session: id.to_string(), number, watching: false, status: ended }),
    };
    let spec = Spec {
        key: Key { root: place.root.clone(), session: id.to_string(), number },
        dir: place.dir.to_string_lossy().into_owned(),
        repo: reach.repo,
        provider,
        seen: Some(seen),
        started: now_ms(),
        // A private session leaves nothing on disk, not even that it watches a pull request.
        keep: !meta.private,
        first: super::interval(&timing, provider, &read.pr),
        timing,
    };
    let halted =
        || (agent.is_some() && crate::ipc::halted(&app.state::<crate::ipc::Sessions>(), id)).then(|| "The user stopped this session, so nothing is watched for it. Nothing was started.".to_string());
    registry::start_unless(spec, Arc::new(forge), &halted)
}

/// What a pass of `resume` finds out about a saved watch before it decides.
#[derive(Default)]
pub(super) struct Facts {
    pub meta: Option<SessionMeta>,
    /// Why the project's clone keeps its sessions from starting.
    pub cloning: Option<String>,
    /// The host was turned off in Settings.
    pub off: Option<String>,
    /// Why the host cannot be reached for now.
    pub unreachable: Option<String>,
    /// `host/owner/name` of the folder's remote now, in lower case; empty when it cannot be told.
    pub repo: String,
    pub provider: Option<Provider>,
}

#[derive(Debug, PartialEq)]
pub(super) enum Verdict {
    Resume,
    /// Kept in the file, asked again in a minute.
    Later(String),
    /// Forgotten, with why.
    Drop(String),
}

/// Whether a saved watch comes back: only while everything the user chose still stands. The order matters: a watch
/// whose session is gone, archived or settled is forgotten even while its project's clone still runs.
pub(super) fn decide(record: &Record, facts: &Facts, wall: u64, stopped: bool) -> Verdict {
    if stopped {
        return Verdict::Drop("The user stopped it.".to_string());
    }
    let Some(meta) = &facts.meta else { return Verdict::Drop("The session no longer exists.".to_string()) };
    if meta.private {
        return Verdict::Drop("A private session keeps no watch on disk.".to_string());
    }
    if let Some(why) = revoked(meta, &record.dir) {
        return Verdict::Drop(why);
    }
    if wall.saturating_sub(record.started) >= LEASE_MS {
        return Verdict::Drop("It was watched for 30 days.".to_string());
    }
    if let Some(why) = &facts.cloning {
        return Verdict::Later(why.clone());
    }
    if let Some(why) = &facts.off {
        return Verdict::Drop(why.clone());
    }
    if let Some(why) = &facts.unreachable {
        return Verdict::Later(why.clone());
    }
    if facts.repo.is_empty() {
        return Verdict::Later("Agent cannot tell which repository the folder belongs to.".to_string());
    }
    if !record.repo.is_empty() && record.repo != facts.repo {
        return Verdict::Drop(format!("The folder's remote is now {}, not {}.", facts.repo, record.repo));
    }
    match facts.provider {
        Some(Provider::Github | Provider::Gitlab | Provider::Forgejo) => Verdict::Resume,
        _ => Verdict::Drop("Agent cannot watch pull requests on this host.".to_string()),
    }
}

fn gather(app: &AppHandle, root: &Path, record: &Record) -> Facts {
    let (meta, cloning) = {
        let state = app.state::<Mutex<Store>>();
        let store = state.lock().unwrap_or_else(PoisonError::into_inner);
        let meta = store.session(&record.session);
        let cloning = meta.as_ref().and_then(|meta| crate::project_sources::clone_block_reason(&store.root, meta.project())).map(String::from);
        (meta, cloning)
    };
    let mut facts = Facts { meta, cloning, ..Facts::default() };
    if facts.meta.is_none() {
        return facts;
    }
    let place = Place { dir: PathBuf::from(&record.dir), root: root.to_path_buf() };
    match place.reach() {
        Ok(reach) => {
            facts.repo = reach.repo;
            facts.provider = Some(reach.provider);
        }
        Err(Blocked::Off(why)) => facts.off = Some(why),
        Err(Blocked::Failed(why)) => facts.unreachable = Some(why),
    }
    facts
}

static RESUMING: AtomicBool = AtomicBool::new(false);
/// A watch kept for later (a clone still running, a host that does not answer) is asked again every minute, for half an
/// hour.
const PASSES: u32 = 30;
const PASS_WAIT: Duration = Duration::from_secs(60);

/// Brings back the watches the file holds, in a thread of its own, once per run. Each comes back only while everything
/// the user chose still stands (`decide`); its baseline is the one in the file, so what changed while the app was
/// closed wakes the session, in one message, a few seconds after the start.
pub fn resume(app: &AppHandle) {
    if RESUMING.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    let spawned = std::thread::Builder::new().name("forge-watch-resume".to_string()).spawn(move || {
        for pass in 0..PASSES {
            if pass > 0 {
                std::thread::sleep(PASS_WAIT);
            }
            if pass_over(&app, pass == 0) == 0 {
                return;
            }
        }
    });
    if let Err(error) = spawned {
        RESUMING.store(false, Ordering::SeqCst);
        eprintln!("ade: cannot bring the saved pull request watches back: {error}");
    }
}

/// One pass over the file. How many watches it kept for later.
fn pass_over(app: &AppHandle, first: bool) -> usize {
    let root = {
        let state = app.state::<Mutex<Store>>();
        let store = state.lock().unwrap_or_else(PoisonError::into_inner);
        store.root.clone()
    };
    let records = match disk::load(&root) {
        Ok(records) => records,
        Err(error) => {
            eprintln!("ade: {error}");
            return 0;
        }
    };
    let timing = Timing::of_app();
    let mut later = 0;
    for record in records {
        let key = Key { root: root.clone(), session: record.session.clone(), number: record.number };
        if registry::runs(&key) {
            continue;
        }
        let facts = gather(app, &root, &record);
        match decide(&record, &facts, now_ms(), registry::was_stopped(&key)) {
            Verdict::Resume => {
                let place = Place { dir: PathBuf::from(&record.dir), root: root.clone() };
                let spec = Spec {
                    key: key.clone(),
                    dir: record.dir.clone(),
                    repo: facts.repo.clone(),
                    provider: facts.provider.unwrap_or(Provider::Github),
                    seen: record.seen.clone(),
                    started: record.started,
                    keep: true,
                    first: timing.resumed,
                    timing,
                };
                if let Err(error) = registry::start(spec, Arc::new(Forge::new(app.clone(), place, facts.repo.clone()))) {
                    later += 1;
                    eprintln!("ade: could not bring back the watch of #{} of session {}: {error}", record.number, record.session);
                }
            }
            Verdict::Later(why) => {
                later += 1;
                if first {
                    eprintln!("ade: the watch of #{} of session {} waits: {why}", record.number, record.session);
                }
            }
            Verdict::Drop(why) => {
                match disk::remove(&root, &record.session, record.number, Some(record.started)) {
                    Ok(_) => registry::forgotten(&key),
                    Err(error) => eprintln!("ade: {error}"),
                }
                eprintln!("ade: the watch of #{} of session {} was not brought back: {why}", record.number, record.session);
            }
        }
    }
    later
}
