//! Moves a thread to another computer (#394): its session file, and its checkout as a git bundle of HEAD plus
//! patches of the staged and the unstaged changes, including untracked files, so the other computer ends with
//! the same HEAD and the same `git status --porcelain`. A merge, rebase or cherry-pick in progress refuses the move.

use std::path::{Path, PathBuf};

use crate::agent::Session;

mod checkout;
mod handoff;
mod scratch;
pub(crate) use handoff::{Move, Receive, keep_receipt, metadata, prepare, receipt, state};
pub(crate) use scratch::belongs as scratch_folder;

pub(crate) fn public_state(session: Option<&Path>) -> serde_json::Value {
    let mut result = serde_json::json!({});
    if let Some(session) = session {
        match state(session) {
            Ok(status) => metadata(&status, &mut result),
            Err(_) => result["movePending"] = serde_json::json!("unavailable"),
        }
    }
    result
}

pub(crate) fn constrained(path: &Path) -> Result<bool, String> {
    let state = state(path)?;
    Ok(state["pending"].is_object() || state["moved"].is_object() || state["maxMode"].is_string())
}

const MAX_BYTES: usize = 50 * 1024 * 1024;
const SECRET: &str = "The transfer contains a possible credential. Remove it from the conversation or files before trying again.";

pub(crate) fn excluded(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.starts_with(".env")
        || matches!(
            name.as_str(),
            "node_modules" | ".agents" | ".ssh" | ".aws" | ".gnupg" | ".netrc" | ".npmrc" | ".pypirc" | ".git-credentials" | "credentials.json" | "id_ed25519" | "id_rsa" | "id_ecdsa" | "id_dsa"
        )
        || [".pem", ".key", ".p12", ".pfx"].iter().any(|suffix| name.ends_with(suffix))
}

fn reject_secret(bytes: &[u8]) -> Result<(), String> {
    if std::str::from_utf8(bytes).is_ok_and(|text| !text.contains('\0') && text.lines().any(crate::tui::transfer_secret)) {
        return Err(SECRET.into());
    }
    Ok(())
}

/// Local bundle plumbing only. Never fetch missing objects, invoke hooks,
/// authenticate, smudge LFS data, or recurse into a submodule during a move.
pub(crate) fn git_command(cwd: &Path) -> std::process::Command {
    let mut git = crate::process::command("git");
    git.current_dir(cwd)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", if cfg!(windows) { "NUL" } else { "/dev/null" })
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_LFS_SKIP_SMUDGE", "1")
        .env("GIT_ALLOW_PROTOCOL", "file")
        .args(["-c", "core.hooksPath=/dev/null", "-c", "core.fsmonitor=false", "-c", "submodule.recurse=false", "-c", "gc.auto=0"])
        .args(["-c", "filter.lfs.process=", "-c", "filter.lfs.clean=", "-c", "filter.lfs.smudge=", "-c", "filter.lfs.required=false"]);
    for name in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_COMMON_DIR", "GIT_OBJECT_DIRECTORY", "GIT_ALTERNATE_OBJECT_DIRECTORIES", "GIT_CONFIG_COUNT", "GIT_CONFIG_PARAMETERS"] {
        git.env_remove(name);
    }
    git
}

/// `git_command` for listing files: it reads no global configuration, so the user's own ignore file is named to it.
pub(crate) fn listing_command(cwd: &Path) -> std::process::Command {
    let mut git = git_command(cwd);
    if let Some(file) = excludes_file(crate::process::command("git").current_dir(cwd)) {
        git.arg("-c").arg(format!("core.excludesFile={file}"));
    }
    git
}

fn excludes_file(git: &mut std::process::Command) -> Option<String> {
    for name in ["GIT_DIR", "GIT_WORK_TREE", "GIT_COMMON_DIR"] {
        git.env_remove(name);
    }
    let output = git.args(["config", "--type=path", "--get", "core.excludesFile"]).stderr(std::process::Stdio::null()).output().ok()?;
    let file = String::from_utf8(output.stdout).ok()?.trim_end_matches(['\r', '\n']).to_string();
    (output.status.success() && !file.is_empty()).then_some(file)
}

