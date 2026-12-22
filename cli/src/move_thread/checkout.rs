//! A private Git directory borrows the project's objects, with its own index,
//! refs and object writes. Two temporary commits preserve the index and the
//! working tree separately. The receiving worktree ends on their real parent.
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::{MAX_BYTES, excluded, git_command, listing_command, reject_secret};
mod lfs;

const LARGE: &str = "The transfer exceeds 50 MiB. Push the branch, remove large new files or add the project on the destination first.";
const REPO: &str = "Select the same Git project on the other computer. A project needs at least one commit.";
const BRANCH: &str = "The destination branch has commits that this thread lacks. Reconcile the branches before moving.";
const LFS: &str = "Stage LFS renames and deletions. Commit and push new or edited LFS content before moving.";
const GITLINK: &str = "Commit and push submodule changes and the parent gitlink before moving. This transfer skips submodule checkouts.";
const SNAPSHOT: &str = "refs/heads/thread-snapshot";
const EXTRA: &str = "refs/heads/t3code/moved/";
const CARRY: &str = "refs/heads/thread-carry/";
const BAD: &str = "The Git transfer is incomplete. Check the project and retry.";

fn object(id: &str) -> bool {
    matches!(id.len(), 40 | 64) && id.bytes().all(|b| b.is_ascii_hexdigit())
}

fn command(mut cmd: Command, args: &[&str]) -> Result<Vec<u8>, String> {
    let result = cmd.args(args).output().map_err(|e| format!("Cannot run Git: {e}"))?;
    if !result.status.success() {
        // Git errors may quote paths, configuration values or repository URLs.
        return Err(format!("Git could not finish {}. Check the project and available space, then try again.", args[0]));
    }
    Ok(result.stdout)
}

fn run(cmd: Command, args: &[&str]) -> Result<String, String> {
    String::from_utf8(command(cmd, args)?).map(|s| s.trim_end_matches(['\r', '\n']).to_owned()).map_err(|_| BAD.into())
}

fn git(cwd: &Path, args: &[&str]) -> Result<String, String> {
    run(git_command(cwd), args)
}

fn arg(path: &Path) -> Result<&str, String> {
    path.to_str().filter(|s| !s.contains(['\n', '\r'])).ok_or_else(|| BAD.into())
}

fn root(cwd: &Path) -> Result<PathBuf, String> {
    git(cwd, &["rev-parse", "--show-toplevel"]).map(PathBuf::from).map_err(|_| REPO.into())
}

fn tip(cwd: &Path) -> Result<String, String> {
    git(cwd, &["rev-parse", "--verify", "HEAD^{commit}"]).map_err(|_| REPO.into())
}

fn branch(cwd: &Path) -> Result<String, String> {
    git(cwd, &["branch", "--show-current"])
}

fn valid_ref(cwd: &Path, reference: &str) -> bool {
    reference.starts_with("refs/heads/") && !reference.starts_with("refs/heads/-") && git(cwd, &["check-ref-format", reference]).is_ok()
}

pub(super) fn moved_branch(name: &str) -> bool {
    name.strip_prefix("t3code/moved/")
        .and_then(|rest| rest.split_once('/'))
        .is_some_and(|(id, index)| !id.is_empty() && id.len() <= 16 && id.bytes().all(|b| b.is_ascii_hexdigit()) && !index.is_empty() && index.len() <= 4 && index.bytes().all(|b| b.is_ascii_digit()))
}

fn object_dir(cwd: &Path) -> Result<String, String> {
    let folder = git(cwd, &["rev-parse", "--path-format=absolute", "--git-path", "objects"])?;
    if folder.contains(['\r', '\n']) || folder.contains(if cfg!(windows) { ';' } else { ':' }) {
        return Err("The repository path cannot be used as a temporary Git object source.".into());
    }
    Ok(folder)
}

/// Never add the source project's config, hooks, remote addresses or indexes to
/// the transfer. Neither working repository sees these intermediate refs.
struct Store {
    dir: PathBuf,
    source: Option<String>,
}

impl Store {
    fn new(staging: &Path, repo: Option<&Path>, format: &str) -> Result<Self, String> {
        let dir = staging.join("objects.git");
        if !matches!(format, "sha1" | "sha256") {
            return Err(BAD.into());
        }
        git(staging, &["init", "--bare", "--quiet", &format!("--object-format={format}"), arg(&dir)?])?;
        Ok(Self { dir, source: repo.map(object_dir).transpose()? })
    }

    fn command(&self) -> Command {
        let mut git = git_command(&self.dir);
        git.arg("--git-dir").arg(&self.dir).env("GIT_AUTHOR_NAME", "Agent").env("GIT_COMMITTER_NAME", "Agent").env("GIT_AUTHOR_EMAIL", "move@localhost").env("GIT_COMMITTER_EMAIL", "move@localhost");
        if let Some(objects) = &self.source {
            git.env("GIT_ALTERNATE_OBJECT_DIRECTORIES", objects);
        }
        git
    }

