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

#[cfg(test)]
mod tests {
    use super::super::scan::tests::{Scratch, claude_record};
    use super::super::scan::{Home, collect as scan_collect};
    use super::*;

    const DAY: u64 = 24 * 60 * 60 * 1000;

    fn set_modified(path: &Path, ms: u64) {
        let time = std::time::UNIX_EPOCH + std::time::Duration::from_millis(ms);
        File::options().write(true).open(path).unwrap().set_modified(time).unwrap();
    }

    fn now() -> u64 {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64
    }

    fn no_exclusions() -> Exclusions {
        Exclusions::new(Path::new("/nonexistent-home"), Path::new("/nonexistent-temp"), Path::new("/nonexistent-app"))
    }

    fn conversation(cwd: &Path, prompt: &str) -> String {
        let user = claude_record(cwd, "user", prompt);
        let reply = serde_json::json!({"type": "assistant", "cwd": cwd, "message": {"role": "assistant", "model": "claude-opus", "content": [{"type": "text", "text": "done"}]}}).to_string();
        format!("{user}\n{reply}\n")
    }

    #[test]
    fn a_project_imports_its_recent_conversations_and_its_worktrees_and_skips_the_rest() {
        let scratch = Scratch::new("import");
        let repo = scratch.dir("code/repo");
        scratch.write("code/repo/.git/config", "[remote \"origin\"]\n\turl = https://github.com/me/repo\n");
        scratch.write("code/repo/.git/worktrees/topic/commondir", "../..\n");
        let topic = scratch.dir("code/repo-topic");
        scratch.write("code/repo-topic/.git", &format!("gitdir: {}\n", repo.join(".git/worktrees/topic").display()));
        let elsewhere = scratch.dir("code/elsewhere");
        let now = now();
        let recent = scratch.write("claude/projects/a/11111111-1111-4111-8111-111111111111.jsonl", &conversation(&repo, "fix the build"));
        set_modified(&recent, now - DAY);
        let in_worktree = scratch.write("claude/projects/b/22222222-2222-4222-8222-222222222222.jsonl", &conversation(&topic, "try the topic"));
        set_modified(&in_worktree, now - 2 * DAY);
        let old = scratch.write("claude/projects/a/33333333-3333-4333-8333-333333333333.jsonl", &conversation(&repo, "old work"));
        set_modified(&old, now - 40 * DAY);
        let known = scratch.write("claude/projects/a/44444444-4444-4444-8444-444444444444.jsonl", &conversation(&repo, "already here"));
        set_modified(&known, now - 3 * DAY);
        let broken = scratch.write("claude/projects/a/55555555-5555-4555-8555-555555555555.jsonl", &format!("{}\n", claude_record(&repo, "user", "")));
        set_modified(&broken, now - 4 * DAY);
        let other = scratch.write("claude/projects/c/66666666-6666-4666-8666-666666666666.jsonl", &conversation(&elsewhere, "not this project"));
        set_modified(&other, now - DAY);
        let collection = scan_collect(vec![Home { source: Source::Claude, dir: scratch.0.join("claude"), account: "work".into() }]);
        let collected = collect(&collection, &repo, &no_exclusions(), Path::new("/nonexistent-home"), now, &|id| id == "44444444-4444-4444-8444-444444444444");
        let imported: Vec<(&str, &str, &str)> = collected.threads.iter().map(|found| (found.thread.session_id.as_str(), found.cwd.as_str(), found.thread.title.as_str())).collect();
        let (repo_text, topic_text) = (repo.to_string_lossy().into_owned(), topic.to_string_lossy().into_owned());
        assert_eq!(imported, vec![("11111111-1111-4111-8111-111111111111", repo_text.as_str(), "fix the build"), ("22222222-2222-4222-8222-222222222222", topic_text.as_str(), "try the topic")]);
        assert!(collected.threads.iter().all(|found| found.account == "work" && found.source == Source::Claude));
        assert_eq!((collected.already, collected.skipped), (1, 0), "the empty session is neither imported nor a failure");
    }

