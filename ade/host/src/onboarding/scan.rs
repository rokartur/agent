//! The folders the user worked in, found in Claude Code, Codex and Pi session files the way T3 Code's
//! `AgentSessionScanner.scan` finds them (`apps/server/src/project/AgentSessionScanner.ts`): the newest session files
//! of each agent, the working directory each one names, and the Git repository that directory belongs to. A linked
//! worktree counts toward its main checkout. Budgets bound every pass, so a huge history makes the scan stop early
//! and say so instead of running on.
//!
//! What T3 Code reads and this does not: Codex's `state_5.sqlite` (which moves a chat left in a scratch folder to its
//! project) and zstd-compressed rollouts (`.jsonl.zst`). Agent has neither SQLite nor zstd.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant, UNIX_EPOCH};

use serde_json::Value;

use super::history::{self, Source};

/// The most session files of one agent whose working directory is read.
pub const MAX_TRANSCRIPTS_PER_SOURCE: usize = 5000;
const MAX_DISCOVERY_OPERATIONS_PER_SOURCE: usize = MAX_TRANSCRIPTS_PER_SOURCE * 4;
const MAX_METADATA_BYTES_PER_SOURCE: u64 = 64 * 1024 * 1024;
const MAX_METADATA_OPERATIONS_PER_SOURCE: usize = MAX_TRANSCRIPTS_PER_SOURCE * 4;
const MAX_METADATA_RECORDS_PER_SOURCE: usize = 100_000;
const MAX_METADATA_RECORDS_PER_TRANSCRIPT: usize = 1_000;
/// How far into one session file its working directory is looked for.
const MAX_TRANSCRIPT_SCAN_BYTES: u64 = 1024 * 1024;
const METADATA_READ_BYTES: u64 = 8 * 1024;
/// How far into an open record its top-level `cwd` is looked for before the record ends.
const MAX_TOP_LEVEL_SCAN_BYTES: usize = 64 * 1024;
const MAX_GIT_FILE_BYTES: u64 = 1024 * 1024;
/// `open()` of a file under macOS privacy protection waits on a consent prompt, so a read that takes longer than this
/// counts as unreadable and the scan goes on.
const GIT_FILE_READ_DEADLINE: Duration = Duration::from_secs(2);
const GIT_FILE_READ_CONCURRENCY: usize = 16;

/// A folder an agent keeps its sessions in: Claude's or Codex's config directory, or Pi's sessions directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Home {
    pub source: Source,
    pub dir: PathBuf,
    /// The Agent account whose config directory this is; empty for the agent's own.
    pub account: String,
}

/// The config directories to read for `source`: the one each of the agent's entries names in its settings (`None`
/// when it names none, so the process's variable or the default applies), then the accounts' directories. Pi has no
/// accounts. A directory two of them share is read once.
pub fn homes(source: Source, home: &Path, env: &dyn Fn(&str) -> Option<String>, configured: &[Option<String>], accounts: &[(String, PathBuf)]) -> Vec<Home> {
    let given = |value: Option<String>| value.map(|value| value.trim().to_string()).filter(|value| !value.is_empty());
    let mut dirs: Vec<(PathBuf, String)> = Vec::new();
    match source {
        Source::Claude | Source::Codex => {
            let (variable, default) = if source == Source::Claude { ("CLAUDE_CONFIG_DIR", ".claude") } else { ("CODEX_HOME", ".codex") };
            let fallback = || given(env(variable)).map(|dir| lexical(&expand_home(&dir, home))).unwrap_or_else(|| home.join(default));
            if configured.is_empty() {
                dirs.push((fallback(), String::new()));
            }
            for value in configured {
                let dir = given(value.clone()).map(|dir| lexical(&expand_home(&dir, home))).unwrap_or_else(fallback);
                dirs.push((dir, String::new()));
            }
            dirs.extend(accounts.iter().map(|(account, dir)| (dir.clone(), account.clone())));
        }
        Source::Pi => dirs.push((pi_sessions_dir(home, env), String::new())),
    }
    let mut seen = HashSet::new();
    dirs.into_iter().filter(|(dir, _)| seen.insert(directory_identity(dir))).map(|(dir, account)| Home { source, dir, account }).collect()
}

/// Where Pi keeps its session files, by Pi's own lookup: `PI_CODING_AGENT_SESSION_DIR`, else an absolute `sessionDir`
/// in its `settings.json`, else `sessions` in its agent directory.
fn pi_sessions_dir(home: &Path, env: &dyn Fn(&str) -> Option<String>) -> PathBuf {
    if let Some(dir) = env("PI_CODING_AGENT_SESSION_DIR").filter(|dir| !dir.is_empty()) {
        return lexical(&expand_home(&dir, home));
    }
    let agent = env("PI_CODING_AGENT_DIR").filter(|dir| !dir.is_empty()).map(|dir| lexical(&expand_home(&dir, home))).unwrap_or_else(|| home.join(".pi").join("agent"));
    let configured =
        fs::read_to_string(agent.join("settings.json")).ok().and_then(|text| serde_json::from_str::<Value>(&text).ok()).and_then(|settings| settings["sessionDir"].as_str().map(str::to_string));
    // A relative `sessionDir` follows each launch's working directory, so only an absolute one names one folder.
    match configured.map(|dir| expand_home(&dir, home)) {
        Some(dir) if dir.is_absolute() => lexical(&dir),
        _ => agent.join("sessions"),
    }
}

/// `~` and `~/…` under `home`; any other path as it is.
pub fn expand_home(path: &str, home: &Path) -> PathBuf {
    if path == "~" {
        return home.to_path_buf();
    }
    match path.strip_prefix("~/").or_else(|| path.strip_prefix("~\\")) {
        Some(rest) => home.join(rest),
        None => PathBuf::from(path),
    }
}