    fn tree(&self, repo: &Path) -> Command {
        let mut cmd = self.command();
        cmd.current_dir(repo).arg("--work-tree").arg(repo).args(["-c", "core.bare=false", "--literal-pathspecs"]);
        cmd
    }

    fn git(&self, args: &[&str]) -> Result<String, String> {
        run(self.command(), args)
    }

    fn commit(&self, tree: &str, parent: &str, message: &str) -> Result<String, String> {
        self.git(&["commit-tree", tree, "-p", parent, "-m", message])
    }

    /// Validate every object being sent, including earlier unpushed commits.
    /// Stream cat-file instead of expanding a compressed bundle into memory.
    fn inspect(&self, revisions: &[&str]) -> Result<(), String> {
        let mut args = vec!["rev-list", "--objects"];
        args.extend_from_slice(revisions);
        let objects = self.git(&args)?;
        let mut ids = String::new();
        for line in objects.lines() {
            let (id, name) = line.split_once(' ').unwrap_or((line, ""));
            if !object(id) {
                return Err(BAD.into());
            }
            if name.split('/').any(excluded) {
                return Err(super::SECRET.into());
            }
            ids.push_str(id);
            ids.push('\n');
        }
        self.batch(&ids, |_, kind, bytes| {
            if matches!(kind, "blob" | "commit") {
                reject_secret(bytes)?;
            }
            Ok(())
        })
    }

    fn batch(&self, ids: &str, mut visit: impl FnMut(&str, &str, &[u8]) -> Result<(), String>) -> Result<(), String> {
        if ids.is_empty() {
            return Ok(());
        }
        let input = self.dir.join("inspect");
        fs::write(&input, ids).map_err(|e| e.to_string())?;
        let mut child =
            self.command().args(["cat-file", "--batch"]).stdin(fs::File::open(input).map_err(|e| e.to_string())?).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| e.to_string())?;
        let mut out = BufReader::new(child.stdout.take().unwrap());
        let result: Result<(), String> = (|| {
            for id in ids.lines() {
                let mut header = String::new();
                out.read_line(&mut header).map_err(|_| BAD)?;
                let mut parts = header.split_whitespace();
                if parts.next() != Some(id) {
                    return Err(BAD.into());
                }
                let kind = parts.next().ok_or(BAD)?;
                let size = parts.next().and_then(|n| n.parse::<usize>().ok()).ok_or(BAD)?;
                if size > MAX_BYTES {
                    return Err(LARGE.into());
                }
                let mut bytes = vec![0; size + 1];
                out.read_exact(&mut bytes).map_err(|_| BAD)?;
                visit(id, kind, &bytes[..size])?;
            }
            Ok(())
        })();
        if result.is_err() {
            let _ = child.kill();
        }
        let exit = child.wait().map_err(|e| e.to_string())?;
        result?;
        if !exit.success() {
            return Err(BAD.into());
        }
        Ok(())
    }

    /// The source index can be split, sparse or associated with another
    /// worktree. Read its portable NUL-delimited entries instead of copying it.
    fn snapshot(&self, repo: &Path, extra: bool, bases: &[String]) -> Result<String, String> {
        super::ready(repo)?;
        let head = tip(repo)?;
        let index = git(repo, &["ls-files", "--stage", "-z"])?;
        if !git(repo, &["ls-files", "--unmerged", "-z"])?.is_empty() {
            return Err("Resolve merge conflicts before moving this thread.".into());
        }
        let mut links = HashSet::new();
        for entry in index.split_terminator('\0') {
            if entry.starts_with("160000 ") {
                links.insert(entry.split_once('\t').ok_or(BAD)?.1);
            }
        }
        if !links.is_empty() || git(repo, &["ls-tree", "-r", "HEAD"])?.lines().any(|entry| entry.starts_with("160000 ")) {
            for base in ["HEAD", "--cached"] {
                let changes = git(repo, &["diff", "--raw", "--no-renames", "--no-ext-diff", "--ignore-submodules=none", base])?;
                if changes.lines().any(|line| line.starts_with(":160000 ") || line.contains(" 160000 ")) {
                    return Err(GITLINK.into());
                }
            }
            // The gitlink contains only a commit id. A pointer in the child
            // repository cannot be materialised by the parent's transfer.
            for name in &links {
                let child = repo.join(name);
                if !child.join(".git").try_exists().map_err(|_| GITLINK)? {
                    continue;
                }
                let status = git_command(&child)
                    .args(["grep", "-q", "-I", "--no-textconv", "-E", r"^version https://(git-lfs[.]github[.]com|hawser[.]github[.]com)/spec/v1$", "HEAD", "--"])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .map_err(|_| GITLINK)?;
                match status.code() {
                    Some(0) => return Err(LFS.into()),
                    Some(1) => (),
                    _ => return Err(GITLINK.into()),
                }
            }
        }
        let file = self.dir.join("staged");
        fs::write(&file, index.as_bytes()).map_err(|e| e.to_string())?;
        run(self.tree(repo), &["read-tree", "--empty"])?;
        let mut update = self.tree(repo);
        update.stdin(fs::File::open(&file).map_err(|e| e.to_string())?);
        run(update, &["update-index", "-z", "--index-info"])?;
        let staged = run(self.tree(repo), &["write-tree"])?;
        let pointers = lfs::checked(self, repo, &head, &staged, bases)?;
        let changed = git(repo, &["diff", "--no-ext-diff", "--no-renames", "--name-only", "--ignore-submodules=all", "-z"])?;
        let new = run(listing_command(repo), &["ls-files", "-z", "--others", "--exclude-standard"])?;
        let mut paths = Vec::new();
        for (tracked, names) in [(true, changed.as_str()), (false, new.as_str())] {
            for name in names.split_terminator('\0') {
                if name.split('/').any(excluded) {
                    if tracked {
                        return Err(super::SECRET.into());
                    }
                    continue;
                }
                if name.ends_with('/') || links.iter().any(|link| name.strip_prefix(link).is_some_and(|suffix| suffix.starts_with('/'))) {
                    return Err(GITLINK.into());
                }
                let path = repo.join(name);
                if let Some(pointer) = pointers.get(name) {
                    if !pointer.matches(&path) {
                        return Err(LFS.into());
                    }
                    // A clean smudged asset is represented by its staged pointer.
                    continue;
                }
                if let Ok(meta) = fs::symlink_metadata(&path)
                    && (!meta.is_file() || meta.len() > MAX_BYTES as u64)
                {
                    return Err(if meta.is_file() { LARGE } else { "A new link, nested repository or special file cannot move." }.into());
                }
                paths.extend_from_slice(name.as_bytes());
                paths.push(0);
            }
        }
        if !paths.is_empty() {
            fs::write(&file, &paths).map_err(|e| e.to_string())?;
            let mut attributes = self.tree(repo);
            attributes.stdin(fs::File::open(&file).map_err(|e| e.to_string())?);
            if run(attributes, &["check-attr", "-z", "--stdin", "filter"])?.contains("\0lfs\0") {
                return Err(LFS.into());
            }
            run(self.tree(repo), &["add", "--force", "--all", "--pathspec-file-nul", &format!("--pathspec-from-file={}", arg(&file)?)])?;
        }
        let tree = run(self.tree(repo), &["write-tree"])?;
        if tree != staged && lfs::pointers(self, &tree)? != pointers {
            return Err(LFS.into());
        }
        if tip(repo)? != head || git(repo, &["ls-files", "--stage", "-z"])? != index {
            return Err("The branch or index changed during the transfer. Wait for it to finish and try again.".into());
        }
        let original = self.git(&["rev-parse", &format!("{head}^{{tree}}")])?;
        let parent = if extra && (staged == original || staged == tree) { head } else { self.commit(&staged, &head, "Staged changes before moving")? };
        if extra && (tree == staged && staged == original) { Ok(parent) } else { self.commit(&tree, &parent, "Working tree before moving") }
    }
}

