//! The worktree of a draft, checked out while its first message is typed. It sits where the draft's job would put it,
//! detached and marked, and gets its branch only from that job. An emptied or deleted draft, a start point that moved
//! and a draft nobody edits take it away again. On macOS `fast` clones a checkout instead.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::sync::{Arc, Condvar, Mutex};

use super::*;

/// In the worktree's own git folder: empty while the files are checked out, then the commit they are of. A worktree
/// with this file belongs to nobody yet.
const MARKER: &str = "ade-early";
const NO_HOOKS: [&str; 2] = ["-c", "core.hooksPath=/dev/null"];
/// `git hook run --ignore-missing` and the sparse settings a new worktree inherits.
const GIT: (u32, u32) = (2, 36);
/// How long a worktree waits after the last edit of its draft.
const KEPT: Duration = Duration::from_secs(300);
/// A draft is saved several times a second; its start point is looked at this often.
const CHECKED: Duration = Duration::from_secs(10);
/// The window empties a draft as it sends it, a moment before the job asks for the worktree.
const EMPTIED: Duration = Duration::from_secs(30);
const WATCHED: Duration = Duration::from_secs(5);
/// A marked worktree this old that no draft here has is one a crash left.
const LEFT: Duration = Duration::from_secs(3600);

struct Early {
    repo: PathBuf,
    path: PathBuf,
    start_from: String,
    /// The commit that is checked out, locked while it is. `None` when it could not be: the job then makes its own.
    commit: Mutex<Option<String>>,
}

struct Slot {
    checked: Option<Instant>,
    until: Instant,
    early: Option<Arc<Early>>,
}

/// By draft: the id of its thread, which is also the name of the worktree's folder.
struct Slots {
    drafts: BTreeMap<String, Slot>,
    watched: bool,
}

static SLOTS: Mutex<Slots> = Mutex::new(Slots { drafts: BTreeMap::new(), watched: false });

fn slots() -> MutexGuard<'static, Slots> {
    SLOTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The worktree folders, by draft, that something here makes, removes or hands to a job right now. A job that asked for
/// one just after its draft was given up would otherwise lose the files it goes on to use.
static HELD: (Mutex<BTreeSet<OsString>>, Condvar) = (Mutex::new(BTreeSet::new()), Condvar::new());

struct Hold(OsString);

fn draft_of(path: &Path) -> OsString {
    path.file_name().unwrap_or_default().to_os_string()
}

/// Waits until nobody else holds the worktree at `path`.
fn hold(path: &Path) -> Hold {
    let draft = draft_of(path);
    let mut held = HELD.1.wait_while(HELD.0.lock().unwrap(), |held| held.contains(&draft)).unwrap();
    held.insert(draft.clone());
    Hold(draft)
}

fn hold_if_free(path: &Path) -> Option<Hold> {
    let draft = draft_of(path);
    HELD.0.lock().unwrap().insert(draft.clone()).then(|| Hold(draft))
}

impl Drop for Hold {
    fn drop(&mut self) {
        HELD.0.lock().unwrap().remove(&self.0);
        HELD.1.notify_all();
    }
}

impl Early {
    fn commit(&self) -> MutexGuard<'_, Option<String>> {
        self.commit.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn discard(&self) {
        let _made = self.commit();
        let _held = hold(&self.path);
        discard(&self.repo, &self.path);
    }

    /// Git removes the worktree on its own time. Without `--force` it still deletes ignored files and commits of its own.
    fn leave(&self) {
        if !self.commit.try_lock().is_ok_and(|commit| commit.as_ref().is_some_and(|commit| untouched(&self.path, commit))) {
            return;
        }
        let mut command = git_command(&self.repo, &["worktree", "remove", &self.path.to_string_lossy()]);
        command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        let _ = spawn_in_group(&mut command);
    }
}

/// The draft of thread `draft` changed: its worktree, where `worktree_path` puts it, is made on a thread of its own, or
/// kept for longer when it is there already.
pub fn typed(draft: &str, root: PathBuf, project: PathBuf, layers: Layers) {
    let now = Instant::now();
    {
        let mut slots = slots();
        let slot = slots.drafts.entry(draft.to_string()).or_insert(Slot { checked: None, until: now, early: None });
        slot.until = now + KEPT;
        if slot.checked.is_some_and(|at| now.duration_since(at) < CHECKED) {
            return;
        }
        slot.checked = Some(now);
        if !std::mem::replace(&mut slots.watched, true) {
            std::thread::spawn(watch);
        }
    }
    let draft = draft.to_string();
    std::thread::spawn(move || refresh(&draft, &root, &project, &layers));
}

