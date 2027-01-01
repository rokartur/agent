use super::*;

const SNAPSHOT_FAILED: &str = "File snapshot failed, a rewind will not restore files from this tool call";

/// Git's mode of a folder.
const FOLDER: &str = "040000";
/// Making and using one tree takes up to four git processes, so fewer files than this are not slower with one process each.
const ONE_TREE_FROM: usize = 5;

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
    // Any file it leaves out, all of them after an error, gets its own `git diff` below.
    let mut diffs = diffs_at_once(snapshots, &changed, &now).unwrap_or_default();
    let mut changes = Vec::new();
    for (path, change) in changed {
        let diff = match diffs.remove(&path) {
            Some(diff) => diff,
            None => snapshots.diff(change.tree, &now, &path)?,
        };
        if !diff.is_empty() {
            changes.push(FileChange { path, diff });
        }
    }
    Ok(changes)
}

/// The diffs of the paths that are plain files before and `now`: git shows a folder's files under the folder's own path too, and a submodule as the user set it.
fn diffs_at_once(snapshots: &Snapshots, changed: &BTreeMap<String, ChangedPath>, now: &str) -> Result<HashMap<String, String>, String> {
    // The paths come from different trees, so one can be a file in its own and a folder in another's.
    let folders: HashSet<&Path> = changed.keys().flat_map(|path| Path::new(path).ancestors().skip(1)).collect();
    let files: Vec<_> = changed.iter().filter(|(path, change)| !matches!(change.before_mode.as_str(), FOLDER | "160000") && !folders.contains(Path::new(path)) && !snapshots.is_folder(path)).collect();
    if files.len() < ONE_TREE_FROM {
        return Ok(HashMap::new());
    }
    let entries: String = files.iter().map(index_entry).collect();
    let mut diffs = snapshots.diffs(&snapshots.tree(&entries, true)?, now)?;
    Ok(files.into_iter().map(|(path, _)| (path.clone(), diffs.remove(path).unwrap_or_default())).collect())
}

/// The path as it was before, for `Snapshots::tree`; mode 0 takes it out.
fn index_entry((path, change): &(&String, &ChangedPath)) -> String {
    match &change.before {
        Some(id) => format!("{} {id}\t{path}\0", change.before_mode),
        None => format!("0 {}\t{path}\0", "0".repeat(change.tree.len())),
    }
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
    let (mut restores, mut deletions) = (Vec::new(), Vec::new());
    for (path, change) in &changed {
        let ChangedPath { before, after, .. } = change;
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
            deletions.push(path.as_str());
        } else {
            restores.push((path, change));
        }
    }
    // One git process reads `.gitattributes` once, and those of a folder's tree come with the folder.
    let alone = |(path, change): &(&String, &ChangedPath)| change.before_mode == FOLDER || is_named(path, ".gitattributes");
    for batch in restores.chunk_by(|a, b| !alone(a) && !alone(b)) {
        let entries: String = batch.iter().map(index_entry).collect();
        let tree = if batch.len() < ONE_TREE_FROM { None } else { Some(snapshots.tree(&entries, false)?) };
        // Git goes on when a write fails, so a disk that fills up would leave every later file cut short, not only one.
        match tree.filter(|tree| snapshots.fits(tree, snapshots.free_space())) {
            Some(tree) => snapshots.checkout(&tree, ".")?,
            None => {
                for (path, change) in batch {
                    snapshots.checkout(change.tree, path)?;
                }
            }
        }
        files.restored.extend(batch.iter().map(|(path, _)| path.to_string()));
    }
    // Snapshots skip ignored files, so a path missing from `before` may have been ignored then (an unignored `.env`).
    // Asked after the restores above, so the ignore files are as they were before.
    // A deleted `.gitignore` no longer rules the paths after it.
    for batch in deletions.split_inclusive(|path| is_named(path, ".gitignore")) {
        let all = snapshots.ignored(batch);
        for path in batch {
            // One path git gives no answer for, as one behind a link, leaves the others without theirs.
            let ignored = match &all {
                Ok(all) => all.contains(*path),
                Err(_) => !snapshots.ignored(&[path])?.is_empty(),
            };
            if ignored {
                files.kept.push(path.to_string());
            } else {
                snapshots.delete(path)?;
                files.restored.push(path.to_string());
            }
        }
    }
    Ok(files)
}

/// A disk that ignores case reads `.GITIGNORE` as `.gitignore`.
fn is_named(path: &str, name: &str) -> bool {
    path.rsplit('/').next().is_some_and(|file| file.eq_ignore_ascii_case(name))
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
    before_mode: String,
    after: Option<String>,
}

