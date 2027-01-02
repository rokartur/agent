//! GitHub Copilot's own history, `<copilot home>/session-state/<session>/events.jsonl`, read only for a user who allowed
//! it (see `access`). Per request it takes the numbers of `session.usage_record`, and the folder from the session's
//! start. Message text, tool output, paths other than a folder's name and the sign-in file stay where they are.

use std::path::Path;

use serde_json::Value;

use super::{Journal, Rec, UsageOrigin, codex, files, kept};

const DEPTH: usize = 2;

pub fn scan(dir: &Path, kept: &kept::Files, from: u64, to: u64) -> codex::Scan {
    codex::scan_history(dir, DEPTH, ("copilot_cli", "GitHub Copilot"), read, kept, from, to)
}

fn read(path: &Path) -> std::io::Result<kept::Parsed> {
    let id = path.parent().and_then(Path::file_name).and_then(|name| name.to_str()).unwrap_or_default().to_string();
    let mut journal = Journal { id, started: u64::MAX, cwd: String::new(), name: String::new(), parent: String::new(), recs: Vec::new(), origin: UsageOrigin::Outside };
    let mut malformed = 0;
    let mut recs = Vec::new();
    files::lines(path, &["\"session.usage_record\"", "\"session.start\""], |line| {
        let Ok(entry) = serde_json::from_str::<Value>(line) else {
            malformed += 1;
            return;
        };
        match entry["type"].as_str() {
            Some("session.start") => journal.cwd = entry["data"]["context"]["cwd"].as_str().unwrap_or_default().into(),
            Some("session.usage_record") => {
                let Some(rec) = request(&entry) else {
                    malformed += 1;
                    return;
                };
                // A fork has the requests of its source too, which sorts first and keeps them.
                if entry["data"]["usage"]["accounting"]["sourceSessionId"] == journal.id.as_str() {
                    journal.started = journal.started.min(rec.at);
                }
                if rec.input + rec.cache_read + rec.cache_write + rec.output > 0 {
                    recs.push(rec);
                }
            }
            _ => {}
        }
    })?;
    Ok(kept::Parsed { journal, recs, malformed, duplicates: 0, observed: None })
}

fn request(entry: &Value) -> Option<Rec> {
    let usage = &entry["data"]["usage"];
    let count = |key: &str| usage[key].as_u64().unwrap_or(0);
    // Copilot counts both caches inside the input and the reasoning inside the output.
    let (input, output) = (count("inputTokens"), count("outputTokens"));
    let cache_read = count("cacheReadTokens").min(input);
    let cache_write = count("cacheWriteTokens").min(input - cache_read);
    Some(Rec {
        at: entry["timestamp"].as_str().and_then(files::rfc3339_ms)?,
        provider: "copilot".into(),
        model: usage["model"].as_str().map(str::trim).filter(|model| !model.is_empty())?.into(),
        id: entry["id"].as_str().filter(|id| !id.is_empty())?.into(),
        input: input - cache_read - cache_write,
        output,
        reasoning: count("reasoningTokens").min(output),
        cache_read,
        cache_write,
        // Copilot's own cost is in premium requests, not dollars.
        ..Rec::default()
    })
}

#[cfg(test)]
mod tests {
    use super::super::{UsageStatus, dedup};
    use super::*;
    use serde_json::json;

    fn record(id: &str, source: &str, minute: u32, input: u64) -> Value {
        json!({"type": "session.usage_record", "id": id, "timestamp": format!("2026-12-20T10:{minute:02}:00Z"), "data": {"usage": {
            "accounting": {"sourceSessionId": source}, "model": "claude-sonnet-4.5", "inputTokens": input, "outputTokens": 50, "cacheReadTokens": 600, "cacheWriteTokens": 100, "reasoningTokens": 20
        }}})
    }

    #[test]
    fn a_request_counts_once_with_its_caches_apart_and_a_fork_repeats_none() {
        let dir = tempfile::tempdir().unwrap();
        let write = |session: &str, lines: &[Value]| {
            let folder = dir.path().join(session);
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join("events.jsonl"), lines.iter().map(|line| format!("{line}\n")).collect::<String>()).unwrap();
        };
        let start = json!({"type": "session.start", "id": "s", "timestamp": "2026-12-20T09:59:00Z", "data": {"context": {"cwd": "/work/shop"}}});
        let said = json!({"type": "assistant.message", "data": {"content": "a \"session.usage_record\" in the text"}});
        write("zz-source", &[start.clone(), said, record("r1", "zz-source", 0, 1000), json!({"type": "session.usage_record", "id": "bad", "data": {}})]);
        write("aa-fork", &[start, record("r1", "zz-source", 0, 1000), record("r2", "aa-fork", 5, 800)]);
        let mut scan = scan(dir.path(), &kept::Files::default(), 0, u64::MAX);
        assert_eq!(dedup(&mut scan.journals), 1);
        let found: Vec<_> = scan.journals.iter().map(|journal| (journal.id.as_str(), journal.cwd.as_str(), journal.recs.iter().map(|rec| rec.id.as_str()).collect::<Vec<_>>())).collect();
        assert_eq!(found, [("zz-source", "/work/shop", vec!["r1"]), ("aa-fork", "/work/shop", vec!["r2"])]);
        let rec = &scan.journals[0].recs[0];
        assert_eq!((rec.input, rec.cache_read, rec.cache_write, rec.output, rec.reasoning, rec.billed), (300, 600, 100, 50, 20, None));
        assert_eq!((scan.source.status, scan.source.malformed_records, scan.source.kind.as_str()), (UsageStatus::Partial, 1, "copilot_cli"));
    }

    #[test]
    fn a_computer_without_copilot_says_so() {
        let dir = tempfile::tempdir().unwrap();
        let scan = scan(&dir.path().join("none"), &kept::Files::default(), 0, u64::MAX);
        assert_eq!(scan.source.status, UsageStatus::Missing);
        assert_eq!(scan.source.message.as_deref(), Some("GitHub Copilot has no history folder on this computer, so none of its usage was read."));
    }
}
