use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ring::digest::{Context, Digest, SHA256};

const KEEP_DAYS: u64 = 30;
/// Index bytes, about 1,600 files: below that, hashing every file costs less than the checks of a kept index.
const KEEP_INDEX_FROM: u64 = if cfg!(test) { 1 } else { 128 * 1024 };
/// A filter such as Git LFS can write more to the disk than git stores.
const SPARE_ROOM: u64 = 1 << 30;
/// FAT rounds an mtime down to 2 s.
const MTIME_STEP: Duration = Duration::from_secs(2);

/// Trees of one git work tree, kept in a private repo under ~/.agents/snapshots so a rewind can put files back.
/// Ignored files are not stored, like in the project's own repo.
pub struct Snapshots {
    git_dir: PathBuf,
    work_tree: PathBuf,
    index: PathBuf,
    /// The project's `.git/info/exclude`; `git add` with our git dir would read our own instead.
    exclude: PathBuf,
    /// The ref this process wrote last.
    last_ref: RefCell<String>,
    /// ~/.agents relative to the work tree, when inside it (a dotfiles repo).
    agent_data: Option<PathBuf>,
    /// One store for every file `take` leaves out, so a move to another work tree keeps them.
    files_git_dir: PathBuf,
}

/// A file that differs between two trees, with its id in each; None where a tree lacks it, a tree id where it is a folder.
#[derive(Default)]
pub struct Change {
    pub before: Option<String>,
    pub after: Option<String>,
    /// Git's mode of `before`, empty where there is none.
    pub before_mode: String,
    /// False when it is a folder on both sides.
    file: bool,
}

/// The directory under ~/.agents/snapshots that holds the store of `work_tree`.
pub(crate) fn store_name(work_tree: &Path) -> String {
    let name = work_tree.to_string_lossy().replace('/', "-");
    // git prints C:/Users/... on Windows, and joining "C:-Users-..." would resolve against drive C instead.
    #[cfg(windows)]
    let name = name.replace([':', '\\'], "-");
    name
}

impl Snapshots {
    pub(crate) fn contains_checkout(&self, cwd: &Path) -> bool {
        let Ok(path) = crate::process::canonicalize(cwd) else { return false };
        let root = crate::process::canonicalize(&self.work_tree).unwrap_or_else(|_| self.work_tree.clone());
        path.starts_with(&root) && !path.ancestors().take_while(|dir| *dir != root).any(|dir| dir.join(".git").exists())
    }

    /// Name of the existing private store. A historical view must not
    /// initialize a new store or inspect the current checkout after /clear.
    pub(crate) fn archive_name(&self) -> Option<&str> {
        self.git_dir.file_name()?.to_str()
    }

    /// None outside a git work tree: snapshotting any directory (say ~) could copy gigabytes.
    pub fn open(home: &Path, cwd: &Path) -> Option<Snapshots> {
        let paths = run(crate::process::command("git").arg("-C").arg(cwd).args(["rev-parse", "--show-toplevel", "--path-format=absolute", "--git-path", "info/exclude"])).ok()?;
        let (top, exclude) = paths.split_once('\n')?;
        let (work_tree, exclude) = (PathBuf::from(top), PathBuf::from(exclude));
        let git_dir = home.join(".agents/snapshots").join(store_name(&work_tree));
        // One index per process, so two agents in the same repo do not fight over index.lock; the private
        // spill dir keeps other local users from locking or planting it, and quitting removes it.
        let spills = crate::tools::spill_dir();
        crate::process::private_dir(&spills).ok()?;
        let index = spills.join("snapshot.index");
        let agent_data = crate::process::canonicalize(home.join(".agents")).ok().and_then(|dir| dir.strip_prefix(&work_tree).ok().map(Path::to_path_buf));
        let files_git_dir = home.join(".agents/snapshots/files");
        Some(Snapshots { git_dir, work_tree, index, exclude, last_ref: RefCell::default(), agent_data, files_git_dir })
    }

    /// Stores the work tree as it is now and returns the tree id.
    /// The tree stays reachable from a ref named after today, so gc packs it and `prune` keeps it for KEEP_DAYS.
    pub fn take(&self) -> Result<String, String> {
        self.init()?;
        self.copy_exclude()?;
        let first = self.last_ref.borrow().is_empty();
        let mut kept = if first { self.load_index() } else { None };
        let mut started = SystemTime::now();
        let mut tree = self.add();
        // A kept index can name objects the store has lost: `git add` would not write them again.
        if kept.is_some() && !tree.as_ref().is_ok_and(|tree| self.git(&["rev-list", "--objects", "--quiet", tree]).is_ok()) {
            kept = None;
            self.empty_index();
            started = SystemTime::now();
            tree = self.add();
        }
        let tree = tree?;
        if first {
            // Only saves time for the next process.
            let _ = self.keep_index(kept, started);
        }
        let tree_ref = format!("refs/snapshots/{}/{tree}", today());
        // Most tool calls change nothing: the ref already exists and no new objects need a gc check.
        if *self.last_ref.borrow() == tree_ref {
            return Ok(tree);
        }
        self.git(&["update-ref", &tree_ref, &tree])?;
        // add and write-tree never start auto gc; it checks a count, and packs in the background.
        self.git(&["gc", "--auto", "--quiet"])?;
        *self.last_ref.borrow_mut() = tree_ref;
        Ok(tree)
    }

    fn add(&self) -> Result<String, String> {
        self.git(&["add", "-A"])?;
        self.git(&["write-tree"])
    }

    fn empty_index(&self) {
        let _ = std::fs::remove_file(&self.index);
    }

    fn kept_index(&self) -> PathBuf {
        self.git_dir.join("kept-index")
    }

    /// Starts this process from the index an earlier one kept, so `git add` hashes only what changed since.
    /// Returns the rules that index was made under, None with an empty index when it cannot give the tree an empty one gives.
    fn load_index(&self) -> Option<Digest> {
        self.empty_index();
        let kept = self.read_kept_index();
        if kept.is_none() {
            self.empty_index();
        }
        kept
    }

    fn read_kept_index(&self) -> Option<Digest> {
        let kept = std::fs::read(self.kept_index()).ok()?;
        let (seal, body) = kept.split_at_checked(SHA256.output_len())?;
        // With no index yet, "others" are all the files `git add` would store.
        let files = self.names(&["-o", "--exclude-standard"])?;
        let (rules, filters) = self.rules(&files, None)?;
        if seal != sealed(&rules, body).as_ref() {
            return None;
        }
        let (at, index) = body.split_first_chunk()?;
        let mut file = crate::process::private_file().write(true).create_new(true).open(&self.index).ok()?;
        file.write_all(index).ok()?;
        // `git add` keeps a tracked file that became ignored, the old case of a renamed file, and a submodule with `ignore = all`.
        let files: HashSet<&str> = files.split('\0').collect();
        let mut stale: String = self.names(&[])?.split_inclusive('\0').filter(|name| !files.contains(name.trim_end_matches('\0'))).collect();
        if filters {
            // What a filter program makes of a file can change without the file.
            stale += &self.names(&["--", ":(exclude,attr:!filter)"])?;
        }
        if !stale.is_empty() {
            let mut child = self.command(&["update-index", "--force-remove", "-z", "--stdin"]).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok()?;
            child.stdin.take().expect("stdin is piped").write_all(stale.as_bytes()).ok()?;
            child.wait().ok()?.success().then_some(())?;
        }
        set_mtime(&self.index, UNIX_EPOCH + Duration::from_secs(u64::from_le_bytes(*at)))?;
        Some(rules)
    }