const BUNDLE: &str = "repo.bundle";
const BRANCH: &str = "branch";
const STAGED: &str = "staged.patch";
const UNSTAGED: &str = "unstaged.patch";
const UNTRACKED: &str = "untracked.tar";
const SESSION: &str = "session.jsonl";

/// Check the destination before touching a checkout. Staging and publication
/// are on one filesystem. A file that appears in between also wins, since a
/// hard link, unlike rename or copy, cannot replace an existing directory entry.
pub(crate) struct Incoming {
    staging: PathBuf,
    destination: PathBuf,
    _lock: TransferLock,
}

struct TransferLock(std::fs::File);

impl Drop for TransferLock {
    fn drop(&mut self) {
        // Closing our descriptor alone leaves the reservation live while a child spawned
        // on another thread still holds its copy between fork and exec.
        let _ = self.0.unlock();
    }
}

impl Incoming {
    pub(crate) fn reserve(home: &Path, id: &str) -> Result<Self, String> {
        if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric()) {
            return Err("The moved thread needs a session id.".into());
        }
        let sessions = home.join(".agents/sessions");
        std::fs::create_dir_all(&sessions).map_err(|e| format!("Cannot create the sessions directory: {e}"))?;
        let lock = crate::process::private_file().write(true).create(true).truncate(false).open(sessions.join(".moving")).map_err(|e| format!("Cannot reserve the transfer: {e}"))?;
        lock.try_lock().map_err(|_| "Another thread is arriving here. Wait for the transfer to finish and try again.")?;
        let lock = TransferLock(lock);
        let destination = sessions.join(format!("{id}.jsonl"));
        if !std::fs::symlink_metadata(&destination).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) || crate::serve::live(home).iter().any(|peer| peer.session == id) {
            return Err(format!("Session {id} is already here. Open it or use /clone on the source before moving another copy."));
        }
        let staging = sessions.join(format!(".receiving-{}", crate::api::oauth::random_hex(16)));
        crate::process::private_dir(&staging)?;
        Ok(Self { staging, destination, _lock: lock })
    }

    pub(crate) fn prepare(&self, file: &Path) -> Result<(), String> {
        let id = Session::import(&self.staging, file)?;
        if self.destination.file_stem() != Some(id.as_ref()) {
            return Err("The moved conversation has another session id.".into());
        }
        Session::history(&self.staging.join(format!("{id}.jsonl")))?;
        Ok(())
    }

    pub(crate) fn publish(&self) -> Result<(), String> {
        let source = self.staging.join(self.destination.file_name().unwrap());
        std::fs::hard_link(source, &self.destination).map_err(|e| format!("Cannot save the moved session: {e}"))
    }
}

impl Drop for Incoming {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.staging);
    }
}

/// Writes the checkout `cwd` and the session file `session` into the empty directory `out`.
fn ready(cwd: &Path) -> Result<(), String> {
    for marker in ["MERGE_HEAD", "CHERRY_PICK_HEAD", "REVERT_HEAD", "rebase-merge", "rebase-apply"] {
        if cwd.join(git(cwd, &["rev-parse", "--git-path", marker])?.trim_end()).exists() {
            return Err(format!("{} is in the middle of a merge, rebase or cherry-pick; finish or abort it, then move the thread.", cwd.display()));
        }
    }
    Ok(())
}

pub fn pack(cwd: &Path, session: &Path, out: &Path) -> Result<(), String> {
    ready(cwd)?;
    if constrained(session)? {
        return Err("Use a current window to move or review this restricted thread.".into());
    }
    crate::process::private_dir(out)?;
    checkout::legacy(cwd, out)?;
    std::fs::write(out.join(SESSION), handoff::legacy_journal(session)?).map_err(|e| e.to_string())
}

