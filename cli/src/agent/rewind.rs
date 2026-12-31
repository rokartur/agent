use super::*;

const SNAPSHOT_FAILED: &str = "File snapshot failed, a rewind will not restore files from this tool call";

/// A user prompt the conversation can go back to.
#[derive(Debug, PartialEq)]
pub struct RewindPoint {
    /// Message index of the prompt.
    pub at: usize,
    pub text: String,
    pub images: Vec<Value>,
}

impl Agent {
    /// Files this session changed, with diffs; None when the work tree is not snapshotted.
    pub fn changes(&self) -> Result<Option<Vec<FileChange>>, String> {
        let Some(snapshots) = &self.snapshots else { return Ok(None) };
        session_changes(snapshots, &self.history.checkpoints).map(Some)
    }

    /// Drops the message at `index` and everything after it, and puts back the files those prompts changed.
    /// None: the work tree is not snapshotted, so files stay as they are.
    pub fn rewind(&mut self, index: usize) -> Result<Option<RestoredFiles>, String> {
        // A transfer can complete while the terminal's rewind picker is open.
        // Refusing a journal append after restoring the workspace is too late.
        self.session.check_writable()?;
        let files = self.snapshots.as_ref().map(|snapshots| restore_files(snapshots, &self.history.checkpoints, &self.history.file_checkpoints, index)).transpose()?;
        self.forget_from(index)?;
        Ok(files)
    }

    /// Puts back the files the prompts from message `index` on changed, and keeps the conversation; the next prompt tells the model.
    pub fn restore_files_only(&mut self, index: usize) -> Result<Option<RestoredFiles>, String> {
        // The picker sends this straight to the worker, so it needs the same check as `rewind`.
        self.session.check_writable()?;
        let Some(snapshots) = &self.snapshots else { return Ok(None) };
        let files = restore_files(snapshots, &self.history.checkpoints, &self.history.file_checkpoints, index)?;
        if !files.restored.is_empty() {
            self.shell_context.push(format!("The user put these files back as they were before an earlier prompt, undoing the later edits to them: {}", files.restored.join(", ")));
        }
        Ok(Some(files))
    }

    /// Replaces message `index` and every later one with a summary, which goes to the model with the next prompt. Files stay.
    pub fn summarize_from(&mut self, index: usize) -> Result<(), String> {
        // A session that cannot be written must not pay for a summary it cannot keep.
        self.session.check_writable()?;
        let mut tail = self.history.messages[index..].to_vec();
        // An earlier summary no prompt has carried yet belongs to the tail too.
        tail.extend(self.history.waiting_summary().map(|text| json!({"role": "user", "content": [{"type": "text", "text": text}]})));
        let summary = self.summarize(&tail, None)?;
        // One entry for both: quitting before the next prompt must not lose the summary of what was dropped.
        self.go_back(json!({"type": "rewind", "index": index, "summary": summary}), index)
    }

    /// Drops message `index` and every later one from the context, and leaves the files as they are.
    pub fn forget_from(&mut self, index: usize) -> Result<(), String> {
        self.go_back(json!({"type": "rewind", "index": index}), index)
    }

    fn go_back(&mut self, entry: Value, index: usize) -> Result<(), String> {
        // Saved first: a rewind only in memory would come back on resume.
        self.record(entry)?;
        self.instructions.lock().unwrap().rewind(self.history.messages.len());
        // The messages that carried them can be gone, so a later read loads them again.
        self.nested_instructions.clear();
        if let Some(path) = &self.session.path {
            answer_files::clean(path, index);
        }
        self.stop_precompute();
        self.estimate_context_tokens();
        Ok(())
    }

    /// Snapshots around a tool that can change files, so a rewind touches only what this session changed.
    /// A file another session edits while this call runs still counts as this session's.
    pub(super) fn run_tool_with_checkpoint(&mut self, id: &str, name: &str, input: &Value, targets: &[PathBuf], emit: &mut dyn FnMut(Event)) -> Result<(String, bool), String> {
        // Before the snapshot: the move swaps the snapshot repo, so before and after would come from different checkouts.
        if name == "Bash"
            && let Some(dir) = tools::cd_target(input["command"].as_str().unwrap_or_default())
        {
            // The auto reviewer trusts calls inside the working directory, so moving it is a call to review.
            if let Some(reason) = self.check_permission(Some(id), name, input, targets, emit) {
                return Ok((reason, true));
            }
            let (output, is_error) = match self.cd(dir, emit) {
                Ok(text) => (text, false),
                Err(text) => (text, true),
            };
            self.post_tool_hooks(&self.hook_config(), name, input, &output, is_error);
            return Ok((output, is_error));
        }
        if self.runs_as_read(name, input).is_some() && !self.a_hook_runs_on_read() {
            return Ok(self.run_tool(id, name, input, targets, emit));
        }
        self.checkpointed(name, targets, emit, |agent, emit| agent.run_tool(id, name, input, targets, emit))
    }