/// `path` made absolute against the working directory, with `.` and `..` resolved by name, as Node's `path.resolve`.
pub fn lexical(path: &Path) -> PathBuf {
    let absolute = if path.is_absolute() { path.to_path_buf() } else { std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/")).join(path) };
    let mut out = PathBuf::new();
    for component in absolute.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if !matches!(out.components().next_back(), Some(Component::RootDir | Component::Prefix(_)) | None) {
                    out.pop();
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Folders that are never offered as projects: the home folder and temporary folders themselves, anything in
/// Downloads or Codex's scratch folder, and anything in Agent's own data (its scratch folders and worktrees).
#[derive(Clone, Debug)]
pub struct Exclusions {
    roots: HashSet<String>,
    prefixes: Vec<String>,
}

impl Exclusions {
    pub fn new(home: &Path, temp: &Path, app: &Path) -> Exclusions {
        let roots = [home.to_path_buf(), lexical(temp), PathBuf::from("/tmp"), PathBuf::from("/private/tmp")].iter().map(|dir| comparable(dir)).collect();
        let prefixes = [home.join("Downloads"), home.join("Documents").join("Codex"), lexical(app)].iter().map(|dir| prefix_form(dir)).collect();
        Exclusions { roots, prefixes }
    }

    pub fn excludes(&self, path: &Path) -> bool {
        let form = prefix_form(path);
        self.roots.contains(&comparable(path)) || self.prefixes.iter().any(|prefix| form.starts_with(prefix.as_str()))
    }
}

/// A path as two spellings of it compare: without trailing separators, and on Windows in one case with `\`.
fn comparable(path: &Path) -> String {
    let text = path.to_string_lossy();
    let trimmed = text.trim_end_matches(['/', '\\']);
    let trimmed = if trimmed.is_empty() { &text[..text.len().min(1)] } else { trimmed };
    if cfg!(windows) { trimmed.replace('/', "\\").to_lowercase() } else { trimmed.to_string() }
}

/// A path with `/` separators and one at its end, so a prefix test stops at a component.
fn prefix_form(path: &Path) -> String {
    let text = format!("{}/", path.to_string_lossy().replace('\\', "/").trim_end_matches('/'));
    if cfg!(windows) { text.to_lowercase() } else { text }
}

/// One session file found on disk.
#[derive(Clone, Debug, PartialEq)]
pub struct Transcript {
    pub path: PathBuf,
    /// Its modification time, in milliseconds since the Unix epoch.
    pub modified: u64,
    pub size: u64,
    /// The index of its folder in the homes the scan read.
    pub home: usize,
}

/// The session files of one agent folder that ran in one working directory.
#[derive(Clone, Debug, PartialEq)]
pub struct RawCandidate {
    pub cwd: String,
    pub source: Source,
    pub home: usize,
    pub thread_count: usize,
    pub last_active: u64,
    pub transcripts: Vec<Transcript>,
}

/// What one pass over the agents' folders found, kept so an import right after the scan reads no folder again.
#[derive(Clone, Debug, Default)]
pub struct Collection {
    pub homes: Vec<Home>,
    pub candidates: Vec<RawCandidate>,
    /// A budget ran out: some session files were not looked at.
    pub truncated: bool,
    /// The budget for reading working directories ran out, so an import collects again.
    pub metadata_truncated: bool,
}

/// Reads the folders of `homes`, each agent within its own budgets.
pub fn collect(homes: Vec<Home>) -> Collection {
    let mut collection = Collection { homes, ..Collection::default() };
    for source in Source::ALL {
        let indices: Vec<usize> = collection.homes.iter().enumerate().filter(|(_, home)| home.source == source).map(|(index, _)| index).collect();
        if indices.is_empty() {
            continue;
        }
        let shares = split_budget(MAX_DISCOVERY_OPERATIONS_PER_SOURCE, indices.len());
        let mut discovered: Vec<Discovered> = indices
            .iter()
            .zip(&shares)
            .map(|(index, share)| if *share == 0 { Discovered { truncated: true, ..Discovered::default() } } else { discover(&collection.homes[*index], *index, *share) })
            .collect();
        // Budget the small folders left goes to those that ran out, which read again with it.
        let mut unused = MAX_DISCOVERY_OPERATIONS_PER_SOURCE.saturating_sub(discovered.iter().map(|result| result.used).sum::<usize>());
        let mut starved: Vec<usize> = (0..discovered.len()).filter(|at| discovered[*at].truncated).collect();
        while unused > 0 && !starved.is_empty() {
            for (position, at) in starved.iter().enumerate() {
                if unused == 0 {
                    break;
                }
                let before = discovered[*at].used;
                let extra = unused.div_ceil(starved.len() - position);
                let result = discover(&collection.homes[indices[*at]], indices[*at], before + extra);
                unused = unused.saturating_sub(result.used.saturating_sub(before));
                discovered[*at] = result;
            }
            // A folder still cut short spent all it was given, so every pass leaves less unused.
            starved.retain(|at| discovered[*at].truncated);
        }
        let mut transcripts = Vec::new();
        for result in discovered {
            collection.truncated |= result.truncated;
            transcripts.extend(result.transcripts);
        }
        transcripts.sort_by(|left, right| right.modified.cmp(&left.modified).then_with(|| left.path.cmp(&right.path)));
        if transcripts.len() > MAX_TRANSCRIPTS_PER_SOURCE {
            collection.truncated = true;
        }
        let selected = round_robin(transcripts);
        let mut budget = Budget { bytes: MAX_METADATA_BYTES_PER_SOURCE, operations: MAX_METADATA_OPERATIONS_PER_SOURCE, records: MAX_METADATA_RECORDS_PER_SOURCE, truncated: false };
        collection.candidates.extend(group_by_cwd(source, selected, &mut budget));
        collection.metadata_truncated |= budget.truncated;
    }
    collection.truncated |= collection.metadata_truncated;
    collection
}

fn split_budget(budget: usize, count: usize) -> Vec<usize> {
    (0..count).map(|index| budget / count + usize::from(index < budget % count)).collect()
}

/// The newest files, taken from each folder in turn, so one folder with a long history leaves room for the others.
fn round_robin(transcripts: Vec<Transcript>) -> Vec<Transcript> {
    let mut by_home: Vec<(usize, std::collections::VecDeque<Transcript>)> = Vec::new();
    for transcript in transcripts {
        match by_home.iter_mut().find(|(home, _)| *home == transcript.home) {
            Some((_, queue)) => queue.push_back(transcript),
            None => by_home.push((transcript.home, std::collections::VecDeque::from([transcript]))),
        }
    }
    let mut selected = Vec::new();
    while selected.len() < MAX_TRANSCRIPTS_PER_SOURCE && by_home.iter().any(|(_, queue)| !queue.is_empty()) {
        for (_, queue) in &mut by_home {
            if selected.len() == MAX_TRANSCRIPTS_PER_SOURCE {
                break;
            }
            if let Some(next) = queue.pop_front() {
                selected.push(next);
            }
        }
    }
    selected
}

#[derive(Debug, Default)]
struct Discovered {
    transcripts: Vec<Transcript>,
    truncated: bool,
    used: usize,
}

/// Lists one folder's session files within `budget` directory reads and file stats.
fn discover(home: &Home, index: usize, budget: usize) -> Discovered {
    let mut walk = Walk { remaining: budget, truncated: false, transcripts: Vec::new(), home: index };
    match home.source {
        Source::Claude => walk.claude(&home.dir.join("projects"), budget),
        Source::Codex => walk.codex(&home.dir.join("sessions")),
        Source::Pi => walk.pi(&home.dir),
    }
    Discovered { used: budget - walk.remaining, truncated: walk.truncated, transcripts: walk.transcripts }
}

struct Walk {
    remaining: usize,
    truncated: bool,
    transcripts: Vec<Transcript>,
    home: usize,
}

#[derive(Clone, Copy, PartialEq)]
enum Listing {
    Folders,
    Files,
    /// Pi's sessions folder: its session files and the folders it nests them in.
    Pi,
}

impl Walk {
    fn spend(&mut self) -> bool {
        if self.remaining == 0 {
            self.truncated = true;
            return false;
        }
        self.remaining -= 1;
        true
    }

    fn list(&mut self, dir: &Path, listing: Listing) -> Vec<String> {
        if !self.spend() {
            return Vec::new();
        }
        let Ok(entries) = fs::read_dir(dir) else { return Vec::new() };
        let mut names = Vec::new();
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else { continue };
            let name = entry.file_name().to_string_lossy().into_owned();
            let keep = match listing {
                Listing::Folders => kind.is_dir() || kind.is_symlink(),
                Listing::Files => !kind.is_dir(),
                Listing::Pi => !kind.is_file() || name.ends_with(".jsonl"),
            };
            if keep {
                names.push(name);
            }
        }
        names
    }

    /// Stats `path` as one operation and keeps it when it is a file with a modification time.
    fn add(&mut self, path: PathBuf) -> bool {
        if !self.spend() {
            return false;
        }
        if let Some((modified, size)) = file_info(&path) {
            self.transcripts.push(Transcript { path, modified, size, home: self.home });
        }
        true
    }

    /// `projects/<folder per cwd>/<session>.jsonl`. Folder names carry no date, so the newest folders are read first and
    /// a budget that runs out drops the oldest sessions. Dating has its own allowance.
    fn claude(&mut self, projects: &Path, allowance: usize) {
        let mut dates = allowance;
        let mut dated = Vec::new();
        let mut undated = Vec::new();
        for name in self.list(projects, Listing::Folders) {
            if dates == 0 {
                undated.push(name);
                continue;
            }
            dates -= 1;
            match fs::metadata(projects.join(&name)) {
                Ok(meta) if meta.is_dir() => dated.push((meta.modified().ok().and_then(|time| time.duration_since(UNIX_EPOCH).ok()).map_or(0, |since| since.as_millis() as u64), name)),
                _ => {}
            }
        }
        dated.sort_by(|left, right| right.0.cmp(&left.0).then_with(|| left.1.cmp(&right.1)));
        for name in dated.into_iter().map(|(_, name)| name).chain(undated) {
            if self.remaining == 0 {
                self.truncated = true;
                break;
            }
            let dir = projects.join(&name);
            for file in self.list(&dir, Listing::Files).into_iter().filter(|file| file.ends_with(".jsonl")) {
                if !self.add(dir.join(file)) {
                    break;
                }
            }
        }
    }

    /// `sessions/YYYY/MM/DD/rollout-*.jsonl`, newest day first.
    fn codex(&mut self, sessions: &Path) {
        let newest_first = |mut names: Vec<String>| {
            names.sort();
            names.reverse();
            names
        };
        for year in newest_first(self.list(sessions, Listing::Folders)) {
            if self.remaining == 0 {
                self.truncated = true;
                return;
            }
            for month in newest_first(self.list(&sessions.join(&year), Listing::Folders)) {
                if self.remaining == 0 {
                    self.truncated = true;
                    return;
                }
                for day in newest_first(self.list(&sessions.join(&year).join(&month), Listing::Folders)) {
                    if self.remaining == 0 {
                        self.truncated = true;
                        return;
                    }
                    let dir = sessions.join(&year).join(&month).join(&day);
                    for file in newest_first(self.list(&dir, Listing::Files)) {
                        if !file.starts_with("rollout-") || !file.ends_with(".jsonl") {
                            continue;
                        }
                        if !self.add(dir.join(file)) {
                            break;
                        }
                    }
                }
            }
        }
    }

    /// Pi nests sessions in one folder per working directory, but a custom sessions folder holds them flat.
    fn pi(&mut self, sessions: &Path) {
        for entry in self.list(sessions, Listing::Pi) {
            if self.remaining == 0 {
                self.truncated = true;
                break;
            }
            let path = sessions.join(&entry);
            let files = if entry.ends_with(".jsonl") { vec![path] } else { self.list(&path, Listing::Files).into_iter().filter(|file| file.ends_with(".jsonl")).map(|file| path.join(file)).collect() };
            for file in files {
                if !self.add(file) {
                    break;
                }
            }
        }
    }
}

/// A regular file's modification time in milliseconds and its size.
pub fn file_info(path: &Path) -> Option<(u64, u64)> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let modified = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_millis() as u64;
    Some((modified, meta.len()))
}

/// Codex's thread id in a rollout's file name: `rollout-<time>-<thread>.jsonl`, or `…-<thread>_<rollout>.jsonl` for a
/// rewound thread.
pub fn codex_thread_id(path: &Path) -> Option<String> {
    let name = path.file_name()?.to_str()?;
    let stem = name.strip_suffix(".jsonl.zst").or_else(|| name.strip_suffix(".jsonl"))?;
    let uuid = |text: &str| {
        let bytes = text.as_bytes();
        bytes.len() == 36 && bytes.iter().enumerate().all(|(at, byte)| if matches!(at, 8 | 13 | 18 | 23) { *byte == b'-' } else { byte.is_ascii_hexdigit() })
    };
    let take = |stem: &str| -> Option<String> {
        let at = stem.len().checked_sub(37)?;
        (stem.is_char_boundary(at) && stem.as_bytes()[at] == b'-' && uuid(&stem[at + 1..])).then(|| stem[at + 1..].to_lowercase())
    };
    if stem.len() > 37 && stem.is_char_boundary(stem.len() - 37) && stem.as_bytes()[stem.len() - 37] == b'_' && uuid(&stem[stem.len() - 36..]) {
        return take(&stem[..stem.len() - 37]);
    }
    take(stem)
}

struct Budget {
    bytes: u64,
    operations: usize,
    records: usize,
    truncated: bool,
}

impl Budget {
    fn reserve_record(&mut self, read: &mut usize) -> bool {
        if *read == MAX_METADATA_RECORDS_PER_TRANSCRIPT || self.records == 0 {
            self.truncated = true;
            return false;
        }
        *read += 1;
        self.records -= 1;
        true
    }
}

fn group_by_cwd(source: Source, transcripts: Vec<Transcript>, budget: &mut Budget) -> Vec<RawCandidate> {
    let mut groups: Vec<RawCandidate> = Vec::new();
    let mut at: HashMap<(usize, String), usize> = HashMap::new();
    for transcript in transcripts {
        let Some(cwd) = read_cwd(source, &transcript, budget) else { continue };
        match at.get(&(transcript.home, cwd.clone())) {
            Some(index) => {
                let group = &mut groups[*index];
                group.last_active = group.last_active.max(transcript.modified);
                group.transcripts.push(transcript);
            }
            None => {
                at.insert((transcript.home, cwd.clone()), groups.len());
                groups.push(RawCandidate { cwd, source, home: transcript.home, thread_count: 0, last_active: transcript.modified, transcripts: vec![transcript] });
            }
        }
    }
    for group in &mut groups {
        group.thread_count = if source == Source::Codex {
            group.transcripts.iter().map(|transcript| codex_thread_id(&transcript.path).unwrap_or_else(|| transcript.path.to_string_lossy().into_owned())).collect::<HashSet<_>>().len()
        } else {
            group.transcripts.len()
        };
    }
    groups
}

/// What one record says of the session's working directory.
enum Said {
    Cwd(String),
    /// A Codex subagent's rollout: not the user's own session, whatever later records say.
    Excluded,
    Nothing,
}

fn said(source: Source, record: &Value) -> Said {
    if source == Source::Pi {
        return match record["type"].as_str() {
            Some("session") => record["cwd"].as_str().filter(|cwd| !cwd.trim().is_empty()).map_or(Said::Nothing, |cwd| Said::Cwd(cwd.to_string())),
            _ => Said::Nothing,
        };
    }
    if let Some(cwd) = record["cwd"].as_str().filter(|cwd| !cwd.trim().is_empty()) {
        return Said::Cwd(cwd.to_string());
    }
    if source == Source::Codex && history::codex_subagent(record) {
        return Said::Excluded;
    }
    match record["payload"]["cwd"].as_str().filter(|cwd| !cwd.trim().is_empty()) {
        Some(cwd) => Said::Cwd(cwd.to_string()),
        None => Said::Nothing,
    }
}

/// The working directory a session file names in its first records, within the scan's budgets. A record that is
/// not JSON makes the file unreadable, as in T3 Code.
fn read_cwd(source: Source, transcript: &Transcript, budget: &mut Budget) -> Option<String> {
    if transcript.size == 0 {
        return None;
    }
    if budget.bytes == 0 || budget.operations < 2 || budget.records == 0 {
        budget.truncated = true;
        return None;
    }
    budget.operations -= 1;
    let mut file = File::open(&transcript.path).ok()?;
    let max = transcript.size.min(MAX_TRANSCRIPT_SCAN_BYTES);
    let mut read = 0u64;
    let mut records = 0usize;
    let mut record: Vec<u8> = Vec::new();
    let mut chunk = vec![0u8; METADATA_READ_BYTES as usize];
    let finish = |record: &[u8]| -> Option<Said> {
        let value: Value = serde_json::from_slice(record).ok()?;
        Some(said(source, &value))
    };
    while read < max {
        if budget.bytes == 0 || budget.operations == 0 {
            budget.truncated = true;
            return None;
        }
        let want = METADATA_READ_BYTES.min(max - read).min(budget.bytes) as usize;
        budget.operations -= 1;
        budget.bytes -= want as u64;
        let count = file.read(&mut chunk[..want]).ok()?;
        if count == 0 {
            break;
        }
        read += count as u64;
        let mut start = 0;
        while start < count {
            let newline = chunk[start..count].iter().position(|byte| *byte == b'\n').map(|at| start + at);
            record.extend_from_slice(&chunk[start..newline.unwrap_or(count)]);
            let Some(at) = newline else { break };
            start = at + 1;
            if record.iter().all(u8::is_ascii_whitespace) {
                record.clear();
                continue;
            }
            if !budget.reserve_record(&mut records) {
                return None;
            }
            let found = finish(&record)?;
            record.clear();
            match found {
                Said::Cwd(cwd) => return Some(cwd),
                Said::Excluded => return None,
                Said::Nothing => {}
            }
        }
        // Claude writes `cwd` before the message, so a record that carries a large image need not be read to its end.
        if source != Source::Pi
            && !record.is_empty()
            && record.len() <= MAX_TOP_LEVEL_SCAN_BYTES
            && let Some(cwd) = top_level_string(&record, "cwd")
        {
            return budget.reserve_record(&mut records).then_some(cwd);
        }
    }
    if read < transcript.size && read == max {
        budget.truncated = true;
        return None;
    }
    if record.iter().all(u8::is_ascii_whitespace) || !budget.reserve_record(&mut records) {
        return None;
    }
    match finish(&record)? {
        Said::Cwd(cwd) => Some(cwd),
        _ => None,
    }
}

/// The non-blank string value of `key` at the top level of a JSON object, read from a prefix of the object; None when
/// the prefix ends first or the value is no string.
pub fn top_level_string(bytes: &[u8], key: &str) -> Option<String> {
    let mut at = skip_space(bytes, 0);
    if bytes.get(at) != Some(&b'{') {
        return None;
    }
    at += 1;
    loop {
        at = skip_space(bytes, at);
        match bytes.get(at)? {
            b',' => {
                at += 1;
                continue;
            }
            b'"' => {}
            _ => return None,
        }
        let end = string_end(bytes, at)?;
        let name: String = serde_json::from_slice(&bytes[at..end]).ok()?;
        at = skip_space(bytes, end);
        if bytes.get(at)? != &b':' {
            return None;
        }
        at = skip_space(bytes, at + 1);
        if name == key && bytes.get(at)? == &b'"' {
            let end = string_end(bytes, at)?;
            let value: String = serde_json::from_slice(&bytes[at..end]).ok()?;
            if !value.trim().is_empty() {
                return Some(value);
            }
            at = end;
            continue;
        }
        at = value_end(bytes, at)?;
    }
}

fn skip_space(bytes: &[u8], mut at: usize) -> usize {
    while bytes.get(at).is_some_and(|byte| matches!(byte, b' ' | b'\t' | b'\r' | b'\n')) {
        at += 1;
    }
    at
}

/// Where the JSON string that opens at `at` ends, after its closing quote.
fn string_end(bytes: &[u8], at: usize) -> Option<usize> {
    let mut index = at + 1;
    while index < bytes.len() {
        match bytes[index] {
            b'\\' => index += 2,
            b'"' => return Some(index + 1),
            _ => index += 1,
        }
    }
    None
}

/// Where the JSON value that starts at `at` ends.
fn value_end(bytes: &[u8], at: usize) -> Option<usize> {
    match bytes.get(at)? {
        b'"' => string_end(bytes, at),
        b'{' | b'[' => {
            let mut depth = 0usize;
            let mut index = at;
            while index < bytes.len() {
                match bytes[index] {
                    b'"' => {
                        index = string_end(bytes, index)?;
                        continue;
                    }
                    b'{' | b'[' => depth += 1,
                    b'}' | b']' => {
                        depth -= 1;
                        if depth == 0 {
                            return Some(index + 1);
                        }
                    }
                    _ => {}
                }
                index += 1;
            }
            None
        }
        _ => {
            let end = bytes[at..].iter().position(|byte| matches!(byte, b',' | b'}' | b']' | b' ' | b'\t' | b'\r' | b'\n'))?;
            Some(at + end)
        }
    }
}

/// Where a working directory belongs: its project folder, keyed by the folder's identity on disk.
#[derive(Clone, Debug, PartialEq)]
pub struct DirProject {
    pub key: String,
    pub path: PathBuf,
    pub git: Option<Git>,
    /// The linked worktree's own Git folder when the directory is a linked worktree of `path`.
    pub worktree_git_dir: Option<PathBuf>,
}

/// A repository's origin: a key two checkouts of it share, and its path on the host (`owner/name`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Git {
    pub remote_key: Option<String>,
    pub repository: Option<String>,
}

