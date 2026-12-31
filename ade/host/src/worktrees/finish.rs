//! Review and finish the worktree belonging to a local session.
//! The window can confirm a snapshot but cannot supply a directory to remove.
use super::{Worktrees, blocking};
use crate::shell::AppHandle;
use ade_core::store::{SessionMeta, Store};
use ade_core::workspace::{self, Discard, Script, Worktree};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct Confirmation {
    pub path: String,
    pub branch: String,
    pub revision: String,
    pub risk: Vec<String>,
    pub ignored: Vec<String>,
    pub cleanup: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Finished {
    #[serde(flatten)]
    pub snapshot: Confirmation,
    pub repo: String,
    pub file: Option<String>,
    pub removed: bool,
    pub threads: usize,
    pub notice: Option<String>,
}

fn local(meta: &SessionMeta) -> bool {
    meta.remote_cwd().is_none() && ade_core::agents::attach::host(&meta.command).is_none()
}

pub(crate) fn check_available(app: &AppHandle, store: &Store, id: &str) -> Result<(), String> {
    let Some(state) = app.try_state::<Worktrees>() else { return Ok(()) };
    let paths = state.finishing.lock().unwrap();
    if !paths.is_empty()
        && let Some(meta) = store.session(id).filter(local)
    {
        workspace::check_occupancy(&paths, &[PathBuf::from(meta.cwd)]).map_err(|_| "Wait for the worktree operation to finish.".to_string())?;
    }
    Ok(())
}

pub(crate) struct Reservation<'a>(pub(super) &'a Worktrees);
pub(crate) fn reserve_name<'a>(jobs: &'a Worktrees, path: &Path) -> Option<Reservation<'a>> {
    let mut active = jobs.finishing.lock().unwrap();
    if !active.is_empty() {
        return None;
    }
    active.push(path.to_owned());
    Some(Reservation(jobs))
}

impl Drop for Reservation<'_> {
    fn drop(&mut self) {
        self.0.finishing.lock().unwrap().clear();
    }
}

fn current(store: &Store, id: &str, deleting: bool) -> Result<SessionMeta, String> {
    let meta = store.session(id).filter(|m| local(m) && (deleting || !m.archived)).ok_or("Select a local, unarchived worktree session.")?;
    if store.running().contains(id) {
        return Err("Wait for this turn to finish.".into());
    }
    Ok(meta)
}

#[tauri::command]
pub async fn worktree_finish(app: AppHandle, id: String, merge: bool, confirmed: Option<Confirmation>) -> Result<Finished, String> {
    finish(app, id, merge, confirmed, None).await
}

#[derive(Deserialize, Serialize, PartialEq)]
pub struct Removal {
    id: String,
    #[serde(flatten)]
    snapshot: Confirmation,
}

impl Removal {
    pub(crate) fn has_local_changes(&self) -> bool {
        !self.snapshot.risk.is_empty() || !self.snapshot.ignored.is_empty()
    }
}

/// Only an explicit sidebar deletion can include a tree. A second owner,
/// including a thread in a subfolder, keeps its checkout.
pub(crate) async fn preview(app: AppHandle, ids: Vec<String>) -> Result<Vec<Removal>, String> {
    let handle = app.clone();
    let (selected, trees) = blocking(move || {
        let (root, sessions, selected) = {
            let state = handle.state::<Mutex<Store>>();
            let store = state.lock().unwrap();
            ade_core::sidebar::require_idle_children(&store, &ids)?;
            let side = ade_core::sidebar::side_chats_of(&store, &ids);
            let mut selected = ids;
            selected.extend(side.into_iter().map(|s| s.id));
            (store.root.clone(), store.sessions(), selected)
        };
        let mut trees = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for m in sessions.iter().filter(|s| local(s) && selected.contains(&s.id)) {
            let path = Path::new(&m.cwd);
            let repo = Path::new(m.project());
            if !workspace::managed_worktree_folder(&root, repo, path) || !seen.insert(path.to_owned()) {
                continue;
            }
            let checkout = ade_core::workspace::canonicalize(path).map_err(|e| e.to_string())?;
            if sessions.iter().any(|s| local(s) && !selected.contains(&s.id) && ade_core::workspace::canonicalize(&s.cwd).is_ok_and(|p| p.starts_with(&checkout))) {
                continue;
            }
            let tree = Worktree::of(path)?;
            if tree.made_by_ade()
                && ade_core::workspace::canonicalize(&tree.path).is_ok_and(|dir| dir == checkout)
                && ade_core::workspace::canonicalize(&tree.repo).ok() == ade_core::workspace::canonicalize(repo).ok()
            {
                trees.push(m.id.clone());
            }
        }
        trees.sort();
        Ok::<_, String>((selected, trees))
    })
    .await??;
    let mut list = Vec::new();
    for id in trees {
        let result = finish(app.clone(), id.clone(), false, None, Some(selected.clone())).await?;
        list.push(Removal { id, snapshot: result.snapshot });
    }
    Ok(list)
}