/// A pre-handoff host without a checkout needs a complete Git directory.
/// Rebuild one from the checked pack rather than copying the user's .git.
pub(crate) fn fresh(pack: &Path, cwd: &Path) -> Result<(), String> {
    crate::process::private_dir(cwd)?;
    let refs = git(pack, &["bundle", "list-heads", &path(&pack.join(BUNDLE)), "HEAD"])?;
    let format = match refs.split_whitespace().next().map(str::len) {
        Some(40) => "sha1",
        Some(64) => "sha256",
        _ => return Err("Cannot identify the moved repository.".into()),
    };
    git(cwd, &["init", "--quiet", "--template=", &format!("--object-format={format}")])?;
    unpack(pack, cwd)?;
    let _ = std::fs::remove_file(cwd.join(".git/FETCH_HEAD"));
    Ok(())
}

/// Recreates a packed checkout in `cwd`, a clone of the same repository without changes of its own, and returns the
/// session file to save under `~/.agents/sessions`.
pub fn unpack(pack: &Path, cwd: &Path) -> Result<PathBuf, String> {
    if !git(cwd, &["status", "--porcelain"])?.is_empty() {
        return Err(format!("{} has changes of its own on this computer; commit or stash them, then move the thread again.", cwd.display()));
    }
    git(cwd, &["fetch", "--quiet", &path(&pack.join(BUNDLE)), "HEAD"])?;
    let branch = std::fs::read_to_string(pack.join(BRANCH)).map_err(|e| format!("Cannot read the moved branch: {e}"))?;
    if branch.is_empty() {
        git(cwd, &["checkout", "--quiet", "--no-overwrite-ignore", "--detach", "FETCH_HEAD"])?;
    } else {
        let local = format!("refs/heads/{branch}");
        if git(cwd, &["rev-parse", "--verify", "--quiet", &local]).is_ok() && git(cwd, &["merge-base", "--is-ancestor", &local, "FETCH_HEAD"]).is_err() {
            return Err(format!("{branch} in {} has commits the moved thread lacks; push, rename or delete it, then move the thread again.", cwd.display()));
        }
        git(cwd, &["checkout", "--quiet", "--no-overwrite-ignore", "-B", &branch, "FETCH_HEAD"])?;
    }
    for (patch, index) in [(STAGED, true), (UNSTAGED, false)] {
        let file = pack.join(patch);
        if std::fs::metadata(&file).is_ok_and(|meta| meta.len() > 0) {
            let file = path(&file);
            git(cwd, &if index { vec!["apply", "--index", "--binary", &file] } else { vec!["apply", "--binary", &file] })?;
        }
    }
    if pack.join(UNTRACKED).exists() {
        run(cwd, "tar", &["-kxf", &path(&pack.join(UNTRACKED))])?;
    }
    Ok(session(pack))
}

/// The session file in a pack.
pub fn session(pack: &Path) -> PathBuf {
    pack.join(SESSION)
}

fn git(cwd: &Path, args: &[&str]) -> Result<String, String> {
    run(cwd, "git", args)
}

