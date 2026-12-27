//! The commands without their host: what a target names, the snapshot, the review and the write.
//!
//! A review (`preview`) keeps the exact text it showed under a token; `apply` writes that text and nothing the page
//! sends. The token is single use, bound to the folder it was made for, and refused once either file moved.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use ade_core::agents::attach;
use ade_core::store::{Layers, Store};
use ade_core::workspace::{self, plan::Action};

use super::edit::{self, Context, File, MAX_SCRIPTS};
use super::model::*;
use super::write::{self, WriteError};

/// How long a review can be applied. Long enough to read it, short enough that a forgotten one is not a standing
/// permission to write.
const TTL: Duration = Duration::from_secs(10 * 60);
/// Reviews kept at once; the oldest goes first.
const KEPT: usize = 32;

/// What a target resolved to, copied out of the store so the work runs off its lock.
pub struct Resolved {
    pub kind: FolderKind,
    /// Where `t3.json` and `agent.json` live.
    pub folder: PathBuf,
    pub project: String,
    pub root: PathBuf,
    pub layers: Layers,
}

struct Pending {
    token: String,
    folder: PathBuf,
    file: File,
    path: PathBuf,
    base_file: String,
    base_revision: String,
    new: String,
    changed: bool,
    needs_ack: bool,
    expires: Instant,
}

static PENDING: Mutex<Vec<Pending>> = Mutex::new(Vec::new());

fn pending() -> std::sync::MutexGuard<'static, Vec<Pending>> {
    PENDING.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn remember(entry: Pending) {
    let mut kept = pending();
    let now = Instant::now();
    kept.retain(|known| known.expires > now);
    kept.push(entry);
    let extra = kept.len().saturating_sub(KEPT);
    kept.drain(..extra);
}

fn take(token: &str) -> Option<Pending> {
    let mut kept = pending();
    let at = kept.iter().position(|known| known.token == token)?;
    let entry = kept.remove(at);
    (entry.expires > Instant::now()).then_some(entry)
}

fn new_token() -> Result<String, String> {
    use ring::rand::SecureRandom;
    let mut bytes = [0u8; 16];
    ring::rand::SystemRandom::new().fill(&mut bytes).map_err(|_| "The system has no random numbers to name this review. Nothing was changed.".to_string())?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

// ---- the target ----------------------------------------------------------------------------------------------------

/// A session id becomes a lookup key only in this shape, like the worktree commands'.
fn valid_id(id: &str) -> Result<(), String> {
    if id.is_empty() || id.len() > 64 || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return Err(format!("{id:?} is not a valid session id. Nothing was changed."));
    }
    Ok(())
}

/// The folder of a project: absolute and there.
fn project_dir(project: &str) -> Result<PathBuf, String> {
    let dir = Path::new(project.trim_end_matches(['/', '\\']));
    if !dir.is_absolute() || !dir.is_dir() {
        return Err(format!("{project} is not the full path of a folder. Nothing was changed."));
    }
    Ok(dir.to_path_buf())
}

fn repository(project: &str) -> Result<PathBuf, String> {
    let dir = project_dir(project)?;
    Ok(workspace::repo_of(&dir).unwrap_or(dir))
}

