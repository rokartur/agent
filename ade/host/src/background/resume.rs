//! Which sessions a start of the window resumes (T3 Code's RestartContinuation at 3f4e5a2). A session resumes only
//! when a quit, a crash or an update cut its turn off and nobody is needed to go on: one that waits on an approval, a
//! question or a secret, an archived one and one whose turn ended stay as they are. After three recoveries in a row
//! that were cut off again, the session waits for the user's next message, so a turn that crashes the window cannot
//! restart it forever. Everything is read from the session's own records; nothing about a session is kept elsewhere.

use serde::Serialize;
use serde_json::Value;

/// What a resumed session is told. Whether a record is a recovery is this text, so the count needs no other mark.
pub const PROMPT: &str = "Resume working. Agent restarted while this turn ran, so a command or an edit it started may have finished or may still be running. Before you repeat one that changes state, check that it did not take effect and is not still running; if you cannot tell, say so instead of repeating it.";
/// The recoveries in a row that may be cut off before a session waits for its user.
pub const LIMIT: usize = 3;

/// Why a session that was working when the window closed is left alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum Skip {
    /// `resume_on_start` is off.
    Disabled,
    Archived,
    /// Its last turn ended before the window closed.
    Finished,
    /// It waits on a permission request.
    Approval,
    Question,
    /// It waits on a question with a secret field.
    Secret,
    /// A session server runs its turns and decides about them.
    Served,
    /// The agent kept no session to go back to.
    NoAgentSession,
    /// `LIMIT` recoveries in a row were cut off.
    CrashLoop,
    /// The prompt could not be sent.
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct Entry {
    pub session: String,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct Skipped {
    pub session: String,
    pub title: String,
    pub reason: Skip,
}

/// What the last start did, for the settings page. It lives in memory only.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, specta::Type)]
pub struct Report {
    pub resumed: Vec<Entry>,
    pub skipped: Vec<Skipped>,
}

/// One session whose index record says a turn ran.
pub struct Candidate<'a> {
    /// `resume_on_start` for the session's project.
    pub enabled: bool,
    pub archived: bool,
    pub served: bool,
    pub agent_session: bool,
    /// The session's log as JSON, each `{seq, at, event: {type, ...}}`.
    pub records: &'a [Value],
}

pub fn decide(candidate: &Candidate) -> Result<(), Skip> {
    if candidate.served {
        return Err(Skip::Served);
    }
    if candidate.archived {
        return Err(Skip::Archived);
    }
    if !candidate.enabled {
        return Err(Skip::Disabled);
    }
    let log = Log::of(candidate.records);
    if !log.open {
        return Err(Skip::Finished);
    }
    if let Some((_, waits)) = log.requests.first() {
        return Err(*waits);
    }
    if !candidate.agent_session {
        return Err(Skip::NoAgentSession);
    }
    if log.cut_recoveries() >= LIMIT {
        return Err(Skip::CrashLoop);
    }
    Ok(())
}

#[derive(Clone, Copy)]
struct Turn {
    /// The window sent its prompt, not the user.
    recovery: bool,
    /// Ended as `aborted`, which is how a turn a crash left open is closed, or not ended at all.
    cut: bool,
}

/// The fold of a session's records, as `ade_core::turn::Turn` folds them, with the turns kept.
#[derive(Default)]
struct Log {
    open: bool,
    /// The open turn's requests nobody answered, oldest first.
    requests: Vec<(Value, Skip)>,
    turns: Vec<Turn>,
}