fn changed_paths<'a>(snapshots: &Snapshots, checkpoints: impl IntoIterator<Item = &'a Checkpoint>) -> Result<BTreeMap<String, ChangedPath<'a>>, String> {
    let pairs: Vec<(&str, &str)> = checkpoints.into_iter().map(|checkpoint| (checkpoint.before.as_str(), checkpoint.after.as_str())).collect();
    let mut changed = BTreeMap::new();
    for ((tree, _), files) in pairs.iter().zip(snapshots.changed(&pairs)?) {
        for (path, change) in files {
            let first = changed.entry(path).or_insert(ChangedPath { tree, before: change.before, before_mode: change.before_mode, after: None });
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

    #[test]
    fn many_changed_files_start_no_more_git_processes_than_a_few() {
        let _index = SNAPSHOT_INDEX.lock().unwrap();
        let started = [10, 40].map(|count| {
            let (root, work) = git_work("agent-rewind-wide");
            let names: Vec<String> = (10..10 + count).map(|n| format!("{n}.txt")).collect();
            let (old, new) = names.split_at(count / 2);
            old.iter().for_each(|name| std::fs::write(work.join(name), "v1").unwrap());
            let snapshots = Snapshots::open(&root, &work).unwrap();
            let edits = [old, new].map(|names| tool_call(&snapshots, || names.iter().for_each(|name| std::fs::write(work.join(name), "v2").unwrap())));
            STARTED.set(0);
            let changes = session_changes(&snapshots, &edits).unwrap();
            let outcome = restore_files(&snapshots, &edits, &[], 0).unwrap();
            let started = STARTED.get();
            let texts: Vec<_> = names.iter().map(|name| std::fs::read_to_string(work.join(name)).ok()).collect();
            std::fs::remove_dir_all(&root).unwrap();
            assert_eq!(changes.iter().map(|change| &change.path).collect::<Vec<_>>(), names.iter().collect::<Vec<_>>());
            assert_eq!(outcome, RestoredFiles { restored: names.clone(), kept: Vec::new() });
            assert!(texts[..count / 2].iter().all(|text| text.as_deref() == Some("v1")) && texts[count / 2..].iter().all(Option::is_none));
            started
        });
        assert_eq!(started[0], started[1]);
    }

    #[cfg(unix)]
    #[test]
    fn changes_shows_for_each_of_many_files_the_diff_git_gives_for_it_alone() {
        let _index = SNAPSHOT_INDEX.lock().unwrap();
        let (root, work) = git_work("agent-changes-many");
        let write = |name: &str, text: &str| std::fs::write(work.join(name), text).unwrap();
        for name in ["*.txt", "a.txt", "binary", "file", "gone", "link", "mode", "new\nline", "patch", "swap"] {
            write(name, "v1\n\n\n");
        }
        write(".gitattributes", "a.txt diff=hide\n");
        let folder = |name: &str| std::fs::create_dir(work.join(name)).unwrap();
        folder("folder");
        write("folder/f", "v1");
        folder("sub");
        assert!(crate::process::command("git").arg("-C").arg(work.join("sub")).args(["init", "-q"]).status().unwrap().success());
        write("sub/s", "v1");
        commit(&work.join("sub"), "v1");
        let snapshots = Snapshots::open(&root, &work).unwrap();
        let first = tool_call(&snapshots, || {
            write("*.txt", "v2\n\n\n");
            write("a.txt", "v2");
            write("binary", "\0");
            write("new\nline", "v2");
            write("patch", "diff --git a/a.txt b/a.txt\n--- a/a.txt\n+++ b/a.txt\n");
            write("created", "v2");
            write("turned", "v2");
            std::fs::remove_file(work.join("swap")).unwrap();
        });
        // The user's own: "swap" is a file before the first call and a folder before the second.
        folder("swap");
        write("swap/u", "user");
        let second = tool_call(&snapshots, || {
            for name in ["file", "gone", "link", "folder/f"] {
                std::fs::remove_file(work.join(name)).unwrap();
            }
            for name in ["folder", "sub", "swap"] {
                std::fs::remove_dir_all(work.join(name)).unwrap();
            }
            write("folder", "v2");
            folder("file");
            write("file/f", "v2");
            std::os::unix::fs::symlink("a.txt", work.join("link")).unwrap();
            crate::process::make_executable(&work.join("mode")).unwrap();
        });
        std::fs::remove_file(work.join("turned")).unwrap();
        folder("turned");
        write("turned/u", "user");
        let edits = [first, second];
        let both = || {
            let now = snapshots.take().unwrap();
            let alone = changed_paths(&snapshots, &edits).unwrap().into_iter().map(|(path, change)| (snapshots.diff(change.tree, &now, &path).unwrap(), path)).filter(|(diff, _)| !diff.is_empty());
            let shown = session_changes(&snapshots, &edits).unwrap().into_iter().map(|change| (change.diff, change.path));
            (shown.collect::<Vec<_>>(), alone.collect::<Vec<_>>())
        };
        let mut results = vec![both()];
        let store = std::fs::read_dir(root.join(".agents/snapshots")).unwrap().next().unwrap().unwrap().path();
        // The user's: the first gives a submodule a line and no patch, the second hides that a.txt changed.
        for setting in [["diff.submodule", "log"], ["diff.hide.textconv", "true"]] {
            assert!(crate::process::command("git").arg("--git-dir").arg(&store).arg("config").args(setting).status().unwrap().success());
            results.push(both());
        }
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!([0, 1, 2].map(|n| results[n].0.len()), [17, 17, 16]);
        for (shown, alone) in results {
            assert_eq!(shown, alone);
        }
    }

    #[test]
    fn rewind_of_many_files_follows_the_rule_files_it_puts_back_or_deletes() {
        let _index = SNAPSHOT_INDEX.lock().unwrap();
        let (root, work) = git_work("agent-rewind-rules");
        let texts = ["1.txt", "2.txt", "3.txt", "4.txt", "5.txt"];
        let write = |name: &str, text: &str| std::fs::write(work.join(name), text).unwrap();
        texts.iter().chain(&["!first"]).for_each(|name| write(name, "v1\n"));
        write(".gitattributes", "# nothing\n");
        let snapshots = Snapshots::open(&root, &work).unwrap();
        let edits = [
            tool_call(&snapshots, || write("new.log", "x")),
            tool_call(&snapshots, || {
                texts.iter().chain(&["!first"]).for_each(|name| write(name, "v2\n"));
                write(".gitattributes", "*.txt eol=crlf\n");
                write(".gitignore", "*.log\n");
            }),
        ];
        let outcome = restore_files(&snapshots, &edits, &[], 0).unwrap();
        let restored = texts.map(|name| std::fs::read_to_string(work.join(name)).unwrap());
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(outcome, files(&["!first", ".gitattributes", "1.txt", "2.txt", "3.txt", "4.txt", "5.txt", ".gitignore", "new.log"], &[]));
        assert_eq!(restored, ["v1\n"; 5]);
    }

    #[cfg(unix)]
    #[test]
    fn rewind_puts_back_the_other_files_when_one_folder_cannot_be_written() {
        use std::os::unix::fs::PermissionsExt;
        let _index = SNAPSHOT_INDEX.lock().unwrap();
        let (root, work) = git_work("agent-rewind-denied");
        let names = ["a", "b", "locked/f", "y", "z"];
        std::fs::create_dir(work.join("locked")).unwrap();
        let write = |text: &str| names.iter().for_each(|name| std::fs::write(work.join(name), text).unwrap());
        write("v1");
        let snapshots = Snapshots::open(&root, &work).unwrap();
        let edit = tool_call(&snapshots, || write("v2"));
        let lock = |mode: u32| std::fs::set_permissions(work.join("locked"), std::fs::Permissions::from_mode(mode)).unwrap();
        lock(0o555);
        let error = restore_files(&snapshots, &[edit], &[], 0).unwrap_err();
        lock(0o755);
        let texts = names.map(|name| std::fs::read_to_string(work.join(name)).unwrap());
        std::fs::remove_dir_all(&root).unwrap();
        assert!(error.contains("locked/f"), "{error}");
        assert_eq!(texts, ["v1", "v1", "v2", "v1", "v1"]);
    }

    #[cfg(unix)]
    #[test]
    fn rewind_deletes_the_other_new_files_and_nothing_behind_a_link_it_put_back() {
        let _index = SNAPSHOT_INDEX.lock().unwrap();
        let (root, work) = git_work("agent-rewind-link");
        let (outside, link) = (root.join("outside"), work.join("link"));
        std::fs::create_dir(&outside).unwrap();
        std::fs::write(outside.join("f"), "outside").unwrap();
        std::os::unix::fs::symlink(&outside, &link).unwrap();
        let snapshots = Snapshots::open(&root, &work).unwrap();
        let edit = tool_call(&snapshots, || {
            std::fs::remove_file(&link).unwrap();
            std::fs::create_dir(&link).unwrap();
            std::fs::write(link.join("f"), "agent").unwrap();
            std::fs::write(work.join("a"), "agent").unwrap();
        });
        let error = restore_files(&snapshots, &[edit], &[], 0).unwrap_err();
        let (target, text, new) = (std::fs::read_link(&link), std::fs::read_to_string(outside.join("f")), work.join("a").exists());
        std::fs::remove_dir_all(&root).unwrap();
        assert!(error.contains("link/f"), "{error}");
        assert_eq!((target.unwrap(), text.unwrap(), new), (outside, "outside".to_string(), false));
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
        let names = ["a/b", "1", "2", "3", "z"];
        names.iter().for_each(|name| std::fs::write(work.join(name), "x").unwrap());
        let snapshots = Snapshots::open(&root, &work).unwrap();
        let add = tool_call(&snapshots, || std::fs::write(work.join("a/new"), "x").unwrap());
        let replace = tool_call(&snapshots, || {
            std::fs::remove_dir_all(work.join("a")).unwrap();
            ["a", "1", "2", "3", "z"].iter().for_each(|name| std::fs::write(work.join(name), "file").unwrap());
        });
        let outcome = restore_files(&snapshots, &[add, replace], &[], 0);
        let texts = names.map(|name| std::fs::read_to_string(work.join(name)).unwrap_or_default());
        let new = work.join("a/new").exists();
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(outcome, Ok(files(&["1", "2", "3", "a", "a/b", "z"], &[])));
        assert!(new, "the folder comes back as it was before the call that replaced it");
        assert_eq!(texts, ["x"; 5]);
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
