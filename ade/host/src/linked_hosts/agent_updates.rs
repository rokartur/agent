//! The updates of a linked computer's agent CLIs (ADR 0010): what is installed there, its own choice of automatic
//! updates, and an update started from here. All of it takes the link's right to the settings (`Inbound::settings`),
//! and what starts installers there full access too. That computer picks the packages and the commands itself: a
//! request names an agent and a version, never a program.

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::providers::maintenance::{Row, Weight, weight};

use super::access::Access;
use super::hosts::Hosts;
use super::peer::said;

pub const READ: &str = "agent-updates";
pub const CHANGE: &str = "agent-updates-set";

const MAX_ROWS: usize = 64;
const PAUSE: Duration = Duration::from_millis(if cfg!(test) { 10 } else { 2000 });
/// A computer that misses this many questions in a row while it works is said to be gone.
const MISSES: u32 = 10;
/// An installer there ends within an hour; a few may run one after another.
const LONGEST: Duration = Duration::from_secs(4 * 60 * 60);

/// Why a link of `access` may not make `request` through the route `name`, as a refusal's code and message.
pub fn refused(name: &str, access: Access, request: &Value) -> Option<(&'static str, &'static str)> {
    let Some(weight) = weight(request).filter(|weight| (*weight == Weight::Reads) == (name == READ)) else {
        return Some(("settings_key", "This cannot be asked from another computer."));
    };
    match weight {
        Weight::Reads => None,
        Weight::Any | Weight::Full if !access.operates() => Some(("settings_level", "This link reads only, so it changes no settings.")),
        Weight::Full if access != Access::Full => Some(("settings_level", "Only a link with full access may update that computer's agents or turn automatic updates on.")),
        Weight::Any | Weight::Full => None,
    }
}

/// How far a link of `access` may go, for the other computer's window to offer no more.
pub fn may(access: Access) -> &'static str {
    match access {
        Access::Full => "all",
        access if access.operates() => "some",
        _ => "none",
    }
}

/// What a linked computer answered about its CLIs, for this window.
fn rows(answer: &Value) -> Vec<Row> {
    let mut rows: Vec<Row> = answer["rows"].as_array().into_iter().flatten().take(MAX_ROWS).filter_map(|row| serde_json::from_value(row.clone()).ok()).collect();
    for row in &mut rows {
        let Row { id, name, package, current, source, latest, newer, command, error, .. } = row;
        for text in [id, name, package, current, source, command].into_iter().chain(latest).chain(newer).chain(error) {
            *text = said(text);
        }
    }
    rows
}

/// Passes this window's request to the linked computer `id`. A check or an update runs there for as long as it needs:
/// this asks until it is done, and answers with the rows as `provider_maintenance` does here.
pub fn run(hosts: &Hosts, id: &str, request: &Value) -> Result<Value, String> {
    let mut sent = request.clone();
    sent.as_object_mut().ok_or("Unknown provider maintenance action.")?.remove("host");
    let name = if weight(&sent) == Some(Weight::Reads) { READ } else { CHANGE };
    let told = hosts.call(id, name, sent)?;
    if request["action"] == "rows" {
        return Ok(json!({"busy": told["busy"] == true, "problem": said(told["problem"].as_str().unwrap_or_default()), "rows": rows(&told)}));
    }
    if !matches!(request["action"].as_str(), Some("check" | "update")) {
        return Ok(told);
    }
    let (mut missed, began) = (0, Instant::now());
    loop {
        std::thread::sleep(PAUSE);
        match hosts.call(id, READ, json!({"action": "rows"})) {
            Ok(told) if told["busy"] == true && began.elapsed() > LONGEST => return Err("That computer is still at work. Look again later.".into()),
            Ok(told) if told["busy"] == true => missed = 0,
            Ok(told) => {
                let problem = said(told["problem"].as_str().unwrap_or_default());
                let mut done = rows(&told);
                if request["action"] == "update" {
                    done.retain(|row| request["versions"][row.id.as_str()].is_string());
                }
                return if problem.is_empty() { Ok(json!(done)) } else { Err(problem) };
            }
            Err(error) if missed == MISSES => return Err(error),
            Err(_) => missed += 1,
        }
    }
}