impl Log {
    fn of(records: &[Value]) -> Log {
        let seq = |record: &Value| record["seq"].as_u64().unwrap_or(0);
        let kind = |record: &Value| record["event"]["type"].as_str().unwrap_or_default().to_string();
        // A rewind retires the records from its `from` up to itself; the log keeps them.
        let retired: Vec<(u64, u64)> = records.iter().filter(|record| kind(record) == "rewind").map(|record| (record["event"]["from"].as_u64().unwrap_or(0), seq(record))).collect();
        let mut log = Log::default();
        for record in records.iter().filter(|record| !retired.iter().any(|(from, to)| (*from..*to).contains(&seq(record)))) {
            let event = &record["event"];
            match kind(record).as_str() {
                // The agent replays its conversation next, in place of what the log held.
                "replay" => log = Log::default(),
                "user" => log.turns.push(Turn { recovery: event["text"].as_str() == Some(PROMPT), cut: true }),
                "turn_start" => {
                    log.open = true;
                    log.requests.clear();
                }
                "turn_end" => {
                    log.open = false;
                    if let Some(turn) = log.turns.last_mut() {
                        turn.cut = event["stop_reason"].as_str() == Some("aborted");
                    }
                }
                "permission" => log.requests.push((event["request"].clone(), Skip::Approval)),
                "question" => log.requests.push((event["request"].clone(), if secret(&event["schema"]) { Skip::Secret } else { Skip::Question })),
                "answered" => log.requests.retain(|(request, _)| *request != event["request"]),
                _ => {}
            }
        }
        if !log.open {
            log.requests.clear();
        }
        log
    }

    /// The recoveries at the end of the log that were each cut off, the open one included.
    fn cut_recoveries(&self) -> usize {
        self.turns.iter().rev().take_while(|turn| turn.recovery && turn.cut).count()
    }
}