pub(crate) async fn remove_selected(app: AppHandle, ids: &[String], confirmed: Vec<Removal>) -> Result<(), String> {
    if preview(app.clone(), ids.to_vec()).await? != confirmed {
        return Err("The worktree or its changes no longer match. Review the selection again.".into());
    }
    let mut selected = ids.to_vec();
    selected.extend(ade_core::sidebar::side_chats_of(&app.state::<Mutex<Store>>().lock().unwrap(), ids).into_iter().map(|m| m.id));
    for item in confirmed {
        let result = finish(app.clone(), item.id, false, Some(item.snapshot), Some(selected.clone())).await?;
        if let Some(notice) = result.notice {
            return Err(format!("Worktree removed. Thread history was kept. {notice}"));
        }
    }
    Ok(())
}

/// Include changes to already-dirty and ignored files, not just newly listed
/// paths. Never read or send the contents of ignored files to the window.
fn deletion_revision(dir: &Path) -> Result<u64, String> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut stamp = DefaultHasher::new();
    workspace::git(dir, &["diff", "--cached", "--raw", "--no-abbrev", "--no-ext-diff", "-z"])?.hash(&mut stamp);
    let status = workspace::git_raw(dir, &["status", "--porcelain=v1", "-z", "--untracked-files=all", "--ignored=traditional"])?;
    if !status.status.success() {
        return Err("Could not verify local and ignored files before deletion.".into());
    }
    let status = std::str::from_utf8(&status.stdout).map_err(|_| "Cannot confirm deletion of paths that are not valid UTF-8.")?;
    status.hash(&mut stamp);
    let mut entries = status.split_terminator('\0');
    while let Some(entry) = entries.next() {
        if entry.starts_with(['R', 'C']) {
            entries.next();
        }
        let path = Path::new(entry.get(3..).ok_or("Unexpected Git status record.")?);
        if path.components().any(|part| !matches!(part, std::path::Component::Normal(_))) {
            return Err("Unexpected Git status path.".into());
        }
        let metadata = match dir.join(path).symlink_metadata() {
            Ok(info) => Some((info.file_type(), info.len(), info.modified().map_err(|error| error.to_string())?, info.permissions().readonly())),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(format!("Could not verify {}: {error}", path.display())),
        };
        metadata.hash(&mut stamp);
    }
    Ok(stamp.finish())
}

