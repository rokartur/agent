//! TypeScript workflow requests are evaluated by the agent's own program, with no
//! project path, provider command, environment or terminal supplied by a script.
use super::model::{Choice, Question, Run};
use super::workflows;
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::process::Stdio;
use std::time::{Duration, Instant};

fn evaluate(request: Value) -> Result<Value, String> {
    let source = serde_json::to_vec(&request).map_err(|e| e.to_string())?;
    if source.len() > 4 << 20 {
        return Err("The workflow request exceeds 4 MiB.".into());
    }
    let program = ade_core::agents::find_program(ade_core::agents::built_in::NAME, &ade_core::agents::path())
        .filter(|file| file.is_absolute())
        .ok_or("This build has no agent of its own, so TypeScript workflows require the Agent CLI on your PATH.")?;
    let mut command = ade_core::agents::attach::isolated(program.to_str().ok_or("The Agent CLI path must be valid Unicode.")?);
    command.arg("--workflow-evaluate").env_clear().current_dir(program.parent().ok_or("Invalid CLI path.")?).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    if let Some(root) = std::env::var_os("SystemRoot") {
        command.env("SystemRoot", root);
    }
    let mut child = command.spawn().map_err(|e| e.to_string())?;
    let mut input = child.stdin.take().unwrap();
    let output = child.stdout.take().unwrap();
    let error = child.stderr.take().unwrap();
    // Drain both streams concurrently so large replies cannot block the timeout.
    let send = std::thread::spawn(move || input.write_all(&source));
    let out = std::thread::spawn(move || std::io::read_to_string(output.take((1 << 20) + 2)));
    let err = std::thread::spawn(move || std::io::read_to_string(error.take(8192)));
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if start.elapsed() < Duration::from_secs(5) => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("The workflow did not respond within five seconds.".into());
            }
        }
    };
    let read = |handle: std::thread::JoinHandle<std::io::Result<String>>| handle.join().map_err(|_| "Cannot read the workflow response.".to_string())?.map_err(|e| e.to_string());
    if status.code() == Some(2) {
        return Err("Update the Agent CLI to run TypeScript workflows.".into());
    }
    if !status.success() {
        return Err(ade_core::log::redact(read(err)?.trim()));
    }
    send.join().map_err(|_| "Could not send the workflow.")?.map_err(|e| e.to_string())?;
    let result = read(out)?;
    if result.len() > (1 << 20) + 1 {
        return Err("The workflow checkpoint exceeds 1 MiB.".into());
    }
    serde_json::from_str(&result).map_err(|_| "Update the Agent CLI to run TypeScript workflows.".to_string())
}

pub fn inspect(source: &str) -> Result<Vec<(String, super::model::Trigger)>, String> {
    let state = evaluate(json!({"source":source,"inspect":true}))?;
    state["workflow"].as_str().ok_or("No default workflow export.")?;
    triggers(&state["triggers"])
}

fn triggers(list: &Value) -> Result<Vec<(String, super::model::Trigger)>, String> {
    use super::model::Trigger;
    let items = list.as_array().ok_or("Expected a list of workflow triggers.")?;
    if items.len() > 32 {
        return Err("Use at most 32 triggers in one workflow.".into());
    }
    let mut result = vec![];
    for item in items {
        let (label, trigger) = match item["type"].as_str() {
            Some("every") => {
                let interval = item["interval"].as_str().ok_or("Use an interval like 10 minutes.")?;
                let mut words = interval.split_whitespace();
                let count = words.next().and_then(|v| v.parse::<u64>().ok()).ok_or("Use a positive whole number for the interval.")?;
                let unit = match words.next() {
                    Some("minute" | "minutes") => 60_000,
                    Some("hour" | "hours") => 3_600_000,
                    Some("day" | "days") => 86_400_000,
                    _ => return Err("Use minutes, hours or days for this interval.".into()),
                };
                if words.next().is_some() {
                    return Err("Expected one interval.".into());
                }
                let every_ms = count.checked_mul(unit).ok_or("The interval is too large.")?;
                (format!("Every {interval}"), Trigger::Interval { every_ms })
            }
            Some("daily") => {
                let time = item["time"].as_str().ok_or("Expected a local time like 09:00.")?;
                let weekdays = serde_json::from_value(item["weekdays"].clone()).map_err(|e| e.to_string())?;
                (format!("Daily {time}"), Trigger::FixedTime { time_of_day: time.into(), weekdays })
            }
            Some("issues" | "pullRequests") => {
                let pull_requests = item["type"] == "pullRequests";
                let project = item["project"].as_str().ok_or("Select a tracked project.")?.to_owned();
                let query = item["query"].as_str().ok_or("Use a text query.")?.to_owned();
                let labels = serde_json::from_value(item["labels"].clone()).map_err(|e| e.to_string())?;
                let kind = if pull_requests { "New pull requests" } else { "New issues" };
                (format!("{kind} · {project}"), Trigger::Opened { project, pull_requests, labels, query })
            }
            Some("webhook") => {
                let name = item["name"].as_str().filter(|name| !name.trim().is_empty()).ok_or("Name each webhook.")?;
                (
                    format!("Webhook {name}"),
                    Trigger::Webhook { replay_key: Some("{{headers.x-github-delivery}}".into()), signature: None, coalesce_key: None, coalesce_window_seconds: None, filters: vec![] },
                )
            }
            _ => return Err("Unknown workflow trigger.".into()),
        };
        super::schedule::validate(&trigger)?;
        result.push((label, trigger));
    }
    Ok(result)
}

