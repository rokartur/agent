//! Search the prompts and replies of saved sessions, including the ones the CLI keeps.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::event::{Event, Record};

// A streamed reply can be one very long line. Limit both the number and size of the entries kept.
// Anything over the limits gets the ordinary scan.
const FILES: usize = 2048;
// For tiny logs, opening the file costs more than decoding it. Save the slots for larger sessions.
const MIN_FILE_BYTES: usize = 4096;
const PATH_BYTES: usize = 1024;
const LINE_BYTES: usize = 512;
const QUERY_BYTES: usize = 256;

/// Only the most recent query and its answers in this store survive a search.
pub struct SessionSearch {
    root: PathBuf,
    latest: Mutex<Arc<Scan>>,
}

#[derive(Default)]
struct Scan {
    query: String,
    files: Mutex<HashMap<PathBuf, Answer>>,
}

#[derive(Clone, Copy, PartialEq)]
enum Source {
    Log,
    Journal,
}

#[derive(Clone)]
struct Answer {
    source: Source,
    len: usize,
    digest: u128,
    line: Option<Said>,
}

impl SessionSearch {
    pub fn new(root: &Path) -> Self {
        Self { root: root.to_path_buf(), latest: Mutex::default() }
    }

    /// Each matching session and the first line that matched, in log order then journal order.
    pub fn sessions(&self, journals: &[(String, PathBuf)], query: &str) -> Vec<(String, Said)> {
        super::settle();
        let query = query.trim().to_lowercase();
        let mut hits = Vec::new();
        if query.is_empty() {
            return hits;
        }
        // A phone or window may still be scanning. Take only the answers it already has for files
        // we read ourselves. Never hold a lock while reading, hashing or parsing.
        let scan = Arc::new(Scan { query: if query.len() <= QUERY_BYTES { query.clone() } else { String::new() }, files: Mutex::default() });
        let previous = std::mem::replace(&mut *self.latest.lock().unwrap(), scan.clone());
        let related = !previous.query.is_empty() && query.contains(&previous.query);
        let mut remaining = FILES;
        let mut search = |path: &Path, source: Source| {
            let bytes = fs::read(path).ok()?;
            // A rewrite can leave the inode, length and timestamps alone. Hash the bytes we would parse.
            let keep = remaining > 0 && bytes.len() >= MIN_FILE_BYTES && path.as_os_str().len() <= PATH_BYTES && !scan.query.is_empty();
            let digest = keep.then(|| xxhash_rust::xxh3::xxh3_128(&bytes));
            let old = if related && keep { previous.files.try_lock().ok().and_then(|files| files.get(path).cloned()) } else { None };
            // Any match would also have matched the shorter query. A miss stays a miss. If the
            // first matching line still matches, no earlier one can have taken its place.
            let line = if let Some(answer) = old
                && answer.source == source
                && answer.len == bytes.len()
                && digest == Some(answer.digest)
                && answer.line.as_ref().is_none_or(|said| said.line.to_lowercase().contains(&query))
            {
                answer.line
            } else {
                let records = match source {
                    Source::Log => crate::event::retire(super::parse::<Record>(&bytes).0),
                    Source::Journal => crate::cli_journal::said_in(&bytes),
                };
                first_line_holding(&records, &query)
            };
            if let Some(digest) = digest
                && line.as_ref().is_none_or(|said| said.line.len() <= LINE_BYTES)
                && let Ok(mut files) = scan.files.try_lock()
            {
                files.insert(path.to_owned(), Answer { source, len: bytes.len(), digest, line: line.clone() });
                remaining -= 1;
            }
            line
        };
        for entry in fs::read_dir(self.root.join("sessions")).into_iter().flatten().flatten() {
            let path = entry.path();
            let Some(id) = path.file_name().and_then(|name| name.to_str()?.strip_suffix(".log")) else { continue };
            if let Some(line) = search(&path, Source::Log) {
                hits.push((id.to_string(), line));
            }
        }
        for (id, path) in journals {
            if !hits.iter().any(|(found, _)| found == id)
                && let Some(line) = search(path, Source::Journal)
            {
                hits.push((id.clone(), line));
            }
        }
        hits
    }
}

/// A line of a message, who wrote it and when.
#[derive(Clone, Debug, PartialEq)]
pub struct Said {
    pub line: String,
    /// The user's prompt, not the agent's reply.
    pub user: bool,
    /// When the message began, in milliseconds since the Unix epoch.
    pub at: u64,
}