pub fn resolve(store: &Store, target: &Target) -> Result<Resolved, String> {
    let root = store.root.clone();
    match target {
        Target::Session(id) => {
            valid_id(id)?;
            let meta = store.session(id).ok_or_else(|| format!("There is no session {id}. Nothing was changed."))?;
            if attach::host(&meta.command).is_some() {
                return Err("This session runs on another host. Change the actions of its project on that host. Nothing was changed.".into());
            }
            let scratch = workspace::scratch_root(&root);
            if Path::new(&meta.project) == scratch {
                // A session without a project: its own folder under the scratch root, and only that.
                let (cwd, base) = (ade_core::workspace::canonicalize(&meta.cwd), ade_core::workspace::canonicalize(&scratch));
                return match (cwd, base) {
                    (Ok(cwd), Ok(base)) if cwd.parent() == Some(base.as_path()) && cwd.is_dir() => {
                        Ok(Resolved { kind: FolderKind::Scratch, folder: PathBuf::from(&meta.cwd), project: meta.project.clone(), root, layers: store.layers(&meta.project) })
                    }
                    _ => Err("The folder of this session is not an isolated scratch folder of Agent. Nothing was changed.".into()),
                };
            }
            let project = meta.project().to_string();
            let folder = repository(&project)?;
            Ok(Resolved { kind: FolderKind::Repository, folder, layers: store.layers(&project), project, root })
        }
        Target::Project(path) => {
            let known = store.project(path).or_else(|| store.project(path.trim_end_matches(['/', '\\'])));
            let Some(project) = known else { return Err(format!("{path} is not a project Agent knows. Add it on the projects page first. Nothing was changed.")) };
            let folder = repository(&project.path)?;
            Ok(Resolved { kind: FolderKind::Repository, folder, layers: store.layers(&project.path), project: project.path, root })
        }
    }
}

// ---- reading -------------------------------------------------------------------------------------------------------

pub fn snapshot(resolved: &Resolved) -> Result<Snapshot, String> {
    let loaded = edit::load(&resolved.folder);
    let entries = loaded.entries();
    let setup_text = edit::joined_setup(&entries);
    let approved = |text: &str| !text.is_empty() && workspace::approved(&resolved.root, &resolved.folder, text).unwrap_or(false);
    let scripts: Vec<ScriptView> = entries.iter().map(|entry| script_view(entry, &setup_text, &approved)).collect();
    let sources = [&loaded.t3, &loaded.agent]
        .iter()
        .map(|slot| Source {
            file: slot.file.name().into(),
            path: slot.path.to_string_lossy().into_owned(),
            state: slot.state,
            detail: slot.detail.clone(),
            scripts: entries.iter().filter(|entry| entry.file == slot.file).count() as u32,
            reformats: slot.reformats,
        })
        .collect();
    let (setup, cleanup, worktree, layout_error) = layout(resolved, &approved);
    Ok(Snapshot {
        kind: resolved.kind,
        folder: resolved.folder.to_string_lossy().into_owned(),
        project: resolved.project.clone(),
        revision: loaded.revision(),
        sources,
        scripts,
        warnings: loaded.warnings(),
        max_scripts: MAX_SCRIPTS as u32,
        write_blocked: loaded.write_blocked(),
        setup,
        cleanup,
        worktree,
        layout_error,
    })
}

fn script_view(entry: &edit::Entry, setup_text: &str, approved: &dyn Fn(&str) -> bool) -> ScriptView {
    let action: &Action = &entry.action;
    // A script that runs by itself needs the approval of the text it runs: its own, or the joined setup it is part of.
    let mut needed: Vec<(&str, bool)> = Vec::new();
    if action.run_on_settle {
        needed.push(("command", approved(&action.command)));
    }
    if action.run_on_worktree_create && entry.file == File::T3 {
        needed.push(("setup", approved(setup_text)));
    }
    let approval = needed.first().map(|(of, _)| Approval { approved: needed.iter().all(|(_, ok)| *ok), of: if needed.len() > 1 { "command and setup".into() } else { (*of).into() } });
    ScriptView {
        id: action.id.clone(),
        name: action.name.clone(),
        command: action.command.clone(),
        icon: action.icon.clone(),
        run_on_worktree_create: action.run_on_worktree_create,
        wait_for_setup: action.wait_for_setup,
        run_on_settle: action.run_on_settle,
        stop_on_settle: action.stop_on_settle,
        preview_url: action.preview_url.clone(),
        auto_open_preview: action.auto_open_preview,
        source: action.source.clone(),
        fields: if entry.file == File::T3 { Fields::Full } else { Fields::Basic },
        approval,
    }
}

type Layout = (Option<SetupView>, Option<SetupView>, Option<WorktreeView>, Option<String>);