fn refresh(draft: &str, root: &Path, project: &Path, layers: &Layers) {
    let Ok(repo) = repo_of(project) else { return };
    if !plan::attached_folders(project, layers).is_empty() {
        return;
    }
    let Ok(file) = ProjectFile::read(&repo, layers) else { return };
    let current = git(&repo, &["branch", "--show-current"]).unwrap_or_default();
    let start_from = plan::preferred_base(&repo, plan::default_start(&repo, file.worktree.start_from.as_deref(), &current), layers);
    let Ok(tip) = commit_of(&repo, &start_from) else { return };
    let early = Arc::new(Early { path: worktree_path(root, &repo, draft), repo, start_from, commit: Mutex::default() });
    let mut commit = early.commit();
    let old = {
        let mut slots = slots();
        // Gone when the draft was sent or emptied in the meantime.
        let Some(slot) = slots.drafts.get_mut(draft) else { return };
        if let Some(known) = &slot.early {
            let moved = known.commit.try_lock().is_ok_and(|made| made.as_ref().is_some_and(|made| *made != tip));
            if known.path == early.path && known.start_from == early.start_from && !moved {
                return;
            }
        }
        slot.early.replace(early.clone())
    };
    if let Some(old) = old {
        old.discard();
    }
    *commit = make(&early, &file).ok();
}

fn commit_of(repo: &Path, reference: &str) -> Result<String, String> {
    git(repo, &["rev-parse", "--verify", "--quiet", "--end-of-options", &format!("{reference}^{{commit}}")])
}

fn make(Early { repo, path, start_from, .. }: &Early, file: &ProjectFile) -> Result<String, String> {
    let own = || Err("This project's worktrees are made by their own job.".to_string());
    if !fast::git_at_least(&git(repo, &["version"])?, GIT) || !file.worktree.sparse.is_empty() || custom::declared(repo, custom::CREATE)?.is_some() {
        return own();
    }
    let _held = hold(path);
    sweep(repo);
    // What a crash left of this very draft.
    discard(repo, path);
    if path.symlink_metadata().is_ok() {
        return own();
    }
    if let Some((remote, name)) = remote_branch(repo, start_from)? {
        // Offline, the local copy is the start point, as it is for the job.
        let _ = git_within(repo, &[&NO_HOOKS[..], &["fetch", "--end-of-options", remote, name]].concat(), NETWORK_LIMIT);
    }
    let commit = commit_of(repo, start_from)?;
    if job::sparse_patterns(repo, &commit)?.is_some() {
        return own();
    }
    let hookless = |dir: &Path, args: &[&str]| git(dir, &[&NO_HOOKS[..], args].concat());
    hookless(repo, &["worktree", "add", "--quiet", "--detach", "--no-checkout", &path.to_string_lossy(), &commit])?;
    let filled = (|| {
        let marker = git_folder(path).ok_or("The new worktree has no git folder.")?.join(MARKER);
        std::fs::write(&marker, "").map_err(|error| error.to_string())?;
        hookless(path, &["reset", "--hard", "--quiet", "--no-recurse-submodules"])?;
        // A repository whose files differ as soon as they are checked out: a change in them would go unnoticed.
        if !untouched(path, &commit) {
            return own();
        }
        std::fs::write(&marker, &commit).map_err(|error| error.to_string())?;
        Ok(commit)
    })();
    if filled.is_err() {
        let _ = remove(repo, path);
    }
    filled
}

fn git_folder(path: &Path) -> Option<PathBuf> {
    let link = std::fs::read_to_string(path.join(".git")).ok()?;
    Some(path.join(link.strip_prefix("gitdir: ")?.trim_end_matches(['\r', '\n'])))
}

fn marker(path: &Path) -> Option<PathBuf> {
    git_folder(path).map(|folder| folder.join(MARKER)).filter(|marker| marker.is_file())
}

/// Whether the worktree at `path` was made ahead of its thread: no list shows it.
pub(crate) fn waiting(path: &Path) -> bool {
    marker(path).is_some()
}

fn detached_at(path: &Path, commit: &str) -> bool {
    git(path, &["symbolic-ref", "--quiet", "HEAD"]).is_err() && git(path, &["rev-parse", "--verify", "--quiet", "HEAD"]).is_ok_and(|head| head == commit)
}

