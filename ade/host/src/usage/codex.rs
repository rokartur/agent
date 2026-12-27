//! Codex's own history, `<codex home>/sessions/**/rollout-*.jsonl`, read only for a user who allowed it (see
//! `access`). Per request it takes the `token_count` numbers, and the model from the turn that asked. It also takes the
//! newest `rate_limits` Codex recorded, which is the only subscription percent that exists on disk, and says when
//! it was recorded. Message text, tool output, paths other than a folder's name and the sign-in file stay where they are.

use std::path::Path;

use serde_json::Value;

use super::{Journal, Rec, UsageOrigin, UsageSource, UsageStatus, files};

/// `sessions/<year>/<month>/<day>/rollout-*.jsonl` is the deepest a history goes.
const DEPTH: usize = 4;
/// A fork copies its parent's history in a burst, a few milliseconds apart; a request of its own follows a model turn.
const COPY_GAP_MS: u64 = 1000;

/// The newest window report found in the history: what Codex last wrote about its limits, and when.
#[derive(Debug, Clone, PartialEq)]
pub struct Observed {
    pub session: String,
    pub at: u64,
    pub cwd: String,
    /// `(window label, percent used, resets at in epoch seconds or 0)`.
    pub windows: Vec<(String, f64, u64)>,
    pub reached: bool,
}

pub struct Scan {
    pub journals: Vec<Journal>,
    pub source: UsageSource,
    pub observed: Option<Observed>,
}

fn source() -> UsageSource {
    UsageSource { kind: "codex_cli".into(), status: UsageStatus::Ok, scanned_files: 0, skipped_files: 0, malformed_records: 0, duplicate_records: 0, distinct_sessions: 0, message: None }
}

/// The journals of `dir` with their requests inside `[from, to)`, oldest first, the newest limit report, and how the
/// read went.
pub fn scan(dir: &Path, from: u64, to: u64) -> Scan {
    let mut source = source();
    let mut result = Scan { journals: Vec::new(), source: source.clone(), observed: None };
    let (paths, unreadable_dirs) = match files::jsonl_files(dir, DEPTH) {
        Ok(found) => found,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            source.status = UsageStatus::Missing;
            source.message = Some("Codex has no history folder on this computer, so none of its usage was read.".into());
            result.source = source;
            return result;
        }
        Err(error) => {
            source.status = UsageStatus::Failed;
            source.message = Some(format!("Cannot read Codex's history folder ({error}). Nothing was changed. Check its permissions, then refresh."));
            result.source = source;
            return result;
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
        match read(&path, from, to, &mut source) {
            Ok((journal, observed)) => {
                source.scanned_files += 1;
                if observed.as_ref().is_some_and(|new| result.observed.as_ref().is_none_or(|best| new.at >= best.at)) {
                    result.observed = observed;
                }
                journals.push((touched.unwrap_or(u64::MAX), journal));
            }
            Err(_) => {
                unreadable += 1;
                source.skipped_files += 1;
            }
        }
    }
    // The original first, so a copy of its history loses the copied requests to it.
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
    result.journals = journals.into_iter().map(|(_, journal)| journal).collect();
    result.source = source;
    result
}

/// One snapshot of Codex's token counters.
#[derive(Clone, Copy, PartialEq, Default)]
struct Counts {
    input: u64,
    cached: u64,
    written: u64,
    output: u64,
    reasoning: u64,
    total: u64,
}

impl Counts {
    /// `None` for a counter that cannot be: the cached part larger than the input, or more reasoning than output.
    fn read(value: &Value) -> Option<Counts> {
        let count = |key: &str| value[key].as_u64();
        let (input, output) = (count("input_tokens")?, count("output_tokens")?);
        let counts = Counts {
            input,
            output,
            cached: count("cached_input_tokens").unwrap_or(0),
            written: count("cache_write_input_tokens").unwrap_or(0),
            reasoning: count("reasoning_output_tokens").unwrap_or(0),
            total: count("total_tokens").unwrap_or(input + output),
        };
        (counts.cached + counts.written <= input && counts.reasoning <= output && counts.total >= input + output).then_some(counts)
    }