/// A folder's identity on disk: two spellings of it, symlinks included, give the same.
pub fn directory_identity(path: &Path) -> String {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if let Ok(meta) = fs::metadata(path)
            && meta.ino() > 0
        {
            return format!("inode:{}:{}", meta.dev(), meta.ino());
        }
    }
    let real = ade_core::workspace::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    format!("path:{}", comparable(&real))
}

/// A folder that may be offered as a project: it exists, is a folder, and neither it nor what its symlinks lead to
/// is excluded.
fn project_dir(dir: &Path, exclusions: &Exclusions) -> bool {
    if exclusions.excludes(dir) || !fs::metadata(dir).is_ok_and(|meta| meta.is_dir()) {
        return false;
    }
    let real = ade_core::workspace::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    !exclusions.excludes(&real)
}

enum Identity {
    Repository(Option<Git>),
    Worktree { git_dir: PathBuf, main: Option<PathBuf>, git: Option<Git> },
    NotGit,
}

/// The project each directory counts toward: itself, or for a linked worktree its main checkout. None for a directory
/// that is missing or excluded, and for a linked worktree whose main checkout cannot be found.
pub fn resolve_projects(dirs: &[PathBuf], exclusions: &Exclusions) -> HashMap<PathBuf, Option<DirProject>> {
    let mut usable = Vec::new();
    let mut projects = HashMap::new();
    for dir in dirs {
        if projects.contains_key(dir) || usable.contains(dir) {
            continue;
        }
        if project_dir(dir, exclusions) {
            usable.push(dir.clone());
        } else {
            projects.insert(dir.clone(), None);
        }
    }
    let identities = git_identities(&usable);
    for dir in usable {
        let project = match identities.get(&dir) {
            None => None,
            Some(Identity::Worktree { git_dir, main, git }) => match main {
                Some(main) if project_dir(main, exclusions) => Some(DirProject { key: directory_identity(main), path: main.clone(), git: git.clone(), worktree_git_dir: Some(git_dir.clone()) }),
                _ => None,
            },
            Some(Identity::Repository(git)) => Some(DirProject { key: directory_identity(&dir), path: dir.clone(), git: git.clone(), worktree_git_dir: None }),
            Some(Identity::NotGit) => Some(DirProject { key: directory_identity(&dir), path: dir.clone(), git: None, worktree_git_dir: None }),
        };
        projects.insert(dir, project);
    }
    projects
}