pub(super) fn source(cwd: &Path) -> Result<(PathBuf, String, String), String> {
    let repo = root(cwd)?;
    super::ready(&repo)?;
    Ok((repo, branch(cwd)?, tip(cwd)?))
}

/// Emit the old bundle and patch names from the very same immutable, scanned
/// trees as a modern handoff. New files are additions in the unstaged patch.
/// Applying that patch without --index leaves those files untracked.
pub(super) fn legacy(repo: &Path, staging: &Path) -> Result<(), String> {
    let (repo, branch, head) = source(repo)?;
    let store = Store::new(staging, Some(&repo), &git(&repo, &["rev-parse", "--show-object-format"])?)?;
    let working = store.snapshot(&repo, false, &[])?;
    let staged = store.git(&["rev-parse", &format!("{working}^")])?;
    if store.git(&["rev-parse", &format!("{staged}^")])? != head {
        return Err(BAD.into());
    }
    store.inspect(&[&working])?;
    store.git(&["update-ref", "HEAD", &head])?;
    store.git(&["bundle", "create", arg(&staging.join(super::BUNDLE))?, "HEAD"])?;
    reject_secret(branch.as_bytes())?;
    super::write(&staging.join(super::BRANCH), &branch)?;
    let mut total = fs::metadata(staging.join(super::BUNDLE)).map_err(|e| e.to_string())?.len();
    for (name, old, new) in [(super::STAGED, &head, &staged), (super::UNSTAGED, &staged, &working)] {
        let output = staging.join(name);
        store.git(&["diff", "--no-ext-diff", "--no-renames", "--no-textconv", "--binary", "--output", arg(&output)?, old, new, "--"])?;
        total += fs::metadata(output).map_err(|e| e.to_string())?.len();
    }
    if total > MAX_BYTES as u64 {
        return Err(LARGE.into());
    }
    fs::remove_dir_all(store.dir).map_err(|e| e.to_string())
}