fn untouched(path: &Path, commit: &str) -> bool {
    detached_at(path, commit) && git(path, &["status", "--porcelain", "--untracked-files=all", "--ignored"]).is_ok_and(|changed| changed.is_empty())
}

fn remove(repo: &Path, path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    crate::windows::wait_unused(path, Duration::from_secs(10))?;
    git(repo, &["worktree", "remove", "--force", &path.to_string_lossy()]).map(drop)
}

/// Removes a worktree that still waits. One somebody worked in stays, from now on as a worktree like any other.
fn discard(repo: &Path, path: &Path) {
    let Some(marker) = marker(path) else { return };
    let Ok(commit) = std::fs::read_to_string(&marker) else { return };
    if !commit.is_empty() && !untouched(path, &commit) {
        let _ = std::fs::remove_file(marker);
        return;
    }
    // Emptied first: a removal that stops half-way goes on next time.
    let _ = std::fs::write(&marker, "");
    let _ = remove(repo, path);
}

fn sweep(repo: &Path) {
    let drafts: Vec<PathBuf> = slots().drafts.values().filter_map(|slot| slot.early.as_ref().map(|early| early.path.clone())).collect();
    for listed in plan::every_worktree(repo).unwrap_or_default() {
        let old = marker(&listed.path).and_then(|marker| marker.metadata().ok()?.modified().ok()?.elapsed().ok()).is_some_and(|age| age > LEFT);
        if old
            && !drafts.iter().any(|path| same_dir(path, &listed.path))
            && let Some(_held) = hold_if_free(&listed.path)
        {
            discard(repo, &listed.path);
        }
    }
}

/// The draft was emptied or its thread deleted.
pub fn abandon(draft: &str) {
    if let Some(slot) = slots().drafts.get_mut(draft) {
        slot.until = slot.until.min(Instant::now() + EMPTIED);
    }
}

fn watch() {
    loop {
        std::thread::sleep(WATCHED);
        expire(Instant::now());
        let mut slots = slots();
        if slots.drafts.is_empty() {
            slots.watched = false;
            return;
        }
    }
}

fn expire(now: Instant) {
    let gone = {
        let mut slots = slots();
        let (kept, gone): (BTreeMap<_, _>, BTreeMap<_, _>) = std::mem::take(&mut slots.drafts).into_iter().partition(|(_, slot)| slot.until > now);
        slots.drafts = kept;
        gone
    };
    for early in gone.into_values().filter_map(|slot| slot.early) {
        early.discard();
    }
}

/// Removes every worktree that waits: the setting was turned off.
pub fn clear() {
    let drafts = std::mem::take(&mut slots().drafts);
    for early in drafts.into_values().filter_map(|slot| slot.early) {
        early.discard();
    }
}

/// The app quits and removes the finished worktrees nobody worked in. The others stay for `sweep`.
pub fn stop() {
    let drafts = std::mem::take(&mut slots().drafts);
    for early in drafts.into_values().filter_map(|slot| slot.early) {
        early.leave();
    }
}

/// A waiting worktree its job asked for. Dropped without `take`, it is removed.
pub(super) struct Claimed {
    repo: PathBuf,
    path: PathBuf,
    marker: PathBuf,
    commit: String,
    taken: bool,
    _held: Hold,
}

/// The worktree that waits at `path`, its draft's id as the last part, once its checkout has ended. From here on no
/// draft has it.
pub(super) fn claim(repo: &Path, path: &Path) -> Option<Claimed> {
    let slot = path.file_name().and_then(|draft| slots().drafts.remove(draft.to_string_lossy().as_ref()));
    if let Some(early) = slot.and_then(|slot| slot.early) {
        drop(early.commit());
    }
    let held = hold(path);
    let marker = marker(path)?;
    let commit = std::fs::read_to_string(&marker).ok()?;
    Some(Claimed { repo: repo.to_path_buf(), path: path.to_path_buf(), marker, commit, taken: false, _held: held })
}

impl Claimed {
    pub(super) fn is_at(&self, commit: &str) -> bool {
        self.commit == commit && detached_at(&self.path, commit)
    }

    /// Puts the worktree on the new branch `branch`, then runs the hook `git worktree add` would have run.
    pub(super) fn take(mut self, branch: &str, hooks: &[&str]) -> Result<(), String> {
        self.taken = true;
        git(&self.path, &[&NO_HOOKS[..], &["checkout", "--quiet", "-b", branch]].concat())?;
        std::fs::remove_file(&self.marker).map_err(|error| format!("{}: {error}", self.marker.display()))?;
        let none = "0".repeat(self.commit.len());
        git(&self.path, &[hooks, &["hook", "run", "--ignore-missing", "post-checkout", "--", &none, &self.commit, "1"]].concat()).map(drop)
    }
}

