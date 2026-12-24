//! A session server's copy. The server holds the conversation, so the fork and the side chat of its session are its
//! own `/clone`: cut back to the chosen reply with its `rewind` and, for a fork, moved to a worktree of its own with
//! its `/worktree`. Nothing of the conversation is written here; the window only keeps which session the copy is of.

use std::path::Path;
use std::sync::Mutex;

use ade_core::agents;
use ade_core::event::{self, Event, Record};
use ade_core::store::{SessionMeta, Store};
use ade_core::workspace::pull_request;
use serde_json::json;
use tauri::{AppHandle, Manager};

use super::copy::{self, ORIGIN};
use super::{Branch, BranchKind};
use crate::ipc::{SessionReply, Sessions, control};

pub(super) const PLAN: &str = "The session server copies the conversation and moves the fork to a worktree of its own, on the computer it runs on.";
/// The choice that copies and leaves the session and its clients where they are. A private session's `/clone` offers
/// "Continue in a private copy" instead, which moves every client and ends the original: never confirmed here.
const COPIES: &str = "Clone conversation";

/// The command that confirms a copy, from the server's answer to `/clone`.
pub(super) fn confirmation(reply: &SessionReply) -> Result<String, String> {
    let copies = |command: &str| command.strip_prefix("/clone confirm ").is_some_and(|ticket| ticket.parse::<u64>().is_ok());
    match reply.choices.iter().find(|choice| choice.label == COPIES && copies(&choice.command)) {
        Some(choice) => Ok(choice.command.clone()),
        None if reply.text.is_empty() => Err("The session server did not offer a copy. The conversation is unchanged.".into()),
        None => Err(format!("The session server did not offer a copy. The conversation is unchanged. It said: {}", reply.text)),
    }
}

/// What to undo in the server's copy so that it ends at the chosen reply: the prompt to rewind to, counted from
/// zero, with its text. None when the copy keeps the whole conversation. `records` are the session's as the server
/// sent them to this window.
pub(super) fn cut(records: &[Record], turns: u32, expected: Option<&str>) -> Result<Option<(usize, String)>, String> {
    if turns == u32::MAX {
        return Ok(None);
    }
    if turns == 0 {
        return Err(super::NOT_STARTED_FORK.into());
    }
    copy::check_position(&copy::copy(records.to_vec(), turns), turns, expected)?;
    let mut prompts = event::retire(records.to_vec()).into_iter().filter_map(|record| match record.event {
        Event::User { text, .. } => Some(text),
        _ => None,
    });
    Ok(prompts.nth(turns as usize).map(|text| (turns as usize, text)))
}

/// Marks the window's session for the server's copy as what it is.
fn mark(store: &mut Store, id: &str, source: &SessionMeta, kind: BranchKind, draft: &str, turns: u32) -> Result<(), String> {
    let mut meta = store.session(id).ok_or("The copy was closed before it opened. Find it in the server's session list.")?;
    meta.forked_from = source.id.clone();
    meta.side = kind == BranchKind::Side;
    if meta.side {
        meta.title = copy::SIDE_TITLE.into();
    }
    // A copy in its source's folder stays in its source's project.
    if meta.cwd == source.cwd {
        meta.project = source.project().to_owned();
    }
    meta.draft = draft.into();
    meta.extra.insert(ORIGIN.into(), super::origin_value(0, turns, draft));
    store.save_session(meta)
}

/// Copies the server's session `source` and opens the copy in the window: a side chat as it is, a fork cut at `cut`
/// and in a worktree of its own. `prompts` is how many prompts the source shows here. Once the server made the
/// copy, a later step that fails is told in the note rather than undone: the copy is the user's to keep or delete.
pub(super) async fn branch(app: &AppHandle, source: &SessionMeta, kind: BranchKind, cut: Option<(usize, String)>, draft: String, prompts: u32) -> Result<Branch, String> {
    let offered = control(app, &source.id, json!({"method": "command", "text": "/clone"})).await?;
    let confirm = confirmation(&offered)?;
    let made = control(app, &source.id, json!({"method": "command", "text": confirm})).await?;
    let session = made.session.ok_or("The session server did not name the copy. Find it in the server's session list.")?;
    let store = app.state::<Mutex<Store>>();
    // Not the server's fresh start of its source: the copy is marked below as what it is.
    let id = crate::cli_sessions::open_cli_session(app.state::<Mutex<Store>>(), app.state::<Sessions>(), made.host.clone(), session, None).await?;
    let mut turns = cut.as_ref().map_or(prompts, |(nth, _)| *nth as u32);
    let mut notes = Vec::new();
    if let Some((nth, expected)) = cut
        && let Err(error) = control(app, &id, json!({"method": "rewind", "nth": nth, "files": false, "expected": expected})).await
    {
        turns = prompts;
        notes.push(format!("The fork holds the whole conversation, not only the part up to the reply: {error}"));
    }
    mark(&mut store.inner().lock().unwrap(), &id, source, kind, &draft, turns)?;
    let mut worktree = false;
    if kind == BranchKind::Fork {
        match control(app, &id, json!({"method": "command", "text": format!("/worktree fork-{id}")})).await {
            Ok(SessionReply { cwd: Some(cwd), .. }) => {
                worktree = true;
                // A server that has run since before the update leaves the mark to the window.
                if agents::attach::host(&source.command).is_none()
                    && pull_request::of(Path::new(&source.cwd)).is_some()
                    && let Err(error) = pull_request::mark(Path::new(&cwd))
                {
                    notes.push(format!("Do not send to the fork: it holds a pull request, and its worktree could not be protected. {error}"));
                }
            }
            Ok(reply) => notes.push(format!("The fork works in its source's folder. The session server said: {}", reply.text)),
            Err(error) => notes.push(format!("The fork works in its source's folder: {error}")),
        }
    }
    let meta = store.inner().lock().unwrap().session(&id).ok_or("The copy was closed before it opened. Find it in the server's session list.")?;
    Ok(Branch { id, kind, source: source.id.clone(), title: meta.title, cwd: meta.cwd, worktree, turns, served: true, note: notes.join(" ") })
}

