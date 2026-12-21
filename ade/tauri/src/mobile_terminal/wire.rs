//! What a device sends and is sent: the parameters of each method, read strictly, and the events of a stream. A
//! device names a session, a terminal, a size and what it typed. No method takes a program, a folder or a variable,
//! and a field outside these is a request that does not read.

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::policy::{self, Refusal};

/// The stream of a terminal's output: `/client/v1/x/terminal/<id>/output`.
const ROUTE: &str = "/client/v1/x/terminal/";
const OUTPUT: &str = "/output";

/// `terminal_list`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OfSession {
    /// The session.
    pub id: String,
}

/// `terminal_open`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Open {
    /// The session.
    pub id: String,
    pub cols: u16,
    pub rows: u16,
}

/// `terminal_write`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Typed {
    pub terminal: String,
    pub data: String,
}

/// `terminal_resize`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Resize {
    pub terminal: String,
    pub cols: u16,
    pub rows: u16,
}

/// `terminal_clear` and `terminal_close`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Named {
    pub terminal: String,
}

pub fn read<T: DeserializeOwned>(params: Value) -> Result<T, Refusal> {
    serde_json::from_value(params).map_err(|error| Refusal::Invalid(format!("The parameters do not read: {error}.")))
}

/// A grid within T3 Code's bounds.
pub fn grid(cols: u16, rows: u16) -> Result<(), Refusal> {
    if (1..=policy::MAX_COLS).contains(&cols) && (1..=policy::MAX_ROWS).contains(&rows) {
        return Ok(());
    }
    Err(Refusal::Invalid(format!("A terminal is 1 to {} columns wide and 1 to {} rows high.", policy::MAX_COLS, policy::MAX_ROWS)))
}

/// What is typed at once: something, and no more than `MAX_WRITE_BYTES`.
pub fn typed(data: &str) -> Result<(), Refusal> {
    if data.is_empty() {
        return Err(Refusal::Invalid("Nothing was typed.".into()));
    }
    if data.len() > policy::MAX_WRITE_BYTES {
        return Err(Refusal::Invalid(format!("One write is at most {} bytes. Send what is typed in pieces.", policy::MAX_WRITE_BYTES)));
    }
    Ok(())
}

/// A terminal's id is 32 hex digits, as this computer makes them.
pub fn is_terminal_id(text: &str) -> bool {
    text.len() == 32 && text.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// The terminal a path of the output stream names.
pub fn terminal_of_path(path: &str) -> Option<&str> {
    path.strip_prefix(ROUTE)?.strip_suffix(OUTPUT).filter(|id| is_terminal_id(id))
}

/// The count of output a device says it has seen, from the stream's `after`.
pub fn seen(after: Option<&str>) -> Result<Option<u64>, Refusal> {
    match after {
        None => Ok(None),
        Some(text) if !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit()) => text.parse().map(Some).map_err(|_| unreadable_count()),
        Some(_) => Err(unreadable_count()),
    }
}

fn unreadable_count() -> Refusal {
    Refusal::Invalid("`after` is the count of output this device has seen: a whole number.".into())
}

/// One event of a stream. The data is JSON on one line, so nothing in it ends the event early.
pub fn event(name: &str, data: &Value) -> Vec<u8> {
    format!("event: {name}\ndata: {data}\n\n").into_bytes()
}

/// What a device may count on, sent with the list.
pub fn limits() -> Value {
    json!({
        "terminals": policy::MAX_PER_CLIENT,
        "write_bytes": policy::MAX_WRITE_BYTES,
        "cols": policy::MAX_COLS,
        "rows": policy::MAX_ROWS,
        "kept_bytes": policy::KEPT_BYTES,
        "stream_ms": policy::STREAM_LIFE_MS,
        "idle_ms": policy::IDLE_LIFE_MS,
    })
}