    /// A hook is a command of the user's, so it can change files around a call that only reads.
    /// shortcut: any before_tool hook counts, whatever tool it names; match its rule once people with such hooks miss the speed.
    fn a_hook_runs_on_read(&self) -> bool {
        let hooks = self.hook_config();
        !self.before_tool.is_empty() || ["PreToolUse", "PostToolUse"].iter().any(|event| hooks.matching(event, Some("Read")).next().is_some())
    }

    /// `run` between two snapshots when tool `name` can change files; a Code script's Bash calls that run together share one pair.
    pub(super) fn checkpointed<T>(&mut self, name: &str, targets: &[PathBuf], emit: &mut dyn FnMut(Event), run: impl FnOnce(&mut Self, &mut dyn FnMut(Event)) -> T) -> Result<T, String> {
        let Some(snapshots) = self.snapshots.as_ref().filter(|_| tools::facts(name).is_some_and(|facts| facts.changes_files)) else {
            return Ok(run(self, emit));
        };
        let files_before = match save_files_left_out(snapshots, targets) {
            Ok(files) => files,
            Err(error) => {
                emit(Event::Notice(format!("{SNAPSHOT_FAILED}: {error}")));
                Vec::new()
            }
        };
        let before = match snapshots.take() {
            Ok(before) => before,
            Err(error) => {
                emit(Event::Notice(format!("{SNAPSHOT_FAILED}: {error}")));
                return Ok(run(self, emit));
            }
        };
        let head = snapshots.head();
        let result = run(self, emit);
        let snapshots = self.snapshots.as_ref().expect("checked at the top of checkpointed");
        let at = self.history.messages.len();
        let mut entries = Vec::new();
        for (path, before) in files_before {
            match snapshots.save_file(&path) {
                Ok(after) if after == before => {}
                Ok(after) => entries.push(json!({"type": "file_checkpoint", "index": at, "path": path, "before": before, "after": after})),
                Err(error) => emit(Event::Notice(format!("{SNAPSHOT_FAILED}: {error}"))),
            }
        }
        match snapshots.take() {
            Ok(after) if after == before => {}
            Ok(after) => entries.push(json!({"type": "tool_checkpoint", "index": at, "before": before, "after": after, "head": head})),
            Err(error) => emit(Event::Notice(format!("{SNAPSHOT_FAILED}: {error}"))),
        }
        for entry in entries {
            self.record(entry)?;
        }
        Ok(result)
    }
}

/// User prompts that can be rewound to, oldest first.
pub fn rewind_points(messages: &[Value]) -> Vec<RewindPoint> {
    let mut points = Vec::new();
    for (at, message) in messages.iter().enumerate() {
        let Some(blocks) = message["content"].as_array().filter(|_| message["role"] == "user") else { continue };
        if blocks.iter().any(|block| block["type"] == "tool_result") {
            continue;
        }
        // The typed text is the last block; shell output and todo notes come before it.
        let Some(text) = blocks.iter().rev().find_map(|block| block["text"].as_str()) else { continue };
        // A turn started by finished background work has no typed prompt.
        if harness_source(text).is_some() {
            continue;
        }
        let images = blocks.iter().filter(|block| block["type"] == "image").cloned().collect();
        points.push(RewindPoint { at, text: text.to_string(), images });
    }
    points
}

/// A file this session's tool calls changed, with its diff from before the first of them to now.
#[derive(Debug)]
pub struct FileChange {
    pub path: String,
    pub diff: String,
}