fn run(cwd: &Path, program: &str, args: &[&str]) -> Result<String, String> {
    let mut command = if program == "git" { git_command(cwd) } else { crate::process::command(program) };
    let output = command.args(args).current_dir(cwd).output().map_err(|e| format!("Cannot run {program}: {e}"))?;
    if !output.status.success() {
        return Err(format!("{program} {} failed: {}", args.first().unwrap_or(&""), String::from_utf8_lossy(&output.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn write(file: &Path, text: &str) -> Result<(), String> {
    std::fs::write(file, text).map_err(|e| format!("Cannot write {}: {e}", file.display()))
}

fn path(file: &Path) -> String {
    file.display().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn repo(dir: &Path) {
        std::fs::create_dir_all(dir).unwrap();
        for args in [&["init", "-q", "-b", "main"][..], &["config", "user.email", "t@t"], &["config", "user.name", "t"]] {
            git(dir, args).unwrap();
        }
        std::fs::write(dir.join("kept.txt"), "one\n").unwrap();
        std::fs::write(dir.join("staged.txt"), "one\n").unwrap();
        git(dir, &["add", "."]).unwrap();
        git(dir, &["commit", "-qm", "first"]).unwrap();
    }

    #[test]
    fn a_listing_keeps_the_users_own_ignore_file() {
        let dir = std::env::temp_dir().join(format!("agent-move-excludes-{}", crate::api::oauth::random_hex(8)));
        repo(&dir);
        let config = dir.join("global");
        let file = dir.join("ignored-everywhere");
        git(&dir, &["config", "--file", config.to_str().unwrap(), "core.excludesFile", file.to_str().unwrap()]).unwrap();
        let found = excludes_file(crate::process::command("git").current_dir(&dir).env("GIT_CONFIG_GLOBAL", &config));
        assert_eq!(found.as_deref(), file.to_str());
        // The listing passes whatever Git reports; the repository's own setting stands in for the global one here.
        std::fs::write(&file, "private.db\nglobal\nignored-everywhere\n").unwrap();
        std::fs::write(dir.join("private.db"), "x").unwrap();
        std::fs::write(dir.join("shown.txt"), "x").unwrap();
        git(&dir, &["config", "core.excludesFile", file.to_str().unwrap()]).unwrap();
        let output = listing_command(&dir).args(["ls-files", "--others", "--exclude-standard"]).output().unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(String::from_utf8(output.stdout).unwrap(), "shown.txt\n");
    }

    #[cfg(unix)]
    #[test]
    fn a_duplicate_descriptor_cannot_keep_a_finished_transfer_reserved() {
        let home = std::env::temp_dir().join(format!("agent-move-lock-{}", crate::api::oauth::random_hex(8)));
        let first = Incoming::reserve(&home, "first").unwrap();
        // Simulate the descriptor a concurrently spawned child holds between fork and exec.
        let inherited = first._lock.0.try_clone().unwrap();
        assert!(Incoming::reserve(&home, "second").is_err());
        drop(first);
        let second = Incoming::reserve(&home, "second").unwrap();
        drop(inherited);
        assert!(Incoming::reserve(&home, "third").is_err());
        drop(second);
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn legacy_copy_leaves_local_configuration_private_and_refuses_credentials() {
        let root = std::env::temp_dir().join(format!("agent-move-privacy-{}", crate::api::oauth::random_hex(8)));
        let (here, there, out) = (root.join("here"), root.join("there"), root.join("pack"));
        repo(&here);
        git(&root, &["clone", "-q", &path(&here), &path(&there)]).unwrap();
        git(&here, &["config", "remote.origin.url", "https://demo:fixture@example.invalid/project"]).unwrap();
        for name in [".env.local", ".npmrc", "example.key"] {
            std::fs::write(here.join(name), "never-share").unwrap();
        }
        std::fs::write(here.join("new.txt"), "keep").unwrap();
        let journal = root.join("abc.jsonl");
        let entries = [
            serde_json::json!({"type":"session","id":"abc","cwd":here,"model":"fixture"}),
            serde_json::json!({"type":"message","message":{"role":"user","content":[{"type":"text","text":"hidden-context"}]},"display":{"text":"visible words"}}),
            serde_json::json!({"type":"usage","provider":"fixture","account":"never-share"}),
        ];
        std::fs::write(&journal, entries.iter().map(|row| format!("{row}\n")).collect::<String>()).unwrap();
        pack(&here, &journal, &out).unwrap();
        let new = root.join("fresh");
        fresh(&out, &new).unwrap();
        assert_eq!(git(&new, &["remote"]).unwrap(), "");
        assert_eq!(std::fs::read_to_string(new.join("new.txt")).unwrap(), "keep");
        assert!(!new.join(".env.local").exists());
        assert_eq!(git(&new, &["status", "--porcelain"]).unwrap(), "?? new.txt\n");
        let saved = unpack(&out, &there).unwrap();
        assert_eq!(std::fs::read_to_string(there.join("new.txt")).unwrap(), "keep");
        assert!(!there.join(".env.local").exists() && !there.join(".npmrc").exists() && !there.join("example.key").exists());
        let history = std::fs::read_to_string(saved).unwrap();
        assert!(history.contains("visible words") && !history.contains("never-share") && !history.contains("hidden-context"));
        for stage in ["untracked", "staged", "committed"] {
            std::fs::write(here.join("new.txt"), "api_key=keep-private").unwrap();
            if stage != "untracked" {
                git(&here, &["add", "new.txt"]).unwrap();
            }
            if stage == "committed" {
                git(&here, &["commit", "-qm", "local only"]).unwrap();
                std::fs::write(here.join("new.txt"), "safe now").unwrap();
                git(&here, &["commit", "-qam", "removed"]).unwrap();
            }
            assert_eq!(pack(&here, &journal, &root.join(stage)).unwrap_err(), SECRET);
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_moved_thread_arrives_with_the_same_head_and_status() {
        let root = std::env::temp_dir().join(format!("agent-move-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (here, there, pack) = (root.join("here"), root.join("there"), root.join("pack"));
        repo(&here);
        // windows-latest sets core.autocrlf, which would check `there` out with CRLF.
        git(&root, &["clone", "-q", "-c", "core.autocrlf=false", &path(&here), &path(&there)]).unwrap();
        git(&here, &["checkout", "-qb", "feature"]).unwrap();
        std::fs::write(here.join("kept.txt"), "two\n").unwrap();
        git(&here, &["commit", "-qam", "second"]).unwrap();
        std::fs::write(here.join("staged.txt"), "staged\n").unwrap();
        git(&here, &["add", "staged.txt"]).unwrap();
        std::fs::write(here.join("staged.txt"), "staged, then edited\n").unwrap();
        std::fs::write(here.join("kept.txt"), "unstaged\n").unwrap();
        std::fs::write(here.join("new file.txt"), "untracked\n").unwrap();
        let session = root.join("abc.jsonl");
        std::fs::write(&session, "{\"type\":\"session\"}\n").unwrap();

        let status = git(&here, &["status", "--porcelain"]).unwrap();
        assert!(status.contains("MM staged.txt") && status.contains(" M kept.txt") && status.contains("?? \"new file.txt\""), "{status}");
        super::pack(&here, &session, &pack).unwrap();
        let saved = unpack(&pack, &there).unwrap();

        assert_eq!(git(&there, &["rev-parse", "HEAD"]), git(&here, &["rev-parse", "HEAD"]));
        assert_eq!(git(&there, &["branch", "--show-current"]).unwrap(), "feature\n");
        assert_eq!(git(&there, &["status", "--porcelain"]), git(&here, &["status", "--porcelain"]));
        assert_eq!(std::fs::read_to_string(there.join("staged.txt")).unwrap(), "staged, then edited\n");
        assert_eq!(std::fs::read_to_string(saved).unwrap(), "{\"type\":\"session\"}\n");
        assert!(unpack(&pack, &there).unwrap_err().contains("changes of its own"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_branch_with_commits_of_its_own_refuses_the_move() {
        let root = std::env::temp_dir().join(format!("agent-move-diverged-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (here, there, pack) = (root.join("here"), root.join("there"), root.join("pack"));
        repo(&here);
        git(&root, &["clone", "-q", &path(&here), &path(&there)]).unwrap();
        for dir in [&here, &there] {
            git(dir, &["-c", "user.email=t@t", "-c", "user.name=t", "commit", "-q", "--allow-empty", "-m", &path(dir)]).unwrap();
        }
        let kept = git(&there, &["rev-parse", "main"]).unwrap();
        let session = root.join("abc.jsonl");
        std::fs::write(&session, "{\"type\":\"session\"}\n").unwrap();
        super::pack(&here, &session, &pack).unwrap();
        assert!(unpack(&pack, &there).unwrap_err().contains("commits the moved thread lacks"));
        assert_eq!(git(&there, &["rev-parse", "main"]).unwrap(), kept);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_rebase_in_progress_refuses_the_move() {
        let root = std::env::temp_dir().join(format!("agent-move-rebase-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        repo(&root);
        std::fs::create_dir_all(root.join(".git/rebase-merge")).unwrap();
        let error = pack(&root, &root.join("kept.txt"), &root.join("pack")).unwrap_err();
        assert!(error.contains("rebase"), "{error}");
        let _ = std::fs::remove_dir_all(&root);
    }
}