/// A question's schema marks a secret field with `writeOnly` or the `password` format, at any depth.
fn secret(schema: &Value) -> bool {
    match schema {
        Value::Object(fields) => fields.get("writeOnly") == Some(&Value::Bool(true)) || fields.get("format").and_then(Value::as_str) == Some("password") || fields.values().any(secret),
        Value::Array(items) => items.iter().any(secret),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn log(events: Vec<Value>) -> Vec<Value> {
        events.into_iter().zip(0u64..).map(|(event, seq)| json!({"seq": seq, "at": seq * 10, "event": event})).collect()
    }

    fn user(text: &str) -> Value {
        json!({"type": "user", "text": text, "attachments": []})
    }

    fn start() -> Value {
        json!({"type": "turn_start"})
    }

    fn end(reason: &str) -> Value {
        json!({"type": "turn_end", "stop_reason": reason, "tokens": null})
    }

    fn judged(records: &[Value]) -> Result<(), Skip> {
        decide(&Candidate { enabled: true, archived: false, served: false, agent_session: true, records })
    }

    /// A turn cut off, then `count` recoveries that were each cut off as well, the last still open.
    fn crashed(count: usize) -> Vec<Value> {
        let mut events = vec![user("fix the build"), start(), json!({"type": "agent_text", "text": "On it."})];
        for _ in 0..count {
            events.extend([end("aborted"), user(PROMPT), start()]);
        }
        log(events)
    }

    #[test]
    fn only_a_cut_off_turn_resumes_and_never_one_that_waits_on_a_person() {
        let cut = crashed(0);
        assert_eq!(judged(&cut), Ok(()));
        let with = |enabled, archived, served, agent_session| decide(&Candidate { enabled, archived, served, agent_session, records: &cut });
        assert_eq!(with(false, false, false, true), Err(Skip::Disabled));
        assert_eq!(with(true, true, false, true), Err(Skip::Archived));
        assert_eq!(with(true, false, true, true), Err(Skip::Served), "a session server decides about its own turns");
        assert_eq!(with(true, false, false, false), Err(Skip::NoAgentSession));
        assert_eq!(with(false, true, true, false), Err(Skip::Served));

        // A turn that ended, however it ended, and a session that never ran one.
        for reason in ["end_turn", "cancelled", "error", "aborted"] {
            assert_eq!(judged(&log(vec![user("hi"), start(), end(reason)])), Err(Skip::Finished), "{reason}");
        }
        assert_eq!(judged(&[]), Err(Skip::Finished));
        assert_eq!(judged(&log(vec![user("typed, never sent to a turn")])), Err(Skip::Finished));

        // The agent waits on a person: nothing goes on by itself.
        let permission = json!({"type": "permission", "request": 7, "title": "Run rm -rf build", "options": [], "tool": {}});
        let question = |schema: Value| json!({"type": "question", "request": "q1", "message": "Which one?", "schema": schema});
        let plain = json!({"type": "object", "properties": {"choice": {"type": "string"}}});
        let hidden = json!({"type": "object", "properties": {"login": {"type": "object", "properties": {"token": {"type": "string", "format": "password"}}}}});
        assert_eq!(judged(&log(vec![user("clean"), start(), permission.clone()])), Err(Skip::Approval));
        assert_eq!(judged(&log(vec![user("pick"), start(), question(plain.clone())])), Err(Skip::Question));
        assert_eq!(judged(&log(vec![user("log in"), start(), question(hidden)])), Err(Skip::Secret));
        assert_eq!(judged(&log(vec![user("log in"), start(), question(json!({"properties": {"pin": {"writeOnly": true}}}))])), Err(Skip::Secret));
        // The oldest open request names the wait; an answered one is no wait.
        assert_eq!(judged(&log(vec![user("both"), start(), question(plain.clone()), permission.clone()])), Err(Skip::Question));
        let answered =
            log(vec![user("clean"), start(), permission.clone(), json!({"type": "answered", "request": 7, "answer": {"outcome": "allow"}}), json!({"type": "tool_call", "id": "t", "title": "rm"})]);
        assert_eq!(judged(&answered), Ok(()));
        // A request of an earlier turn went with that turn.
        assert_eq!(judged(&log(vec![user("clean"), start(), permission, end("cancelled"), user("again"), start()])), Ok(()));
    }

    #[test]
    fn three_cut_off_recoveries_in_a_row_trip_the_breaker_until_the_user_writes() {
        for count in 0..LIMIT {
            assert_eq!(judged(&crashed(count)), Ok(()), "{count} cut off recoveries");
        }
        assert_eq!(judged(&crashed(LIMIT)), Err(Skip::CrashLoop));
        assert_eq!(judged(&crashed(LIMIT + 2)), Err(Skip::CrashLoop));

        // The user's own message starts the count again, and so does a recovery that finished its turn.
        let mut written = crashed(LIMIT);
        written.extend(log(vec![end("aborted"), user("try another way"), start()]).into_iter().map(|mut record| {
            record["seq"] = json!(record["seq"].as_u64().unwrap() + 100);
            record
        }));
        assert_eq!(judged(&written), Ok(()));
        let recovered = log(vec![
            user("fix"),
            start(),
            end("aborted"),
            user(PROMPT),
            start(),
            end("aborted"),
            user(PROMPT),
            start(),
            end("end_turn"),
            user(PROMPT),
            start(),
            end("aborted"),
            user(PROMPT),
            start(),
        ]);
        assert_eq!(judged(&recovered), Ok(()), "two in a row since the one that finished");
        // The words of the prompt typed by a person count as a recovery; anything else does not.
        assert_eq!(Log::of(&log(vec![user(&PROMPT.to_lowercase()), start()])).cut_recoveries(), 0);
        assert!(PROMPT.starts_with("Resume working. ") && PROMPT.contains("say so instead of repeating it"));
    }

    #[test]
    fn a_rewound_log_is_judged_by_what_it_still_holds() {
        // Three cut off recoveries, then a rewind to before them: the records stay in the log and count no more.
        let mut records = crashed(LIMIT);
        let first_recovery = records.iter().position(|record| record["event"]["text"] == PROMPT).unwrap() as u64;
        let next = records.len() as u64;
        records.push(json!({"seq": next, "at": 0, "event": {"type": "rewind", "from": first_recovery}}));
        records.push(json!({"seq": next + 1, "at": 0, "event": user("start over")}));
        records.push(json!({"seq": next + 2, "at": 0, "event": start()}));
        assert_eq!(judged(&records), Ok(()));
        // A rewind that retires the open turn's start leaves a turn that ended.
        let mut ended = log(vec![user("one"), start(), end("end_turn"), user("two"), start()]);
        ended.push(json!({"seq": 5, "at": 0, "event": {"type": "rewind", "from": 3}}));
        assert_eq!(judged(&ended), Err(Skip::Finished));
        // A replay replaces what came before it, an open request included.
        let replayed = log(vec![user("clean"), start(), json!({"type": "permission", "request": 1}), json!({"type": "replay"}), user("clean"), start()]);
        assert_eq!(judged(&replayed), Ok(()));
        assert_eq!(judged(&log(vec![user("clean"), start(), json!({"type": "replay"})])), Err(Skip::Finished));
        // Records of another shape are skipped, not fatal.
        assert_eq!(judged(&[json!(null), json!({"event": 7}), json!({"seq": "x", "event": {"type": "turn_start"}})]), Ok(()));
    }
}