/// Only advertise commit ids. In particular neither server needs to see the
/// other's remote urls or credentials, even when adding a new project.
pub(super) fn bases(project: &Path) -> Result<Vec<String>, String> {
    if crate::process::canonicalize(root(project)?).ok() != crate::process::canonicalize(project).ok() {
        return Err(REPO.into());
    }
    let mut ids = vec![tip(project)?];
    let refs = git(project, &["for-each-ref", "--count=128", "--format=%(objectname)", "refs/heads", "refs/remotes"])?;
    ids.extend(refs.lines().filter(|id| object(id)).map(String::from));
    ids.sort();
    ids.dedup();
    Ok(ids)
}

pub(super) enum Extra {
    Checkout { label: String, branch: String, dir: PathBuf },
    Existing(String),
}

fn branch_tip(store: &Store, repo: &Path, bases: &[String], extra: &Extra, report: &mut String) -> Result<Option<(String, String)>, String> {
    match extra {
        Extra::Existing(branch) => {
            if !moved_branch(branch) {
                return Err(BAD.into());
            }
            let name = format!("refs/heads/{branch}");
            let commit = git(repo, &["rev-parse", "--verify", &format!("{name}^{{commit}}")])
                .map_err(|_| format!("The earlier subagent branch {branch} is missing from this project. Restore it before moving."))?;
            Ok(Some((branch.clone(), commit)))
        }
        Extra::Checkout { label, branch, dir } => {
            if !moved_branch(branch) {
                return Err(BAD.into());
            }
            let Ok(root) = root(dir) else {
                report.push_str(&format!("{label}: the checkout is unavailable and stayed on the source computer.\n"));
                return Ok(None);
            };
            if root == repo {
                return Ok(None);
            }
            if object_dir(&root)? != object_dir(repo)? {
                report.push_str(&format!("{label}: the checkout belongs to another project and stayed on the source computer.\n"));
                return Ok(None);
            }
            let commit = match store.snapshot(&root, true, bases) {
                Ok(commit) => commit,
                Err(reason) if matches!(reason.as_str(), LFS | LARGE | GITLINK | super::SECRET) => {
                    report.push_str(&format!("{label}: this checkout stayed on the source computer. {reason}\n"));
                    return Ok(None);
                }
                Err(error) => return Err(error),
            };
            if commit == tip(&root)? {
                if git(repo, &["merge-base", "--is-ancestor", &commit, "HEAD"]).is_ok() {
                    return Ok(None);
                }
                if git(repo, &["rev-list", "--max-count=1", &commit, "--not", "--remotes"])?.is_empty() {
                    report.push_str(&format!("{label}: remote commit {commit}.\n"));
                    return Ok(None);
                }
            }
            Ok(Some((branch.clone(), commit)))
        }
    }
}

pub(super) fn pack(repo: &Path, staging: &Path, bases: &[String], extras: &[Extra], report: &mut String) -> Result<Vec<u8>, String> {
    let store = Store::new(staging, Some(repo), &git(repo, &["rev-parse", "--show-object-format"])?)?;
    let snapshot = store.snapshot(repo, false, bases)?;
    store.git(&["update-ref", SNAPSHOT, &snapshot])?;
    let mut references = vec![SNAPSHOT.to_owned()];
    for id in bases {
        if object(id) && store.git(&["cat-file", "-e", &format!("{id}^{{commit}}")]).is_ok() {
            references.push(format!("^{id}"));
        }
    }
    if extras.len() > 500 {
        return Err("Too many subagent branches. Archive old branches before moving this thread.".into());
    }
    let mut carried = Vec::new();
    for extra in extras {
        let Some((branch, commit)) = branch_tip(&store, repo, bases, extra, report)? else { continue };
        let reference = format!("{CARRY}{}", branch.strip_prefix("t3code/moved/").ok_or(BAD)?);
        // A bundle omits a named commit already reachable from a prerequisite.
        // Wrap it only for transport and restore the exact original ref at import.
        let tree = store.git(&["rev-parse", &format!("{commit}^{{tree}}")])?;
        let wrapper = store.commit(&tree, &commit, "Transfer subagent branch")?;
        store.git(&["update-ref", &reference, &wrapper])?;
        references.push(reference);
        carried.push((branch, extra));
    }
    loop {
        match bundle(&store, staging, &references) {
            Ok(bytes) => {
                for (branch, extra) in carried {
                    if let Extra::Checkout { label, .. } = extra {
                        report.push_str(&format!("{label}: checkout on {branch}.\n"));
                    }
                }
                return Ok(bytes);
            }
            Err(error) if matches!(error.as_str(), LARGE | super::SECRET) && carried.iter().any(|(_, extra)| matches!(extra, Extra::Checkout { .. })) => {
                let at = carried.iter().rposition(|(_, extra)| matches!(extra, Extra::Checkout { .. })).ok_or(BAD)?;
                references.remove(references.len() - carried.len() + at);
                if let (_, Extra::Checkout { label, .. }) = carried.remove(at) {
                    report.push_str(&format!("{label}: the checkout stayed on the source computer. {error}\n"));
                }
            }
            Err(error) => return Err(error),
        }
    }
}