fn git_identities(dirs: &[PathBuf]) -> HashMap<PathBuf, Identity> {
    let mut identities = HashMap::new();
    // (directory, its Git folder, the linked worktree's own Git folder)
    let mut repositories: Vec<(PathBuf, PathBuf, Option<PathBuf>)> = Vec::new();
    let mut pointers = Vec::new();
    for dir in dirs {
        let git = dir.join(".git");
        match fs::metadata(&git) {
            Err(_) => {
                identities.insert(dir.clone(), Identity::NotGit);
            }
            Ok(meta) if meta.is_dir() => repositories.push((dir.clone(), git, None)),
            Ok(_) => pointers.push((dir.clone(), git)),
        }
    }
    let texts = read_git_files(&pointers.iter().map(|(_, git)| git.clone()).collect::<Vec<_>>());
    let mut linked = Vec::new();
    for (dir, git) in pointers {
        let Some(target) = texts.get(&git).and_then(|text| gitfile_target(text)) else {
            identities.insert(dir, Identity::NotGit);
            continue;
        };
        let git_dir = lexical(&dir.join(target));
        if linked_worktree(&git_dir) {
            linked.push((dir, git_dir));
        } else {
            repositories.push((dir, git_dir, None));
        }
    }
    let commons = read_git_files(&linked.iter().map(|(_, git_dir)| git_dir.join("commondir")).collect::<Vec<_>>());
    for (dir, git_dir) in linked {
        let common = commons.get(&git_dir.join("commondir")).map(|text| text.trim().to_string()).unwrap_or_default();
        if common.is_empty() {
            identities.insert(dir, Identity::Worktree { git_dir, main: None, git: None });
        } else {
            repositories.push((dir, lexical(&git_dir.join(common)), Some(git_dir)));
        }
    }
    let configs = read_git_files(&repositories.iter().map(|(_, git_dir, _)| git_dir.join("config")).collect::<Vec<_>>());
    for (dir, git_dir, worktree) in repositories {
        let config = configs.get(&git_dir.join("config")).map(String::as_str).unwrap_or("");
        let origin = origin_url(config);
        let git = Git { remote_key: origin.as_deref().map(remote_key), repository: origin.as_deref().and_then(repository_path) };
        match worktree {
            // A bare repository has no main checkout, so its linked worktrees are offered on their own.
            Some(worktree) if !is_bare(config) => {
                // Only a common folder named `.git` sits in its main checkout, and an unreadable config cannot rule out
                // a bare repository.
                let main = (!config.is_empty() && git_dir.file_name().is_some_and(|name| name == ".git")).then(|| git_dir.parent().map(Path::to_path_buf)).flatten();
                identities.insert(dir, Identity::Worktree { git_dir: worktree, main, git: Some(git) });
            }
            _ => {
                identities.insert(dir, Identity::Repository(Some(git)));
            }
        }
    }
    identities
}

