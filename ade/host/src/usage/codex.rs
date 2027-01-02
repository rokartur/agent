//! Codex's own history, `<codex home>/sessions/**/rollout-*.jsonl`, read only for a user who allowed it (see
//! `access`). Per request it takes the `token_count` numbers, and the model from the turn that asked. It also takes the
//! newest `rate_limits` Codex recorded, which is the only subscription percent that exists on disk, and says when
//! it was recorded. Message text, tool output, paths other than a folder's name and the sign-in file stay where they are.

use std::path::Path;

use serde_json::Value;

use super::{Journal, Rec, UsageOrigin, UsageSource, UsageStatus, files, kept};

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

fn source(kind: &str) -> UsageSource {
    UsageSource { kind: kind.into(), status: UsageStatus::Ok, scanned_files: 0, skipped_files: 0, malformed_records: 0, duplicate_records: 0, distinct_sessions: 0, message: None }
}

/// The journals of `dir` with their requests inside `[from, to)`, oldest first, the newest limit report, and how the
/// read went.
pub fn scan(dir: &Path, kept: &kept::Files, from: u64, to: u64) -> Scan {
    scan_history(dir, DEPTH, ("codex_cli", "Codex"), read, kept, from, to)
}

/// `scan` of the agent `name`, whose files lie at most `depth` folders down and are parsed by `read`.
pub(super) fn scan_history(dir: &Path, depth: usize, (kind, name): (&str, &str), read: fn(&Path) -> std::io::Result<kept::Parsed>, kept: &kept::Files, from: u64, to: u64) -> Scan {
    let mut source = source(kind);
    let mut result = Scan { journals: Vec::new(), source: source.clone(), observed: None };
    let (paths, unreadable_dirs) = match files::jsonl_files(dir, depth) {
        Ok(found) => found,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            source.status = UsageStatus::Missing;
            source.message = Some(format!("{name} has no history folder on this computer, so none of its usage was read."));
            result.source = source;
            return result;
        }
        Err(error) => {
            source.status = UsageStatus::Failed;
            source.message = Some(format!("Cannot read {name}'s history folder ({error}). Nothing was changed. Check its permissions, then refresh."));
            result.source = source;
            return result;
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
                source.duplicate_records += parsed.duplicates;
                if parsed.observed.as_ref().is_some_and(|new| result.observed.as_ref().is_none_or(|best| new.at >= best.at)) {
                    result.observed = parsed.observed.clone();
                }
                journals.push((touched.unwrap_or(u64::MAX), parsed.within(from, to)));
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

fn read(path: &Path) -> std::io::Result<kept::Parsed> {
    let id = path.file_stem().and_then(|stem| stem.to_str()).unwrap_or_default().to_string();
    let mut journal = Journal { id, started: u64::MAX, cwd: String::new(), name: String::new(), parent: String::new(), recs: Vec::new(), origin: UsageOrigin::Outside };
    let (mut malformed, mut duplicates) = (0, 0);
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
            malformed += 1;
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
                    malformed += 1;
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
                        duplicates += 1;
                        return;
                    }
                    copying = false;
                    last_before = None;
                }
                let Some(last) = last else {
                    malformed += 1;
                    return;
                };
                if total == Some(None) {
                    malformed += 1;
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
                            duplicates += 1;
                            return;
                        }
                        // Counters that fell without restarting at this request are an older snapshot written again.
                        if total_before.is_some_and(|before| total.lower_than(&before)) && !total.is(&last) {
                            duplicates += 1;
                            total_before = Some(total);
                            return;
                        }
                        total_before = Some(total);
                    }
                    None => {
                        if last_before == Some(last) {
                            duplicates += 1;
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
    Ok(kept::Parsed { journal, recs: all, malformed, duplicates, observed })
}