#[cfg(test)]
mod tests {
    use super::super::copy::tests::{records, two_turns, user};
    use super::*;
    use crate::ipc::SessionChoice;

    fn reply(text: &str, choices: &[(&str, &str)]) -> SessionReply {
        SessionReply {
            text: text.into(),
            choices: choices.iter().map(|(label, command)| SessionChoice { label: (*label).into(), command: (*command).into(), remove: None }).collect(),
            ..SessionReply::default()
        }
    }

    #[test]
    fn served_copy_confirms_only_the_choice_that_leaves_the_session_where_it_is() {
        let copy =
            reply("Copy this conversation and its published pages to another thread? The current session and its attached clients will stay here.", &[("Clone conversation", "/clone confirm 42")]);
        assert_eq!(confirmation(&copy), Ok("/clone confirm 42".into()));
        // An unsaved session's `/clone` moves every client and ends the original.
        let private = reply("Continue this unsaved conversation under a new ID?", &[("Continue in a private copy", "/clone confirm 7"), ("Cancel", "/clone cancel 7")]);
        assert!(confirmation(&private).unwrap_err().contains("did not offer a copy"));
        // Neither another command under the label nor a ticket that is not one.
        for choices in [[("Clone conversation", "/clear confirm 42")], [("Clone conversation", "/clone confirm 42 --force")], [("Clone conversation", "/clone confirm")]] {
            assert!(confirmation(&reply("", &choices)).is_err());
        }
        assert_eq!(confirmation(&reply("", &[])), Err("The session server did not offer a copy. The conversation is unchanged.".into()));
    }

    #[test]
    fn served_cut_rewinds_the_copy_to_the_prompt_after_the_reply() {
        let log = two_turns();
        assert_eq!(cut(&log, 1, Some("first")), Ok(Some((1, "second".into()))));
        // The last reply and the whole conversation keep everything.
        assert_eq!(cut(&log, 2, Some("second")), Ok(None));
        assert_eq!(cut(&log, u32::MAX, None), Ok(None));
        assert_eq!(cut(&log, 1, Some("second")), Err(copy::CHANGED.into()));
        assert_eq!(cut(&log, 0, None), Err(super::super::NOT_STARTED_FORK.into()));
        // The conversation has not reached the window: the page cannot have chosen a reply in it.
        assert_eq!(cut(&[], 1, Some("first")), Err(copy::CHANGED.into()));
        // A prompt a rewind retired is neither counted nor rewound to.
        let mut rewound = log.clone();
        rewound.push(Record { seq: 10, at: 0, event: Event::Rewind { from: 6 } });
        rewound.extend(records(vec![user("again")]).into_iter().map(|record| Record { seq: 11, ..record }));
        assert_eq!(cut(&rewound, 1, Some("first")), Ok(Some((1, "again".into()))));
    }

    #[test]
    fn served_copy_is_marked_in_the_window_without_a_transcript() {
        let home = tempfile::tempdir().unwrap();
        let mut store = Store::open(home.path()).unwrap();
        let source = SessionMeta { id: "s".into(), cwd: "/repo/app".into(), project: "/repo".into(), command: vec!["agent".into(), "serve".into()], title: "Source".into(), ..SessionMeta::default() };
        let copied = SessionMeta { id: "copy".into(), cwd: "/repo/app".into(), command: source.command.clone(), agent_session: "server-2".into(), title: "Source".into(), ..SessionMeta::default() };
        store.save_session(source.clone()).unwrap();
        store.save_session(copied).unwrap();
        mark(&mut store, "copy", &source, BranchKind::Side, "> quote\n\n", 2).unwrap();
        let side = store.session("copy").unwrap();
        assert_eq!((side.forked_from.as_str(), side.side, side.title.as_str(), side.project.as_str(), side.draft.as_str()), ("s", true, "Side chat", "/repo", "> quote\n\n"));
        assert_eq!(copy::origin(&side.extra), Some(copy::Origin { records: 0, turns: 2, draft: "> quote\n\n".into() }));
        // The server's session stays the one to resume, and no log is written for it here.
        assert_eq!(side.agent_session, "server-2");
        assert!(!store.session_log("copy").exists());
        assert!(mark(&mut store, "gone", &source, BranchKind::Fork, "", 1).is_err());
    }
}