fn linked_worktree(git_dir: &Path) -> bool {
    let parent = git_dir.parent();
    parent.and_then(Path::file_name).is_some_and(|name| name == "worktrees") && git_dir.file_name().is_some()
}

/// The target of a `.git` file: `gitdir: <path>`.
pub fn gitfile_target(text: &str) -> Option<String> {
    let target = text.strip_prefix("gitdir: ")?.trim_end_matches(['\r', '\n']);
    (!target.is_empty()).then(|| target.to_string())
}

/// Reads small Git files, a batch at a time, each batch within one deadline: a file that does not answer in time, a
/// file that is no regular file and one too large are left out.
pub fn read_git_files(paths: &[PathBuf]) -> HashMap<PathBuf, String> {
    let mut texts = HashMap::new();
    for batch in paths.chunks(GIT_FILE_READ_CONCURRENCY) {
        let (sender, receiver) = mpsc::channel();
        for path in batch {
            let (sender, path) = (sender.clone(), path.clone());
            std::thread::spawn(move || {
                let text = read_small(&path);
                let _ = sender.send((path, text));
            });
        }
        drop(sender);
        let deadline = Instant::now() + GIT_FILE_READ_DEADLINE;
        while let Some(left) = deadline.checked_duration_since(Instant::now()) {
            match receiver.recv_timeout(left) {
                Ok((path, Some(text))) => {
                    texts.insert(path, text);
                }
                Ok((_, None)) => {}
                Err(_) => break,
            }
        }
    }
    texts
}