    /// Leaves a copy of the index for the next process. `started` is the time before `git add` read the first file.
    fn keep_index(&self, rules: Option<Digest>, started: SystemTime) -> Option<()> {
        // Windows has no time of the last change git could check: a copy with the old size and mtime would go unseen.
        if cfg!(windows) || self.index.metadata().ok()?.len() < KEEP_INDEX_FROM {
            return None;
        }
        // Git compares the content of a file whose mtime is not older than the index: it may have changed after `git add` read it.
        set_mtime(&self.index, started)?;
        let rules = match rules {
            Some(rules) => rules,
            None => self.rules(&self.names(&[])?, Some(started))?.0,
        };
        let at = (started - MTIME_STEP).duration_since(UNIX_EPOCH).ok()?.as_secs();
        let body = [&at.to_le_bytes()[..], &std::fs::read(&self.index).ok()?].concat();
        // `git gc` deletes an old `objects/tmp_*`, so a copy cut by a kill does not stay.
        let new = self.git_dir.join(format!("objects/tmp_index_{}", std::process::id()));
        let _ = std::fs::remove_file(&new);
        let write = || {
            let mut file = crate::process::private_file().write(true).create_new(true).open(&new)?;
            file.write_all(sealed(&rules, &body).as_ref())?;
            file.write_all(&body)?;
            std::fs::rename(&new, self.kept_index())
        };
        write().inspect_err(|_| drop(std::fs::remove_file(&new))).ok()
    }

    /// Everything besides a file's content that decides what `git add` stores for `files`, and whether an attribute may name a filter.
    /// None when an index cannot be kept under these rules, or when they may have changed after `since`.
    fn rules(&self, files: &str, since: Option<SystemTime>) -> Option<(Digest, bool)> {
        let variables = self.git(&["var", "-l"]).ok()?;
        let attributes: Vec<&str> = variables.lines().filter_map(|line| line.strip_prefix("GIT_ATTR_")?.split_once('=').map(|(_, path)| path)).collect();
        // git before 2.42 does not say where the user's attributes are.
        if attributes.is_empty() {
            return None;
        }
        let mut dirs = BTreeSet::new();
        for file in files.split_terminator('\0') {
            for dir in Path::new(file).ancestors().skip(1) {
                if !dirs.insert(dir) {
                    break;
                }
            }
        }
        // What git makes of names that differ only in case depends on which of them the index already holds.
        if variables.contains("core.ignorecase=true") {
            let names = || files.split_terminator('\0').chain(dirs.iter().filter_map(|dir| dir.to_str()));
            if names().map(str::to_ascii_lowercase).collect::<HashSet<_>>().len() < names().count() {
                return None;
            }
        }
        let (mut rules, mut filters) = (Context::new(&SHA256), false);
        rules.update(self.git_dir.as_os_str().as_encoded_bytes());
        for line in variables.lines().filter(|line| !line.starts_with("GIT_") || line.starts_with("GIT_ATTR_")) {
            rules.update(line.as_bytes());
            rules.update(b"\n");
        }
        let unchanged = |metadata: &std::fs::Metadata| since.is_none_or(|since| metadata.modified().is_ok_and(|at| at < since - MTIME_STEP)).then_some(());
        let mut add = |path: &Path, metadata: std::io::Result<std::fs::Metadata>| {
            let Ok(metadata) = metadata else { return Some(()) };
            unchanged(&metadata)?;
            // A project can hold a link to /dev/zero here.
            if !metadata.is_file() || metadata.len() > 1 << 20 {
                return None;
            }
            let text = std::fs::read(path).ok()?;
            filters |= text.windows(6).any(|word| word == b"filter");
            // With the mtime: a file changed and changed back may have ruled some files in between.
            rules.update(format!("{path:?} {:?} {}\n", metadata.modified(), text.len()).as_bytes());
            rules.update(&text);
            Some(())
        };
        for dir in &dirs {
            let dir = self.work_tree.join(dir);
            // A deleted .gitattributes shows only here.
            unchanged(&dir.metadata().ok()?)?;
            let path = dir.join(".gitattributes");
            add(&path, path.symlink_metadata())?;
        }
        for path in attributes.iter().map(Path::new) {
            add(path, path.metadata())?;
        }
        Some((rules.finish(), filters))
    }

    /// The names `git ls-files` lists, each ended by a NUL; None when one is not UTF-8.
    fn names(&self, args: &[&str]) -> Option<String> {
        let output = self.command(&["ls-files", "-z"]).args(args).env("GIT_LITERAL_PATHSPECS", "0").output().ok()?;
        output.status.success().then(|| String::from_utf8(output.stdout).ok())?
    }