pub fn advance(dir: &std::path::Path, run: &Run, file: &str, store: &std::collections::BTreeMap<String, Value>) -> Result<Value, String> {
    let script = workflows::read(dir, file)?;
    if run.task.starts_with("wf-") && !run.task.starts_with(&format!("wf-{}-", script.definition.hash)) {
        return Err("The workflow changed. Review it and enable its triggers again.".into());
    }
    if let Some(previous) = &run.checkpoint
        && previous["hash"] != script.definition.hash
    {
        return Err("The workflow script changed. Restore the original version before resuming this run.".into());
    }
    let payload: Value = serde_json::from_str(&run.prompt).unwrap_or_else(|_| json!(run.prompt));
    let mut result = evaluate(json!({
        "runId": run.id,
        "project": run.project,
        "opened": run.cause == super::model::Cause::Opened,
        "scheduled": run.cause == super::model::Cause::Schedule,
        "store": store,
        "cancelled": run.checkpoint.as_ref().map(|state| &state["cancelled"]),
        "tries": run.checkpoint.as_ref().map(|state| &state["retry"]["tries"]),
        "source": script.text,
        "payload": payload,
        "history": run.checkpoint.as_ref().map(|state| &state["history"])
    }))?;
    if !result["history"].is_object() {
        return Err("The CLI did not return valid workflow checkpoints.".into());
    }
    result["hash"] = json!(script.definition.hash);
    if let Some(reason) = run.checkpoint.as_ref().map(|state| &state["cancelled"]).filter(|reason| reason.is_string()) {
        result["cancelled"] = reason.clone();
    }
    Ok(result)
}

pub fn asking(run: &Run) -> bool {
    run.checkpoint.as_ref().is_some_and(|state| state["question"].is_object() || state["wait"].is_object())
}

pub fn question(state: &Value, now: u64) -> Result<Question, String> {
    let ask = &state["question"];
    let mut choices = Vec::new();
    for choice in ask["choices"].as_array().ok_or("Expected a list of choices.")? {
        let value = choice.as_str().or_else(|| choice["value"].as_str()).filter(|value| !value.trim().is_empty()).ok_or("Each choice needs a value.")?;
        if choices.iter().any(|other: &Choice| other.value == value) {
            return Err("Choice values must be unique.".into());
        }
        choices.push(Choice { value: value.into(), description: choice["description"].as_str().unwrap_or_default().into(), require_reason: choice["requireReason"].as_bool().unwrap_or(false) });
    }
    if choices.is_empty() {
        return Err("The question has no choices.".into());
    }
    let links = serde_json::from_value(ask.get("links").cloned().unwrap_or(json!([]))).map_err(|e| e.to_string())?;
    Ok(Question {
        id: state["name"].as_str().ok_or("A question needs a name.")?.into(),
        title: ask["title"].as_str().ok_or("A question needs a title.")?.into(),
        choices,
        links,
        kind: ask["kind"].as_str().map(String::from),
        field: Some("choice".into()),
        reason_field: Some("reason".into()),
        asked_at: now,
        expires_at: ask["timeoutMs"].as_u64().map(|ms| now.saturating_add(ms)),
        kind_label: ask["kindLabel"].as_str().map(String::from),
        answered_at: None,
        answer: None,
        reason: None,
    })
}

/// What a wait gets when its time is up.
pub fn timed_out() -> Value {
    json!({"@expired": true})
}

/// When the wait, the sleep, the poll or the agent of `next` is over. Asked again under one name, it keeps its end.
pub fn until(previous: Option<&Value>, next: &Value, now: u64) -> Option<u64> {
    let ms = ["wait", "poll"].iter().find_map(|kind| next[kind]["timeoutMs"].as_u64())?;
    previous.filter(|state| state["name"] == next["name"]).and_then(|state| state["until"].as_u64()).or(Some(now.saturating_add(ms)))
}