/// Files this session's tool calls changed that still differ from how they were before the first change.
pub(super) fn session_changes(snapshots: &Snapshots, checkpoints: &[Checkpoint]) -> Result<Vec<FileChange>, String> {
    let changed = changed_paths(snapshots, checkpoints)?;
    if changed.is_empty() {
        return Ok(Vec::new());
    }
    let now = snapshots.take()?;
    let mut changes = Vec::new();
    for (path, change) in changed {
        let diff = snapshots.diff(change.tree, &now, &path)?;
        if !diff.is_empty() {
            changes.push(FileChange { path, diff });
        }
    }
    Ok(changes)
}

/// Files a rewind put back, and files it left alone: changed after the agent last wrote them, or moved by a commit HEAD still points at.
#[derive(Debug, Default, PartialEq)]
pub struct RestoredFiles {
    pub restored: Vec<String>,
    pub kept: Vec<String>,
}

/// Puts each file this session's tool calls from message `index` on changed back as it was before the first of them.
pub(super) fn restore_files(snapshots: &Snapshots, checkpoints: &[Checkpoint], file_checkpoints: &[FileCheckpoint], index: usize) -> Result<RestoredFiles, String> {
    let mut files = restore_files_left_out(snapshots, file_checkpoints, index)?;
    let rewound: Vec<&Checkpoint> = checkpoints.iter().filter(|checkpoint| checkpoint.at >= index).collect();
    let changed = changed_paths(snapshots, rewound.iter().copied())?;
    if changed.is_empty() {
        return Ok(files);
    }
    let paths: Vec<&str> = changed.keys().map(String::as_str).collect();
    // A pull or commit in these calls moved HEAD, and the rewind leaves HEAD where it is: a file git moved from
    // the old commit to the new one stays, or the tree would undo the commit against a HEAD that still has it.
    let head_move = match (rewound.first().and_then(|checkpoint| checkpoint.head.clone()), snapshots.head()) {
        (Some(old), Some(new)) if old != new => Some((snapshots.committed_ids(&old, &paths), snapshots.committed_ids(&new, &paths))),
        _ => None,
    };
    let current = snapshots.ids(&snapshots.take()?, &paths)?;
    let mut deletions = Vec::new();
    for (path, ChangedPath { tree, before, after }) in &changed {
        let current = current.get(path);
        if current != after.as_ref() {
            files.kept.push(path.clone());
            continue;
        }
        if current == before.as_ref() {
            continue;
        }
        if head_move.as_ref().is_some_and(|(old, new)| before.as_ref() == old.get(path) && current == new.get(path)) {
            files.kept.push(path.clone());
        } else if before.is_none() {
            deletions.push(path);
        } else {
            snapshots.checkout(tree, path)?;
            files.restored.push(path.clone());
        }
    }
    // Snapshots skip ignored files, so a path missing from `before` may have been ignored then (an unignored `.env`).
    // Asked after the restores above, so the ignore files are as they were before.
    for path in deletions {
        if snapshots.ignored(path)? {
            files.kept.push(path.clone());
        } else {
            snapshots.delete(path)?;
            files.restored.push(path.clone());
        }
    }
    Ok(files)
}

/// Saves each target the work tree snapshots leave out, with its blob id from before the tool call.
fn save_files_left_out(snapshots: &Snapshots, targets: &[PathBuf]) -> Result<Vec<(PathBuf, Option<String>)>, String> {
    let mut saved = Vec::new();
    for path in targets {
        if !snapshots.stores(path)? {
            saved.push((path.clone(), snapshots.save_file(path)?));
        }
    }
    Ok(saved)
}

/// Like the work tree part of `restore_files`, for the files `save_files_left_out` saved.
fn restore_files_left_out(snapshots: &Snapshots, file_checkpoints: &[FileCheckpoint], index: usize) -> Result<RestoredFiles, String> {
    let mut changed: BTreeMap<&Path, (Option<&str>, Option<&str>)> = BTreeMap::new();
    for checkpoint in file_checkpoints.iter().filter(|checkpoint| checkpoint.at >= index) {
        let (_, last_after) = changed.entry(&checkpoint.path).or_insert((checkpoint.before.as_deref(), checkpoint.after.as_deref()));
        *last_after = checkpoint.after.as_deref();
    }
    let mut files = RestoredFiles::default();
    for (path, (before, after)) in changed {
        let current = snapshots.file_id(path)?;
        if current.as_deref() != after {
            files.kept.push(path.display().to_string());
        } else if current.as_deref() != before {
            snapshots.restore_file(path, before)?;
            files.restored.push(path.display().to_string());
        }
    }
    Ok(files)
}