async fn finish(app: AppHandle, id: String, merge: bool, confirmed: Option<Confirmation>, deleting: Option<Vec<String>>) -> Result<Finished, String> {
    blocking(move || {
        let state = app.state::<Mutex<Store>>();
        let jobs = app.state::<Worktrees>();
        let meta = current(&state.lock().unwrap(), &id, deleting.is_some())?;
        let tree = Worktree::of(Path::new(&meta.cwd))?;
        let checkout = ade_core::workspace::canonicalize(&tree.path).map_err(|e| e.to_string())?;
        if !tree.made_by_ade() || ade_core::workspace::canonicalize(&meta.cwd).as_ref().ok() != Some(&checkout) {
            return Err("Select a worktree created by Agent.".into());
        }
        let paths = workspace::removal_paths(&tree, merge)?;
        let (root, layers, affected, _reservation) = {
            let store = state.lock().unwrap();
            let now = current(&store, &id, deleting.is_some())?;
            if now.cwd != meta.cwd || now.project != meta.project {
                return Err("The session moved. Review its changes again.".into());
            }
            let sessions = store.sessions();
            let busy: Vec<_> = sessions.iter().filter(|m| local(m) && store.running().contains(&m.id)).map(|m| PathBuf::from(&m.cwd)).collect();
            workspace::check_occupancy(&paths, &busy)?;
            let affected: Vec<_> = sessions.into_iter().filter(|m| local(m) && ade_core::workspace::canonicalize(&m.cwd).is_ok_and(|dir| dir.starts_with(&checkout))).collect();
            if let Some(selected) = &deleting
                && (!workspace::managed_worktree_folder(&store.root, &tree.repo, &tree.path)
                    || ade_core::workspace::canonicalize(meta.project()).ok() != ade_core::workspace::canonicalize(&tree.repo).ok()
                    || affected.iter().any(|m| !selected.contains(&m.id)))
            {
                return Err("The worktree is shared or changed. Review the selection again.".into());
            }
            let mut active = jobs.finishing.lock().unwrap();
            if !active.is_empty() {
                return Err("Another worktree operation is in progress.".into());
            }
            let guard = confirmed.as_ref().map(|_| {
                *active = paths;
                Reservation(&jobs)
            });
            (store.root.clone(), store.layers(meta.project()), affected, guard)
        };
        if merge {
            workspace::merge_check(&tree, &layers)?;
            if let Some(target) = workspace::removal_paths(&tree, true)?.get(1)
                && !workspace::uncommitted(target)?.is_empty()
            {
                return Err("The destination checkout has uncommitted changes. Commit or stash them before merging.".into());
            }
        }
        let ask = workspace::to_ask(&root, &tree.repo, &layers, Script::Cleanup)?;
        let mut threads: Vec<_> = affected.iter().filter(|m| !m.archived).map(|m| m.id.as_str()).collect();
        threads.sort_unstable();
        let stamp = deleting.is_some().then(|| deletion_revision(&tree.path)).transpose()?;
        let revision = serde_json::to_string(&(merge, &id, &tree.start_from, &tree.base, workspace::git(&tree.path, &["rev-parse", "HEAD"])?, &threads, stamp)).map_err(|e| e.to_string())?;
        let mut result = Finished {
            snapshot: Confirmation {
                path: tree.path.to_string_lossy().into_owned(),
                branch: tree.branch.clone(),
                revision,
                risk: if merge { Vec::new() } else { workspace::at_risk(&tree)? },
                ignored: workspace::ignored_entries(&tree)?,
                cleanup: ask.as_ref().map(|a| a.script.clone()),
            },
            repo: tree.repo.to_string_lossy().into_owned(),
            file: ask.map(|a| a.file.to_owned()),
            removed: false,
            threads: threads.len(),
            notice: None,
        };
        let Some(seen) = confirmed else { return Ok(result) };
        if seen != result.snapshot {
            return Err("The worktree or cleanup script changed. Review it again.".into());
        }
        let consent = seen.cleanup.as_deref();
        result.notice = if merge {
            workspace::merge(&tree, consent, &root, &layers)?
        } else {
            match workspace::discard(&tree, &seen.risk, consent, &root, &layers)? {
                Discard::Confirm(_) => return Err("New changes appeared. Review the worktree again.".into()),
                Discard::Removed(notice) => notice,
            }
        };
        result.removed = true;
        let mut store = state.lock().unwrap();
        for previous in affected {
            if let Some(mut item) = store.session(&previous.id).filter(|item| item.cwd == previous.cwd && local(item)) {
                app.state::<crate::ipc::Sessions>().forget(&item.id);
                item.archived = true;
                item.working = false;
                if let Err(error) = store.save_session(item) {
                    result.notice = Some(format!("{} Worktree removed, but the session could not be archived: {error}", result.notice.unwrap_or_default()));
                }
            }
        }
        Ok(result)
    })
    .await?
}