fn bundle(store: &Store, staging: &Path, references: &[String]) -> Result<Vec<u8>, String> {
    let revisions = references.iter().map(String::as_str).collect::<Vec<_>>();
    store.inspect(&revisions)?;
    let file = staging.join(super::BUNDLE);
    let mut args = vec!["bundle", "create", arg(&file)?];
    args.extend(revisions);
    store.git(&args)?;
    if file.metadata().map_err(|e| e.to_string())?.len() > MAX_BYTES as u64 {
        return Err(LARGE.into());
    }
    fs::read(file).map_err(|e| e.to_string())
}

pub(super) struct Target<'a> {
    pub project: &'a Path,
    pub cwd: &'a Path,
    pub branch: &'a str,
    pub tip: &'a str,
    pub add: bool,
}

/// Worktree and refs are provisional until the fully replayable conversation
/// is published. Roll back only refs that still point at the value we wrote.
pub(super) struct Checkout<'a> {
    project: &'a Path,
    cwd: &'a Path,
    added: bool,
    attached: bool,
    committed: bool,
    refs: BTreeMap<String, (String, Option<String>)>,
    pub detached: bool,
    pub extra: Vec<String>,
}

impl Checkout<'_> {
    pub fn commit(mut self) {
        self.committed = true;
    }
}

impl Drop for Checkout<'_> {
    fn drop(&mut self) {
        if self.committed {
            return;
        }
        if self.attached
            && let Ok(cwd) = arg(self.cwd)
        {
            let _ = git(self.project, &["worktree", "remove", "--force", cwd]);
        }
        if self.added {
            let _ = fs::remove_dir_all(self.project);
        } else {
            for (name, (new, before)) in &self.refs {
                if let Some(old) = before {
                    let _ = git(self.project, &["update-ref", name, old, new]);
                } else {
                    let _ = git(self.project, &["update-ref", "-d", name, new]);
                }
            }
        }
    }
}