/// The setup and cleanup scripts and the worktree settings in effect, from the same reader a new worktree uses. When it
/// fails (a broken `t3.json`), what `agent.json` and the settings say is still shown, with the reason.
fn layout(resolved: &Resolved, approved: &dyn Fn(&str) -> bool) -> Layout {
    let view = |script: &str, file: &str| (!script.is_empty()).then(|| SetupView { script: script.to_string(), file: file.to_string(), approved: approved(script) });
    let worktree = |defaults: &ade_core::store::WorktreeDefaults| WorktreeView {
        shared: defaults.shared.clone(),
        branch_prefix: defaults.branch_prefix.clone(),
        start_from: defaults.start_from.clone(),
        sparse: defaults.sparse.clone(),
        submodules: serde_json::to_value(defaults.submodules).ok().and_then(|value| value.as_str().map(String::from)).unwrap_or_default(),
    };
    match workspace::ProjectFile::read(&resolved.folder, &resolved.layers) {
        Ok(file) => (view(&file.scripts.setup, file.setup_file), view(&file.scripts.cleanup, file.cleanup_file), Some(worktree(&file.worktree)), None),
        Err(error) => match resolved.layers.over(&resolved.folder) {
            Ok(settings) => {
                let source = |pointer: &str| if [&resolved.layers.project, &resolved.layers.user].iter().any(|layer| layer.pointer(pointer).is_some()) { "Agent settings" } else { "agent.json" };
                (view(&settings.scripts.setup, source("/scripts/setup")), view(&settings.scripts.cleanup, source("/scripts/cleanup")), Some(worktree(&settings.worktree)), Some(error))
            }
            Err(_) => (None, None, None, Some(error)),
        },
    }
}

// ---- review and write ----------------------------------------------------------------------------------------------

pub fn preview(resolved: &Resolved, revision: &str, change: &Change) -> Result<Preview, String> {
    let loaded = edit::load(&resolved.folder);
    let base_revision = loaded.revision();
    if base_revision != revision {
        return Err("The project files changed since this page read them. Nothing was changed; reload the actions and review again.".into());
    }
    let ctx = Context { root: &resolved.root, repo: &resolved.folder, layers: &resolved.layers };
    let planned = edit::plan(&loaded, change, &ctx)?;
    let token = new_token()?;
    remember(Pending {
        token: token.clone(),
        folder: resolved.folder.clone(),
        file: planned.file,
        path: planned.path.clone(),
        base_file: planned.base_file.clone(),
        base_revision,
        new: planned.new.clone(),
        changed: !planned.unchanged,
        needs_ack: planned.needs_ack,
        expires: Instant::now() + TTL,
    });
    Ok(Preview {
        token,
        file: planned.file.name().into(),
        path: planned.path.to_string_lossy().into_owned(),
        creates_file: planned.creates,
        unchanged: planned.unchanged,
        diff: planned.diff,
        effects: planned.effects,
        needs_acknowledgement: planned.needs_ack,
        expires_in_ms: TTL.as_millis() as u64,
    })
}

pub fn apply(resolved: &Resolved, token: &str, acknowledged: bool) -> Result<Snapshot, String> {
    let gone = || "That review is gone: it was already saved, closed or expired. Nothing was changed; review the change again.".to_string();
    let review = take(token).ok_or_else(gone)?;
    if review.folder != resolved.folder {
        let error = "This review belongs to another project. Nothing was changed.".to_string();
        remember(review);
        return Err(error);
    }
    if review.needs_ack && !acknowledged {
        let error = "This change removes something: confirm it to save. Nothing was changed.".to_string();
        remember(review);
        return Err(error);
    }
    if edit::load(&resolved.folder).revision() != review.base_revision {
        return Err(format!("{} changed since you reviewed it. Nothing was changed; review the change again.", review.file.name()));
    }
    if review.changed {
        match write::write(&review.path, &review.base_file, review.new.as_bytes()) {
            Ok(()) => {}
            Err(WriteError::Stale(error)) => return Err(error),
            Err(WriteError::Failed(error)) => {
                // Nothing was written; the same review can be tried again once the cause is gone.
                remember(review);
                return Err(error);
            }
        }
    }
    snapshot(resolved)
}

pub fn cancel(token: &str) -> bool {
    take(token).is_some()
}
