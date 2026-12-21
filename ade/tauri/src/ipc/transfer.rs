//! The CLI owns confirmation and the transfer. The window can request only the
//! documented destinations and cannot add fields to a previously approved move.
use ade_core::event::{MoveDestination, ThreadTransfer};
use ade_core::store::SessionMeta;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Debug, Default, Deserialize, Serialize, specta::Type)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct HandoffOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scratch: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub add_project: Option<bool>,
}

pub(crate) fn stored(meta: &SessionMeta) -> Option<ThreadTransfer> {
    if meta.private {
        return None;
    }
    meta.extra.get("thread_transfer").map(ThreadTransfer::from_status).filter(ThreadTransfer::active)
}

fn project_path(path: &str) -> bool {
    let drive = path.as_bytes().first().is_some_and(u8::is_ascii_alphabetic) && matches!(path.as_bytes().get(1..3), Some(b":/" | b":\\"));
    path.len() <= 4096
        && (drive || (path.starts_with('/') && !path.starts_with("//")))
        && !path.contains(char::is_control)
        && !path.split(['/', '\\']).any(|segment| matches!(segment, "." | ".."))
        && ade_core::log::redact(path) == path
}

pub(super) fn command(text: &str, options: Option<HandoffOptions>) -> Result<Value, String> {
    const BAD: &str = "Choose a destination and review the move again.";
    if text.contains(char::is_control) {
        return Err(BAD.into());
    }
    // Keep the marker even for the list and the single-use confirmation. An
    // older CLI must never interpret this transaction as a legacy copy.
    let options = options.unwrap_or_default();
    let empty = options.scratch.is_none() && options.project.is_none() && options.add_project.is_none();
    let parts: Vec<_> = text.split_whitespace().collect();
    match parts.as_slice() {
        ["/move", "confirm" | "cancel", ticket] if empty && ticket.parse::<u64>().is_ok() => {}
        ["/move"] | ["/move", "normal"] if empty => {}
        ["/move", name] if !matches!(*name, "normal" | "auto" | "local" | "confirm" | "cancel") && MoveDestination::valid_host(name) => {
            if options.scratch == Some(true) && (options.project.is_some() || options.add_project == Some(true))
                || options.project.as_deref().is_some_and(|path| !project_path(path))
                || options.add_project == Some(true) && options.project.is_none()
            {
                return Err(BAD.into());
            }
        }
        _ => return Err(BAD.into()),
    }
    Ok(json!({"method":"command", "text":text, "handoff":options}))
}

/// A source cannot direct the window to an arbitrary program, path or session
/// through an unrelated command's response. The actual open rediscovers the id on that host.
pub(super) fn check_receipt(reply: &Value, moving: bool) -> Result<(), String> {
    const INVALID: &str = "The destination was not confirmed. Refresh the original thread before opening the destination.";
    if reply["moved"] == true {
        if !moving || !serde_json::from_value::<MoveDestination>(reply.clone()).is_ok_and(|target| target.valid()) {
            return Err(INVALID.into());
        }
    } else if (moving && reply["session"].is_string()) || reply["host"].is_string() {
        return Err(INVALID.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn handoff_marks_every_stage_including_the_host_list_and_the_confirmation() {
        for text in ["/move", "/move studio", "/move confirm 7", "/move cancel 7", "/move normal"] {
            for options in [None, Some(HandoffOptions::default())] {
                assert_eq!(command(text, options).unwrap(), json!({"method":"command","text":text,"handoff":{}}), "{text}");
            }
        }
        assert!(command("/move", Some(HandoffOptions { scratch: Some(true), ..Default::default() })).is_err());
    }

    #[test]
    fn only_a_destination_may_change_the_scope_of_a_move() {
        let options = || Some(HandoffOptions { project: Some("/work/my repo".into()), add_project: Some(true), ..Default::default() });
        let request = command("/move studio", options()).unwrap();
        assert_eq!(request["handoff"], json!({"project":"/work/my repo","addProject":true}));
        assert!(command("/move confirm 7", None).is_ok());
        assert!(command("/move cancel 7", None).is_ok());
        assert!(command("/move normal", None).is_ok());
        for text in ["/move confirm 7", "/move cancel 7", "/move normal", "/move --help", "/move here\n/stop", "/move a/b", "/exit"] {
            assert!(command(text, options()).is_err());
        }
        for options in [json!({"scratch":true,"project":"/x"}), json!({"addProject":true}), json!({"project":"relative"}), json!({"project":"/root/../dir"})] {
            assert!(command("/move studio", serde_json::from_value(options).unwrap()).is_err());
        }
        assert!(serde_json::from_value::<HandoffOptions>(json!({"ticket":1})).is_err());
    }

    #[test]
    fn only_the_confirmed_reply_can_open_a_destination() {
        let mut reply = json!({"moved":true,"host":"box","session":"123-abc","project":"/work","cwd":"/work","scratch":false});
        assert!(check_receipt(&reply, true).is_ok());
        assert!(check_receipt(&reply, false).is_err());
        reply["session"] = json!("../another");
        assert!(check_receipt(&reply, true).is_err());
        assert!(check_receipt(&json!({"text":"Confirm","choices":[]}), true).is_ok());
        assert!(check_receipt(&json!({"session":"fork"}), false).is_ok());
        assert!(check_receipt(&json!({"session":"fork"}), true).is_err());
    }
}
