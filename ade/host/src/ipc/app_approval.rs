//! What Agent itself asks for in a session, as before it runs a repository's push hooks for a tool, or for a secret the
//! agent needs. The answer comes back here and never reaches the agent.
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::time::{Duration, Instant};

use ade_core::event::{Event, PermissionOption};
use serde_json::{Value, json};

use super::Sessions;
use crate::linked_hosts::secret;

const ALLOW: &str = "allow";
/// Starts the id of each request of Agent's own; no agent's request has it.
const PREFIX: &str = "ade-approval-";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reply {
    Allowed,
    Declined,
    /// The turn ended, or nobody was asked: not an answer.
    Unanswered,
    /// No turn ran when the agent called, so the session has nowhere to show a request.
    Unavailable,
}

/// How a request of Agent's own ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Ended {
    Answered,
    /// The turn or its agent ended first.
    Stopped,
    TimedOut,
}

/// Takes an answer; an error goes back to the window, and the request stays open.
type Take = Box<dyn FnMut(&Value) -> Result<(), String> + Send>;

fn waiting() -> &'static Mutex<HashMap<String, Take>> {
    static WAITING: OnceLock<Mutex<HashMap<String, Take>>> = OnceLock::new();
    WAITING.get_or_init(Mutex::default)
}

/// Whether Agent asked `request` itself, so no agent waits for its answer.
pub(super) fn own(request: &Value) -> bool {
    request.as_str().is_some_and(|id| id.starts_with(PREFIX))
}

/// Hands `answer` to the tool waiting on `request`; None when the agent asked it.
pub(super) fn deliver(request: &Value, answer: &Value) -> Option<Result<(), String>> {
    let id = request.as_str().filter(|id| id.starts_with(PREFIX))?;
    let Some(mut take) = waiting().lock().unwrap().remove(id) else {
        return Some(Err("The agent no longer waits for this answer.".into()));
    };
    let taken = take(answer);
    if taken.is_err() {
        waiting().lock().unwrap().insert(id.into(), take);
    }
    Some(taken)
}

/// Whether session `id` runs without asking, by its own mode and the policy's limit.
pub(crate) fn full_access(sessions: &Sessions, id: &str) -> bool {
    let Some(live) = sessions.live.lock().unwrap().get(id).cloned() else { return false };
    let state = live.state.lock().unwrap();
    let full = |mode: &str| matches!(mode, "full-access" | "bypassPermissions");
    (state.max_mode.is_empty() || full(&state.max_mode)) && state.options.iter().any(|option| option.category == "mode" && full(&option.current))
}

/// Whether session `id` is in a turn, so a request can be shown in it.
pub(crate) fn can_ask(sessions: &Sessions, id: &str) -> bool {
    sessions.live.lock().unwrap().get(id).cloned().is_some_and(|live| live.state.lock().unwrap().turn.open)
}

/// Shows `title` in session `id` and waits for its answer, for as long as the turn that asked runs. There is no
/// "always": each push asks again.
pub(crate) fn ask(sessions: &Sessions, id: &str, title: &str, tool: Value) -> Reply {
    let option = |id: &str, name: &str, kind: &str| PermissionOption { id: id.into(), name: name.into(), kind: kind.into() };
    let options = vec![option(ALLOW, "Allow", "allow_once"), option("decline", "Deny", "reject_once")];
    let allowed = Arc::new(AtomicBool::new(false));
    let chosen = allowed.clone();
    let take = move |answer: &Value| {
        chosen.store(answer["outcome"]["outcome"] == "selected" && answer["outcome"]["optionId"] == ALLOW, Ordering::Release);
        Ok(())
    };
    let event = |request| Event::Permission { request, title: title.into(), options, tool };
    match open(sessions, id, event, Box::new(take), None) {
        Ended::Answered if allowed.load(Ordering::Acquire) => Reply::Allowed,
        Ended::Answered => Reply::Declined,
        _ => Reply::Unanswered,
    }
}

/// Shows the request `event` makes of its id in session `id`, until `take` accepts an answer, the turn that asked ends
/// or `limit` passes.
pub(super) fn open(sessions: &Sessions, id: &str, event: impl FnOnce(Value) -> Event, mut take: Take, limit: Option<Duration>) -> Ended {
    let Some(live) = sessions.live.lock().unwrap().get(id).cloned() else { return Ended::Stopped };
    let Ok(ticket) = secret::id() else { return Ended::Stopped };
    let request = format!("{PREFIX}{ticket}");
    if !live.state.lock().unwrap().turn.open {
        return Ended::Stopped;
    }
    let agent = live.agent.lock().unwrap().clone();
    let (sender, reply) = mpsc::channel();
    let take: Take = Box::new(move |answer| {
        // Stop closes what is open as cancelled; the person did not say no.
        let stopped = answer["action"] == "cancel" || answer["outcome"]["outcome"] == "cancelled";
        if !stopped {
            take(answer)?;
        }
        _ = sender.send(if stopped { Ended::Stopped } else { Ended::Answered });
        Ok(())
    });
    waiting().lock().unwrap().insert(request.clone(), take);
    // Taken out here, no answer can come any more; one that is being taken now still counts.
    let close = || waiting().lock().unwrap().remove(&request).is_some();
    if live.events.send_blocking(event(json!(request))).is_err() {
        close();
        return Ended::Stopped;
    }
    let deadline = limit.map(|limit| Instant::now() + limit);
    let mut shown = false;
    loop {
        match reply.recv_timeout(Duration::from_millis(250)) {
            Ok(ended) => return ended,
            Err(mpsc::RecvTimeoutError::Disconnected) => return Ended::Stopped,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        // A turn that ended takes its requests along, and an agent that died left nobody to do the work for.
        let same = match (&agent, &*live.agent.lock().unwrap()) {
            (Some(was), Some(now)) => Arc::ptr_eq(was, now),
            (None, None) => true,
            _ => false,
        };
        let state = live.state.lock().unwrap();
        let open = state.turn.requests().iter().any(|event| matches!(event, Event::Permission { request: id, .. } | Event::Question { request: id, .. } if *id == request));
        shown |= open;
        let stopped = !same || !state.turn.open || (shown && !open) || live.events.is_closed();
        drop(state);
        if stopped && close() {
            return Ended::Stopped;
        }
        if deadline.is_some_and(|deadline| Instant::now() >= deadline) && close() {
            let _ = live.events.send_blocking(Event::Answered { request: json!(request), answer: json!({"action": "cancel"}) });
            return Ended::TimedOut;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_is_taken_once_and_one_that_fails_leaves_the_request_open() {
        let (sender, taken) = mpsc::channel();
        let take: Take = Box::new(move |answer| if answer == "bad" { Err("Try again.".into()) } else { sender.send(answer.clone()).map_err(|error| error.to_string()) });
        let id = format!("{PREFIX}test");
        waiting().lock().unwrap().insert(id.clone(), take);
        assert_eq!(deliver(&json!(id), &json!("bad")), Some(Err("Try again.".into())));
        assert_eq!(deliver(&json!(id), &json!("good")), Some(Ok(())));
        assert_eq!(taken.try_iter().collect::<Vec<_>>(), [json!("good")]);
        assert!(deliver(&json!(id), &json!("late")).unwrap().is_err(), "a late answer never reaches the agent");
        for own in [json!(7), json!("approval")] {
            assert_eq!(deliver(&own, &json!("good")), None, "the agent's own request");
        }
    }
}
