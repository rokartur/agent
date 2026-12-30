//! Claude Code's own history, `<config>/projects/**/<session>.jsonl`, read only for a user who allowed it (see
//! `access`). Only the numbers of `assistant` entries are taken: tokens, model, time, ids and the session. Message
//! text, tool input, paths other than a folder's name and every sign-in file stay where they are.

use std::collections::HashMap;
use std::path::Path;

use serde_json::Value;

use super::{Journal, Rec, UsageOrigin, UsageSource, UsageStatus, files, kept};

/// Claude Code's placeholder for a reply that never reached the API.
const SYNTHETIC: &str = "<synthetic>";
/// `projects/<project>/<session>/subagents/<agent>.jsonl` is the deepest a history goes.
const DEPTH: usize = 5;

fn source() -> UsageSource {
    UsageSource { kind: "claude_code".into(), status: UsageStatus::Ok, scanned_files: 0, skipped_files: 0, malformed_records: 0, duplicate_records: 0, distinct_sessions: 0, message: None }
}

/// The journals of `dir` with their replies inside `[from, to)`, oldest first, and how the read went.
pub fn scan(dir: &Path, kept: &kept::Files, from: u64, to: u64) -> (Vec<Journal>, UsageSource) {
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
    kept.fill(&paths, from, read);
    for path in paths {
        let touched = files::touched(&path);
        // A history is only appended to, so a file untouched since the window opened holds nothing inside it.
        if touched.is_some_and(|touched| touched < from) {
            source.skipped_files += 1;
            continue;
        }
        match kept.read(&path, read) {
            Ok(parsed) => {
                source.scanned_files += 1;
                source.malformed_records += parsed.malformed;
                journals.push((touched.unwrap_or(u64::MAX), parsed.within(from, to)));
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

fn read(path: &Path) -> std::io::Result<kept::Parsed> {
    let id = path.file_stem().and_then(|stem| stem.to_str()).unwrap_or_default().to_string();
    let mut journal = Journal { id, started: u64::MAX, cwd: String::new(), name: String::new(), parent: String::new(), recs: Vec::new(), origin: UsageOrigin::Outside };
    let subagent = path.components().any(|part| part.as_os_str() == "subagents");
    let mut malformed = 0;
    let mut all: Vec<Rec> = Vec::new();
    let mut at_key: HashMap<String, usize> = HashMap::new();
    files::lines(path, &["\"usage\""], |line| {
        if !line.contains("\"assistant\"") {
            return;
        }
        let Ok(entry) = serde_json::from_str::<Value>(line) else {
            malformed += 1;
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
            malformed += 1;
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
    Ok(kept::Parsed { journal, recs: all, malformed, duplicates: 0, observed: None })
}