fn read_small(path: &Path) -> Option<String> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_GIT_FILE_BYTES {
        return None;
    }
    let mut text = String::new();
    File::open(path).ok()?.take(MAX_GIT_FILE_BYTES).read_to_string(&mut text).ok()?;
    Some(text)
}

/// A Git config's logical lines: comments after a continued line end it, and a `\` at the end joins the next line.
fn config_lines(text: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut pending = String::new();
    for line in text.strip_prefix('\u{feff}').unwrap_or(text).lines() {
        if let Some(joined) = line.strip_suffix('\\').filter(|_| !line.ends_with("\\\\")) {
            pending.push_str(joined);
            continue;
        }
        pending.push_str(line);
        lines.push(std::mem::take(&mut pending));
    }
    if !pending.is_empty() {
        lines.push(pending);
    }
    lines
}

/// A config value: quotes removed, escapes resolved, a comment after it dropped, ASCII space trimmed.
fn config_value(raw: &str) -> String {
    let mut out = String::new();
    let mut quoted = false;
    let mut chars = raw.chars();
    while let Some(char) = chars.next() {
        match char {
            '\\' => {
                if let Some(next) = chars.next() {
                    out.push(match next {
                        'n' => '\n',
                        't' => '\t',
                        other => other,
                    });
                }
            }
            '"' => quoted = !quoted,
            '#' | ';' if !quoted => break,
            other => out.push(other),
        }
    }
    out.trim_matches([' ', '\t', '\n', '\r', '\x0c', '\x0b']).to_string()
}

/// The fetch URL of `origin`, else of the first remote that has one.
pub fn origin_url(config: &str) -> Option<String> {
    let mut section: Option<String> = None;
    let mut urls: Vec<(String, String)> = Vec::new();
    let mut cleared: HashSet<String> = HashSet::new();
    for raw in config_lines(config) {
        let mut line = raw.trim_start().to_string();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') {
            let Some(close) = line.find(']') else {
                section = None;
                continue;
            };
            let header = line[1..close].trim().to_string();
            let rest = line[close + 1..].trim_start().to_string();
            section = if let Some(name) = header.strip_prefix("remote").filter(|name| name.starts_with([' ', '\t'])).map(str::trim) {
                name.strip_prefix('"').and_then(|name| name.strip_suffix('"')).map(|name| name.replace("\\\"", "\"").replace("\\\\", "\\"))
            } else {
                header.strip_prefix("remote.").filter(|name| !name.is_empty()).map(str::to_lowercase)
            };
            line = rest;
            if line.is_empty() {
                continue;
            }
        }
        let Some(name) = &section else { continue };
        let lower = line.to_lowercase();
        let Some(value) = lower.strip_prefix("url").map(str::trim_start).filter(|rest| rest.starts_with('=')).map(|_| &line[line.find('=').unwrap() + 1..]) else { continue };
        let blank = value.trim_matches([' ', '\t', '\r']).trim_start_matches("\"\"").trim_start_matches([' ', '\t', '\r']);
        if blank.is_empty() || blank.starts_with(['#', ';']) {
            urls.retain(|(remote, _)| remote != name);
            cleared.insert(name.clone());
        } else if !urls.iter().any(|(remote, _)| remote == name) {
            let url = config_value(value);
            if !url.is_empty() {
                urls.push((name.clone(), url));
            }
        }
    }
    urls.iter().find(|(remote, _)| remote == "origin").or(urls.first()).map(|(_, url)| url.clone())
}

/// `core.bare` is true.
pub fn is_bare(config: &str) -> bool {
    let mut core = false;
    let mut bare = false;
    for raw in config_lines(config) {
        let mut line = raw.trim().to_string();
        if line.starts_with('[')
            && let Some(close) = line.find(']')
        {
            core = line[1..close].trim().eq_ignore_ascii_case("core");
            line = line[close + 1..].trim().to_string();
        }
        if !core {
            continue;
        }
        let lower = line.to_lowercase();
        let Some(rest) = lower.strip_prefix("bare") else { continue };
        let rest = rest.trim_start();
        let value = if rest.is_empty() || rest.starts_with(['#', ';']) {
            "true".to_string()
        } else if let Some(value) = rest.strip_prefix('=') {
            config_value(value).to_lowercase()
        } else {
            continue;
        };
        bare = matches!(value.as_str(), "true" | "yes" | "on") || value.parse::<i64>().is_ok_and(|number| number != 0);
    }
    bare
}

/// The host and repository path a remote names, lower case, without a port, user or `.git`; None for a local path.
fn remote_parts(url: &str) -> Option<(String, String)> {
    let url = url.trim();
    if url.contains("::") {
        return None;
    }
    let lower = url.to_lowercase();
    let (host, path) = if let Some(rest) = ["ssh://", "https://", "http://", "git://"].iter().find_map(|scheme| lower.strip_prefix(scheme)) {
        let rest = rest.split(['?', '#']).next().unwrap_or("");
        let (authority, path) = rest.split_once('/')?;
        let host = authority.rsplit('@').next().unwrap_or(authority);
        let host = if host.starts_with('[') { host.split(']').next().map(|host| format!("{host}]"))? } else { host.split(':').next().unwrap_or(host).to_string() };
        (host, path.to_string())
    } else {
        // `user@host:path` or `host:path`; a one-letter host is a Windows drive.
        let (authority, path) = lower.split_once(':')?;
        let host = authority.rsplit('@').next().unwrap_or(authority);
        if host.len() < 2 || host.contains(['/', '\\', ' ']) {
            return None;
        }
        (host.to_string(), path.trim_start_matches('/').to_string())
    };
    let path = path.trim_end_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path).trim_end_matches('/');
    let segments: Vec<&str> = path.split('/').filter(|segment| !segment.is_empty()).collect();
    (!host.is_empty() && segments.len() > 1).then(|| (host, segments.join("/")))
}

/// The key two remotes of one repository share: `host/owner/name` in lower case.
pub fn remote_key(url: &str) -> String {
    match remote_parts(url) {
        Some((host, path)) => format!("{host}/{path}"),
        None => {
            let lower = url.trim().trim_end_matches('/').to_lowercase();
            lower.strip_suffix(".git").map(str::to_string).unwrap_or(lower)
        }
    }
}

/// The repository's path on its host as the remote spells it: `owner/name`.
pub fn repository_path(url: &str) -> Option<String> {
    let url = url.trim();
    let rest = if let Some(at) = ["ssh://", "https://", "http://", "git://"].iter().find_map(|scheme| url.get(..scheme.len()).filter(|start| start.eq_ignore_ascii_case(scheme)).map(|_| scheme.len()))
    {
        url[at..].split(['?', '#']).next()?.split_once('/')?.1
    } else {
        let (authority, path) = url.split_once(':')?;
        if authority.len() < 2 || authority.contains(['/', '\\', ' ']) || path.starts_with(':') {
            return None;
        }
        path.trim_start_matches('/')
    };
    let rest = rest.trim_end_matches('/');
    let rest = rest.strip_suffix(".git").unwrap_or(rest);
    let segments: Vec<&str> = rest.split('/').collect();
    (segments.len() > 1 && segments.iter().all(|segment| !segment.trim().is_empty())).then(|| rest.to_string())
}

