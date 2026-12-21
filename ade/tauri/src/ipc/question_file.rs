//! A question's files travel to the agent that asked it. The renderer never
//! supplies a local path, host name or executable, including for a remote session.

use super::{Agent, Event, SessionState, Sessions, State, Value, json};
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

const CHUNK: usize = 256 * 1024;
const MIB: usize = 1024 * 1024;
const EXPIRED: &str = "This question is no longer open. Check the latest messages.";
const UNAVAILABLE: &str = "This session cannot receive files with an answer. You can still answer without files.";
const BAD_TICKET: &str = "The attachment is no longer available. Attach it again.";

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Image,
    File,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Assignment {
    question: usize,
    ticket: String,
}

#[derive(Deserialize)]
#[serde(tag = "operation", rename_all = "lowercase", deny_unknown_fields)]
pub enum Action {
    Upload {
        name: String,
        kind: Kind,
        #[serde(rename = "mimeType")]
        mime_type: String,
        size: usize,
        offset: usize,
        data: String,
        ticket: Option<String>,
    },
    Remove {
        ticket: String,
    },
    Answer {
        result: Value,
        attachments: Vec<Assignment>,
    },
}

fn schema<'a>(state: &'a SessionState, request: &Value) -> Result<&'a Value, String> {
    let active = state
        .turn
        .requests()
        .iter()
        .find_map(|event| match event {
            Event::Question { request: key, schema, .. } if request == key => Some(schema),
            _ => None,
        })
        .ok_or(EXPIRED)?;
    let offer = &active["_meta"]["agent"]["questionAttachments"];
    if !offer["private"].is_boolean() || !offer["maxTotalBytes"].as_u64().is_some_and(|size| size > 0) {
        return Err(UNAVAILABLE.into());
    }
    Ok(active)
}

fn valid_ticket(ticket: &str) -> bool {
    !ticket.is_empty() && ticket.len() <= 256 && ticket.bytes().all(|c| c.is_ascii_graphic())
}