/// A checked-out main branch is deliberately left alone. A moved subagent
/// branch, in contrast, is part of the promised handoff and may not be lost.
pub(super) fn install<'a>(target: Target<'a>, staging: &Path, bytes: &[u8]) -> Result<Checkout<'a>, String> {
    let Target { project, cwd, branch, tip, add } = target;
    if bytes.len() > MAX_BYTES || !object(tip) || !project.is_absolute() || !cwd.is_absolute() || cwd.try_exists().map_err(|e| e.to_string())? {
        return Err(BAD.into());
    }
    let format = if tip.len() == 64 { "sha256" } else { "sha1" };
    let file = staging.join(super::BUNDLE);
    fs::write(&file, bytes).map_err(|e| e.to_string())?;
    let store = Store::new(staging, (!add).then_some(project), format)?;
    let refs = store.git(&["bundle", "unbundle", arg(&file)?])?;
    let mut received = BTreeMap::new();
    for row in refs.lines() {
        let (id, name) = row.split_once(' ').ok_or(BAD)?;
        if !object(id) || !valid_ref(staging, name) {
            return Err(BAD.into());
        }
        let (name, id) = if let Some(suffix) = name.strip_prefix(CARRY) { (format!("{EXTRA}{suffix}"), store.git(&["rev-parse", &format!("{id}^")])?) } else { (name.to_owned(), id.to_owned()) };
        if !(name == SNAPSHOT || name.strip_prefix("refs/heads/").is_some_and(moved_branch)) || received.len() > 500 || received.insert(name, id).is_some() {
            return Err(BAD.into());
        }
    }
    let snapshot = received.remove(SNAPSHOT).ok_or(BAD)?;
    let staged = store.git(&["rev-parse", &format!("{snapshot}^")])?;
    if store.git(&["rev-parse", &format!("{staged}^")])? != tip {
        return Err(BAD.into());
    }
    let mut checkout = Checkout { project, cwd, added: false, attached: false, committed: false, refs: BTreeMap::new(), detached: true, extra: Vec::new() };
    let mut occupied = HashSet::new();
    if !add {
        let current = super::checkout::tip(project)?;
        store.git(&["merge-base", tip, &current]).map_err(|_| REPO)?;
        let list = git(project, &["worktree", "list", "--porcelain", "-z"])?;
        occupied.extend(list.split('\0').filter_map(|row| row.strip_prefix("branch ")).map(String::from));
    }
    checkout.extra = received.keys().map(|name| name.trim_start_matches("refs/heads/").to_owned()).collect();
    let main = format!("refs/heads/{branch}");
    if !branch.is_empty() && !occupied.contains(&main) {
        if !valid_ref(staging, &main) || received.insert(main.clone(), tip.to_owned()).is_some() {
            return Err(BAD.into());
        }
        checkout.detached = false;
    }
    let mut commands = String::new();
    let mut changes = BTreeMap::new();
    for (name, new) in received {
        let old = if add { None } else { git(project, &["rev-parse", "--verify", "--quiet", &name]).ok() };
        if old.as_deref() == Some(&new) {
            continue;
        }
        if occupied.contains(&name) {
            return Err("A moved subagent branch is checked out on the other computer. Switch that worktree to another branch first.".into());
        }
        if let Some(id) = &old {
            store.git(&["merge-base", "--is-ancestor", id, &new]).map_err(|_| BRANCH)?;
            commands.push_str(&format!("update {name} {new} {id}\n"));
        } else {
            commands.push_str(&format!("create {name} {new}\n"));
        }
        changes.insert(name, (new, old));
    }
    if add {
        fs::create_dir(project).map_err(|_| "The new project path is already taken or cannot be created. Choose another folder.")?;
        checkout.added = true;
        git(project, &["init", "--quiet", &format!("--object-format={format}")])?;
    }
    git(project, &["bundle", "unbundle", arg(&file)?])?;
    if add {
        git(project, &["checkout", "--quiet", "--detach", tip])?;
    }
    git(project, &["worktree", "add", "--quiet", "--no-checkout", "--detach", arg(cwd)?, tip])?;
    checkout.attached = true;
    git(cwd, &["read-tree", "--reset", "-u", &snapshot])?;
    git(cwd, &["read-tree", "--reset", &staged])?;
    if !commands.is_empty() {
        let file = staging.join("refs");
        fs::write(&file, commands).map_err(|e| e.to_string())?;
        let mut update = git_command(project);
        update.stdin(fs::File::open(file).map_err(|e| e.to_string())?);
        run(update, &["update-ref", "--stdin"]).map_err(|_| "A destination branch changed during the transfer. Review it and try again.")?;
        checkout.refs = changes;
    }
    if !checkout.detached {
        git(cwd, &["symbolic-ref", "HEAD", &main])?;
    }
    Ok(checkout)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pack(repo: &Path, staging: &Path, bases: &[String], extras: &[(String, PathBuf)]) -> Result<Vec<u8>, String> {
        let extras = extras.iter().map(|(name, dir)| Extra::Checkout { label: "sa-1".into(), branch: format!("t3code/moved/{name}"), dir: dir.clone() }).collect::<Vec<_>>();
        super::pack(repo, staging, bases, &extras, &mut String::new())
    }

    fn folder(parent: &Path) -> PathBuf {
        let path = parent.join(crate::api::oauth::random_hex(6));
        fs::create_dir(&path).unwrap();
        path
    }

    fn fixture() -> (PathBuf, PathBuf, PathBuf) {
        let root = folder(&std::env::temp_dir());
        let a = root.join("from");
        let b = root.join("to");
        super::super::tests::repo(&a);
        git(&root, &["clone", "-q", arg(&a).unwrap(), arg(&b).unwrap()]).unwrap();
        (root, a, b)
    }

    #[test]
    fn oversized_new_files_are_refused_before_touching_either_checkout() {
        let (root, a, b) = fixture();
        let size = MAX_BYTES as u64 + 1;
        fs::File::create(a.join("large.bin")).unwrap().set_len(size).unwrap();
        let status = |cwd: &Path| git(cwd, &["status", "--porcelain"]).unwrap();
        let tip = |cwd: &Path| git(cwd, &["rev-parse", "HEAD"]).unwrap();
        let unchanged = (tip(&a), status(&a), tip(&b), status(&b));
        assert_eq!(pack(&a, &folder(&root), &[], &[]).unwrap_err(), LARGE);
        assert_eq!(unchanged, (tip(&a), status(&a), tip(&b), status(&b)));
        assert_eq!(fs::metadata(a.join("large.bin")).unwrap().len(), size);
        assert!(!b.join("large.bin").exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_submodule_with_an_lfs_pointer_or_a_local_change_cannot_be_omitted() {
        let (root, a, b) = fixture();
        let module = root.join("module");
        super::super::tests::repo(&module);
        git(&a, &["submodule", "add", "-q", arg(&module).unwrap(), "dep"]).unwrap();
        git(&a, &["commit", "-qm", "module"]).unwrap();
        let bases = bases(&b).unwrap();
        pack(&a, &folder(&root), &bases, &[]).unwrap();
        let dep = a.join("dep");
        fs::write(dep.join("kept.txt"), "edited").unwrap();
        assert_eq!(pack(&a, &folder(&root), &bases, &[]).unwrap_err(), GITLINK);
        git(&dep, &["restore", "kept.txt"]).unwrap();
        let pointer = format!("version https://git-lfs.github.com/spec/v1\noid sha256:{}\nsize 12\n", "a".repeat(64));
        fs::write(dep.join("asset"), pointer).unwrap();
        git(&dep, &["add", "asset"]).unwrap();
        git(&dep, &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "committed pointer"]).unwrap();
        git(&a, &["commit", "-qam", "advance gitlink"]).unwrap();
        assert_eq!(pack(&a, &folder(&root), &bases, &[]).unwrap_err(), LFS);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn lfs_is_transferred_as_pushed_pointers_and_never_as_smudged_or_unpushed_data() {
        let (root, a, b) = fixture();
        let content = "An LFS fixture that must remain on the host.\n";
        let pointer = format!("version https://git-lfs.github.com/spec/v1\noid {}\nsize {}\n", crate::process::hash(content), content.len());
        fs::write(a.join(".gitattributes"), "*.lfs filter=lfs diff=lfs merge=lfs -text\n").unwrap();
        fs::write(a.join("asset.lfs"), &pointer).unwrap();
        git(&a, &["add", ".gitattributes", "asset.lfs"]).unwrap();
        assert_eq!(pack(&a, &folder(&root), &[], &[]).unwrap_err(), LFS);
        git(&a, &["commit", "-qm", "add pointer"]).unwrap();
        assert_eq!(pack(&a, &folder(&root), &[], &[]).unwrap_err(), LFS);
        git(&a, &["update-ref", "refs/remotes/origin/main", "HEAD"]).unwrap();
        fs::write(a.join("asset.lfs"), content).unwrap();
        let bytes = pack(&a, &folder(&root), &[], &[]).unwrap();
        let cwd = root.join("lfs");
        let head = tip(&a).unwrap();
        let installed = install(Target { project: &b, cwd: &cwd, branch: "main", tip: &head, add: false }, &folder(&root), &bytes).unwrap();
        assert_eq!(fs::read_to_string(cwd.join("asset.lfs")).unwrap(), pointer);
        drop(installed);
        fs::write(a.join("asset.lfs"), "A modification.").unwrap();
        assert_eq!(pack(&a, &folder(&root), &[], &[]).unwrap_err(), LFS);
        fs::write(a.join("asset.lfs"), &pointer).unwrap();
        fs::rename(a.join("asset.lfs"), a.join("renamed.lfs")).unwrap();
        assert_eq!(pack(&a, &folder(&root), &[], &[]).unwrap_err(), LFS);
        git(&a, &["add", "-A"]).unwrap();
        let bytes = pack(&a, &folder(&root), &[], &[]).unwrap();
        let installed = install(Target { project: &b, cwd: &cwd, branch: "main", tip: &head, add: false }, &folder(&root), &bytes).unwrap();
        assert_eq!(fs::read_to_string(cwd.join("renamed.lfs")).unwrap(), pointer);
        assert!(!cwd.join("asset.lfs").exists());
        drop(installed);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn linked_checkout_keeps_index_worktree_branch_and_binary_data_separate_from_the_main_checkout() {
        let (root, a, b) = fixture();
        git(&a, &["checkout", "-qb", "new-branch"]).unwrap();
        fs::write(a.join("kept.txt"), "unpushed\n").unwrap();
        git(&a, &["commit", "-qam", "unpushed"]).unwrap();
        fs::write(a.join("staged.txt"), "staged\n").unwrap();
        git(&a, &["add", "staged.txt"]).unwrap();
        fs::write(a.join("staged.txt"), "working\n").unwrap();
        fs::write(a.join("new.bin"), [0, 255, 1]).unwrap();
        fs::write(a.join(".env.local"), "secret=leave-this").unwrap();
        fs::write(b.join("kept.txt"), "existing changes\n").unwrap();
        let (project, branch, head) = source(&a).unwrap();
        let before = git(&a, &["show-ref"]).unwrap();
        let target_head = tip(&b).unwrap();
        let bytes = pack(&project, &folder(&root), &bases(&b).unwrap(), &[]).unwrap();
        let cwd = root.join("new-worktree");
        let installed = install(Target { project: &b, cwd: &cwd, branch: &branch, tip: &head, add: false }, &folder(&root), &bytes).unwrap();
        assert!(!installed.detached);
        assert_eq!(tip(&cwd).unwrap(), head);
        assert_eq!(super::branch(&cwd).unwrap(), branch);
        assert_eq!(git(&cwd, &["show", ":staged.txt"]).unwrap(), "staged");
        assert_eq!(fs::read_to_string(cwd.join("staged.txt")).unwrap(), "working\n");
        assert_eq!(fs::read(cwd.join("new.bin")).unwrap(), [0, 255, 1]);
        assert!(!cwd.join(".env.local").exists());
        assert_eq!(git(&cwd, &["status", "--porcelain"]).unwrap(), "MM staged.txt\n?? new.bin");
        assert_eq!(git(&a, &["show-ref"]).unwrap(), before);
        assert_eq!(tip(&b).unwrap(), target_head);
        assert_eq!(fs::read_to_string(b.join("kept.txt")).unwrap(), "existing changes\n");
        drop(installed);
        assert!(!cwd.exists());
        assert!(git(&b, &["show-ref", "--verify", "refs/heads/new-branch"]).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_checked_out_branch_stays_put_but_a_divergent_free_branch_prevents_the_move() {
        let (root, a, b) = fixture();
        let old = tip(&b).unwrap();
        git(&a, &["commit", "--allow-empty", "-qm", "later"]).unwrap();
        let head = tip(&a).unwrap();
        let bytes = pack(&a, &folder(&root), &bases(&b).unwrap(), &[]).unwrap();
        let cwd = root.join("detached");
        let target = || Target { project: &b, cwd: &cwd, branch: "main", tip: &head, add: false };
        let installed = install(target(), &folder(&root), &bytes).unwrap();
        assert!(installed.detached);
        assert_eq!(branch(&cwd).unwrap(), "");
        assert_eq!(tip(&b).unwrap(), old);
        installed.commit();
        git(&b, &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "--allow-empty", "-m", "different"]).unwrap();
        git(&b, &["checkout", "-qb", "spare"]).unwrap();
        let other = root.join("refused");
        let refs = git(&b, &["show-ref"]).unwrap();
        assert_eq!(install(Target { cwd: &other, ..target() }, &folder(&root), &bytes).err().unwrap(), BRANCH);
        assert_eq!(git(&b, &["show-ref"]).unwrap(), refs);
        assert!(!other.exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn add_project_preserves_both_stages_of_a_separate_subagent_checkout() {
        let (root, a, third) = fixture();
        let sub = root.join("work");
        git(&a, &["worktree", "add", "--quiet", "--detach", arg(&sub).unwrap(), "HEAD"]).unwrap();
        fs::write(sub.join("kept.txt"), "sub staged\n").unwrap();
        git(&sub, &["add", "kept.txt"]).unwrap();
        fs::write(sub.join("kept.txt"), "sub working\n").unwrap();
        let canonical = crate::process::canonicalize(&sub).unwrap();
        let bytes = pack(&a, &folder(&root), &[], &[("abc123/1".to_string(), canonical)]).unwrap();
        let b = root.join("added");
        let cwd = root.join("worktree");
        let head = tip(&a).unwrap();
        let tx = install(Target { project: &b, cwd: &cwd, branch: "main", tip: &head, add: true }, &folder(&root), &bytes).unwrap();
        assert_eq!(tx.extra, ["t3code/moved/abc123/1"]);
        assert_eq!(git(&b, &["show", "t3code/moved/abc123/1:kept.txt"]).unwrap(), "sub working");
        assert_eq!(git(&b, &["show", "t3code/moved/abc123/1^:kept.txt"]).unwrap(), "sub staged");
        assert!(git(&b, &["remote"]).unwrap().is_empty());
        tx.commit();
        let moved = "t3code/moved/abc123/1";
        let carried = git(&b, &["rev-parse", moved]).unwrap();
        let bytes = super::pack(&cwd, &folder(&root), &bases(&third).unwrap(), &[Extra::Existing(moved.into())], &mut String::new()).unwrap();
        git(&third, &["checkout", "-qb", moved]).unwrap();
        let next = root.join("third-worktree");
        let target = || Target { project: &third, cwd: &next, branch: "main", tip: &head, add: false };
        let refs = git(&third, &["show-ref"]).unwrap();
        assert!(install(target(), &folder(&root), &bytes).err().unwrap().contains("checked out"));
        assert!(!next.exists());
        assert_eq!(git(&third, &["show-ref"]).unwrap(), refs);
        git(&third, &["checkout", "-q", "main"]).unwrap();
        let tx = install(target(), &folder(&root), &bytes).unwrap();
        assert_eq!(tx.extra, [moved]);
        assert_eq!(git(&third, &["rev-parse", moved]).unwrap(), carried);
        assert_eq!(git(&third, &["show", "t3code/moved/abc123/1^:kept.txt"]).unwrap(), "sub staged");
        tx.commit();
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_pushed_subagent_commit_is_reported_without_creating_a_new_branch() {
        let (root, a, b) = fixture();
        let child = root.join("sub");
        git(&a, &["worktree", "add", "--quiet", "--detach", arg(&child).unwrap(), "HEAD"]).unwrap();
        git(&child, &["commit", "--allow-empty", "-qm", "already published"]).unwrap();
        let id = tip(&child).unwrap();
        git(&a, &["update-ref", "refs/remotes/origin/child", &id]).unwrap();
        let extra = Extra::Checkout { label: "sa-1".into(), branch: "t3code/moved/abc123/1".into(), dir: child };
        let mut reports = String::new();
        let bytes = super::pack(&a, &folder(&root), &bases(&b).unwrap(), &[extra], &mut reports).unwrap();
        assert!(reports.contains(&format!("remote commit {id}")));
        let next = root.join("next");
        let head = tip(&a).unwrap();
        let tx = install(Target { project: &b, cwd: &next, branch: "main", tip: &head, add: false }, &folder(&root), &bytes).unwrap();
        assert!(tx.extra.is_empty());
        drop(tx);
        fs::remove_dir_all(root).unwrap();
    }
}