/// A folder the scan offers as a project.
#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    pub path: PathBuf,
    pub title: String,
    pub key: String,
    pub sources: Vec<Source>,
    pub thread_count: usize,
    pub last_active: u64,
    pub git: Option<Git>,
    /// An Agent project already has this folder.
    pub added: bool,
}

/// The projects `collection` found, newest first. A folder Agent already has as a project keeps that project's path.
pub fn candidates(collection: &Collection, exclusions: &Exclusions, home: &Path, projects: &[PathBuf]) -> Vec<Candidate> {
    let dirs: Vec<PathBuf> = collection.candidates.iter().filter_map(|candidate| absolute_cwd(&candidate.cwd, home)).collect();
    let resolved = resolve_projects(&dirs, exclusions);
    let mut merged: Vec<Candidate> = Vec::new();
    for raw in &collection.candidates {
        let Some(dir) = absolute_cwd(&raw.cwd, home) else { continue };
        let Some(Some(project)) = resolved.get(&dir) else { continue };
        match merged.iter_mut().find(|candidate| candidate.key == project.key) {
            Some(candidate) => {
                if !candidate.sources.contains(&raw.source) {
                    candidate.sources.push(raw.source);
                }
                candidate.thread_count += raw.thread_count;
                candidate.last_active = candidate.last_active.max(raw.last_active);
            }
            None => merged.push(Candidate {
                path: project.path.clone(),
                title: String::new(),
                key: project.key.clone(),
                sources: vec![raw.source],
                thread_count: raw.thread_count,
                last_active: raw.last_active,
                git: project.git.clone(),
                added: false,
            }),
        }
    }
    let known: Vec<(String, String, &PathBuf)> = projects.iter().map(|path| (comparable(path), directory_identity(path), path)).collect();
    for candidate in &mut merged {
        if let Some((_, _, path)) = known.iter().find(|(text, identity, _)| *text == comparable(&candidate.path) || *identity == candidate.key) {
            candidate.path = (*path).clone();
            candidate.added = true;
        }
        candidate.title = candidate.path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_else(|| candidate.path.to_string_lossy().into_owned());
        candidate.sources.sort();
    }
    merged.sort_by(|left, right| right.last_active.cmp(&left.last_active).then_with(|| left.path.cmp(&right.path)));
    merged
}

