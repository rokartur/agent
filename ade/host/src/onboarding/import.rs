//! The conversations of one project the welcome page imports, picked as T3 Code's `AgentSessionScanner.recentThreads`
//! picks them: session files changed in the last 30 days that ran in the project folder or in one of its linked
//! worktrees, newest first, within 100 conversations and 4 GiB of files a batch. A conversation Agent already has is
//! left as it is, and one that cannot be read is counted, not imported.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::history::{self, Parsed, Source, Thread};
use super::scan::{self, Collection, DirProject, Exclusions};

/// How far back a conversation's last change may be.
pub const RECENT_THREAD_WINDOW_MS: u64 = 30 * 24 * 60 * 60 * 1000;
/// A larger session file is not read.
pub const MAX_IMPORTED_TRANSCRIPT_BYTES: u64 = 4 * 1024 * 1024 * 1024;
/// The most bytes of session files one import reads.
pub const MAX_IMPORT_BYTES: u64 = 4 * 1024 * 1024 * 1024;
/// The most conversations one import brings in.
pub const MAX_IMPORT_TRANSCRIPTS: usize = 100;
const MAX_CODEX_SESSION_INDEX_BYTES: u64 = 1024 * 1024;

/// A conversation to import.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub source: Source,
    /// The Agent account whose config directory holds it; empty for the agent's own.
    pub account: String,
    /// The working directory the session recorded, which its agent resumes it in.
    pub cwd: String,
    /// Its modification time, in milliseconds since the Unix epoch.
    pub modified: u64,
    pub thread: Thread,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Collected {
    pub threads: Vec<Found>,
    /// Conversations that could not be imported: unreadable, too large, beyond the batch's budget, or not a
    /// conversation the importer can show.
    pub skipped: usize,
    /// Conversations Agent already has.
    pub already: usize,
}