    fn init(&self) -> Result<(), String> {
        if self.git_dir.exists() {
            return Ok(());
        }
        // Renamed once complete, so neither a kill nor a second agent starting here meets half a store.
        let new = self.git_dir.with_file_name(format!("new-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&new);
        init_store(&new)?;
        // Only saves time: `git add` writes whatever this did not bring.
        let _ = self.copy_head(&new);
        if std::fs::rename(&new, &self.git_dir).is_ok() {
            return Ok(());
        }
        let _ = std::fs::remove_dir_all(&new);
        init_store(&self.git_dir)
    }

    /// Copies the files of the project's HEAD as one pack: `git add` would write each as a loose object, about 1 ms per file.
    /// index-pack hashes every object, so a damaged or SHA-256 project cannot put a wrong one in the store.
    fn copy_head(&self, store: &Path) -> std::io::Result<()> {
        let project = || {
            let mut command = crate::process::command("git");
            command.arg("-C").arg(&self.work_tree);
            command
        };
        // HEAD can hold many times the files a sparse checkout has on disk.
        if run(project().args(["config", "--type=bool", "core.sparseCheckout"])).is_ok_and(|sparse| sparse == "true") {
            return Ok(());
        }
        // `allow-any` keeps a partial clone from downloading what it lacks.
        let mut pack = project().args(["pack-objects", "--revs", "--stdout", "--window=0", "--missing=allow-any", "-q"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
        pack.stdin.take().expect("stdin is piped").write_all(b"HEAD^{tree}\n")?;
        store_git(store).args(["index-pack", "--stdin"]).stdin(pack.stdout.take().expect("stdout is piped")).output()?;
        pack.wait().map(|_| ())
    }

    /// Files hidden only by the project's info/exclude (often `.env`) must stay out of the snapshots too, and so must the agent's own data.
    fn copy_exclude(&self) -> Result<(), String> {
        let mut rules = match std::fs::read(&self.exclude) {
            Ok(rules) => rules,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(format!("Cannot read {}: {e}", self.exclude.display())),
        };
        // Each take would store these again, the snapshot stores themselves included.
        // shortcut: glob characters in `agent_data` are not escaped; such a path keeps them in the snapshots.
        if let Some(dir) = &self.agent_data {
            for data in ["sessions", "snapshots", "models"] {
                // Git rules split on `/` only; Windows paths display with `\`.
                let rule = dir.join(data).display().to_string().replace(std::path::MAIN_SEPARATOR, "/");
                rules.extend_from_slice(format!("\n/{rule}/").as_bytes());
            }
        }
        let info = self.git_dir.join("info");
        std::fs::create_dir_all(&info).map_err(|e| format!("Cannot create {}: {e}", info.display()))?;
        let ours = info.join("exclude");
        std::fs::write(&ours, rules).map_err(|e| format!("Cannot write {}: {e}", ours.display()))
    }

    /// The files that differ between the two trees of each pair, by path.
    pub fn changed(&self, pairs: &[(&str, &str)]) -> Result<Vec<HashMap<String, Change>>, String> {
        if pairs.is_empty() {
            return Ok(Vec::new());
        }
        let mut command = self.command(&["diff-tree", "--stdin", "-r", "-t", "--raw", "-z", "--no-renames"]);
        // `git diff` reads this setting and diff-tree does not; a rewind leaves alone the submodules it hides.
        if self.git(&["config", "diff.ignoreSubmodules"]).is_ok_and(|value| value == "all") {
            command.arg("--ignore-submodules=all");
        }
        let output = run_with_input(&mut command, pairs.iter().map(|(from, to)| format!("{from} {to}\n")).collect::<String>().as_bytes())?;
        let mut rest = output.as_slice();
        let mut changed = Vec::new();
        for (from, to) in pairs {
            // diff-tree leaves out a pair whose tree `prune` deleted, and still exits 0.
            rest = rest.strip_prefix(format!("{from} {to}\n").as_bytes()).ok_or_else(|| format!("Cannot read snapshot {from} or {to}"))?;
            let mut files: HashMap<String, Change> = HashMap::new();
            while let Some(record) = rest.strip_prefix(b":") {
                let mut parts = record.splitn(3, |byte| *byte == 0);
                let (Some(fields), Some(path), Some(next)) = (parts.next(), parts.next(), parts.next()) else { return Err("git diff-tree stopped halfway".into()) };
                rest = next;
                // Paths go to git as strings, so a rewind has never put back one that is not UTF-8.
                let Ok(path) = std::str::from_utf8(path) else { continue };
                let fields = String::from_utf8_lossy(fields);
                let [from_mode, to_mode, from_id, to_id, _] = fields.split(' ').collect::<Vec<_>>()[..] else { return Err(format!("Cannot read git diff-tree: {fields}")) };
                // A file that became a folder has one record for each.
                let change = files.entry(path.to_string()).or_default();
                if from_mode != "000000" {
                    change.before = Some(from_id.to_string());
                    change.before_mode = from_mode.to_string();
                }
                if to_mode != "000000" {
                    change.after = Some(to_id.to_string());
                }
                change.file |= from_mode != "040000" && to_mode != "040000";
            }
            files.retain(|_, change| change.file);
            changed.push(files);
        }
        Ok(changed)
    }

    /// The unified diff of `path` between two trees, empty when it is the same in both.
    pub fn diff(&self, from: &str, to: &str, path: &str) -> Result<String, String> {
        self.git(&["--literal-pathspecs", "diff", "--no-color", "--no-ext-diff", "--no-renames", from, to, "--", path])
    }

    /// The diff `diff` gives, for every file that differs between two trees at once, by path.
    /// An error when the answer has another number of patches than files, as when a textconv hides a change.
    pub fn diffs(&self, from: &str, to: &str) -> Result<HashMap<String, String>, String> {
        // A submodule named by the user's `diff.submodule` would add lines that belong to no patch.
        let output = self.git(&["diff", "--no-color", "--no-ext-diff", "--no-renames", "--submodule=short", "--raw", "-p", "-z", from, to])?;
        let mut rest = output.as_str();
        let mut files = Vec::new();
        while let Some(record) = rest.strip_prefix(':') {
            let [fields, path, next] = record.splitn(3, '\0').collect::<Vec<_>>()[..] else { return Err("git diff stopped halfway".into()) };
            // A file that became a symlink has two patches: a deletion and a creation.
            files.push((path, if fields.ends_with('T') { 2 } else { 1 }));
            rest = next;
        }
        // A patch starts every line of a file's text with a space, `+`, `-` or `\`, and escapes a line break in a name.
        let text = rest.replacen('\0', "\n", 1);
        let mut patches = text.split("\ndiff --git ").skip(1);
        let mut diffs = HashMap::new();
        for (path, count) in files {
            let patches: Vec<String> = patches.by_ref().take(count).map(|patch| format!("diff --git {patch}")).collect();
            if patches.len() < count {
                return Err(format!("git diff has no patch for {path}"));
            }
            diffs.insert(path.to_string(), patches.join("\n").trim_end_matches('\n').to_string());
        }
        if patches.next().is_some() {
            return Err("git diff has more patches than files".into());
        }
        Ok(diffs)
    }

    /// The id of each of `paths` that `tree` holds.
    pub fn ids(&self, tree: &str, paths: &[&str]) -> Result<HashMap<String, String>, String> {
        ids(|| self.command(&[]), tree, paths)
    }

    /// The project's HEAD commit, None before its first commit.
    pub fn head(&self) -> Option<String> {
        run(self.project().args(["rev-parse", "--verify", "-q", "HEAD"])).ok()
    }

    /// The id of each of `paths` that the project's `commit` holds; none when git has deleted the commit.
    pub fn committed_ids(&self, commit: &str, paths: &[&str]) -> HashMap<String, String> {
        ids(|| self.project(), commit, paths).unwrap_or_default()
    }

    fn project(&self) -> Command {
        let mut command = crate::process::command("git");
        command.arg("-C").arg(&self.work_tree);
        command
    }

    /// Those of `paths` that the work tree's ignore rules, as they are on disk now, ignore.
    pub fn ignored(&self, paths: &[&str]) -> Result<HashSet<String>, String> {
        let input: String = paths.iter().flat_map(|path| [*path, "\0"]).collect();
        let output = output_with_input(&mut self.command(&["check-ignore", "--no-index", "-z", "--stdin"]), input.as_bytes())?;
        // 1: it ignores none of them.
        if !matches!(output.status.code(), Some(0 | 1)) {
            return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
        }
        Ok(String::from_utf8_lossy(&output.stdout).split_terminator('\0').map(String::from).collect())
    }

    /// Whether `path` is a folder on disk, not a link to one.
    pub fn is_folder(&self, path: &str) -> bool {
        self.work_tree.join(path).symlink_metadata().is_ok_and(|file| file.is_dir())
    }

    /// Stores a tree of `entries`, lines of `update-index --index-info` that end in a NUL: alone, or put in place in what `take` stored last.
    pub fn tree(&self, entries: &str, in_last: bool) -> Result<String, String> {
        let index = self.index.with_extension("entries");
        let _ = std::fs::remove_file(&index);
        if in_last {
            std::fs::copy(&self.index, &index).map_err(|e| format!("Cannot copy {}: {e}", self.index.display()))?;
        }
        run_with_input(self.command(&["update-index", "-z", "--index-info"]).env("GIT_INDEX_FILE", &index), entries.as_bytes())?;
        run(self.command(&["write-tree"]).env("GIT_INDEX_FILE", &index))
    }

    pub fn free_space(&self) -> Option<u64> {
        crate::process::free_space(&self.work_tree)
    }

    /// Whether `free` bytes hold every file of `tree`, with `SPARE_ROOM` left.
    pub fn fits(&self, tree: &str, free: Option<u64>) -> bool {
        let (Some(free), Ok(files)) = (free, self.git(&["ls-tree", "-r", "-l", tree])) else { return false };
        files.lines().filter_map(|file| file.split_whitespace().nth(3)?.parse::<u64>().ok()).sum::<u64>() + SPARE_ROOM <= free
    }

    /// Writes `path` as it is in `tree`; git goes on after a file it cannot write, and then this names every such file.
    pub fn checkout(&self, tree: &str, path: &str) -> Result<(), String> {
        self.git(&["--literal-pathspecs", "checkout", tree, "--", path]).map(|_| ())
    }

    pub fn delete(&self, path: &str) -> Result<(), String> {
        let file = self.work_tree.join(path);
        match std::fs::remove_file(&file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("Cannot delete {}: {e}", file.display())),
            _ => Ok(()),
        }
    }

    /// Whether `take` stores `path`: inside the work tree and not ignored.
    pub fn stores(&self, path: &Path) -> Result<bool, String> {
        let Ok(relative) = path.strip_prefix(&self.work_tree) else { return Ok(false) };
        // Asked before the first `take`, which would make the store.
        self.init()?;
        self.copy_exclude()?;
        Ok(self.ignored(&[&relative.to_string_lossy()])?.is_empty())
    }

    /// Stores one file `take` leaves out and returns its blob id, None when it does not exist.
    pub fn save_file(&self, path: &Path) -> Result<Option<String>, String> {
        let Some(blob) = self.file_blob(path, true)? else { return Ok(None) };
        run(store_git(&self.files_git_dir).args(["update-ref", &format!("refs/snapshots/{}/{blob}", today()), &blob]))?;
        run(store_git(&self.files_git_dir).args(["gc", "--auto", "--quiet"]))?;
        Ok(Some(blob))
    }

    /// The blob id `path` has now, without storing it.
    pub fn file_id(&self, path: &Path) -> Result<Option<String>, String> {
        self.file_blob(path, false)
    }

    /// Writes the stored `blob` to `path`, or deletes `path` when None.
    pub fn restore_file(&self, path: &Path, blob: Option<&str>) -> Result<(), String> {
        let Some(blob) = blob else {
            return match std::fs::remove_file(path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("Cannot delete {}: {e}", path.display())),
                _ => Ok(()),
            };
        };
        let output = store_git(&self.files_git_dir).args(["cat-file", "blob", blob]).output().map_err(|e| format!("Cannot run git: {e}"))?;
        if !output.status.success() {
            return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
        }
        crate::tools::hashline::replace_file(path, &output.stdout)
    }

    /// Hashes the bytes the edit tools read, so a symlink hashes its target like Write follows it.
    fn file_blob(&self, path: &Path, write: bool) -> Result<Option<String>, String> {
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(format!("Cannot read {}: {e}", path.display())),
        };
        init_store(&self.files_git_dir)?;
        let mut command = store_git(&self.files_git_dir);
        command.args(["hash-object", "--stdin"]);
        if write {
            command.arg("-w");
        }
        let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("Cannot run git: {e}"))?;
        child.stdin.take().expect("stdin is piped").write_all(&bytes).map_err(|e| format!("Cannot write to git hash-object: {e}"))?;
        let output = child.wait_with_output().map_err(|e| format!("Cannot run git: {e}"))?;
        if !output.status.success() {
            return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
        }
        Ok(Some(String::from_utf8_lossy(&output.stdout).trim().to_string()))
    }