/// Only extend an existing layout of this session. A missing repository argument previews the choices.
#[tauri::command]
pub async fn worktree_add_repository(app: AppHandle, id: String, project: String, repository: Option<String>) -> Result<Vec<String>, String> {
    blocking(move || {
        use workspace::{job, layout, plan};
        super::valid_id(&id)?;
        let state = app.state::<Mutex<Store>>();
        let jobs = app.state::<Worktrees>();
        let project = Path::new(&project);
        let (root, folder, layers, _reservation) = {
            let store = state.lock().unwrap();
            let meta = current(&store, &id, false)?;
            let folder = PathBuf::from(&meta.cwd);
            if meta.extra.get("setup_layout").and_then(serde_json::Value::as_bool) != Some(true)
                || !matches!(meta.extra.get("setup_status").and_then(serde_json::Value::as_str), Some("ready" | "continued"))
                || crate::ipc::transfer::stored(&meta).is_some()
                || Path::new(&meta.project) != project
                || !workspace::managed_worktree_folder(&store.root, project, &folder)
                || folder.file_name() != Some(id.as_ref())
            {
                return Err("Choose an existing local multi-repository workspace.".to_string());
            }
            let guard = if repository.is_some() {
                let busy: Vec<_> = store.sessions().iter().filter(|m| local(m) && store.running().contains(&m.id)).map(|m| PathBuf::from(&m.cwd)).collect();
                workspace::check_occupancy(std::slice::from_ref(&folder), &busy)?;
                let mut active = jobs.finishing.lock().unwrap();
                if !active.is_empty() {
                    return Err("Another worktree operation is in progress.".to_string());
                }
                active.push(folder.clone());
                Some(Reservation(&jobs))
            } else {
                None
            };
            (store.root.clone(), folder, store.layers(&meta.project), guard)
        };
        if !folder.symlink_metadata().is_ok_and(|info| info.is_dir()) {
            return Err("The layout folder is missing or has changed.".to_string());
        }
        let existing = layout::load_with_layers(&root, project, &folder, &layers)?;
        let mut available = Vec::new();
        let mut locations = std::collections::HashMap::new();
        for candidate in plan::project_repos(project, &layers)? {
            if candidate.unborn {
                continue;
            }
            let repo = Path::new(&candidate.path);
            let rel = plan::layout_relative(project, repo)?;
            if rel.as_os_str().is_empty() || rel.components().any(|part| !matches!(part, std::path::Component::Normal(_))) {
                continue;
            }
            let target = folder.join(&rel);
            if !matches!(target.symlink_metadata(), Err(error) if error.kind() == std::io::ErrorKind::NotFound) {
                continue;
            }
            if let Some(parent) = target.parent() {
                match parent.symlink_metadata() {
                    Ok(info) if info.is_dir() => {}
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    _ => continue,
                }
            }
            locations.insert(rel.to_string_lossy().into_owned(), repo.to_path_buf());
            available.push(rel.to_string_lossy().into_owned());
        }
        let Some(rel) = repository else { return Ok(available) };
        if !available.contains(&rel) {
            return Err("The selected repository is no longer available. Review the list again.".to_string());
        }
        let repo = locations.remove(&rel).ok_or("The selected repository was detached.")?;
        let start = existing.repos.first().map(|repo| repo.worktree.start_from.as_str()).unwrap_or("HEAD");
        let start_from = if plan::check_start_ref(&repo, start).is_ok() { start.to_owned() } else { "HEAD".to_owned() };
        let creation = workspace::Creation { repo, path: folder.join(&rel), name: id.clone(), start_from };
        let mut log = job::Log::in_dir(&root.join(job::LOG_DIR), &id);
        // An extra checkout cannot silently opt a running session into another repository's scripts or links.
        job::run(&creation, &root, &layers, None, &job::Control::default().for_review(), &mut log, &mut |_| {}).map_err(|why| match why {
            job::Stop::Failed(failure) => failure.message,
            job::Stop::Cancelled(cancelled) => cancelled.note,
        })?;
        available.retain(|candidate| candidate != &rel);
        Ok(available)
    })
    .await?
}