    fn lower_than(&self, before: &Counts) -> bool {
        self.input < before.input || self.cached < before.cached || self.written < before.written || self.output < before.output || self.reasoning < before.reasoning
    }

    /// The same request as a counter of the other kind: a restart writes the request as the whole of the totals.
    fn is(&self, other: &Counts) -> bool {
        self == other
    }
}

/// `5h`, `7d`: the window's length as the limits view words it. Codex counts the minutes a little under (299, 10079).
fn window_label(minutes: u64) -> String {
    if minutes >= 23 * 60 {
        format!("{}d", (minutes as f64 / 1440.0).round() as u64)
    } else if minutes >= 55 {
        format!("{}h", (minutes as f64 / 60.0).round() as u64)
    } else {
        format!("{minutes}m")
    }
}

fn windows(limits: &Value, at: u64) -> Vec<(String, f64, u64)> {
    [("primary", 300_u64), ("secondary", 10_080)]
        .into_iter()
        .filter_map(|(key, default)| {
            let window = &limits[key];
            let used = window["used_percent"].as_f64().filter(|used| used.is_finite())?;
            let minutes = window["window_minutes"].as_u64().filter(|minutes| *minutes > 0).unwrap_or(default);
            // Newer Codex writes the time of the reset, older the seconds left from this line's own time.
            let resets_at = window["resets_at"].as_u64().filter(|at| *at > 0).or_else(|| window["resets_in_seconds"].as_u64().map(|left| at / 1000 + left)).unwrap_or(0);
            Some((window_label(minutes), used, resets_at))
        })
        .collect()
}