    fn git(&self, args: &[&str]) -> Result<String, String> {
        run(&mut self.command(args))
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = store_git(&self.git_dir);
        command.arg("--work-tree").arg(&self.work_tree);
        command.args(["-c", "core.autocrlf=false"]);
        // Each of these would let git skip a changed file, and a kept index would carry that into the next session.
        command.args(["-c", "core.trustctime=true", "-c", "core.checkStat=default", "-c", "core.fsmonitor=false"]);
        command.args(args).env("GIT_INDEX_FILE", &self.index);
        command.current_dir(&self.work_tree);
        command
    }
}

fn sealed(rules: &Digest, body: &[u8]) -> Digest {
    let mut seal = Context::new(&SHA256);
    seal.update(rules.as_ref());
    seal.update(body);
    seal.finish()
}

fn set_mtime(path: &Path, at: SystemTime) -> Option<()> {
    std::fs::File::options().write(true).open(path).ok()?.set_modified(at).ok()
}

/// Deletes snapshot days older than KEEP_DAYS from every project's store, and a whole store once none is left.
/// Takes seconds of git gc per store, so run it off the main thread.
pub fn prune(home: &Path) {
    let Ok(stores) = std::fs::read_dir(home.join(".agents/snapshots")) else { return };
    for store in stores.filter_map(|e| e.ok()).map(|e| e.path()) {
        let Some(name) = store.file_name().and_then(|name| name.to_str()).map(String::from) else { continue };
        // Store names start with '-' (the absolute path), so "trash-" is only ever a store an interrupted prune was deleting,
        // and "new-" one an agent is making, or was when it got killed.
        if name.starts_with("trash-") || name.starts_with("new-") && older_than_a_day(&store) {
            let _ = std::fs::remove_dir_all(&store);
            continue;
        }
        // Each failure below only costs disk space until the next prune.
        match expire(&store) {
            // Nothing taken here for KEEP_DAYS, say a removed worktree. Renamed first, so a quit halfway leaves a trash dir.
            Ok((expired, 0)) if expired > 0 => {
                let trash = store.with_file_name(format!("trash{name}"));
                if std::fs::rename(&store, &trash).is_ok() {
                    let _ = std::fs::remove_dir_all(&trash);
                }
            }
            // Auto gc only packs loose objects; the expired ones in old packs go only with a full gc.
            Ok((expired, _)) if expired > 0 => {
                let _ = store_git(&store).args(["gc", "--quiet"]).output();
            }
            _ => {}
        }
    }
}

