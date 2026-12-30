//! A session server's copy. The server holds the conversation, so the fork and the side chat of its session are its
//! own `/clone`: cut back to the chosen reply with its `rewind` and, for a fork, moved to a worktree of its own with
//! its `/worktree`. Nothing of the conversation is written here; the window only keeps which session the copy is of.

use std::sync::Mutex;

use crate::shell::AppHandle;
use ade_core::event::{self, Event, Record};
use ade_core::store::{SessionMeta, Store};
use serde_json::json;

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
            Ok(reply) if reply.cwd.is_some() => worktree = true,
            Ok(reply) => notes.push(format!("The fork works in its source's folder. The session server said: {}", reply.text)),
            Err(error) => notes.push(format!("The fork works in its source's folder: {error}")),
        }
    }
    let meta = store.inner().lock().unwrap().session(&id).ok_or("The copy was closed before it opened. Find it in the server's session list.")?;
    Ok(Branch { id, kind, source: source.id.clone(), title: meta.title, cwd: meta.cwd, worktree, turns, served: true, note: notes.join(" ") })
}
