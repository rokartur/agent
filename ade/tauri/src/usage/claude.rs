//! Claude Code's own history, `<config>/projects/**/<session>.jsonl`, read only for a user who allowed it (see
//! `access`). Only the numbers of `assistant` entries are taken: tokens, model, time, ids and the session. Message
//! text, tool input, paths other than a folder's name and every sign-in file stay where they are.

use std::collections::HashMap;
use std::path::Path;

use serde_json::Value;

use super::{Journal, Rec, UsageOrigin, UsageSource, UsageStatus, files};

/// Claude Code's placeholder for a reply that never reached the API.
const SYNTHETIC: &str = "<synthetic>";
/// `projects/<project>/<session>/subagents/<agent>.jsonl` is the deepest a history goes.
const DEPTH: usize = 5;

fn source() -> UsageSource {
    UsageSource { kind: "claude_code".into(), status: UsageStatus::Ok, scanned_files: 0, skipped_files: 0, malformed_records: 0, duplicate_records: 0, distinct_sessions: 0, message: None }
}

/// The journals of `dir` with their replies inside `[from, to)`, oldest first, and how the read went.
pub fn scan(dir: &Path, from: u64, to: u64) -> (Vec<Journal>, UsageSource) {
    let mut source = source();
    let (paths, unreadable_dirs) = match files::jsonl_files(dir, DEPTH) {
        Ok(found) => found,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            source.status = UsageStatus::Missing;
            source.message = Some("Claude Code has no history folder on this computer, so none of its usage was read.".into());
            return (Vec::new(), source);
        }
        Err(error) => {
            source.status = UsageStatus::Failed;
            source.message = Some(format!("Cannot read Claude Code's history folder ({error}). Nothing was changed. Check its permissions, then refresh."));
            return (Vec::new(), source);
        }
    };
    let mut journals: Vec<(u64, Journal)> = Vec::new();
    let mut unreadable = unreadable_dirs;
    for path in paths {
        let touched = files::touched(&path);
        // A history is only appended to, so a file untouched since the window opened holds nothing inside it.
        if touched.is_some_and(|touched| touched < from) {
            source.skipped_files += 1;
            continue;
        }
        match read(&path, from, to, &mut source.malformed_records) {
            Ok(journal) => {
                source.scanned_files += 1;
                journals.push((touched.unwrap_or(u64::MAX), journal));
            }
            Err(_) => {
                unreadable += 1;
                source.skipped_files += 1;
            }
        }
    }
    // The original first: a resumed session repeats the replies of the one it came from and must lose them to it.
    journals.sort_by(|(a_touched, a), (b_touched, b)| (a.started, a_touched, &a.id).cmp(&(b.started, b_touched, &b.id)));
    let mut notes = Vec::new();
    if unreadable > 0 {
        notes.push(format!("{unreadable} session files could not be read and were left out."));
    }
    if source.malformed_records > 0 {
        notes.push(format!("{} usage records were unreadable and were skipped.", source.malformed_records));
    }
    if !notes.is_empty() {
        source.status = UsageStatus::Partial;
        source.message = Some(format!("{} Totals may be incomplete. Refresh to read again.", notes.join(" ")));
    }
    (journals.into_iter().map(|(_, journal)| journal).collect(), source)
}

fn count(value: &Value, key: &str) -> u64 {
    value[key].as_u64().unwrap_or(0)
}

fn rec(at: u64, model: &str, key: String, usage: &Value, billed: Option<f64>) -> Rec {
    Rec {
        at,
        provider: "claude".into(),
        model: model.into(),
        id: key,
        input: count(usage, "input_tokens"),
        output: count(usage, "output_tokens"),
        cache_read: count(usage, "cache_read_input_tokens"),
        cache_write: count(usage, "cache_creation_input_tokens"),
        write_1h: usage["cache_creation"]["ephemeral_1h_input_tokens"].as_u64().unwrap_or(0),
        billed,
        ..Rec::default()
    }
}