fn older_than_a_day(path: &Path) -> bool {
    path.metadata().and_then(|file| file.modified()).is_ok_and(|at| at.elapsed().is_ok_and(|age| age.as_secs() > 86_400))
}

/// Deletes the refs of days older than KEEP_DAYS; returns how many it deleted and how many are left.
fn expire(git_dir: &Path) -> Result<(usize, usize), String> {
    let refs = run(store_git(git_dir).args(["for-each-ref", "--format=%(refname)", "refs/snapshots/"]))?;
    let oldest_kept = today().saturating_sub(KEEP_DAYS);
    let (expired, kept): (Vec<&str>, Vec<&str>) = refs.lines().partition(|name| name.split('/').nth(2).and_then(|day| day.parse::<u64>().ok()).is_some_and(|day| day < oldest_kept));
    if !expired.is_empty() {
        let deletes: String = expired.iter().map(|name| format!("delete {name}\n")).collect();
        let mut child = store_git(git_dir).args(["update-ref", "--stdin"]).stdin(Stdio::piped()).stdout(Stdio::null()).spawn().map_err(|e| format!("Cannot run git: {e}"))?;
        child.stdin.take().expect("stdin is piped").write_all(deletes.as_bytes()).map_err(|e| format!("Cannot write to git update-ref: {e}"))?;
        if !child.wait().map_err(|e| format!("Cannot run git: {e}"))?.success() {
            return Err("git update-ref could not delete expired snapshots".into());
        }
    }
    Ok((expired.len(), kept.len()))
}

/// git on one snapshot store. The gc settings go on the command line: stores made before 0.1.0 saved gc.auto=0 and never packed.
fn store_git(git_dir: &Path) -> Command {
    #[cfg(test)]
    tests::STARTED.set(tests::STARTED.get() + 1);
    let mut command = crate::process::command("git");
    command.arg("--git-dir").arg(git_dir);
    // Git's default waits for 6700 loose objects; packing sooner stores each edit as a small delta.
    command.args(["-c", "gc.auto=500"]);
    // Expired snapshots leave many unreachable objects; with the default two-week grace gc warns
    // into gc.log and skips auto gc for a day. An hour still covers a take between write-tree and update-ref.
    command.args(["-c", "gc.pruneExpire=1.hour.ago"]);
    command
}

/// Snapshots hold every file of the project, .env included, so only this user may read them.
fn init_store(git_dir: &Path) -> Result<(), String> {
    if git_dir.exists() {
        return Ok(());
    }
    let parent = git_dir.parent().expect("git_dir is under ~/.agents/snapshots");
    std::fs::create_dir_all(parent).map_err(|e| format!("Cannot create {}: {e}", parent.display()))?;
    crate::process::private_dir(git_dir)?;
    run(crate::process::command("git").args(["init", "-q", "--bare", "--shared=0600"]).arg(git_dir)).map(|_| ())
}

/// Days since the Unix epoch, in UTC.
fn today() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).expect("clock is after 1970").as_secs() / 86_400
}

fn ids(git: impl Fn() -> Command, tree: &str, paths: &[&str]) -> Result<HashMap<String, String>, String> {
    let mut ids = HashMap::new();
    // Windows takes at most 32,767 characters on a command line.
    for paths in paths.chunks(100) {
        let entries = run(git().args(["--literal-pathspecs", "ls-tree", "-t", "-z", tree, "--"]).args(paths))?;
        for (fields, path) in entries.split('\0').filter_map(|entry| entry.split_once('\t')) {
            let id = fields.rsplit(' ').next().expect("rsplit gives at least one part");
            ids.insert(path.to_string(), id.to_string());
        }
    }
    Ok(ids)
}

/// The input goes in from its own thread: git answers before it has read all of it, and both pipes can fill up.
fn output_with_input(command: &mut Command, input: &[u8]) -> Result<Output, String> {
    let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("Cannot run git: {e}"))?;
    let mut stdin = child.stdin.take().expect("stdin is piped");
    let output = std::thread::scope(|scope| {
        scope.spawn(move || stdin.write_all(input));
        child.wait_with_output()
    });
    output.map_err(|e| format!("Cannot run git: {e}"))
}

fn run_with_input(command: &mut Command, input: &[u8]) -> Result<Vec<u8>, String> {
    let output = output_with_input(command, input)?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    Ok(output.stdout)
}