/// The workflow store with a step's writes, unless it grows too large.
pub fn stored(store: &std::collections::BTreeMap<String, Value>, writes: &Value) -> Result<std::collections::BTreeMap<String, Value>, String> {
    let mut store = store.clone();
    for (key, entry) in writes.as_object().into_iter().flatten() {
        match entry.get("value") {
            Some(value) => _ = store.insert(key.clone(), value.clone()),
            None => _ = store.remove(key),
        }
    }
    if json!(store).to_string().len() > 50 * 1024 {
        return Err("The workflow store exceeds 50 KiB.".into());
    }
    Ok(store)
}

/// The run this one waits for, started by its `invoke`.
pub fn child(run: &Run) -> Option<&str> {
    run.checkpoint.as_ref().filter(|_| run.status == super::model::RunStatus::Waiting)?["wait"]["child"].as_str()
}

/// How a run ended, as `invoke` gives it to the workflow that started it. None while it goes on.
pub fn outcome(run: Option<&Run>) -> Option<Value> {
    use super::model::RunStatus;
    let Some(run) = run else { return Some(json!({"outcome": "cancelled", "reason": "The run is gone."})) };
    if !run.status.ended() {
        return None;
    }
    let state = run.checkpoint.as_ref().unwrap_or(&Value::Null);
    let reason = run.reason.as_ref().or(run.error.as_ref());
    Some(match run.status {
        RunStatus::Succeeded => json!({"outcome": "completed", "value": state["result"]}),
        RunStatus::Skipped => json!({"outcome": "skipped", "reason": reason}),
        _ if state["stopped"].is_string() => json!({"outcome": "stopped", "reason": reason}),
        _ => json!({"outcome": "cancelled", "reason": reason}),
    })
}

/// Whether a pull request got where its workflow waits for, from `pull_request_read`. A merge or a close ends any wait.
pub fn settled(poll: &Value, pr: &Value) -> Option<Value> {
    let checks = &pr["checks"];
    let some = |list: &Value| list.as_array().is_some_and(|list| !list.is_empty()) || list.as_u64().is_some_and(|count| count > 0);
    let standing = match () {
        () if some(&checks["pending"]) => "pending",
        () if some(&checks["failed"]) => "failing",
        () if some(&checks["passed"]) => "passing",
        () => "none",
    };
    let there = pr["state"] != "open" || poll["until"] == "checks" && standing != "pending";
    there.then(|| json!({"state": pr["state"], "checks": standing, "mergeability": pr["mergeability"], "url": pr["url"]}))
}

pub fn complete(run: &mut Run, value: Value) {
    if let Some(state) = &mut run.checkpoint
        && let Some(step) = state["name"].as_str().map(String::from)
    {
        state["history"][step] = value;
        state["wait"] = Value::Null;
        state["question"] = Value::Null;
        state["agent"] = Value::Null;
        run.status = super::model::RunStatus::Queued;
        run.started_at = None;
        run.attempts = 0;
        run.retry_at = None;
    }
}

/// A question, a wait, a sleep or an agent whose time is up.
pub fn expired(run: &Run, now: u64) -> bool {
    deadline(run).is_some_and(|at| at <= now)
}

/// The channel of a wait that is addressed by its run and name.
pub fn own_channel(run: &str, wait: &str) -> String {
    format!("@run:{run}:{wait}")
}

/// Whether `run` waits for `signal` now.
pub fn hears(run: &Run, signal: &super::store::Signal) -> bool {
    let Some(state) = run.checkpoint.as_ref().filter(|state| run.status == super::model::RunStatus::Waiting && state["wait"].is_object()) else { return false };
    if state["wait"]["sleep"] == true || state["wait"]["child"].is_string() {
        return false;
    }
    let named = state["name"].as_str().is_some_and(|name| own_channel(&run.id, name) == signal.channel);
    named && signal.workflow.is_empty() || run.workflow.as_deref() == Some(&signal.workflow) && state["wait"]["channel"] == signal.channel.as_str()
}

/// How the workflow ended itself, if it did.
pub fn ended(state: &Value) -> Option<super::model::RunStatus> {
    use super::model::RunStatus;
    // A cancelled run keeps its reason in every state, also while its cleanup goes on.
    let busy = ["call", "failure", "retry"].iter().any(|kind| !state[kind].is_null());
    match () {
        () if busy => None,
        () if state["done"] == true => Some(RunStatus::Succeeded),
        () if state["skipped"].is_string() => Some(RunStatus::Skipped),
        () if state["stopped"].is_string() || state["cancelled"].is_string() => Some(RunStatus::Cancelled),
        () => None,
    }
}