impl Drop for Claimed {
    fn drop(&mut self) {
        if !self.taken {
            discard(&self.repo, &self.path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_support::*;
    use super::*;

    fn type_in(repo: &Path, draft: &str) {
        typed(draft, app_root(repo), repo.to_path_buf(), Layers::default());
    }

    /// Lets the next edit look at the start point at once.
    fn recheck(draft: &str) {
        slots().drafts.get_mut(draft).unwrap().checked = None;
    }

    fn path_of(repo: &Path, draft: &str) -> PathBuf {
        worktree_path(&app_root(repo), repo, draft)
    }

    fn ready(repo: &Path, draft: &str) -> bool {
        marker(&path_of(repo, draft)).is_some_and(|marker| std::fs::read_to_string(marker).is_ok_and(|commit| !commit.is_empty()))
    }

    fn type_until_ready(repo: &Path, draft: &str) {
        type_in(repo, draft);
        wait_for("the early worktree", || ready(repo, draft));
    }

    fn send(repo: &Path, draft: &str) -> Result<Worktree, String> {
        create(&Creation::new(repo, &path_of(repo, draft), draft, "main"), &app_root(repo), &Layers::default(), None, &mut |_| {})
    }

    /// Everything git lists next to the main checkout, and the branches.
    fn left(repo: &Path) -> (usize, String) {
        (plan::every_worktree(repo).unwrap().len(), git(repo, &["branch", "--list", "--format=%(refname:short)"]).unwrap())
    }

    /// Ends the wait of `draft` alone: other tests share the process under `cargo test`.
    fn let_expire(draft: &str) {
        slots().drafts.get_mut(draft).unwrap().until = Instant::now();
        expire(Instant::now());
    }

    #[test]
    fn a_sent_draft_finds_its_files_checked_out_and_gets_its_branch() {
        let repo = repo("ahead-sent");
        type_until_ready(&repo, "ahead-sent");
        let path = path_of(&repo, "ahead-sent");
        assert_eq!(std::fs::read_to_string(path.join("README.md")).unwrap().lines().count(), 2);
        assert_eq!(left(&repo), (1, "main".into()), "no branch before the message is sent");
        assert!(plan::list_worktrees(&repo).unwrap().is_empty(), "no list shows it");
        let made = path.join("README.md").metadata().unwrap().modified().unwrap();

        let worktree = send(&repo, "ahead-sent").unwrap();
        assert_eq!(worktree.path, path);
        assert_eq!(path.join("README.md").metadata().unwrap().modified().unwrap(), made, "the files were not written again");
        assert_eq!(git(&path, &["branch", "--show-current"]).unwrap(), worktree.branch);
        assert!(uncommitted(&path).unwrap().is_empty());
        assert!(Worktree::of(&path).unwrap().made_by_ade());
        assert_eq!(plan::list_worktrees(&repo).unwrap().len(), 1);
        assert!(!slots().drafts.contains_key("ahead-sent"));
    }

    #[test]
    fn a_plan_does_not_take_the_waiting_worktree_for_another_session() {
        let repo = repo("ahead-plan");
        type_until_ready(&repo, "ahead-plan");
        let pick = plan::Pick::New { start_from: String::new(), prefix: None, repositories: Vec::new() };
        let plan = plan::plan(&app_root(&repo), &repo, &Layers::default(), &pick, "ahead-plan", &[]).unwrap();
        assert_eq!(plan.problems, Vec::<String>::new());
        assert_eq!(PathBuf::from(plan.path), path_of(&repo, "ahead-plan"));
        let_expire("ahead-plan");
    }

    #[test]
    fn an_abandoned_draft_leaves_no_worktree_and_no_branch() {
        let repo = repo("ahead-abandoned");
        type_until_ready(&repo, "ahead-abandoned");
        expire(Instant::now());
        assert!(ready(&repo, "ahead-abandoned"), "a draft somebody types in keeps it");
        abandon("ahead-abandoned");
        assert!(slots().drafts["ahead-abandoned"].until <= Instant::now() + EMPTIED);
        let_expire("ahead-abandoned");
        assert_eq!(left(&repo), (0, "main".into()));
        assert!(!path_of(&repo, "ahead-abandoned").exists());
    }

    #[test]
    fn a_worktree_its_job_has_asked_for_is_not_removed_by_an_older_decision() {
        let repo = repo("ahead-claimed");
        type_until_ready(&repo, "ahead-claimed");
        let path = path_of(&repo, "ahead-claimed");
        // The draft's time was over and its slot gone just before the job came.
        let early = slots().drafts.remove("ahead-claimed").unwrap().early.unwrap();
        let claimed = claim(&repo, &path).unwrap();
        let late = std::thread::spawn(move || early.discard());
        std::fs::File::options().write(true).open(marker(&path).unwrap()).unwrap().set_modified(std::time::SystemTime::now() - LEFT - Duration::from_secs(60)).unwrap();
        sweep(&repo);
        std::thread::sleep(Duration::from_millis(300));
        assert!(ready(&repo, "ahead-claimed"));
        claimed.take("ahead-claimed", &[]).unwrap();
        late.join().unwrap();
        assert!(path.join("README.md").exists());
        assert_eq!(git(&path, &["branch", "--show-current"]).unwrap(), "ahead-claimed");
    }

    #[test]
    fn a_job_waits_for_a_removal_that_still_runs() {
        let repo = repo("ahead-removal");
        type_until_ready(&repo, "ahead-removal");
        let path = path_of(&repo, "ahead-removal");
        slots().drafts.remove("ahead-removal");
        let removal = hold(&path);
        let (sent, claimed) = std::sync::mpsc::channel();
        let job = (repo.clone(), path.clone());
        std::thread::spawn(move || sent.send(claim(&job.0, &job.1).is_none()));
        assert!(claimed.recv_timeout(Duration::from_millis(300)).is_err());
        discard(&repo, &path);
        drop(removal);
        assert!(claimed.recv_timeout(Duration::from_secs(20)).unwrap(), "nothing is left to take");
    }

    #[test]
    fn quitting_removes_only_a_worktree_nobody_worked_in() {
        let repo = repo("ahead-quit");
        let quit = |draft: &str| slots().drafts.remove(draft).unwrap().early.unwrap().leave();
        for draft in ["quit-clean", "quit-ignored", "quit-commit"] {
            type_until_ready(&repo, draft);
        }
        std::fs::write(repo.join(".git/info/exclude"), "kept.log\n").unwrap();
        std::fs::write(path_of(&repo, "quit-ignored").join("kept.log"), "work").unwrap();
        std::fs::write(path_of(&repo, "quit-commit").join("work.txt"), "work").unwrap();
        commit_all(&path_of(&repo, "quit-commit"), "work");
        quit("quit-ignored");
        quit("quit-commit");
        quit("quit-clean");
        wait_for("the removal", || !path_of(&repo, "quit-clean").exists());
        std::thread::sleep(Duration::from_millis(300));
        assert!(path_of(&repo, "quit-ignored").join("kept.log").exists());
        assert!(path_of(&repo, "quit-commit").join("work.txt").exists());
    }

    #[test]
    fn a_changed_start_point_replaces_the_worktree_and_leaves_no_branch() {
        let repo = repo("ahead-moved");
        type_until_ready(&repo, "ahead-moved");
        git(&repo, &["checkout", "--quiet", "-b", "other"]).unwrap();
        std::fs::write(repo.join("other.txt"), "other").unwrap();
        commit_all(&repo, "other");
        recheck("ahead-moved");
        type_in(&repo, "ahead-moved");
        wait_for("the worktree of the other branch", || ready(&repo, "ahead-moved") && path_of(&repo, "ahead-moved").join("other.txt").exists());
        assert_eq!(left(&repo), (1, "main\nother".into()));

        // The same branch, one commit further.
        std::fs::write(repo.join("next.txt"), "next").unwrap();
        commit_all(&repo, "next");
        recheck("ahead-moved");
        type_in(&repo, "ahead-moved");
        wait_for("the worktree of the new commit", || ready(&repo, "ahead-moved") && path_of(&repo, "ahead-moved").join("next.txt").exists());
        let_expire("ahead-moved");
        assert_eq!(left(&repo), (0, "main\nother".into()));
    }

    #[test]
    fn a_commit_after_the_last_edit_is_checked_out_by_the_job() {
        let repo = repo("ahead-late");
        type_until_ready(&repo, "ahead-late");
        std::fs::write(repo.join("late.txt"), "late").unwrap();
        commit_all(&repo, "late");
        let worktree = send(&repo, "ahead-late").unwrap();
        assert!(worktree.path.join("late.txt").exists());
        assert_eq!(worktree.base, git(&repo, &["rev-parse", "main"]).unwrap());
        assert_eq!(left(&repo).0, 1);
    }

    #[test]
    fn a_job_waits_for_a_checkout_that_still_runs() {
        let repo = repo("ahead-early-send");
        type_in(&repo, "ahead-early-send");
        let worktree = send(&repo, "ahead-early-send").unwrap();
        assert!(worktree.path.join("README.md").exists());
        assert_eq!(left(&repo).0, 1);
    }

    #[test]
    fn a_file_somebody_wrote_keeps_an_abandoned_worktree_and_shows_it() {
        let repo = repo("ahead-touched");
        type_until_ready(&repo, "ahead-touched");
        let path = path_of(&repo, "ahead-touched");
        std::fs::write(path.join("work.txt"), "work").unwrap();
        let_expire("ahead-touched");
        assert!(path.join("work.txt").exists());
        assert_eq!(plan::list_worktrees(&repo).unwrap().len(), 1);
        assert!(send(&repo, "ahead-touched").unwrap_err().contains("already exists"));
        assert!(path.join("work.txt").exists());
    }

    #[test]
    fn what_a_crash_left_goes_when_the_next_draft_is_typed() {
        let repo = repo("ahead-crash");
        for draft in ["crash-old", "crash-new", "crash-half"] {
            type_until_ready(&repo, draft);
            slots().drafts.remove(draft);
        }
        let age = |draft: &str| {
            let marker = std::fs::File::options().write(true).open(marker(&path_of(&repo, draft)).unwrap()).unwrap();
            marker.set_modified(std::time::SystemTime::now() - LEFT - Duration::from_secs(60)).unwrap();
        };
        // The crash came in the middle of a checkout: no commit yet, and a file is missing.
        std::fs::write(marker(&path_of(&repo, "crash-half")).unwrap(), "").unwrap();
        std::fs::remove_file(path_of(&repo, "crash-half").join("README.md")).unwrap();
        age("crash-half");
        age("crash-old");
        type_until_ready(&repo, "crash-next");
        assert!(!path_of(&repo, "crash-old").exists());
        assert!(!path_of(&repo, "crash-half").exists());
        assert!(path_of(&repo, "crash-new").exists(), "another running app may still have it");
        // The draft itself is still there after the restart, and sending it takes what waits.
        assert!(send(&repo, "crash-new").is_ok());
        let_expire("crash-next");
        assert_eq!(left(&repo).0, 1);
    }

    #[test]
    fn a_project_with_a_sparse_checkout_or_its_own_layout_waits_for_the_job() {
        for (name, file, text) in [
            ("ahead-sparse", "agent.json", r#"{"worktree": {"sparse": ["app"]}}"#),
            ("ahead-patterns", "t3.json", r#"{"worktreeSparsePatternsPath": "README.md"}"#),
            ("ahead-layout", "t3.json", r#"{"worktreeLayout": {"create": "true", "remove": "true"}}"#),
        ] {
            let repo = repo(name);
            std::fs::write(repo.join(file), text).unwrap();
            commit_all(&repo, "settings");
            type_in(&repo, name);
            let made = || slots().drafts[name].early.clone();
            wait_for("the attempt", || made().is_some());
            assert_eq!(*made().unwrap().commit(), None, "{name}");
            assert_eq!(left(&repo).0, 0, "{name}");
            slots().drafts.remove(name);
        }
    }

    #[test]
    #[cfg(unix)]
    fn the_post_checkout_hook_runs_once_on_the_branch_of_the_thread() {
        use std::os::unix::fs::PermissionsExt as _;
        let repo = repo("ahead-hook");
        let hook = repo.join(".git/hooks/post-checkout");
        std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
        let log = repo.parent().unwrap().join("hook.log");
        std::fs::write(&hook, format!("#!/bin/sh\necho \"$1 $3 $(git branch --show-current)\" >> '{}'\n", log.display())).unwrap();
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
        type_until_ready(&repo, "ahead-hook");
        assert!(!log.exists(), "nothing of the project runs while the message is typed");
        let worktree = send(&repo, "ahead-hook").unwrap();
        assert_eq!(std::fs::read_to_string(&log).unwrap(), format!("{} 1 {}\n", "0".repeat(40), worktree.branch));
    }
}