fn filename(name: &str) -> bool {
    !matches!(name.trim(), "" | "." | "..") && name.len() <= 255 && !name.chars().any(|c| c.is_control() || matches!(c, '/' | '\\' | ':' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
}

fn offered(schema: &Value, ix: usize) -> bool {
    let property = &schema["properties"][format!("q{ix}_typed")];
    property["type"] == "string" && property["writeOnly"] != true && property["format"] != "password"
}

/// Check the request and its schema before sending even the first byte. Only
/// the final answer reserves the pending question, never a partial upload.
fn message(state: &mut SessionState, request: &Value, action: Action) -> Result<Value, String> {
    let schema = schema(state, request)?;
    match action {
        Action::Upload { name, kind, mime_type, size, offset, data, ticket } => {
            if !filename(&name) {
                return Err("Rename this file and attach it again. Its name contains unsupported characters.".into());
            }
            if mime_type.len() > 127 || !mime_type.bytes().all(|byte| byte.is_ascii_graphic()) {
                return Err("This file type is unsupported.".into());
            }
            let limit = if matches!(kind, Kind::Image) || mime_type.starts_with("image/") || ade_core::prompt::image_mime(&name).is_some() { 10 * MIB } else { 50 * MIB };
            if size > limit || offset > size || (offset > 0 && offset == size) || data.len() > CHUNK.div_ceil(3) * 4 {
                return Err("The file is too large or changed while uploading. Attach it again.".into());
            }
            if (offset > 0) != ticket.is_some() || ticket.as_deref().is_some_and(|value| !valid_ticket(value)) {
                return Err(BAD_TICKET.into());
            }
            let length = base64::engine::general_purpose::STANDARD.decode(&data).map_err(|_| "The file data is incomplete.")?.len();
            if length != CHUNK.min(size - offset) {
                return Err("The file changed while uploading. Attach it again.".into());
            }
            let mut command = json!({"method":"question_upload","request":request,"name":name,"kind":kind,"mimeType":mime_type,"size":size,"offset":offset,"data":data});
            if let Some(ticket) = ticket {
                command["ticket"] = Value::String(ticket);
            }
            Ok(command)
        }
        Action::Remove { ticket } => {
            if !valid_ticket(&ticket) {
                return Err(BAD_TICKET.into());
            }
            Ok(json!({"method":"question_remove","request":request,"ticket":ticket}))
        }
        Action::Answer { result, attachments } => {
            let mut tickets = HashSet::new();
            if result["action"] != "accept"
                || !(1..=100).contains(&attachments.len())
                || !attachments.iter().all(|item| offered(schema, item.question) && valid_ticket(&item.ticket) && tickets.insert(&item.ticket))
            {
                return Err("Review the files on each question and submit the answer again.".into());
            }
            state.start_answer(request, &result)?;
            Ok(json!({"method":"question_answer","request":request,"result":result,"attachments":attachments}))
        }
    }
}

#[tauri::command]
pub async fn question_file(sessions: State<'_, Sessions>, id: String, request: String, action: Action) -> Result<Value, String> {
    let live = sessions.live.lock().unwrap().get(&id).cloned().ok_or(EXPIRED)?;
    let adapter = live.agent.lock().unwrap().clone();
    let Some(Agent::Attach(attach)) = adapter.as_deref() else { return Err(UNAVAILABLE.into()) };
    let request = Value::String(request);
    let answering = matches!(action, Action::Answer { .. });
    let control = message(&mut live.state.lock().unwrap(), &request, action)?;
    let received = attach.control(control).await.map_err(|error| ade_core::log::redact(&error));
    if answering {
        if received.as_ref().is_ok_and(|reply| reply["answered"] == true) {
            return Ok(json!({"answered":true}));
        }
        live.state.lock().unwrap().retry(&request);
        received?;
        return Err("The host did not confirm the answer. Check whether the question is still open.".into());
    }
    let reply = received?;
    schema(&live.state.lock().unwrap(), &request)?;
    if reply["removed"] == true {
        return Ok(json!({"removed":true}));
    }
    if reply["ticket"].as_str().is_some_and(valid_ticket) && reply["offset"].is_u64() {
        return Ok(json!({"ticket":reply["ticket"],"offset":reply["offset"]}));
    }
    Err("The host did not confirm the upload. Attach the file again.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ade_core::event::Record;

    fn pending() -> SessionState {
        let schema = json!({
            "_meta":{"agent":{"questionAttachments":{"private":false,"maxTotalBytes":268435456}}},
            "properties":{"q0_typed":{"type":"string"},"q1_typed":{"type":"string","writeOnly":true}}
        });
        let question = Event::Question { request: json!("pick"), message: "Pick one".into(), schema };
        let mut state = SessionState::default();
        let mut records = [Record { seq: 0, at: 0, event: Event::TurnStart }, Record { seq: 1, at: 0, event: question }];
        state.apply(&mut records, true);
        state
    }

    #[test]
    fn chunks_are_scoped_to_the_open_question_and_never_accept_paths_or_arbitrary_commands() {
        let mut state = pending();
        let input = json!({"operation":"upload","name":"pear.txt","kind":"file","mimeType":"text/plain","offset":0,"size":3,"data":"YWJj"});
        let parse = |value: &Value| serde_json::from_value::<Action>(value.clone()).unwrap();
        assert!(message(&mut state, &json!("other"), parse(&input)).is_err());
        assert_eq!(message(&mut state, &json!("pick"), parse(&input)).unwrap()["method"], "question_upload");
        for (key, bad) in [("name", json!("../pear")), ("name", json!("a\\b")), ("name", json!("a\nb")), ("data", json!("AA==")), ("offset", json!(1)), ("size", json!(51 * MIB))] {
            let mut object = input.clone();
            object[key] = bad;
            assert!(message(&mut state, &json!("pick"), parse(&object)).is_err());
        }
        let mut object = input;
        object["path"] = json!("/other");
        assert!(serde_json::from_value::<Action>(object).is_err());
    }

    #[test]
    fn invalid_files_never_reserve_an_answer_and_accepted_files_reserve_it_once() {
        let mut state = pending();
        let key = json!("pick");
        let answer = |question, tickets: Vec<&str>| Action::Answer {
            result: json!({"action":"accept","content":{}}),
            attachments: tickets.into_iter().map(|ticket| Assignment { question, ticket: ticket.into() }).collect(),
        };
        assert!(message(&mut state, &key, answer(1, vec!["x"])).is_err());
        assert!(message(&mut state, &key, answer(2, vec!["x"])).is_err());
        assert!(message(&mut state, &key, answer(0, vec!["x", "x"])).is_err());
        assert!(message(&mut state, &key, answer(0, vec!["x"])).is_ok());
        assert!(message(&mut state, &key, answer(0, vec!["x"])).is_err());
        state.retry(&key);
        assert!(message(&mut state, &key, answer(0, vec!["x"])).is_ok());
    }
}