    #[test]
    fn codex_names_and_rewinds_come_from_its_own_files() {
        let scratch = Scratch::new("import-codex");
        let repo = scratch.dir("repo");
        let id = "0199a213-81c0-7800-8aa1-bbab2a035a53";
        let rollout = |rewind: &str| {
            let meta = serde_json::json!({"timestamp": "2026-12-01T10:00:00.000Z", "type": "session_meta", "payload": {"id": id, "cwd": repo}}).to_string();
            let prompt = serde_json::json!({"timestamp": "2026-12-01T10:00:01.000Z", "type": "event_msg", "payload": {"type": "user_message", "message": format!("ship it{rewind}")}}).to_string();
            let reply = serde_json::json!({"timestamp": "2026-12-01T10:00:02.000Z", "type": "event_msg", "payload": {"type": "agent_message", "message": "shipped"}}).to_string();
            format!("{meta}\n{prompt}\n{reply}\n")
        };
        let now = now();
        let newest = scratch.write(&format!("codex/sessions/2026/12/02/rollout-2026-12-02T10-00-00-{id}_0199a213-81c0-7800-8aa1-000000000001.jsonl"), &rollout(" again"));
        set_modified(&newest, now - DAY);
        let older = scratch.write(&format!("codex/sessions/2026/12/01/rollout-2026-12-01T10-00-00-{id}.jsonl"), &rollout(""));
        set_modified(&older, now - 2 * DAY);
        scratch.write(
            "codex/session_index.jsonl",
            &format!(
                "{}\n{}\n{}\n",
                serde_json::json!({"id": id, "thread_name": "First name"}),
                serde_json::json!({"id": id, "thread_name": "Release"}),
                serde_json::json!({"id": id, "thread_name": " "})
            ),
        );
        let collection = scan_collect(vec![Home { source: Source::Codex, dir: scratch.0.join("codex"), account: String::new() }]);
        let collected = collect(&collection, &repo, &no_exclusions(), Path::new("/nonexistent-home"), now, &|_| false);
        assert_eq!(collected.threads.len(), 1, "{collected:?}");
        let thread = &collected.threads[0].thread;
        assert_eq!((thread.session_id.as_str(), thread.title.as_str()), (id, "Release"));
        assert_eq!(thread.messages.first().map(|message| message.text.as_str()), Some("ship it again"));
    }

    #[test]
    fn a_batch_stops_at_its_budget_and_counts_what_it_left() {
        let scratch = Scratch::new("import-budget");
        let repo = scratch.dir("repo");
        let now = now();
        for index in 0..(MAX_IMPORT_TRANSCRIPTS + 3) {
            let path = scratch.write(&format!("claude/projects/a/{index:08}-0000-4000-8000-000000000000.jsonl"), &conversation(&repo, &format!("prompt {index}")));
            set_modified(&path, now - DAY - index as u64 * 1000);
        }
        let collection = scan_collect(vec![Home { source: Source::Claude, dir: scratch.0.join("claude"), account: String::new() }]);
        let collected = collect(&collection, &repo, &no_exclusions(), Path::new("/nonexistent-home"), now, &|_| false);
        assert_eq!((collected.threads.len(), collected.skipped), (MAX_IMPORT_TRANSCRIPTS, 3));
        assert_eq!(collected.threads[0].thread.title, "prompt 0", "newest first");
    }

    #[test]
    fn an_excluded_root_imports_nothing() {
        let scratch = Scratch::new("import-excluded");
        let downloads = scratch.dir("home/Downloads/repo");
        let path = scratch.write("claude/projects/a/77777777-7777-4777-8777-777777777777.jsonl", &conversation(&downloads, "hi"));
        set_modified(&path, now() - DAY);
        let collection = scan_collect(vec![Home { source: Source::Claude, dir: scratch.0.join("claude"), account: String::new() }]);
        let exclusions = Exclusions::new(&scratch.0.join("home"), Path::new("/nonexistent-temp"), Path::new("/nonexistent-app"));
        assert_eq!(collect(&collection, &downloads, &exclusions, &scratch.0.join("home"), now(), &|_| false), Collected::default());
    }
}