/// A recorded working directory as an absolute path, `~` expanded; None for a relative one.
pub fn absolute_cwd(cwd: &str, home: &Path) -> Option<PathBuf> {
    let expanded = expand_home(cwd, home);
    expanded.is_absolute().then(|| lexical(&expanded))
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use std::io::Write;

    /// A fresh folder for one test, removed when the value drops.
    pub struct Scratch(pub PathBuf);

    impl Scratch {
        pub fn new(name: &str) -> Scratch {
            let nanos = std::time::SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
            let dir = std::env::temp_dir().join(format!("ade-onboarding-{name}-{}-{nanos}", std::process::id()));
            fs::create_dir_all(&dir).unwrap();
            Scratch(ade_core::workspace::canonicalize(&dir).unwrap())
        }

        pub fn write(&self, relative: &str, text: &str) -> PathBuf {
            let path = self.0.join(relative);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            File::create(&path).unwrap().write_all(text.as_bytes()).unwrap();
            path
        }

        pub fn dir(&self, relative: &str) -> PathBuf {
            let path = self.0.join(relative);
            fs::create_dir_all(&path).unwrap();
            path
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    pub fn claude_record(cwd: &Path, kind: &str, text: &str) -> String {
        serde_json::json!({"type": kind, "cwd": cwd, "message": {"role": kind, "content": text}}).to_string()
    }

    fn no_env(_: &str) -> Option<String> {
        None
    }

    #[test]
    fn the_homes_follow_settings_then_the_variable_then_the_default() {
        let root = tempfile::tempdir().unwrap();
        let home = &root.path().join("Users/u");
        let account = home.join(".agents/app/accounts/Claude Code/work");
        let env = |name: &str| (name == "CODEX_HOME").then(|| "~/custom-codex".to_string());
        let claude = homes(Source::Claude, home, &no_env, &[], &[("work".into(), account.clone())]);
        assert_eq!(claude.iter().map(|home| (home.dir.clone(), home.account.clone())).collect::<Vec<_>>(), vec![(home.join(".claude"), String::new()), (account, "work".to_string())]);
        let configured = root.path().join("elsewhere/codex");
        let codex = homes(Source::Codex, home, &env, &[None, Some(configured.to_string_lossy().into_owned())], &[]);
        assert_eq!(codex.iter().map(|home| home.dir.clone()).collect::<Vec<_>>(), vec![home.join("custom-codex"), configured]);
        let pi = homes(Source::Pi, home, &no_env, &[], &[]);
        assert_eq!(pi[0].dir, home.join(".pi/agent/sessions"));
    }

    #[test]
    fn scratch_downloads_and_agents_own_folders_are_never_projects() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path().join("Users/u");
        let temp = root.path().join("temp");
        let exclusions = Exclusions::new(&home, &temp, &home.join(".agents/app"));
        for excluded in [
            home.clone(),
            home.join(""),
            PathBuf::from("/tmp"),
            PathBuf::from("/private/tmp"),
            temp.clone(),
            home.join("Downloads"),
            home.join("Downloads/repo"),
            home.join("Documents/Codex/chat"),
            home.join(".agents/app/scratch/1"),
            home.join(".agents/app/worktrees/r/b"),
        ] {
            assert!(exclusions.excludes(&excluded), "{excluded:?}");
        }
        for kept in [home.join("code/repo"), home.join("Downloadsx"), temp.join("project"), PathBuf::from("/tmp/project"), home.join("Documents/Codexy")] {
            assert!(!exclusions.excludes(&kept), "{kept:?}");
        }
    }

    #[test]
    fn a_codex_thread_id_comes_from_the_rollout_name() {
        let id = "0199a213-81c0-7800-8aa1-bbab2a035a53";
        assert_eq!(codex_thread_id(Path::new(&format!("/s/rollout-2026-12-01T10-00-00-{id}.jsonl"))).as_deref(), Some(id));
        let rewound = format!("/s/rollout-2026-12-01T10-00-00-{id}_0199a213-81c0-7800-8aa1-000000000001.jsonl");
        assert_eq!(codex_thread_id(Path::new(&rewound)).as_deref(), Some(id));
        assert_eq!(codex_thread_id(Path::new("/s/rollout-2026-12-01.jsonl")), None);
    }

    #[test]
    fn a_top_level_cwd_is_found_before_the_record_ends() {
        let prefix = br#"{"parentUuid":null,"message":{"cwd":"/nested"},"cwd":"/Users/u/repo","sessionId":"s","message2":{"content":[{"type":"image","source":"AAAA"#;
        assert_eq!(top_level_string(prefix, "cwd").as_deref(), Some("/Users/u/repo"));
        assert_eq!(top_level_string(br#"{"payload":{"cwd":"/nested"},"type":"x""#, "cwd"), None);
        assert_eq!(top_level_string(br#"{"cwd":"  ","cwd":"/second"}"#, "cwd").as_deref(), Some("/second"));
    }

    #[test]
    fn git_configs_name_the_origin_and_whether_the_repository_is_bare() {
        let config = "[core]\n\tbare = false\n[remote \"upstream\"]\n\turl = git@github.com:other/repo.git\n[remote \"origin\"]\n\turl = https://github.com/Owner/Repo.git\n\tfetch = +refs/heads/*:refs/remotes/origin/*\n";
        assert_eq!(origin_url(config).as_deref(), Some("https://github.com/Owner/Repo.git"));
        assert!(!is_bare(config));
        assert!(is_bare("[core]\n\tbare = true\n"));
        assert!(is_bare("[core]\n\tbare\n"));
        assert_eq!(origin_url("[remote \"fork\"]\n\turl = git@gitlab.com:a/b.git\n").as_deref(), Some("git@gitlab.com:a/b.git"));
        assert_eq!(origin_url("[core]\n\tbare = false\n"), None);
        assert_eq!(remote_key("https://github.com/Owner/Repo.git"), "github.com/owner/repo");
        assert_eq!(remote_key("git@github.com:owner/repo.git"), "github.com/owner/repo");
        assert_eq!(remote_key("ssh://git@github.com:22/owner/repo"), "github.com/owner/repo");
        assert_eq!(repository_path("https://github.com/Owner/Repo.git").as_deref(), Some("Owner/Repo"));
        assert_eq!(repository_path("git@github.com:owner/repo.git").as_deref(), Some("owner/repo"));
        assert_eq!(repository_path("/srv/git/repo.git"), None);
    }

    #[test]
    fn a_linked_worktree_counts_toward_its_main_checkout_and_a_plain_folder_is_its_own_project() {
        let scratch = Scratch::new("worktree");
        let main = scratch.dir("code/app");
        scratch.write("code/app/.git/config", "[remote \"origin\"]\n\turl = git@github.com:me/app.git\n");
        scratch.write("code/app/.git/worktrees/topic/commondir", "../..\n");
        let topic = scratch.dir("code/app-topic");
        scratch.write("code/app-topic/.git", &format!("gitdir: {}\n", main.join(".git/worktrees/topic").display()));
        let plain = scratch.dir("notes");
        let broken = scratch.dir("broken");
        scratch.write("broken/.git", &format!("gitdir: {}\n", scratch.0.join("gone/.git/worktrees/x").display()));
        let exclusions = Exclusions::new(Path::new("/nonexistent-home"), Path::new("/nonexistent-temp"), Path::new("/nonexistent-app"));
        let projects = resolve_projects(&[topic.clone(), main.clone(), plain.clone(), broken.clone()], &exclusions);
        let of_topic = projects[&topic].clone().unwrap();
        assert_eq!((of_topic.path.clone(), of_topic.key.clone()), (main.clone(), directory_identity(&main)));
        assert_eq!(of_topic.git.as_ref().and_then(|git| git.remote_key.clone()).as_deref(), Some("github.com/me/app"));
        assert_eq!(of_topic.worktree_git_dir, Some(main.join(".git/worktrees/topic")));
        assert_eq!(projects[&main].as_ref().unwrap().git.as_ref().unwrap().repository.as_deref(), Some("me/app"));
        assert_eq!(projects[&plain].as_ref().unwrap().git, None);
        assert_eq!(projects[&broken], None, "a worktree whose main checkout is gone is not offered");
    }

    #[test]
    fn a_scan_counts_threads_per_project_and_keeps_the_newest_activity() {
        let scratch = Scratch::new("scan");
        let repo = scratch.dir("code/repo");
        scratch.write("code/repo/.git/config", "[remote \"origin\"]\n\turl = https://github.com/me/repo\n");
        let other = scratch.dir("code/other");
        let claude = scratch.dir("claude");
        for (name, cwd) in [("a", &repo), ("b", &repo), ("c", &other)] {
            scratch.write(&format!("claude/projects/p-{name}/{name}.jsonl"), &format!("{}\n", claude_record(cwd, "user", "hi")));
        }
        let codex = scratch.dir("codex");
        let id = "0199a213-81c0-7800-8aa1-bbab2a035a53";
        let meta = serde_json::json!({"type": "session_meta", "payload": {"id": id, "cwd": repo}}).to_string();
        scratch.write(&format!("codex/sessions/2026/12/01/rollout-2026-12-01T10-00-00-{id}.jsonl"), &format!("{meta}\n"));
        let sub = "0199a213-81c0-7800-8aa1-bbab2a035a54";
        let subagent = serde_json::json!({"type": "session_meta", "payload": {"id": sub, "cwd": repo, "source": {"subagent": "review"}}}).to_string();
        scratch.write(&format!("codex/sessions/2026/12/01/rollout-2026-12-01T11-00-00-{sub}.jsonl"), &format!("{subagent}\n"));
        let homes = vec![Home { source: Source::Claude, dir: claude, account: String::new() }, Home { source: Source::Codex, dir: codex, account: String::new() }];
        let collection = collect(homes);
        assert!(!collection.truncated);
        let exclusions = Exclusions::new(Path::new("/nonexistent-home"), Path::new("/nonexistent-temp"), Path::new("/nonexistent-app"));
        let found = candidates(&collection, &exclusions, Path::new("/nonexistent-home"), std::slice::from_ref(&other));
        let of_repo = found.iter().find(|candidate| candidate.path == repo).unwrap();
        assert_eq!((of_repo.thread_count, of_repo.sources.clone(), of_repo.added), (3, vec![Source::Claude, Source::Codex], false), "the subagent rollout is not counted");
        assert_eq!(of_repo.git.as_ref().unwrap().remote_key.as_deref(), Some("github.com/me/repo"));
        assert_eq!(of_repo.title, "repo");
        let of_other = found.iter().find(|candidate| candidate.path == other).unwrap();
        assert!(of_other.added && of_other.git.is_none());
    }

    #[test]
    fn a_record_that_is_not_json_makes_the_file_unreadable_and_an_empty_file_says_nothing() {
        let scratch = Scratch::new("broken");
        let claude = scratch.dir("claude");
        scratch.write("claude/projects/p/bad.jsonl", "{not json\n");
        scratch.write("claude/projects/p/empty.jsonl", "");
        let collection = collect(vec![Home { source: Source::Claude, dir: claude, account: String::new() }]);
        assert!(collection.candidates.is_empty());
    }
}