/// A reply streams as many `AgentText` records, so they are joined before the match: a word may span two.
fn first_line_holding(records: &[Record], query: &str) -> Option<Said> {
    let holding = |text: &str, user, at| text.lines().find(|line| line.to_lowercase().contains(query)).map(|line| Said { line: line.trim().to_string(), user, at });
    let mut reply = String::new();
    let mut began = 0;
    for record in records {
        if let Event::AgentText { text } = &record.event {
            if reply.is_empty() {
                began = record.at;
            }
            reply.push_str(text);
            continue;
        }
        if let Some(said) = holding(&reply, false, began) {
            return Some(said);
        }
        reply.clear();
        if let Event::User { text, .. } = &record.event
            && let Some(said) = holding(text, true, record.at)
        {
            return Some(said);
        }
    }
    holding(&reply, false, began)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{framed, payloads};

    fn log(events: &[Event]) -> Vec<u8> {
        let padding = Event::Thought { text: "x".repeat(MIN_FILE_BYTES) };
        let records = std::iter::once(padding).chain(events.iter().cloned()).enumerate().map(|(seq, event)| Record { seq: seq as u64, at: 0, event }).collect::<Vec<_>>();
        framed(&payloads(&records).unwrap())
    }

    fn said(s: &str) -> String {
        serde_json::json!({"type":"message", "message":{"role":"assistant", "content":s}, "padding":"x".repeat(MIN_FILE_BYTES)}).to_string() + "\n"
    }

    fn text(s: &str) -> Event {
        Event::AgentText { text: s.into() }
    }

    fn hit(id: &str, line: &str) -> (String, String) {
        (id.to_string(), line.to_string())
    }

    fn lines(hits: Vec<(String, Said)>) -> Vec<(String, String)> {
        hits.into_iter().map(|(id, said)| (id, said.line)).collect()
    }

    /// The file keeps the same name, length, modification time and inode.
    fn rewrite(path: &Path, bytes: &[u8]) {
        let meta = fs::metadata(path).unwrap();
        assert_eq!(meta.len(), bytes.len() as u64);
        fs::write(path, bytes).unwrap();
        fs::File::options().write(true).open(path).unwrap().set_modified(meta.modified().unwrap()).unwrap();
    }

    #[test]
    fn extending_the_query_can_change_the_first_line_and_rewrites_can_change_the_answer() {
        let dir = tempfile::tempdir().unwrap();
        let search = SessionSearch::new(dir.path());
        let path = dir.path().join("sessions/a.log");
        fs::create_dir(path.parent().unwrap()).unwrap();
        let events = |first: &str| [Event::User { text: first.into(), attachments: vec![] }, text("  PrO"), text("JeCt Łódź \r\n AΣA  ")];
        fs::write(&path, log(&events("Proposal"))).unwrap();
        assert_eq!(lines(search.sessions(&[], " PRO ")), [hit("a", "Proposal")]);
        assert_eq!(search.latest.lock().unwrap().files.lock().unwrap().len(), 1);
        assert_eq!(lines(search.sessions(&[], "proj")), [hit("a", "PrOJeCt Łódź")]);
        assert_eq!(lines(search.sessions(&[], "project ŁÓDŹ")), [hit("a", "PrOJeCt Łódź")]);
        // Lowercasing the longer query changes the sigma.
        assert!(search.sessions(&[], "AΣ").is_empty());
        assert_eq!(lines(search.sessions(&[], "AΣA")), [hit("a", "AΣA")]);
        assert_eq!(lines(search.sessions(&[], "proj")), [hit("a", "PrOJeCt Łódź")]);
        rewrite(&path, &log(&events("Project!")));
        assert_eq!(lines(search.sessions(&[], "project")), [hit("a", "Project!")]);
        let rewind = log(&[text("Project!"), Event::Rewind { from: 0 }]);
        fs::write(&path, &rewind[..rewind.len() - 1]).unwrap();
        assert_eq!(lines(search.sessions(&[], "project")), [hit("a", "Project!")]);
        fs::write(&path, rewind).unwrap();
        assert!(search.sessions(&[], "project").is_empty());
        fs::write(&path, log(&[text("Project!"), Event::TurnStart])).unwrap();
        assert_eq!(lines(search.sessions(&[], "project!")), [hit("a", "Project!")]);
        fs::remove_file(path).unwrap();
        assert!(search.sessions(&[], "project!").is_empty());
    }

    #[test]
    fn journals_are_read_in_order_only_for_the_sessions_still_eligible() {
        let dir = tempfile::tempdir().unwrap();
        let search = SessionSearch::new(dir.path());
        let path = dir.path().join("journal");
        let journals = ["b", "a", "b", "c"].map(|id| (id.to_string(), path.clone()));
        fs::write(&path, said("Progress")).unwrap();
        assert!(search.sessions(&journals, "proj").is_empty());
        assert_eq!(search.latest.lock().unwrap().files.lock().unwrap().len(), 1);
        rewrite(&path, said("PrOJect!").as_bytes());
        assert_eq!(lines(search.sessions(&journals, "project")), [hit("b", "PrOJect!"), hit("a", "PrOJect!"), hit("c", "PrOJect!")]);
        assert!(search.sessions(&[], "project").is_empty());
        fs::create_dir(dir.path().join("sessions")).unwrap();
        let local = dir.path().join("sessions/a.log");
        fs::write(&local, log(&[text("Project log")])).unwrap();
        assert_eq!(lines(search.sessions(&journals, "project")), [hit("a", "Project log"), hit("b", "PrOJect!"), hit("c", "PrOJect!")]);
        // The same bytes have different meanings in the two formats.
        assert_eq!(lines(search.sessions(&[("other".into(), local)], "project")), [hit("a", "Project log")]);
        let next = said("PrOJect!") + "bad\n{\"type\":\"rewind\",\"index\":0}\n" + &said("Project after rewind");
        fs::write(&path, next.trim_end()).unwrap();
        assert_eq!(lines(search.sessions(&journals, "project")), [hit("a", "Project log")]);
        fs::write(&path, next).unwrap();
        assert_eq!(lines(search.sessions(&journals[..1], "project")), [hit("a", "Project log"), hit("b", "Project after rewind")]);
    }

    #[test]
    fn tiny_files_and_large_queries_and_lines_are_searched_in_full_but_not_kept() {
        let dir = tempfile::tempdir().unwrap();
        let search = SessionSearch::new(dir.path());
        let path = dir.path().join("sessions/a.log");
        fs::create_dir(path.parent().unwrap()).unwrap();
        fs::write(&path, framed(&payloads(&[Record { seq: 0, at: 0, event: text("tiny") }]).unwrap())).unwrap();
        assert_eq!(lines(search.sessions(&[], "tiny")), [hit("a", "tiny")]);
        assert!(search.latest.lock().unwrap().files.lock().unwrap().is_empty());
        let long = "x".repeat(LINE_BYTES + 1);
        fs::write(&path, log(&[text(&long)])).unwrap();
        for query in ["xxx", &long] {
            assert_eq!(lines(search.sessions(&[], query)), [hit("a", &long)]);
            let latest = search.latest.lock().unwrap();
            assert!(latest.files.lock().unwrap().is_empty());
            assert!(latest.query.len() <= QUERY_BYTES);
        }
    }

    #[test]
    fn overlapping_searches_only_return_the_requested_journals_and_their_own_first_lines() {
        let dir = tempfile::tempdir().unwrap();
        let search = SessionSearch::new(dir.path());
        let path = dir.path().join("journal");
        fs::write(&path, said("Procedure\nProject")).unwrap();
        std::thread::scope(|scope| {
            let (search, path) = (&search, &path);
            for (id, query, line) in [("a", "pro", "Procedure"), ("b", "project", "Project"), ("c", "procedure", "Procedure")] {
                scope.spawn(move || {
                    let journals = [(id.to_string(), path.clone())];
                    for _ in 0..20 {
                        assert_eq!(lines(search.sessions(&journals, query)), [hit(id, line)]);
                    }
                });
            }
        });
    }

    #[test]
    fn a_session_search_says_who_wrote_the_line_and_when_the_message_began() {
        let prompt = Record { seq: 0, at: 10, event: Event::User { text: "Limit the API".into(), attachments: vec![] } };
        let reply = [(1, 20, "Each client gets 100 req"), (2, 30, "uests per minute.\nOver that, 429.")].map(|(seq, at, part)| Record { seq, at, event: text(part) });
        let records = [vec![prompt], reply.to_vec()].concat();
        let said = |line: &str, user, at| Some(Said { line: line.into(), user, at });
        assert_eq!(first_line_holding(&records, "limit"), said("Limit the API", true, 10));
        assert_eq!(first_line_holding(&records, "requests"), said("Each client gets 100 requests per minute.", false, 20));
        assert_eq!(first_line_holding(&records, "redis"), None);
    }
}