fn read(path: &Path, from: u64, to: u64, source: &mut UsageSource) -> std::io::Result<(Journal, Option<Observed>)> {
    let id = path.file_stem().and_then(|stem| stem.to_str()).unwrap_or_default().to_string();
    let mut journal = Journal { id, started: u64::MAX, cwd: String::new(), name: String::new(), parent: String::new(), recs: Vec::new(), origin: UsageOrigin::Outside };
    let mut observed: Option<Observed> = None;
    let mut all: Vec<Rec> = Vec::new();
    let mut model = String::new();
    let mut saw_meta = false;
    let mut copying = false;
    let mut anchor = 0;
    let mut total_before: Option<Counts> = None;
    let mut last_before: Option<Counts> = None;
    files::lines(path, &["\"token_count\"", "\"turn_context\"", "\"session_meta\""], |line| {
        let Ok(entry) = serde_json::from_str::<Value>(line) else {
            source.malformed_records += 1;
            return;
        };
        let payload = &entry["payload"];
        let at = entry["timestamp"].as_str().and_then(files::rfc3339_ms);
        match entry["type"].as_str() {
            Some("session_meta") => {
                // Only the first meta names the session: a fork copies its parent's after its own.
                if saw_meta {
                    return;
                }
                saw_meta = true;
                if let Some(id) = payload["id"].as_str().or_else(|| payload["session_id"].as_str()).filter(|id| !id.is_empty()) {
                    journal.id = id.to_string();
                }
                journal.cwd = payload["cwd"].as_str().unwrap_or_default().to_string();
                let spawned = payload["source"]["subagent"]["thread_spawn"]["parent_thread_id"].as_str().filter(|parent| !parent.is_empty());
                journal.parent = spawned.unwrap_or_default().to_string();
                if let Some(at) = at {
                    journal.started = journal.started.min(at);
                    if spawned.is_some() || payload["forked_from_id"].is_string() {
                        copying = true;
                        anchor = at;
                    }
                }
            }
            Some("turn_context") => {
                if let Some(next) = payload["model"].as_str().filter(|next| !next.is_empty()) {
                    model = next.to_string();
                }
            }
            _ if payload["type"] == "token_count" => {
                let Some(at) = at else {
                    source.malformed_records += 1;
                    return;
                };
                let found = windows(&payload["rate_limits"], at);
                if !found.is_empty() && observed.as_ref().is_none_or(|best| at >= best.at) {
                    let reached = found.iter().any(|(_, used, _)| *used >= 100.0);
                    observed = Some(Observed { session: journal.id.clone(), at, cwd: journal.cwd.clone(), windows: found, reached });
                }
                let info = &payload["info"];
                if !info.is_object() {
                    return;
                }
                let last = Counts::read(&info["last_token_usage"]);
                let total = match &info["total_token_usage"] {
                    Value::Null => None,
                    value => Some(Counts::read(value)),
                };
                if copying {
                    if at.saturating_sub(anchor) < COPY_GAP_MS {
                        // Copied history is already counted in the parent, but it is where this session's own counters start.
                        anchor = at;
                        if let Some(Some(total)) = total {
                            total_before = Some(total);
                        }
                        last_before = last;
                        source.duplicate_records += 1;
                        return;
                    }
                    copying = false;
                    last_before = None;
                }
                let Some(last) = last else {
                    source.malformed_records += 1;
                    return;
                };
                if total == Some(None) {
                    source.malformed_records += 1;
                    return;
                }
                let total = total.flatten();
                if last.input + last.output == 0 {
                    // A context size or a compaction marker, not a request.
                    last_before = None;
                    if let Some(total) = total {
                        total_before = Some(total);
                    }
                    return;
                }
                match total {
                    Some(total) => {
                        if total_before == Some(total) {
                            // Codex writes the counters again when the limits arrive.
                            source.duplicate_records += 1;
                            return;
                        }
                        // Counters that fell without restarting at this request are an older snapshot written again.
                        if total_before.is_some_and(|before| total.lower_than(&before)) && !total.is(&last) {
                            source.duplicate_records += 1;
                            total_before = Some(total);
                            return;
                        }
                        total_before = Some(total);
                    }
                    None => {
                        if last_before == Some(last) {
                            source.duplicate_records += 1;
                            return;
                        }
                    }
                }
                last_before = Some(last);
                journal.started = journal.started.min(at);
                all.push(Rec {
                    at,
                    provider: "codex".into(),
                    model: if model.is_empty() { "unknown".into() } else { model.clone() },
                    // Codex counts the cached part inside the input.
                    input: last.input - last.cached - last.written,
                    output: last.output,
                    reasoning: last.reasoning,
                    cache_read: last.cached,
                    cache_write: last.written,
                    ..Rec::default()
                });
            }
            _ => {}
        }
    })?;
    journal.recs = all.into_iter().filter(|rec| (from..to).contains(&rec.at)).collect();
    Ok((journal, observed))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    const T0_MS: u64 = 1_797_760_800_000;

    fn put(dir: &Path, name: &str, lines: &[Value]) {
        let path = dir.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, lines.iter().map(|line| format!("{line}\n")).collect::<String>()).unwrap();
        super::super::files::touch(&path, T0_MS + 86_400_000);
    }

    fn at(seconds: u64) -> String {
        // 2026-12-20T10:00:00Z plus `seconds`, in the form Codex writes.
        let total = 10 * 3600 + seconds;
        format!("2026-12-20T{:02}:{:02}:{:02}.000Z", total / 3600, total % 3600 / 60, total % 60)
    }

    fn meta(id: &str, extra: Value) -> Value {
        let mut payload = json!({"id": id, "cwd": "/work/shop", "model_provider": "openai", "instructions": "SECRET instructions"});
        for (key, value) in extra.as_object().unwrap() {
            payload[key] = value.clone();
        }
        json!({"timestamp": at(0), "type": "session_meta", "payload": payload})
    }

    fn turn(seconds: u64, model: &str) -> Value {
        json!({"timestamp": at(seconds), "type": "turn_context", "payload": {"turn_id": "t", "model": model, "cwd": "/work/shop"}})
    }

    fn usage(input: u64, cached: u64, output: u64, reasoning: u64) -> Value {
        json!({"input_tokens": input, "cached_input_tokens": cached, "output_tokens": output, "reasoning_output_tokens": reasoning, "total_tokens": input + output})
    }

    fn count(seconds: u64, last: Value, total: Value, limits: Value) -> Value {
        let mut payload = json!({"type": "token_count", "info": {"last_token_usage": last, "total_token_usage": total, "model_context_window": 258_400}});
        if !limits.is_null() {
            payload["rate_limits"] = limits;
        }
        json!({"timestamp": at(seconds), "type": "event_msg", "payload": payload})
    }

    #[test]
    fn a_request_gives_uncached_input_cache_reads_and_output_with_reasoning_counted_once() {
        let home = tempfile::tempdir().unwrap();
        put(
            home.path(),
            "2026/12/20/rollout-a.jsonl",
            &[
                meta("s1", json!({})),
                turn(1, "gpt-5.5-codex"),
                json!({"timestamp": at(2), "type": "response_item", "payload": {"type": "message", "content": [{"text": "SECRET answer"}]}}),
                count(3, usage(1000, 400, 50, 20), usage(1000, 400, 50, 20), Value::Null),
                count(9, usage(2000, 1500, 70, 30), usage(3000, 1900, 120, 50), Value::Null),
            ],
        );
        let scan = scan(home.path(), 0, u64::MAX);
        assert_eq!(scan.source.kind, "codex_cli");
        assert_eq!((scan.source.status, scan.source.scanned_files, scan.source.malformed_records), (UsageStatus::Ok, 1, 0));
        let journal = &scan.journals[0];
        assert_eq!((journal.id.as_str(), journal.cwd.as_str(), journal.parent.as_str()), ("s1", "/work/shop", ""));
        assert_eq!(journal.recs.len(), 2);
        let first = &journal.recs[0];
        assert_eq!((first.provider.as_str(), first.model.as_str(), first.at), ("codex", "gpt-5.5-codex", T0_MS + 3000));
        // Codex counts the cached part inside the input: the uncached input is what is left.
        assert_eq!((first.input, first.cache_read, first.cache_write, first.output), (600, 400, 0, 50));
        let second = &journal.recs[1];
        assert_eq!((second.input, second.cache_read, second.output), (500, 1500, 70));
        assert!(format!("{:?}{:?}", scan.journals, scan.source).find("SECRET").is_none());
    }

    #[test]
    fn a_counter_written_again_counts_once_and_context_markers_count_nothing() {
        let home = tempfile::tempdir().unwrap();
        put(
            home.path(),
            "2026/12/20/rollout-a.jsonl",
            &[
                meta("s1", json!({})),
                turn(1, "gpt-5.5-codex"),
                count(3, usage(100, 0, 10, 0), usage(100, 0, 10, 0), Value::Null),
                // Codex writes the same snapshot again when the limits arrive.
                count(4, usage(100, 0, 10, 0), usage(100, 0, 10, 0), json!({"primary": {"used_percent": 3.0, "window_minutes": 300, "resets_at": 1_797_778_800}})),
                // Zero input and output is the context size, not a request.
                count(5, usage(0, 0, 0, 0), usage(100, 0, 10, 0), Value::Null),
                // A snapshot without totals repeating the last request.
                count(6, usage(200, 0, 20, 0), Value::Null, Value::Null),
                count(7, usage(200, 0, 20, 0), Value::Null, Value::Null),
                // The info is empty while the first request is still running.
                json!({"timestamp": at(8), "type": "event_msg", "payload": {"type": "token_count", "info": null}}),
            ],
        );
        let scan = scan(home.path(), 0, u64::MAX);
        assert_eq!(scan.journals[0].recs.iter().map(|rec| rec.input).collect::<Vec<_>>(), vec![100, 200]);
        assert_eq!(scan.source.malformed_records, 0);
    }

    #[test]
    fn a_session_resumed_in_a_new_process_counts_its_first_request_from_zero() {
        let home = tempfile::tempdir().unwrap();
        put(
            home.path(),
            "2026/12/20/rollout-a.jsonl",
            &[meta("s1", json!({})), turn(1, "gpt-5.5-codex"), count(3, usage(100, 0, 10, 0), usage(100, 0, 10, 0), Value::Null), count(30, usage(50, 0, 5, 0), usage(50, 0, 5, 0), Value::Null)],
        );
        let scan = scan(home.path(), 0, u64::MAX);
        assert_eq!(scan.journals[0].recs.iter().map(|rec| rec.input).collect::<Vec<_>>(), vec![100, 50]);
    }

    #[test]
    fn the_model_follows_the_latest_turn_and_a_request_before_any_turn_has_no_model_to_price() {
        let home = tempfile::tempdir().unwrap();
        put(
            home.path(),
            "2026/12/20/rollout-a.jsonl",
            &[
                meta("s1", json!({})),
                count(2, usage(1, 0, 1, 0), usage(1, 0, 1, 0), Value::Null),
                turn(3, "gpt-a"),
                count(4, usage(2, 0, 1, 0), usage(3, 0, 2, 0), Value::Null),
                turn(5, "gpt-b"),
                count(6, usage(3, 0, 1, 0), usage(6, 0, 3, 0), Value::Null),
            ],
        );
        let scan = scan(home.path(), 0, u64::MAX);
        assert_eq!(scan.journals[0].recs.iter().map(|rec| rec.model.as_str()).collect::<Vec<_>>(), vec!["unknown", "gpt-a", "gpt-b"]);
    }

    #[test]
    fn a_fork_does_not_repeat_the_history_it_copied_and_a_subagent_names_its_parent() {
        let home = tempfile::tempdir().unwrap();
        put(home.path(), "2026/12/20/rollout-parent.jsonl", &[meta("parent", json!({})), turn(1, "gpt-5.5-codex"), count(3, usage(100, 0, 10, 0), usage(100, 0, 10, 0), Value::Null)]);
        let mut copied = count(0, usage(100, 0, 10, 0), usage(100, 0, 10, 0), Value::Null);
        copied["timestamp"] = json!("2026-12-20T10:00:10.000Z");
        let mut fresh = count(0, usage(40, 0, 4, 0), usage(140, 0, 14, 0), Value::Null);
        fresh["timestamp"] = json!("2026-12-20T10:00:20.000Z");
        let mut forked_meta = meta("child", json!({"forked_from_id": "parent"}));
        forked_meta["timestamp"] = json!("2026-12-20T10:00:10.000Z");
        put(home.path(), "2026/12/20/rollout-child.jsonl", &[forked_meta, turn(11, "gpt-5.5-codex"), copied, fresh]);
        put(
            home.path(),
            "2026/12/20/rollout-sub.jsonl",
            &[meta("sub", json!({"source": {"subagent": {"thread_spawn": {"parent_thread_id": "parent"}}}})), turn(1, "gpt-5.5-codex"), count(40, usage(7, 0, 1, 0), usage(7, 0, 1, 0), Value::Null)],
        );
        let scan = scan(home.path(), 0, u64::MAX);
        let find = |id: &str| scan.journals.iter().find(|journal| journal.id == id).unwrap();
        assert_eq!(find("parent").recs.len(), 1);
        assert_eq!(find("child").recs.iter().map(|rec| rec.input).collect::<Vec<_>>(), vec![40], "the copied burst is the parent's");
        assert_eq!(find("sub").parent, "parent");
        assert_eq!(find("sub").recs.len(), 1);
    }

    #[test]
    fn the_window_includes_its_start_excludes_its_end_and_skips_old_files() {
        let home = tempfile::tempdir().unwrap();
        put(
            home.path(),
            "2026/12/20/rollout-a.jsonl",
            &[
                meta("s1", json!({})),
                turn(1, "m"),
                count(2, usage(1, 0, 0, 0), usage(1, 0, 0, 0), Value::Null),
                count(3, usage(2, 0, 0, 0), usage(3, 0, 0, 0), Value::Null),
                count(4, usage(4, 0, 0, 0), usage(7, 0, 0, 0), Value::Null),
            ],
        );
        let scan_in = scan(home.path(), T0_MS + 3000, T0_MS + 4000);
        assert_eq!(scan_in.journals[0].recs.iter().map(|rec| rec.input).collect::<Vec<_>>(), vec![2]);
        let old = scan(home.path(), u64::MAX / 2, u64::MAX);
        assert!(old.journals.is_empty());
        assert_eq!((old.source.scanned_files, old.source.skipped_files), (0, 1));
    }

    #[test]
    fn broken_lines_and_impossible_counters_are_counted_and_do_not_stop_the_read() {
        let home = tempfile::tempdir().unwrap();
        put(
            home.path(),
            "2026/12/20/rollout-a.jsonl",
            &[
                meta("s1", json!({})),
                turn(1, "m"),
                // Cached input larger than the input cannot be.
                count(2, usage(10, 50, 1, 0), usage(10, 50, 1, 0), Value::Null),
                count(3, usage(5, 0, 1, 0), usage(5, 0, 1, 0), Value::Null),
            ],
        );
        let mut text = std::fs::read_to_string(home.path().join("2026/12/20/rollout-a.jsonl")).unwrap();
        text.push_str("{\"type\":\"event_msg\",\"payload\":{\"type\":\"token_count\" broken\n{\"type\":\"event_msg\",\"payload\":{\"type\":\"token_count\"");
        std::fs::write(home.path().join("2026/12/20/rollout-a.jsonl"), text).unwrap();
        let scan = scan(home.path(), 0, u64::MAX);
        assert_eq!(scan.journals[0].recs.len(), 1);
        assert_eq!(scan.journals[0].recs[0].input, 5);
        assert_eq!(scan.source.malformed_records, 2);
        assert_eq!(scan.source.status, UsageStatus::Partial);
    }

    #[test]
    fn the_newest_limit_report_is_kept_with_when_it_was_written() {
        let home = tempfile::tempdir().unwrap();
        put(
            home.path(),
            "2026/12/20/rollout-a.jsonl",
            &[
                meta("s1", json!({})),
                turn(1, "m"),
                count(
                    2,
                    usage(1, 0, 0, 0),
                    usage(1, 0, 0, 0),
                    json!({"primary": {"used_percent": 10.0, "window_minutes": 300, "resets_at": 1_797_778_800}, "secondary": {"used_percent": 4.5, "window_minutes": 10_080, "resets_at": 1_798_000_000}}),
                ),
            ],
        );
        put(
            home.path(),
            "2026/12/20/rollout-b.jsonl",
            &[
                meta("s2", json!({"cwd": "/work/api"})),
                turn(1, "m"),
                // Older Codex writes the time left rather than the time of the reset.
                count(
                    60,
                    usage(1, 0, 0, 0),
                    usage(1, 0, 0, 0),
                    json!({"primary": {"used_percent": 100.0, "window_minutes": 299, "resets_in_seconds": 600}, "secondary": {"used_percent": 7.0, "window_minutes": 10_079, "resets_in_seconds": 86_400}}),
                ),
            ],
        );
        let observed = scan(home.path(), 0, u64::MAX).observed.unwrap();
        assert_eq!((observed.at, observed.cwd.as_str()), (T0_MS + 60_000, "/work/api"));
        assert_eq!(observed.windows, vec![("5h".to_string(), 100.0, 1_797_760_860 + 600), ("7d".to_string(), 7.0, 1_797_760_860 + 86_400)]);
        assert!(observed.reached, "a window at 100 percent is reported as reached");
    }

    #[test]
    fn a_report_without_a_percent_is_not_a_report() {
        let home = tempfile::tempdir().unwrap();
        put(
            home.path(),
            "2026/12/20/rollout-a.jsonl",
            &[
                meta("s1", json!({})),
                turn(1, "m"),
                count(2, usage(1, 0, 0, 0), usage(1, 0, 0, 0), json!({"primary": {"window_minutes": 300}, "plan_type": "pro"})),
                count(3, usage(2, 0, 0, 0), usage(3, 0, 0, 0), json!({"primary": null, "secondary": {"used_percent": "high"}})),
            ],
        );
        assert_eq!(scan(home.path(), 0, u64::MAX).observed, None);
    }

    #[test]
    fn a_missing_folder_is_missing_without_an_error() {
        let home = tempfile::tempdir().unwrap();
        let scan = scan(&home.path().join("nowhere"), 0, u64::MAX);
        assert_eq!(scan.source.status, UsageStatus::Missing);
        assert!(scan.source.message.as_deref().unwrap().contains("Codex has no history folder"));
        assert!(scan.journals.is_empty() && scan.observed.is_none());
    }
}
