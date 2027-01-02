//! The results asked of turns as data, as T3 Code's `outputSchema` does: the message of a turn carries a JSON Schema,
//! its agent hands the result in with one tool, and whoever sent the message reads it under the name they gave it.
//!
//! The list is kept in a file: a message may wait in a queue for long, and a turn of a session server runs on while
//! Agent restarts.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use ade_core::json_schema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const FILE: &str = "turn-outputs.json";
/// The oldest that nobody waits to send or run is forgotten past this.
const KEPT: usize = 256;
/// What one line of the tools' socket carries, with room for its escapes.
const MAX_OUTPUT_CHARS: usize = 100_000;
const MAX_WRONG_CHARS: usize = 2000;

pub const SUBMIT: &str = "agent_submit_output";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum State {
    /// Its message is not sent yet.
    Waits,
    Runs,
    /// The turn ended. Without a result a later turn of the session may still hand it in.
    Ended,
    /// The turn was stopped or failed: nothing more comes.
    Over,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Asked {
    client: String,
    key: String,
    session: String,
    schema: Value,
    state: State,
    submitted: bool,
    output: Value,
}

pub struct Outputs {
    path: PathBuf,
    asked: Mutex<Vec<Asked>>,
}

impl Outputs {
    /// How a turn that ran when Agent quit ended is not known here, so its result may still come.
    pub fn open(root: &Path) -> Outputs {
        let path = root.join(FILE);
        let mut asked = ade_core::store::read_json::<Vec<Asked>>(&path).ok().flatten().unwrap_or_default();
        asked.iter_mut().filter(|one| one.state == State::Runs).for_each(|one| one.state = State::Ended);
        Outputs { path, asked: Mutex::new(asked) }
    }

    /// Notes that the message `key` of `client` asks `session` for a result of `schema`.
    pub fn ask(&self, client: &str, key: &str, session: &str, schema: Value) {
        let mut asked = self.asked.lock().unwrap();
        asked.retain(|one| !(one.client == client && one.key == key));
        if asked.len() >= KEPT {
            let oldest = asked.iter().position(|one| !matches!(one.state, State::Waits | State::Runs)).unwrap_or(0);
            asked.remove(oldest);
        }
        asked.push(Asked { client: client.into(), key: key.into(), session: session.into(), schema, state: State::Waits, submitted: false, output: Value::Null });
        self.write(&asked);
    }

    /// The message goes to its agent now: what that agent is told about the result, None when none was asked for.
    pub fn begin(&self, client: &str, key: &str) -> Option<String> {
        let mut asked = self.asked.lock().unwrap();
        let at = asked.iter().position(|one| one.client == client && one.key == key)?;
        let mut one = asked.remove(at);
        one.state = State::Runs;
        let told = instructions(&one.schema);
        asked.push(one);
        self.write(&asked);
        Some(told)
    }

    /// The session did not take the message.
    pub fn back(&self, client: &str, key: &str) {
        self.set(client, key, |one| one.state = State::Waits);
    }

    pub fn ended(&self, client: &str, key: &str, completed: bool) {
        self.set(client, key, |one| {
            one.state = if completed { State::Ended } else { State::Over };
            if one.submitted {
                one.schema = Value::Null;
            }
        });
    }

    fn set(&self, client: &str, key: &str, change: impl FnOnce(&mut Asked)) {
        let mut asked = self.asked.lock().unwrap();
        if let Some(one) = asked.iter_mut().find(|one| one.client == client && one.key == key) {
            change(one);
            self.write(&asked);
        }
    }

    pub fn wanted(&self, client: &str, key: &str) -> bool {
        self.asked.lock().unwrap().iter().any(|one| one.client == client && one.key == key)
    }

    /// Adds to `status` of the message `key` the result it asked for, or whether that may still come.
    pub fn report(&self, client: &str, key: &str, status: &mut Value) {
        let asked = self.asked.lock().unwrap();
        let Some(one) = asked.iter().find(|one| one.client == client && one.key == key) else { return };
        if one.submitted {
            status["output"] = one.output.clone();
        } else {
            status["output_owed"] = json!(one.state != State::Over);
        }
    }

    /// Takes the result the agent of `session` hands in: of the turn that runs, else of its last turn that ended
    /// without one.
    pub fn submit(&self, session: &str, text: &str) -> Result<Value, String> {
        if text.chars().count() > MAX_OUTPUT_CHARS {
            return Err(format!("`json` takes up to {MAX_OUTPUT_CHARS} characters. Submit a shorter result."));
        }
        let output: Value = serde_json::from_str(text).map_err(|error| format!("`json` is not valid JSON text: {error}."))?;
        let mut asked = self.asked.lock().unwrap();
        let of = |state: State| asked.iter().rposition(|one| one.session == session && one.state == state && (state == State::Runs || !one.submitted));
        let at = of(State::Runs).or_else(|| of(State::Ended)).ok_or("This turn was not asked for a result. Reply in your message instead.")?;
        let wrong = json_schema::mismatches(&asked[at].schema, &output);
        if !wrong.is_empty() {
            let wrong: String = wrong.join("\n").chars().take(MAX_WRONG_CHARS).collect();
            return Err(format!("The result does not match the schema. Correct it and submit again.\n{wrong}"));
        }
        let one = &mut asked[at];
        (one.submitted, one.output) = (true, output);
        let run = one.key.clone();
        self.write(&asked);
        Ok(json!({"runId": run}))
    }

    /// Forgets what was asked for where `keep` says no, by client, key and session.
    pub fn retain(&self, keep: impl Fn(&str, &str, &str) -> bool) {
        let mut asked = self.asked.lock().unwrap();
        let before = asked.len();
        asked.retain(|one| keep(&one.client, &one.key, &one.session));
        if asked.len() != before {
            self.write(&asked);
        }
    }

    /// A list that cannot be written still holds until Agent quits.
    fn write(&self, asked: &[Asked]) {
        if let Err(error) = ade_core::store::write_json(&self.path, &json!(asked)) {
            eprintln!("ade: {}", ade_core::log::redact(&error));
        }
    }
}

fn instructions(schema: &Value) -> String {
    [
        "A program reads the result of this turn, not a person.",
        &format!("When the work is done, call the `{SUBMIT}` tool once with `json` set to JSON text matching this JSON Schema:"),
        &schema.to_string(),
        "If you could not finish, still submit, with the fields that say so. A rejected submission names what did not fit: correct it and submit again.",
    ]
    .join("\n")
}

/// The tool an agent hands its turn's result in with. It reads nothing and changes nothing but that result, so a
/// thread in plan mode has it too.
pub fn tool() -> Value {
    json!({
        "name": SUBMIT,
        "title": "Submit the result",
        "description": "Return this turn's result as data, when the message asked for one. `json`: JSON text matching the schema it gave. A rejection says what did not fit; fix it and call again.",
        "inputSchema": {
            "type": "object",
            "additionalProperties": false,
            "properties": {"json": {"type": "string", "maxLength": MAX_OUTPUT_CHARS, "description": "The whole result as JSON text."}},
            "required": ["json"],
        },
        "annotations": {"title": "Submit the result", "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false},
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn schema() -> Value {
        json!({"type": "object", "required": ["status"], "properties": {"status": {"enum": ["done", "blocked"]}}})
    }

    fn status(outputs: &Outputs, key: &str) -> Value {
        let mut status = json!({});
        outputs.report("owner", key, &mut status);
        status
    }

    #[test]
    fn a_result_that_does_not_fit_is_refused_with_why_and_the_next_one_taken() {
        let root = tempfile::tempdir().unwrap();
        let outputs = Outputs::open(root.path());
        assert!(outputs.submit("s1", "{}").unwrap_err().contains("not asked for a result"));
        outputs.ask("owner", "message-1", "s1", schema());
        assert!(outputs.submit("s1", r#"{"status": "done"}"#).is_err(), "its message still waits");
        let told = outputs.begin("owner", "message-1").unwrap();
        assert!(told.contains(SUBMIT) && told.contains(&schema().to_string()), "{told}");
        assert!(outputs.submit("s1", "done").unwrap_err().contains("not valid JSON"));
        let refused = outputs.submit("s1", r#"{"status": "maybe"}"#).unwrap_err();
        assert!(refused.contains(r#"result.status must be one of ["done","blocked"]"#), "{refused}");
        assert_eq!(status(&outputs, "message-1"), json!({"output_owed": true}));
        assert!(outputs.submit("s2", r#"{"status": "done"}"#).is_err(), "another thread has no result to hand in");
        assert_eq!(outputs.submit("s1", r#"{"status": "done"}"#), Ok(json!({"runId": "message-1"})));
        outputs.ended("owner", "message-1", true);
        assert_eq!(status(&outputs, "message-1"), json!({"output": {"status": "done"}}));
        assert!(outputs.submit("s1", r#"{"status": "blocked"}"#).is_err(), "a later turn does not replace it");
        assert_eq!(status(&Outputs::open(root.path()), "message-1"), json!({"output": {"status": "done"}}));
    }

    #[test]
    fn a_turn_that_ended_without_its_result_may_still_give_it_and_a_stopped_one_not() {
        let root = tempfile::tempdir().unwrap();
        let outputs = Outputs::open(root.path());
        for key in ["message-1", "message-2"] {
            outputs.ask("owner", key, "s1", json!({"type": "null"}));
            outputs.begin("owner", key);
        }
        outputs.ended("owner", "message-2", false);
        assert_eq!(status(&outputs, "message-2"), json!({"output_owed": false}));
        // Agent quit during the other turn.
        let outputs = Outputs::open(root.path());
        outputs.submit("s1", "null").unwrap();
        assert_eq!((status(&outputs, "message-1"), status(&outputs, "message-2")), (json!({"output": null}), json!({"output_owed": false})));
        assert!(outputs.submit("s1", "null").is_err());
        outputs.retain(|_, _, session| session != "s1");
        assert!(!std::fs::read_to_string(root.path().join(FILE)).unwrap().contains("message-1"));
    }
}