/// Claude Code writes a reply again for each of its content blocks, the early lines with partial output. A reply counts
/// once, at its first time, with the largest figure of each channel.
fn merge(into: &mut Rec, more: &Rec) {
    into.input = into.input.max(more.input);
    into.output = into.output.max(more.output);
    into.cache_read = into.cache_read.max(more.cache_read);
    into.cache_write = into.cache_write.max(more.cache_write);
    into.write_1h = into.write_1h.max(more.write_1h);
    into.billed = into.billed.or(more.billed);
}

fn read(path: &Path, from: u64, to: u64, malformed: &mut u32) -> std::io::Result<Journal> {
    let id = path.file_stem().and_then(|stem| stem.to_str()).unwrap_or_default().to_string();
    let mut journal = Journal { id, started: u64::MAX, cwd: String::new(), name: String::new(), parent: String::new(), recs: Vec::new(), origin: UsageOrigin::Outside };
    let subagent = path.components().any(|part| part.as_os_str() == "subagents");
    let mut all: Vec<Rec> = Vec::new();
    let mut at_key: HashMap<String, usize> = HashMap::new();
    files::lines(path, &["\"usage\""], |line| {
        if !line.contains("\"assistant\"") {
            return;
        }
        let Ok(entry) = serde_json::from_str::<Value>(line) else {
            *malformed += 1;
            return;
        };
        let message = &entry["message"];
        let usage = &message["usage"];
        if entry["type"] != "assistant" || !usage.is_object() {
            return;
        }
        let model = message["model"].as_str().unwrap_or_default();
        if model.is_empty() || model == SYNTHETIC {
            return;
        }
        let Some(at) = entry["timestamp"].as_str().and_then(files::rfc3339_ms) else {
            *malformed += 1;
            return;
        };
        if journal.cwd.is_empty() {
            journal.cwd = entry["cwd"].as_str().unwrap_or_default().to_string();
        }
        if subagent && journal.parent.is_empty() {
            journal.parent = entry["sessionId"].as_str().filter(|session| *session != journal.id).unwrap_or_default().to_string();
        }
        journal.started = journal.started.min(at);
        let key = match (message["id"].as_str(), entry["requestId"].as_str()) {
            (None, None) => String::new(),
            (message, request) => format!("claude:{}:{}", message.unwrap_or_default(), request.unwrap_or_default()),
        };
        let billed = entry["costUSD"].as_f64().filter(|cost| cost.is_finite() && *cost >= 0.0);
        let mut found = vec![rec(at, model, key.clone(), usage, billed)];
        // An advisor call runs on another model at its own rates and is written only inside `iterations`.
        for (index, iteration) in usage["iterations"].as_array().into_iter().flatten().enumerate() {
            let advisor = iteration["model"].as_str().unwrap_or_default();
            if iteration["type"] == "advisor_message" && !advisor.is_empty() && advisor != SYNTHETIC {
                found.push(rec(at, advisor, if key.is_empty() { String::new() } else { format!("{key}:advisor:{index}") }, iteration, None));
            }
        }
        for rec in found {
            match (!rec.id.is_empty()).then(|| at_key.get(&rec.id).copied()).flatten() {
                Some(seen) => merge(&mut all[seen], &rec),
                None => {
                    if !rec.id.is_empty() {
                        at_key.insert(rec.id.clone(), all.len());
                    }
                    all.push(rec);
                }
            }
        }
    })?;
    journal.recs = all.into_iter().filter(|rec| (from..to).contains(&rec.at)).collect();
    Ok(journal)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const T0: &str = "2026-12-20T10:00:00.000Z";
    const T0_MS: u64 = 1_797_760_800_000;
    const DAY: u64 = 86_400_000;

    fn dir() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    fn put(dir: &Path, name: &str, lines: &[Value]) {
        let path = dir.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, lines.iter().map(|line| format!("{line}\n")).collect::<String>()).unwrap();
        files::touch(&path, T0_MS + DAY);
    }

    fn reply(session: &str, message: &str, request: &str, at: &str, usage: Value) -> Value {
        json!({"type": "assistant", "sessionId": session, "cwd": "/work/shop", "requestId": request, "timestamp": at,
               "message": {"id": message, "model": "claude-opus-5-5", "role": "assistant", "content": [{"type": "text", "text": "SECRET reply text"}], "usage": usage}})
    }

    fn tokens(input: u64, output: u64, read: u64, write: u64) -> Value {
        json!({"input_tokens": input, "output_tokens": output, "cache_read_input_tokens": read, "cache_creation_input_tokens": write})
    }

    #[test]
    fn a_reply_gives_its_tokens_model_time_and_project_and_nothing_of_its_text() {
        let home = dir();
        put(
            home.path(),
            "-work-shop/s1.jsonl",
            &[
                json!({"type": "user", "sessionId": "s1", "message": {"content": "SECRET prompt"}}),
                reply(
                    "s1",
                    "m1",
                    "r1",
                    T0,
                    json!({"input_tokens": 10, "output_tokens": 20, "cache_read_input_tokens": 300, "cache_creation_input_tokens": 40,
                "cache_creation": {"ephemeral_5m_input_tokens": 15, "ephemeral_1h_input_tokens": 25}}),
                ),
            ],
        );
        let (journals, source) = scan(home.path(), 0, u64::MAX);
        assert_eq!(source.kind, "claude_code");
        assert_eq!((source.status, source.scanned_files, source.malformed_records), (UsageStatus::Ok, 1, 0));
        assert_eq!(journals.len(), 1);
        let journal = &journals[0];
        assert_eq!((journal.id.as_str(), journal.cwd.as_str(), journal.parent.as_str()), ("s1", "/work/shop", ""));
        assert_eq!(journal.started, T0_MS);
        assert_eq!(journal.recs.len(), 1);
        let rec = &journal.recs[0];
        assert_eq!((rec.at, rec.provider.as_str(), rec.model.as_str(), rec.account.as_str()), (T0_MS, "claude", "claude-opus-5-5", ""));
        assert_eq!((rec.input, rec.output, rec.cache_read, rec.cache_write, rec.write_1h), (10, 20, 300, 40, 25));
        assert_eq!(rec.billed, None);
        assert!(format!("{journals:?}{source:?}").find("SECRET").is_none(), "message text must not leave the reader");
    }

    #[test]
    fn the_blocks_of_one_reply_count_once_with_the_largest_of_each_channel() {
        let home = dir();
        // Claude Code writes the same message again for each content block; early lines can carry partial output.
        put(
            home.path(),
            "p/s1.jsonl",
            &[
                reply("s1", "m1", "r1", T0, tokens(10, 1, 300, 40)),
                reply("s1", "m1", "r1", "2026-12-20T10:00:01.000Z", tokens(10, 25, 300, 40)),
                reply("s1", "m1", "r1", "2026-12-20T10:00:02.000Z", tokens(10, 25, 300, 40)),
                reply("s1", "m2", "r2", "2026-12-20T10:01:00.000Z", tokens(5, 5, 0, 0)),
            ],
        );
        let (journals, _) = scan(home.path(), 0, u64::MAX);
        let recs = &journals[0].recs;
        assert_eq!(recs.len(), 2);
        assert_eq!((recs[0].input, recs[0].output, recs[0].at), (10, 25, T0_MS), "counted once, at its first time");
        assert_eq!(recs[1].output, 5);
    }

    #[test]
    fn a_resumed_session_that_repeats_old_replies_is_counted_once_in_the_oldest_file() {
        let home = dir();
        put(home.path(), "p/old.jsonl", &[reply("old", "m1", "r1", T0, tokens(10, 10, 0, 0))]);
        put(home.path(), "p/new.jsonl", &[reply("new", "m1", "r1", T0, tokens(10, 10, 0, 0)), reply("new", "m9", "r9", "2026-12-20T11:00:00.000Z", tokens(7, 7, 0, 0))]);
        // The resumed file was written later than the one it came from, whatever the replies inside say.
        files::touch(&home.path().join("p/old.jsonl"), T0_MS + DAY - 1000);
        let (mut journals, source) = scan(home.path(), 0, u64::MAX);
        let dropped = super::super::dedup(&mut journals);
        assert_eq!(dropped, 1);
        let by = |id: &str| journals.iter().find(|journal| journal.id == id).unwrap().recs.len();
        assert_eq!((by("old"), by("new")), (1, 1));
        assert_eq!(source.scanned_files, 2);
    }

    #[test]
    fn the_window_includes_its_start_excludes_its_end_and_reads_only_recent_files() {
        let home = dir();
        put(
            home.path(),
            "p/s1.jsonl",
            &[
                reply("s1", "a", "a", "2026-12-20T09:59:59.999Z", tokens(1, 0, 0, 0)),
                reply("s1", "b", "b", T0, tokens(2, 0, 0, 0)),
                reply("s1", "c", "c", "2026-12-20T10:00:00.999Z", tokens(4, 0, 0, 0)),
                reply("s1", "d", "d", "2026-12-20T10:00:01.000Z", tokens(8, 0, 0, 0)),
            ],
        );
        let (journals, _) = scan(home.path(), T0_MS, T0_MS + 1000);
        assert_eq!(journals[0].recs.iter().map(|rec| rec.input).collect::<Vec<_>>(), vec![2, 4]);
        // A file last written before the window opened holds nothing inside it.
        let (journals, source) = scan(home.path(), u64::MAX / 2, u64::MAX);
        assert!(journals.is_empty());
        assert_eq!((source.scanned_files, source.skipped_files), (0, 1));
    }

    #[test]
    fn placeholders_other_entries_and_unknown_fields_are_ignored_and_bad_lines_are_counted() {
        let home = dir();
        let mut synthetic = reply("s1", "m0", "r0", T0, tokens(99, 99, 0, 0));
        synthetic["message"]["model"] = json!(SYNTHETIC);
        let mut no_time = reply("s1", "m5", "r5", "soon", tokens(5, 5, 0, 0));
        no_time["extra"] = json!({"future": true});
        put(
            home.path(),
            "p/s1.jsonl",
            &[
                synthetic,
                json!({"type": "system", "message": "usage"}),
                json!({"type": "assistant", "sessionId": "s1", "timestamp": T0, "message": {"id": "x", "model": "claude-opus-5-5", "content": "no usage here"}}),
                no_time,
                reply("s1", "m1", "r1", T0, tokens(3, 4, 0, 0)),
            ],
        );
        let mut text = std::fs::read_to_string(home.path().join("p/s1.jsonl")).unwrap();
        text.push_str("{\"type\":\"assistant\",\"message\":{\"usage\":{ broken\n{\"type\":\"assistant\",\"usage\":");
        std::fs::write(home.path().join("p/s1.jsonl"), text).unwrap();
        let (journals, source) = scan(home.path(), 0, u64::MAX);
        assert_eq!(journals[0].recs.len(), 1);
        assert_eq!(journals[0].recs[0].input, 3);
        // The unreadable time and the broken line are reported, the line still being written is not.
        assert_eq!(source.malformed_records, 2);
        assert_eq!(source.status, UsageStatus::Partial);
        assert!(source.message.as_deref().unwrap().contains("Totals may be incomplete"));
    }

    #[test]
    fn a_billed_cost_is_kept_and_an_advisor_call_counts_under_its_own_model() {
        let home = dir();
        let mut billed = reply(
            "s1",
            "m1",
            "r1",
            T0,
            json!({"input_tokens": 10, "output_tokens": 10,
            "iterations": [{"type": "message", "input_tokens": 1}, {"type": "advisor_message", "model": "claude-sonnet-5-5", "input_tokens": 100, "output_tokens": 50}]}),
        );
        billed["costUSD"] = json!(0.25);
        put(home.path(), "p/s1.jsonl", &[billed]);
        let (journals, _) = scan(home.path(), 0, u64::MAX);
        let recs = &journals[0].recs;
        assert_eq!(recs.len(), 2);
        assert_eq!((recs[0].model.as_str(), recs[0].billed), ("claude-opus-5-5", Some(0.25)));
        assert_eq!((recs[1].model.as_str(), recs[1].input, recs[1].output, recs[1].billed), ("claude-sonnet-5-5", 100, 50, None));
    }

    #[test]
    fn a_subagent_file_names_its_parent_and_a_replay_in_a_main_file_does_not() {
        let home = dir();
        put(home.path(), "p/s1.jsonl", &[reply("s1", "m1", "r1", T0, tokens(1, 1, 0, 0))]);
        put(home.path(), "p/s1/subagents/agent-a.jsonl", &[reply("s1", "m2", "r2", T0, tokens(2, 2, 0, 0))]);
        // A resumed session whose lines still carry the old session id is its own session, not a subagent.
        put(home.path(), "p/s2.jsonl", &[reply("s1", "m3", "r3", T0, tokens(3, 3, 0, 0))]);
        let (journals, _) = scan(home.path(), 0, u64::MAX);
        let parent = |id: &str| journals.iter().find(|journal| journal.id == id).unwrap().parent.clone();
        assert_eq!((parent("s1"), parent("agent-a"), parent("s2")), (String::new(), "s1".to_string(), String::new()));
    }

    #[test]
    fn a_missing_folder_is_missing_and_a_link_out_of_the_folder_is_not_followed() {
        let home = dir();
        let (journals, source) = scan(&home.path().join("nowhere"), 0, u64::MAX);
        assert!(journals.is_empty());
        assert_eq!(source.status, UsageStatus::Missing);
        assert!(source.message.as_deref().unwrap().contains("Claude Code has no history folder"));
        #[cfg(unix)]
        {
            let outside = dir();
            put(outside.path(), "secret.jsonl", &[reply("x", "m", "r", T0, tokens(9, 9, 0, 0))]);
            let projects = home.path().join("projects");
            std::fs::create_dir_all(&projects).unwrap();
            std::os::unix::fs::symlink(outside.path(), projects.join("link")).unwrap();
            let (journals, source) = scan(&projects, 0, u64::MAX);
            assert!(journals.is_empty());
            assert_eq!(source.scanned_files, 0);
        }
    }

    #[cfg(unix)]
    #[test]
    fn an_unreadable_file_is_skipped_and_said_and_the_rest_is_read() {
        use std::os::unix::fs::PermissionsExt;
        let home = dir();
        put(home.path(), "p/ok.jsonl", &[reply("ok", "m1", "r1", T0, tokens(1, 1, 0, 0))]);
        put(home.path(), "p/locked.jsonl", &[reply("locked", "m2", "r2", T0, tokens(2, 2, 0, 0))]);
        std::fs::set_permissions(home.path().join("p/locked.jsonl"), std::fs::Permissions::from_mode(0o000)).unwrap();
        let readable = std::fs::File::open(home.path().join("p/locked.jsonl")).is_ok();
        let (journals, source) = scan(home.path(), 0, u64::MAX);
        std::fs::set_permissions(home.path().join("p/locked.jsonl"), std::fs::Permissions::from_mode(0o644)).unwrap();
        if readable {
            return; // Running as a user who can read anything: the case cannot be made here.
        }
        assert_eq!(journals.len(), 1);
        assert_eq!((source.status, source.skipped_files), (UsageStatus::Partial, 1));
        assert!(source.message.as_deref().unwrap().contains("1 session files could not be read"));
    }
}