/// The conversations of project `root` in `collection`. `known` says whether Agent already has an agent session;
/// `now` is in milliseconds since the Unix epoch.
pub fn collect(collection: &Collection, root: &Path, exclusions: &Exclusions, home: &Path, now: u64, known: &dyn Fn(&str) -> bool) -> Collected {
    let mut collected = Collected::default();
    let root = scan::lexical(&scan::expand_home(&root.to_string_lossy(), home));
    let real = ade_core::workspace::canonicalize(&root).unwrap_or_else(|_| root.clone());
    if exclusions.excludes(&root) || exclusions.excludes(&real) {
        return collected;
    }
    let identity = scan::directory_identity(&root);
    let cutoff = now.saturating_sub(RECENT_THREAD_WINDOW_MS);
    let dirs: Vec<PathBuf> = collection.candidates.iter().filter_map(|candidate| scan::absolute_cwd(&candidate.cwd, home)).collect();
    let mut projects: HashMap<PathBuf, Option<DirProject>> = scan::resolve_projects(&dirs, exclusions);
    let mut belongs = |dir: &Path| -> bool {
        if scan::directory_identity(dir) == identity {
            return true;
        }
        if !projects.contains_key(dir) {
            let resolved = scan::resolve_projects(&[dir.to_path_buf()], exclusions);
            projects.extend(resolved);
        }
        projects.get(dir).and_then(Option::as_ref).is_some_and(|project| project.key == identity)
    };

    let mut eligible = Vec::new();
    for candidate in &collection.candidates {
        let Some(dir) = scan::absolute_cwd(&candidate.cwd, home) else { continue };
        if !belongs(&dir) {
            continue;
        }
        eligible.extend(candidate.transcripts.iter().filter(|transcript| transcript.modified >= cutoff && transcript.modified <= now).map(|transcript| (candidate.source, transcript)));
    }
    eligible.sort_by(|left, right| right.1.modified.cmp(&left.1.modified).then_with(|| left.1.path.cmp(&right.1.path)));

    let mut seen: HashSet<(Source, String)> = HashSet::new();
    let mut names: HashMap<usize, HashMap<String, String>> = HashMap::new();
    let mut bytes = MAX_IMPORT_BYTES;
    let mut slots = MAX_IMPORT_TRANSCRIPTS;
    for (source, transcript) in eligible {
        // A rewind leaves the older rollouts of a Codex thread on disk; the newest one is the thread.
        let named = match source {
            Source::Claude => transcript.path.file_stem().map(|stem| stem.to_string_lossy().into_owned()),
            Source::Codex => scan::codex_thread_id(&transcript.path),
            Source::Pi => None,
        };
        if let Some(id) = &named {
            if seen.contains(&(source, id.clone())) {
                continue;
            }
            if known(id) {
                seen.insert((source, id.clone()));
                collected.already += 1;
                continue;
            }
        }
        if slots == 0 || bytes == 0 {
            collected.skipped += 1;
            continue;
        }
        let Some((_, size)) = scan::file_info(&transcript.path) else {
            collected.skipped += 1;
            continue;
        };
        if size > MAX_IMPORTED_TRANSCRIPT_BYTES || size > bytes {
            collected.skipped += 1;
            continue;
        }
        bytes -= size;
        let Some(snapshot) = File::open(&transcript.path).ok().and_then(|file| history::read(source, file)) else {
            collected.skipped += 1;
            continue;
        };
        let Some(cwd) = snapshot.cwd.clone() else {
            collected.skipped += 1;
            continue;
        };
        let Some(dir) = scan::absolute_cwd(&cwd, home).filter(|dir| belongs(dir)) else {
            collected.skipped += 1;
            continue;
        };
        let fallback = transcript.path.file_name().map(|name| name.to_string_lossy().trim_end_matches(".jsonl").to_string()).unwrap_or_default();
        let mut thread = match history::parse(source, &snapshot, &fallback, transcript.modified) {
            // A session file that holds no conversation is no failure.
            Parsed::Empty => continue,
            Parsed::Rejected => {
                collected.skipped += 1;
                continue;
            }
            Parsed::Thread(thread) => thread,
        };
        if !seen.insert((source, thread.session_id.clone())) {
            continue;
        }
        if known(&thread.session_id) {
            collected.already += 1;
            continue;
        }
        // Unusable files cost bytes, but a slot goes only to a conversation: one that never imports would otherwise
        // block older ones on every retry.
        slots -= 1;
        if source == Source::Codex {
            let home_dir = &collection.homes[transcript.home].dir;
            let titles = names.entry(transcript.home).or_insert_with(|| codex_thread_names(home_dir));
            if let Some(title) = titles.get(&thread.session_id) {
                thread.title = title.clone();
            }
        }
        let cwd = if cwd.starts_with('~') { dir.to_string_lossy().into_owned() } else { cwd };
        collected.threads.push(Found { source, account: collection.homes[transcript.home].account.clone(), cwd, modified: transcript.modified, thread });
    }
    collected
}

/// The names the user gave Codex threads, from the end of `session_index.jsonl`: Codex appends a line per rename and the
/// newest name that is not empty wins.
pub fn codex_thread_names(home: &Path) -> HashMap<String, String> {
    let mut names = HashMap::new();
    let Ok(mut file) = File::open(home.join("session_index.jsonl")) else { return names };
    let Ok(size) = file.metadata().map(|meta| meta.len()) else { return names };
    // One byte early, so a newline before the first whole line keeps it.
    let start = size.saturating_sub(MAX_CODEX_SESSION_INDEX_BYTES + 1);
    let mut bytes = Vec::new();
    if file.seek(SeekFrom::Start(start)).is_err() || file.read_to_end(&mut bytes).is_err() {
        return names;
    }
    let text = String::from_utf8_lossy(&bytes);
    let text = if start > 0 { text.split_once('\n').map_or("", |(_, rest)| rest) } else { &text };
    for line in text.lines() {
        let Ok(entry) = serde_json::from_str::<Value>(line) else { continue };
        let (Some(id), Some(name)) = (entry["id"].as_str(), entry["thread_name"].as_str()) else { continue };
        if !name.trim().is_empty() {
            names.insert(id.to_string(), name.trim().to_string());
        }
    }
    names
}