fn run(command: &mut Command) -> Result<String, String> {
    let output = command.output().map_err(|e| format!("Cannot run git: {e}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim_end_matches('\n').to_string())
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// Snapshots keeps one git index per process, so tests that take snapshots run one at a time.
    pub static SNAPSHOT_INDEX: std::sync::Mutex<()> = std::sync::Mutex::new(());

    thread_local! {
        /// How many git processes this test started on a snapshot store.
        pub static STARTED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }

    /// A fresh git work tree at `<tmp>/<name>-<pid>/work`; returns the root and the work tree.
    pub fn git_work(name: &str) -> (PathBuf, PathBuf) {
        let root = std::env::temp_dir().join(format!("{name}-{}", std::process::id()));
        let work = root.join("work");
        std::fs::create_dir_all(&work).unwrap();
        assert!(crate::process::command("git").arg("-C").arg(&work).args(["init", "-q"]).status().unwrap().success());
        (root, work)
    }

    #[test]
    fn restoring_a_path_with_glob_characters_touches_only_that_file() {
        let _index = SNAPSHOT_INDEX.lock().unwrap();
        let (root, work) = git_work("agent-restore-glob");
        // `[b]` and not `*`: Windows forbids `*` in file names.
        std::fs::write(work.join("a[b].txt"), "v1").unwrap();
        std::fs::write(work.join("ab.txt"), "v1").unwrap();
        let snapshots = Snapshots::open(&root, &work).unwrap();
        let tree = snapshots.take().unwrap();
        std::fs::write(work.join("a[b].txt"), "v2").unwrap();
        std::fs::write(work.join("ab.txt"), "user").unwrap();
        snapshots.checkout(&tree, "a[b].txt").unwrap();
        let state = [std::fs::read_to_string(work.join("a[b].txt")).unwrap(), std::fs::read_to_string(work.join("ab.txt")).unwrap()];
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(state, ["v1", "user"]);
    }

    #[test]
    fn a_tree_fits_only_with_room_to_spare() {
        let _index = SNAPSHOT_INDEX.lock().unwrap();
        let (root, work) = git_work("agent-snapshot-room");
        std::fs::create_dir(work.join("d")).unwrap();
        std::fs::write(work.join("a b"), "12345").unwrap();
        std::fs::write(work.join("d/c"), "123").unwrap();
        let snapshots = Snapshots::open(&root, &work).unwrap();
        let tree = snapshots.take().unwrap();
        let fits = [None, Some(SPARE_ROOM + 7), Some(SPARE_ROOM + 8)].map(|free| snapshots.fits(&tree, free));
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(fits, [false, false, true]);
    }

    #[test]
    fn thousands_of_pairs_and_hundreds_of_paths_are_read_whole() {
        let _index = SNAPSHOT_INDEX.lock().unwrap();
        let (root, work) = git_work("agent-snapshot-pairs");
        let snapshots = Snapshots::open(&root, &work).unwrap();
        let empty = snapshots.take().unwrap();
        let names: Vec<String> = (0..250).map(|n| format!("{n}.txt")).collect();
        for name in &names[..3] {
            std::fs::write(work.join(name), "x").unwrap();
        }
        let few = snapshots.take().unwrap();
        for name in &names {
            std::fs::write(work.join(name), "x").unwrap();
        }
        let many = snapshots.take().unwrap();
        // Far more than the 64 KB a pipe holds, in both directions.
        let changed = snapshots.changed(&vec![(empty.as_str(), few.as_str()); 10_000]).unwrap();
        let ids = snapshots.ids(&many, &names.iter().map(String::as_str).collect::<Vec<_>>()).unwrap();
        // git also stores names that are not UTF-8; macOS and Windows cannot have such a file on disk.
        let entries = [&b"100644 blob "[..], ids["0.txt"].as_bytes(), b"\tbad\xff\x00100644 blob ", ids["0.txt"].as_bytes(), b"\tgood\0"].concat();
        let odd = String::from_utf8(run_with_input(&mut snapshots.command(&["mktree", "-z"]), &entries).unwrap()).unwrap();
        let named: Vec<String> = snapshots.changed(&[(&empty, odd.trim())]).unwrap().remove(0).into_keys().collect();
        std::fs::remove_dir_all(&root).unwrap();
        assert!(changed.len() == 10_000 && changed.iter().all(|files| files.len() == 3));
        assert_eq!(ids.len(), 250);
        assert_eq!(named, ["good"]);
    }

    #[test]
    fn snapshots_skip_files_the_project_excludes_locally() {
        let _index = SNAPSHOT_INDEX.lock().unwrap();
        let (root, work) = git_work("agent-snapshot-exclude");
        std::fs::write(work.join(".git/info/exclude"), ".env\n").unwrap();
        std::fs::write(work.join(".env"), "TOKEN=x").unwrap();
        std::fs::write(work.join("a.txt"), "a").unwrap();
        let snapshots = Snapshots::open(&root, &work).unwrap();
        let tree = snapshots.take().unwrap();
        let git_dir = std::fs::read_dir(root.join(".agents/snapshots")).unwrap().next().unwrap().unwrap().path();
        let listing = crate::process::command("git").arg("--git-dir").arg(&git_dir).args(["ls-tree", "--name-only", &tree]).output().unwrap();
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(String::from_utf8(listing.stdout).unwrap(), "a.txt\n");
    }

    #[test]
    fn a_project_without_a_store_yet_already_knows_what_it_leaves_out() {
        let _index = SNAPSHOT_INDEX.lock().unwrap();
        let (root, work) = git_work("agent-snapshot-first");
        std::fs::write(work.join(".git/info/exclude"), ".env\n").unwrap();
        let snapshots = Snapshots::open(&root, &work).unwrap();
        let stored = [".env", "a.txt"].map(|name| snapshots.stores(&snapshots.work_tree.join(name)));
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(stored, [Ok(false), Ok(true)]);
    }

    #[test]
    fn snapshots_skip_the_agent_data_inside_the_work_tree() {
        let _index = SNAPSHOT_INDEX.lock().unwrap();
        // The home is the work tree, as with ~/.agents in a dotfiles repo; the store lands inside it too.
        let (root, home) = git_work("agent-snapshot-home");
        for path in [".agents/sessions/a.jsonl", ".agents/models/voice.bin", ".agents/settings.json"] {
            std::fs::create_dir_all(home.join(path).parent().unwrap()).unwrap();
            std::fs::write(home.join(path), "x").unwrap();
        }
        let snapshots = Snapshots::open(&home, &home).unwrap();
        snapshots.take().unwrap();
        let tree = snapshots.take().unwrap();
        let listing = snapshots.git(&["ls-tree", "-r", "--name-only", &tree]).unwrap();
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(listing, ".agents/settings.json");
    }

    fn project_git(work: &Path, args: &[&str]) -> Result<String, String> {
        let settings = ["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"];
        run(crate::process::command("git").arg("-C").arg(work).args(settings).args(args))
    }

    /// The first snapshot's tree, the tree of a store that got nothing from HEAD, and how many loose objects each store holds.
    fn first_snapshots(root: &Path, work: &Path) -> [(String, String); 2] {
        let snapshots = Snapshots::open(root, work).unwrap();
        let empty = Snapshots { git_dir: snapshots.git_dir.with_file_name("-empty"), ..Snapshots::open(root, work).unwrap() };
        init_store(&empty.git_dir).unwrap();
        [snapshots, empty].map(|store| {
            // The other store's index would hide from `git add` that this one lacks the objects.
            let _ = std::fs::remove_file(&store.index);
            (store.take().unwrap(), store.git(&["count-objects"]).unwrap())
        })
    }

    #[test]
    fn the_first_snapshot_writes_only_what_head_lacks_and_outlives_the_project() {
        let _index = SNAPSHOT_INDEX.lock().unwrap();
        let (root, work) = git_work("agent-snapshot-head");
        let git = |args: &[&str]| project_git(&work, args);
        let write = |name: &str, text: &str| std::fs::write(work.join(name), text).unwrap();
        for i in 0..30 {
            std::fs::create_dir(work.join(format!("d{i}"))).unwrap();
            write(&format!("d{i}/f"), &i.to_string());
        }
        write("both", "base");
        write("crlf", "a\r\nb\r\n");
        write("tracked.log", "ignored later");
        #[cfg(unix)]
        std::os::unix::fs::symlink("crlf", work.join("link")).unwrap();
        std::fs::create_dir(work.join("module")).unwrap();
        project_git(&work.join("module"), &["init", "-q"]).unwrap();
        project_git(&work.join("module"), &["commit", "-qm", "module", "--allow-empty"]).unwrap();
        git(&["add", "-A"]).unwrap();
        git(&["commit", "-qm", "base"]).unwrap();
        git(&["checkout", "-qb", "theirs"]).unwrap();
        write("both", "theirs");
        git(&["commit", "-qam", "theirs"]).unwrap();
        git(&["checkout", "-q", "-"]).unwrap();
        write("both", "ours");
        git(&["commit", "-qam", "ours"]).unwrap();
        git(&["merge", "-q", "theirs"]).expect_err("both sides changed the file");
        git(&["config", "core.autocrlf", "true"]).unwrap();
        write(".gitignore", "*.log\n");
        write("new.log", "ignored");
        write(".git/info/exclude", ".env\n");
        write(".env", "TOKEN=x");
        write("d1/f", "edited");
        write("d2/new", "untracked");
        std::fs::remove_file(work.join("d3/f")).unwrap();
        #[cfg(unix)]
        crate::process::make_executable(&work.join("d4/f")).unwrap();

        let snapshots = Snapshots::open(&root, &work).unwrap();
        let [(tree, loose), (expected, all_loose)] = first_snapshots(&root, &work);
        std::fs::remove_dir_all(work.join(".git/objects")).unwrap();
        let stored = snapshots.git(&["cat-file", "blob", &format!("{tree}:d5/f")]);
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(tree, expected);
        let count = |line: &str| line.split(' ').next().unwrap().parse::<usize>().unwrap();
        assert!(count(&loose) < 15 && count(&all_loose) > 60, "{loose}, without HEAD {all_loose}");
        assert_eq!(stored, Ok("5".into()));
    }

    #[test]
    fn the_first_snapshot_is_the_same_whatever_the_project_can_give() {
        let _index = SNAPSHOT_INDEX.lock().unwrap();
        for case in ["no commits", "sha256", "damaged", "sparse", "shared"] {
            let (root, mut work) = git_work("agent-snapshot-odd");
            if case == "sha256" {
                std::fs::remove_dir_all(work.join(".git")).unwrap();
                project_git(&work, &["init", "-q", "--object-format=sha256"]).unwrap();
            }
            std::fs::create_dir(work.join("d")).unwrap();
            std::fs::write(work.join("a.txt"), "a").unwrap();
            std::fs::write(work.join("d/b.txt"), "b").unwrap();
            if case != "no commits" {
                project_git(&work, &["add", "-A"]).unwrap();
                project_git(&work, &["commit", "-qm", "base"]).unwrap();
            }
            if case == "damaged" {
                let blob = project_git(&work, &["rev-parse", "HEAD:a.txt"]).unwrap();
                let object = work.join(".git/objects").join(&blob[..2]).join(&blob[2..]);
                std::fs::remove_file(&object).unwrap();
                std::fs::write(&object, "").unwrap();
            }
            if case == "sparse" {
                project_git(&work, &["sparse-checkout", "set", "d"]).unwrap();
            }
            if case == "shared" {
                project_git(&work, &["clone", "-q", "--shared", ".", "../clone"]).unwrap();
                work = root.join("clone");
            }
            let [(tree, _), (expected, _)] = first_snapshots(&root, &work);
            std::fs::remove_dir_all(&root).unwrap();
            assert_eq!(tree, expected, "{case}");
        }
    }

    #[cfg(unix)]
    type Change<'a> = &'a dyn Fn();

    /// The work tree's snapshot in a new session, the one a store with no kept index makes, and whether the session starts from a kept one.
    #[cfg(unix)]
    fn next_session(root: &Path, work: &Path) -> (Result<String, String>, Result<String, String>, bool) {
        let kept = Snapshots::open(root, work).unwrap().load_index().is_some();
        let tree = Snapshots::open(root, work).unwrap().take();
        let empty = Snapshots { git_dir: root.join(".agents/snapshots/-empty"), ..Snapshots::open(root, work).unwrap() };
        init_store(&empty.git_dir).unwrap();
        std::fs::copy(Snapshots::open(root, work).unwrap().git_dir.join("config"), empty.git_dir.join("config")).unwrap();
        let _ = std::fs::remove_file(empty.kept_index());
        (tree, empty.take(), kept)
    }

    /// Dates every file and directory back, as if nothing had touched the work tree for a while.
    #[cfg(unix)]
    fn age(path: &Path) {
        let kind = path.symlink_metadata().unwrap().file_type();
        if kind.is_dir() {
            std::fs::read_dir(path).unwrap().for_each(|entry| age(&entry.unwrap().path()));
        }
        if !kind.is_symlink() {
            std::fs::File::open(path).unwrap().set_modified(SystemTime::now() - Duration::from_secs(1000)).unwrap();
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_session_that_starts_from_the_kept_index_takes_the_snapshot_an_empty_index_gives() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let _index = SNAPSHOT_INDEX.lock().unwrap();
        let (root, work) = git_work("agent-snapshot-kept");
        let at = |name: &str| work.join(name);
        let write = |name: &str, text: &str| std::fs::write(at(name), text).unwrap();
        let commit = |dir: &Path| drop(project_git(dir, &["commit", "-qam", "x", "--allow-empty"]).unwrap());
        for dir in ["dir", "module", "Case"] {
            std::fs::create_dir(at(dir)).unwrap();
        }
        for name in ["a", "b", "gone", "moved", "dir/f", "file", "touched", "Case/Name", "secret", "mode"] {
            write(name, name);
        }
        write("crlf", "1\r\n2\r\n");
        write(".gitmodules", "[submodule \"module\"]\n\tpath = module\n\turl = ./module\n\tignore = all\n");
        symlink("a", at("link")).unwrap();
        project_git(&at("module"), &["init", "-q"]).unwrap();
        commit(&at("module"));
        project_git(&work, &["add", "-A"]).unwrap();
        commit(&work);
        age(&work);
        let snapshots = Snapshots::open(&root, &work).unwrap();
        snapshots.init().unwrap();
        std::fs::write(root.join("filter"), "1").unwrap();
        let filter = format!("cat - '{}'", root.join("filter").display());
        let monitor = root.join("nothing-changed");
        std::fs::write(&monitor, "#!/bin/sh\nprintf 'token\\0'\n").unwrap();
        crate::process::make_executable(&monitor).unwrap();
        // Settings that let git miss a change; the user's own config can hold them.
        for (name, value) in [
            ("core.trustctime", "false"),
            ("core.checkStat", "minimal"),
            ("core.untrackedCache", "true"),
            ("core.splitIndex", "true"),
            ("core.fsmonitor", monitor.to_str().unwrap()),
            ("filter.x.clean", &filter),
            // A gc still running in the background would write into the folder this test deletes.
            ("gc.autoDetach", "false"),
        ] {
            snapshots.git(&["config", name, value]).unwrap();
        }

        let steps: [(&str, bool, Change); 19] = [
            ("the first session", false, &|| {}),
            ("nothing changed", true, &|| {}),
            ("an edit", true, &|| write("a", "longer")),
            ("same size and mtime", true, &|| {
                let old = at("b").metadata().unwrap().modified().unwrap();
                // Git compares times in whole seconds.
                std::thread::sleep(Duration::from_millis(1100));
                write("b", "B");
                std::fs::File::open(at("b")).unwrap().set_modified(old).unwrap();
            }),
            ("a mode", true, &|| std::fs::set_permissions(at("mode"), std::fs::Permissions::from_mode(0o755)).unwrap()),
            ("a deletion", true, &|| std::fs::remove_file(at("gone")).unwrap()),
            ("a rename", true, &|| std::fs::rename(at("moved"), at("dir/moved")).unwrap()),
            ("a rename that changes only the case", true, &|| std::fs::rename(at("Case"), at("case")).unwrap()),
            ("a file becomes a folder", true, &|| {
                std::fs::remove_file(at("file")).unwrap();
                std::fs::create_dir(at("file")).unwrap();
                write("file/inside", "x");
            }),
            ("and a file again", true, &|| {
                std::fs::remove_dir_all(at("file")).unwrap();
                write("file", "file");
            }),
            ("a symlink", true, &|| {
                std::fs::remove_file(at("link")).unwrap();
                symlink("b", at("link")).unwrap();
            }),
            ("touched", true, &|| std::fs::File::open(at("touched")).unwrap().set_modified(SystemTime::now()).unwrap()),
            (".gitignore", true, &|| write(".gitignore", "secret\n")),
            ("info/exclude", true, &|| write(".git/info/exclude", "touched\n")),
            ("a commit in a submodule its parent ignores", true, &|| commit(&at("module"))),
            ("a branch switch", true, &|| {
                project_git(&work, &["stash", "-qu"]).unwrap();
            }),
            // Aged: a session that starts with no kept index keeps none while folders change.
            ("a new .gitattributes", false, &|| {
                write(".gitattributes", "* text=auto\n");
                age(&work);
            }),
            ("a changed one in a folder", false, &|| {
                write("dir/.gitattributes", "f filter=x\n");
                age(&work);
            }),
            ("a filter that gives another text", true, &|| std::fs::write(root.join("filter"), "2").unwrap()),
        ];
        let mut results = Vec::new();
        for (name, _, change) in &steps {
            change();
            results.push((*name, next_session(&root, &work)));
        }
        let store = snapshots.git_dir.metadata().unwrap().permissions().mode() & 0o777;
        let index = snapshots.kept_index().metadata().unwrap().permissions().mode() & 0o777;
        std::fs::remove_dir_all(&root).unwrap();
        for ((name, expected_kept, _), (_, (tree, expected, kept))) in steps.iter().zip(results) {
            assert!(tree.is_ok(), "{name}: {tree:?}");
            assert_eq!((tree, kept), (expected, *expected_kept), "{name}");
        }
        assert_eq!((store, index), (0o700, 0o600));
    }

    #[cfg(unix)]
    #[test]
    fn an_edit_of_the_same_size_right_after_the_index_is_kept_reaches_the_next_session() {
        let _index = SNAPSHOT_INDEX.lock().unwrap();
        let (root, work) = git_work("agent-snapshot-racy");
        std::fs::write(work.join("a"), "0").unwrap();
        age(&work);
        let _ = next_session(&root, &work);
        for i in 0..5 {
            std::fs::write(work.join("a"), "x").unwrap();
            let _ = next_session(&root, &work);
            std::fs::write(work.join("a"), i.to_string()).unwrap();
            let (tree, expected, kept) = next_session(&root, &work);
            assert_eq!((tree, kept), (expected, true));
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_kept_index_that_is_damaged_or_names_lost_objects_gives_a_whole_snapshot() {
        let _index = SNAPSHOT_INDEX.lock().unwrap();
        let (root, work) = git_work("agent-snapshot-lost");
        std::fs::write(work.join("a"), "a").unwrap();
        std::fs::write(work.join("b"), "b").unwrap();
        age(&work);
        let snapshots = Snapshots::open(&root, &work).unwrap();
        let store = &snapshots.git_dir;
        let index = snapshots.kept_index();
        let whole = |snapshots: &Snapshots, tree: &str| snapshots.git(&["fsck", "--full", "--strict"]).and_then(|_| snapshots.git(&["cat-file", "blob", &format!("{tree}:b")]));
        let expected = snapshots.take().unwrap();
        let good = std::fs::read(&index).unwrap();
        let mut flipped = good.clone();
        flipped[good.len() / 2] ^= 1;
        let lose_objects = || {
            std::fs::remove_dir_all(store).unwrap();
            init_store(store).unwrap();
        };
        let lose_blob = || {
            let blob = &snapshots.ids(&expected, &["b"]).unwrap()["b"];
            std::fs::remove_file(store.join("objects").join(&blob[..2]).join(&blob[2..])).unwrap();
        };
        let other_store = || {
            std::fs::rename(store, store.with_file_name("-other")).unwrap();
        };
        let cases: [(&str, Change, &[u8]); 7] = [
            ("empty", &|| {}, b""),
            ("cut", &|| {}, &good[..good.len() - 30]),
            ("damaged", &|| {}, &flipped),
            ("not ours", &|| {}, b"DIRC"),
            ("a new store", &lose_objects, &good),
            ("one object lost", &lose_blob, &good),
            ("a store that moved", &other_store, b""),
        ];
        for (name, damage, kept) in cases {
            damage();
            if store.exists() {
                std::fs::write(&index, kept).unwrap();
            }
            let next = Snapshots::open(&root, &work).unwrap();
            let tree = next.take().unwrap();
            assert_eq!((tree.as_str(), whole(&next, &tree)), (expected.as_str(), Ok("b".into())), "{name}");
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn prune_drops_expired_days_and_stores_with_none_left() {
        let _index = SNAPSHOT_INDEX.lock().unwrap();
        let (root, work) = git_work("agent-expire");
        std::fs::write(work.join("a.txt"), "v1").unwrap();
        let snapshots = Snapshots::open(&root, &work).unwrap();
        let recent = snapshots.take().unwrap();
        let git = |git_dir: &Path, args: &[&str]| run(crate::process::command("git").arg("--git-dir").arg(git_dir).args(args)).unwrap();
        let refs = |git_dir: &Path| git(git_dir, &["for-each-ref", "--format=%(refname)"]);
        let recent_ref = refs(&snapshots.git_dir);
        git(&snapshots.git_dir, &["update-ref", &format!("refs/snapshots/1/{recent}"), &recent]);
        let stores = root.join(".agents/snapshots");
        let idle = stores.join("-idle");
        run(crate::process::command("git").args(["init", "-q", "--bare"]).arg(&idle)).unwrap();
        let empty_tree = git(&idle, &["mktree"]);
        git(&idle, &["update-ref", &format!("refs/snapshots/1/{empty_tree}"), &empty_tree]);
        std::fs::create_dir(stores.join("trash-interrupted")).unwrap();
        std::fs::create_dir(stores.join("new-1")).unwrap();
        // Windows does not open a directory as a file.
        #[cfg(unix)]
        {
            std::fs::create_dir(stores.join("new-2")).unwrap();
            std::fs::File::open(stores.join("new-2")).unwrap().set_modified(UNIX_EPOCH).unwrap();
        }

        prune(&root);
        let kept = refs(&snapshots.git_dir);
        let mut left: Vec<_> = std::fs::read_dir(&stores).unwrap().map(|entry| entry.unwrap().path()).collect();
        left.sort();
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!((kept, left), (recent_ref, vec![snapshots.git_dir.clone(), stores.join("new-1")]));
    }
}