/// The snapshot from before the first change to a path, with the path's id in it and in the snapshot after the last change.
struct ChangedPath<'a> {
    tree: &'a str,
    before: Option<String>,
    after: Option<String>,
}

fn changed_paths<'a>(snapshots: &Snapshots, checkpoints: impl IntoIterator<Item = &'a Checkpoint>) -> Result<BTreeMap<String, ChangedPath<'a>>, String> {
    let pairs: Vec<(&str, &str)> = checkpoints.into_iter().map(|checkpoint| (checkpoint.before.as_str(), checkpoint.after.as_str())).collect();
    let mut changed = BTreeMap::new();
    for ((tree, _), files) in pairs.iter().zip(snapshots.changed(&pairs)?) {
        for (path, change) in files {
            let first = changed.entry(path).or_insert(ChangedPath { tree, before: change.before, after: None });
            first.after = change.after;
        }
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::super::snapshots::tests::{SNAPSHOT_INDEX, STARTED, git_work};
    use super::*;

    fn tool_call(snapshots: &Snapshots, change: impl FnOnce()) -> Checkpoint {
        let (head, before) = (snapshots.head(), snapshots.take().unwrap());
        change();
        Checkpoint { at: 0, before, after: snapshots.take().unwrap(), head }
    }

    fn commit(work: &Path, message: &str) {
        for args in [&["add", "-A"][..], &["commit", "-qm", message]] {
            assert!(crate::process::command("git").arg("-C").arg(work).args(["-c", "user.name=t", "-c", "user.email=t@t"]).args(args).status().unwrap().success());
        }
    }

    fn files(restored: &[&str], kept: &[&str]) -> RestoredFiles {
        let owned = |paths: &[&str]| paths.iter().map(|path| path.to_string()).collect();
        RestoredFiles { restored: owned(restored), kept: owned(kept) }
    }

    #[test]
    fn a_long_session_starts_no_more_git_processes_than_a_short_one() {
        let _index = SNAPSHOT_INDEX.lock().unwrap();
        let (root, work) = git_work("agent-rewind-processes");
        let file = work.join("a.txt");
        std::fs::write(&file, "v0").unwrap();
        let snapshots = Snapshots::open(&root, &work).unwrap();
        let edits: Vec<Checkpoint> = (1..=20).map(|n| tool_call(&snapshots, || std::fs::write(&file, format!("v{n}")).unwrap())).collect();
        let started = [18, 0].map(|first| {
            std::fs::write(&file, "v20").unwrap();
            STARTED.set(0);
            assert_eq!(session_changes(&snapshots, &edits[first..]).unwrap().len(), 1);
            assert_eq!(restore_files(&snapshots, &edits[first..], &[], 0).unwrap(), files(&["a.txt"], &[]));
            assert_eq!(std::fs::read_to_string(&file).unwrap(), format!("v{first}"));
            STARTED.get()
        });
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(started[0], started[1]);
    }

    #[cfg(unix)]
    #[test]
    fn rewind_reads_any_file_name_and_puts_back_modes_and_links() {
        let _index = SNAPSHOT_INDEX.lock().unwrap();
        let (root, work) = git_work("agent-rewind-names");
        let names = ["*.txt", "--option", ":(top)x", "a b", "end\n", "new\nline", "quo\"te'", "tab\t", "zażółć"];
        for name in names {
            std::fs::write(work.join(name), "v1").unwrap();
        }
        crate::process::make_executable(&work.join("a b")).unwrap();
        std::os::unix::fs::symlink("a b", work.join("link")).unwrap();
        let snapshots = Snapshots::open(&root, &work).unwrap();
        let edit = tool_call(&snapshots, || {
            for name in names.iter().chain(&["link"]) {
                std::fs::remove_file(work.join(name)).unwrap();
                std::fs::write(work.join(name), "v2").unwrap();
            }
        });
        std::fs::write(work.join("new\nline"), "mine").unwrap();
        let outcome = restore_files(&snapshots, &[edit], &[], 0).unwrap();
        let texts = names.map(|name| std::fs::read_to_string(work.join(name)).unwrap());
        let (link, mode) = (std::fs::read_link(work.join("link")), std::fs::metadata(work.join("a b")).unwrap());
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(outcome, files(&["*.txt", "--option", ":(top)x", "a b", "end\n", "link", "quo\"te'", "tab\t", "zażółć"], &["new\nline"]));
        assert_eq!(texts, names.map(|name| if name == "new\nline" { "mine" } else { "v1" }));
        assert_eq!(link.unwrap(), Path::new("a b"));
        assert_ne!(std::os::unix::fs::PermissionsExt::mode(&mode.permissions()) & 0o100, 0);
    }

    #[test]
    fn rewind_keeps_a_folder_the_user_changed_after_it_replaced_a_file() {
        let _index = SNAPSHOT_INDEX.lock().unwrap();
        let (root, work) = git_work("agent-rewind-folder");
        std::fs::write(work.join("a"), "file").unwrap();
        let snapshots = Snapshots::open(&root, &work).unwrap();
        let replace = tool_call(&snapshots, || {
            std::fs::remove_file(work.join("a")).unwrap();
            std::fs::create_dir(work.join("a")).unwrap();
            std::fs::write(work.join("a/agent"), "x").unwrap();
        });
        std::fs::write(work.join("a/mine"), "x").unwrap();
        let outcome = restore_files(&snapshots, &[replace], &[], 0).unwrap();
        let mine = work.join("a/mine").exists();
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(outcome, files(&["a/agent"], &["a"]));
        assert!(mine);
    }

    #[test]
    fn rewind_puts_back_a_folder_the_agent_replaced_with_a_file() {
        let _index = SNAPSHOT_INDEX.lock().unwrap();
        let (root, work) = git_work("agent-rewind-file");
        std::fs::create_dir(work.join("a")).unwrap();
        std::fs::write(work.join("a/b"), "x").unwrap();
        let snapshots = Snapshots::open(&root, &work).unwrap();
        let replace = tool_call(&snapshots, || {
            std::fs::remove_dir_all(work.join("a")).unwrap();
            std::fs::write(work.join("a"), "file").unwrap();
        });
        let outcome = restore_files(&snapshots, &[replace], &[], 0);
        let text = std::fs::read_to_string(work.join("a/b"));
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(outcome, Ok(files(&["a", "a/b"], &[])));
        assert_eq!(text.unwrap(), "x");
    }

    #[test]
    fn a_snapshot_deleted_from_the_store_stops_the_rewind_before_it_writes() {
        let _index = SNAPSHOT_INDEX.lock().unwrap();
        let (root, work) = git_work("agent-rewind-pruned");
        let snapshots = Snapshots::open(&root, &work).unwrap();
        let edits = ["v1", "v2", "v3"].map(|text| tool_call(&snapshots, || std::fs::write(work.join("a.txt"), text).unwrap()));
        let store = std::fs::read_dir(root.join(".agents/snapshots")).unwrap().next().unwrap().unwrap().path();
        let gone = &edits[1].after;
        std::fs::remove_file(store.join("objects").join(&gone[..2]).join(&gone[2..])).unwrap();
        let errors = [session_changes(&snapshots, &edits).unwrap_err(), restore_files(&snapshots, &edits, &[], 0).unwrap_err()];
        let text = std::fs::read_to_string(work.join("a.txt")).unwrap();
        std::fs::remove_dir_all(&root).unwrap();
        assert!(errors.iter().all(|error| error.contains(gone)), "{errors:?}");
        assert_eq!(text, "v3");
    }

    #[test]
    fn rewind_keeps_a_file_the_agent_committed_when_the_old_head_is_gone() {
        let _index = SNAPSHOT_INDEX.lock().unwrap();
        let (root, work) = git_work("agent-rewind-old-head");
        std::fs::write(work.join("a.txt"), "v1").unwrap();
        commit(&work, "base");
        let snapshots = Snapshots::open(&root, &work).unwrap();
        let create = tool_call(&snapshots, || {
            std::fs::write(work.join("new.txt"), "x").unwrap();
            commit(&work, "new");
        });
        let head = create.head.as_ref().unwrap();
        std::fs::remove_file(work.join(".git/objects").join(&head[..2]).join(&head[2..])).unwrap();
        let outcome = restore_files(&snapshots, &[create], &[], 0).unwrap();
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(outcome, files(&[], &["new.txt"]));
    }

    #[test]
    fn rewind_keeps_a_submodule_the_user_moved_and_skips_the_ones_git_diff_hides() {
        let _index = SNAPSHOT_INDEX.lock().unwrap();
        let (root, work) = git_work("agent-rewind-submodule");
        let sub = work.join("sub");
        let step = |text: &str| {
            std::fs::write(sub.join("s.txt"), text).unwrap();
            commit(&sub, text);
        };
        std::fs::create_dir(&sub).unwrap();
        assert!(crate::process::command("git").arg("-C").arg(&sub).args(["init", "-q"]).status().unwrap().success());
        step("v1");
        let snapshots = Snapshots::open(&root, &work).unwrap();
        let edits = [tool_call(&snapshots, || step("v2"))];
        step("mine");
        let moved = restore_files(&snapshots, &edits, &[], 0).unwrap();
        let store = std::fs::read_dir(root.join(".agents/snapshots")).unwrap().next().unwrap().unwrap().path();
        assert!(crate::process::command("git").arg("--git-dir").arg(store).args(["config", "diff.ignoreSubmodules", "all"]).status().unwrap().success());
        let hidden = restore_files(&snapshots, &edits, &[], 0).unwrap();
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!((moved, hidden), (files(&[], &["sub"]), files(&[], &[])));
    }

    #[test]
    fn rewind_restores_shell_edit_and_keeps_concurrent_user_edit_while_clone_preserves_original() {
        let _index = SNAPSHOT_INDEX.lock().unwrap();
        let root = std::env::temp_dir().join(format!("agent-rewind-handoff-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let repo = root.join("repo");
        let home = root.join("home");
        std::fs::create_dir_all(&repo).unwrap();
        std::fs::create_dir_all(&home).unwrap();

        let git = |args: &[&str]| {
            let status = crate::process::command("git")
                .args(args)
                .current_dir(&repo)
                .env("GIT_AUTHOR_NAME", "t")
                .env("GIT_AUTHOR_EMAIL", "t@t")
                .env("GIT_COMMITTER_NAME", "t")
                .env("GIT_COMMITTER_EMAIL", "t@t")
                .status()
                .unwrap();
            assert!(status.success(), "git {args:?} failed");
        };
        git(&["init", "-q"]);
        std::fs::write(repo.join("shell_edited.txt"), "before-shell\n").unwrap();
        std::fs::write(repo.join("user_edited.txt"), "before-both\n").unwrap();
        git(&["add", "."]);
        git(&["commit", "-q", "-m", "init"]);

        let snapshots = Snapshots::open(&home, &repo).unwrap();
        let before = snapshots.take().unwrap();
        // Simulated shell/tool edit touches both files.
        std::fs::write(repo.join("shell_edited.txt"), "after-shell\n").unwrap();
        std::fs::write(repo.join("user_edited.txt"), "after-tool\n").unwrap();
        let after = snapshots.take().unwrap();
        // Concurrent user edit modifies user_edited.txt after the checkpoint.
        std::fs::write(repo.join("user_edited.txt"), "concurrent-user-edit\n").unwrap();

        let checkpoint = Checkpoint { at: 0, before, after, head: None };
        let outcome = restore_files(&snapshots, &[checkpoint], &[], 0).unwrap();
        assert_eq!(std::fs::read_to_string(repo.join("shell_edited.txt")).unwrap(), "before-shell\n");
        assert_eq!(std::fs::read_to_string(repo.join("user_edited.txt")).unwrap(), "concurrent-user-edit\n");
        assert!(outcome.restored.iter().any(|p| p == "shell_edited.txt"), "{outcome:?}");
        assert!(outcome.kept.iter().any(|p| p == "user_edited.txt"), "{outcome:?}");

        // Session copy (backing /clone and /branch) creates a new session ID without mutating the original journal.
        let orig = super::super::Session::start(&home, true, &repo, "anthropic/claude-sonnet-4-6").unwrap();
        orig.append(&serde_json::json!({"type": "message", "message": {"role": "user", "content": "hi"}})).unwrap();
        let cloned = super::super::Session::copy(&home, orig.path.as_ref().unwrap(), &repo, "anthropic/claude-sonnet-4-6").unwrap();
        assert_ne!(orig.id, cloned.id);
        assert!(orig.path.as_ref().unwrap().exists());
        assert!(cloned.path.as_ref().unwrap().exists());

        let _ = std::fs::remove_dir_all(&root);
    }
}