/// Has a cancelled run do its `onEnd` before it ends. False when it has none, or was cancelled in it already.
pub fn clean_up(run: &mut Run, reason: &str) -> bool {
    let Some(state) = run.checkpoint.as_mut().filter(|state| state["onEnd"] == true && !state["cancelled"].is_string()) else { return false };
    state["cancelled"] = json!(reason);
    for left in ["wait", "question", "agent", "call", "poll", "invoke", "retry", "until"] {
        state[left] = Value::Null;
    }
    (run.status, run.started_at, run.attempts, run.error, run.question) = (super::model::RunStatus::Queued, None, 0, None, None);
    true
}

/// The waits before a failed run is tried again: the workflow's own `resumeAfter`, or the engine's.
pub fn retries(run: &Run) -> Vec<u64> {
    let own = run.checkpoint.as_ref().and_then(|state| state["resumeAfter"].as_array());
    own.map_or_else(|| super::engine::RETRY_MS.to_vec(), |waits| waits.iter().filter_map(Value::as_u64).collect())
}

/// The runs `filter` of `T3.runs` asks for, newest first.
pub fn listed(runs: &[Run], filter: &Value) -> Value {
    let field = |key: &str| filter[key].as_str();
    let mut newest = runs.iter().rev().filter(|run| run.workflow.is_some());
    if let Some(before) = field("before") {
        newest.by_ref().find(|run| run.id == before);
    }
    let workflow = field("workflow").map(|name| workflows::file_name(name).unwrap_or_default());
    let matching = newest.filter(|run| workflow.is_none() || run.workflow == workflow).map(|run| (run, super::workflow_cli::summary(run))).filter(|(run, row)| {
        field("status").is_none_or(|status| row["status"] == status)
            && field("keyPrefix").is_none_or(|prefix| run.key.as_ref().is_some_and(|key| key.starts_with(prefix)))
            && super::workflow_cli::about(row, field("tag"), field("subject"))
    });
    json!(matching.take(filter["limit"].as_u64().unwrap_or(100).clamp(1, 500) as usize).map(|(_, row)| row).collect::<Vec<_>>())
}

/// When what the workflow waits for ends by itself.
pub fn deadline(run: &Run) -> Option<u64> {
    use super::model::RunStatus;
    if let Some(state) = &run.checkpoint
        && (run.status == RunStatus::Waiting && state["wait"].is_object() || matches!(run.status, RunStatus::Running | RunStatus::Waiting) && state["agent"].is_object())
    {
        return state["until"].as_u64();
    }
    run.question.as_ref().filter(|asked| run.status == super::model::RunStatus::Waiting && asked.answered_at.is_none() && asking(run)).and_then(|asked| asked.expires_at)
}

/// Whether the run has its places: one under its workflow's limit, and one in each pool its last checkpoint is inside.
/// It keeps them between its steps and while it waits to retry one. A paused run gives them up and, once resumed, is
/// `away` until it gets them back.
pub fn holds(run: &Run) -> bool {
    !run.status.ended() && run.status != super::model::RunStatus::Paused && run.checkpoint.as_ref().is_some_and(|state| state["away"] != true)
}

/// Whether the run may go on to `state`. It takes only the places it does not have yet.
pub fn available(runs: &[Run], run: &str, state: &Value) -> bool {
    let holding = || runs.iter().filter(|other| holds(other));
    let own = holding().find(|other| other.id == run);
    let workflow = runs.iter().find(|other| other.id == run).and_then(|run| run.workflow.as_ref());
    if own.is_none()
        && let Some(cap) = state["concurrency"].as_u64()
        && holding().filter(|other| other.workflow.as_ref() == workflow).count() as u64 >= cap
    {
        return false;
    }
    let place = |run: &Run, pool: &str| run.checkpoint.as_ref().and_then(|held| held["pools"][pool].as_u64());
    state["pools"].as_object().is_none_or(|pools| {
        pools.iter().filter(|(pool, _)| own.is_none_or(|run| place(run, pool).is_none())).all(|(pool, limit)| {
            // The smallest limit inside holds for all, so nobody joins a lock.
            let inside: Vec<u64> = holding().filter_map(|other| place(other, pool)).collect();
            limit.as_u64().is_some_and(|limit| (inside.len() as u64) < inside.iter().copied().fold(limit, u64::min))
        })
    })
}

/// Has the run wait for a place on the way to `state`, without the pools it has left by then.
pub fn queue(run: &mut Run, state: &Value) {
    (run.retry_at, run.error) = (None, None);
    if let Some(held) = run.checkpoint.as_mut().and_then(|held| held["pools"].as_object_mut()) {
        held.retain(|pool, _| !state["pools"][pool].is_null());
    }
}
