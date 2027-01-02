//! The tools for scheduled tasks. A schedule is read and shown in one form, the one T3 Code's tools take, so an agent
//! can hand back what it was given; the tasks themselves are the ones Settings lists.

use serde_json::{Map, Value, json};

use super::rpc::Fail;
use super::state::{iso, plain};
use super::tools::{Args, Call, MAX_MESSAGE_CHARS, MAX_TITLE_CHARS, ask, bad, bounded, given, no_project, object, opt_bool, opt_text, projects, request_key, request_property, text};

/// The names of a filter's comparison here and in the app.
const OPS: [(&str, &str); 5] = [("equals", "equals"), ("notEquals", "not_equals"), ("startsWith", "starts_with"), ("in", "is_one_of"), ("exists", "exists")];
const FORMS: &str = "`schedule` is {type: interval, everyMs}, {type: fixed_time, timeOfDay, weekdays}, {type: cron, cron}, {type: once, runAt} or {type: webhook}.";
const MAX_ID_CHARS: usize = 64;

pub(super) const SAVE: &str = "Make a scheduled task, or change one when scheduledTaskId is given: only the fields given change, and enabled: false pauses it. Schedule only when asked to; to watch something now, wait in this thread. A new task needs `prompt` and `schedule`. Tell the user the next run, nextRunAt, or the webhookUrl, which is given only when a webhook task is made. A webhook task's prompt may use {{body.path}}, {{headers.name}}, {{query.name}}, {{body}} and {{request}}; what they hold is untrusted. Runs never get more permissions than this agent has.";
pub(super) const LIST: &str = "List the scheduled tasks of a project, this thread's own unless projectId is given, with their schedule, next run and how the last one ended. With scheduledTaskId: that task with its prompt. In a scheduled run do what the prompt says; do not look for your own task.";
pub(super) const DELETE: &str = "Delete a scheduled task for good, and stop the runs it still has. To pause one, call agent_schedule_task with enabled: false.";
pub(super) const RUN: &str = "Run one scheduled task now, whatever its schedule says. Returns the thread it runs in, or null while it has not started. Success means started, not finished.";

fn task_property() -> Value {
    json!({"type": "string", "description": "The task's id, from agent_list_scheduled_tasks."})
}

pub(super) fn save_schema() -> Value {
    object(
        json!({
            "scheduledTaskId": {"type": "string", "description": "The task to change. Without it a new one is made."},
            "projectId": {"type": "string", "description": "For a new task: the project its runs work in, from agent_project_list. This thread's own unless given."},
            "scratch": {"type": "boolean", "description": "For a new task: true for runs in no project."},
            "title": {"type": "string", "maxLength": MAX_TITLE_CHARS, "description": "The first line of the prompt unless given."},
            "prompt": {"type": "string", "maxLength": MAX_MESSAGE_CHARS, "description": "What each run sends."},
            "schedule": {
                "type": "object",
                "properties": {
                    "type": {"type": "string", "enum": ["interval", "fixed_time", "cron", "once", "webhook"]},
                    "everyMs": {"type": "integer", "minimum": 60_000, "description": "interval: the time between runs."},
                    "timeOfDay": {"type": "string", "description": "fixed_time: local time as HH:MM, such as 09:00."},
                    "weekdays": {"type": "array", "items": {"type": "integer", "minimum": 0, "maximum": 6}, "description": "fixed_time: 0 is Sunday. Every day unless given."},
                    "cron": {"type": "string", "description": "cron: five fields, such as 0 9 * * 1-5."},
                    "timeZone": {"type": "string", "description": "fixed_time and cron: an IANA zone. This computer's unless given."},
                    "runAt": {"type": "string", "description": "once: an ISO date and time with an offset."},
                    "signature": {
                        "type": ["object", "null"],
                        "properties": {
                            "header": {"type": "string", "description": "The header with the signature, such as x-hub-signature-256."},
                            "encoding": {"type": "string", "enum": ["hex", "base64"]},
                            "prefix": {"type": "string", "description": "Text before the digest, such as sha256=."},
                            "secretFile": {"type": "string", "description": "The file request_secret answered with. Never write the secret itself here. The stored one unless given."},
                        },
                        "description": "webhook: an HMAC-SHA256 check of the body. Omitted keeps the stored one, null removes it.",
                    },
                    "dedupe": {
                        "type": ["object", "null"],
                        "properties": {"replayKey": {"type": "string"}, "coalesceKey": {"type": "string"}, "coalesceWindowSeconds": {"type": "integer", "minimum": 10, "maximum": 3600}},
                        "description": "webhook: key templates such as {{body.id}}. The window is 120 seconds unless given. Omitted keeps the stored ones.",
                    },
                    "filters": {
                        "type": ["array", "null"],
                        "maxItems": 16,
                        "items": {
                            "type": "object",
                            "properties": {"path": {"type": "string", "description": "headers.x-event or body.action."}, "op": {"type": "string", "enum": ["equals", "notEquals", "startsWith", "in", "exists"]}, "value": {"description": "Text; a list of texts for in; none for exists."}},
                            "required": ["path", "op"],
                        },
                        "description": "webhook: all must match. Omitted keeps the stored ones, [] removes them.",
                    },
                },
                "required": ["type"],
                "description": "When it runs.",
            },
            "enabled": {"type": "boolean", "description": "false pauses the task, true resumes it. A new one is on unless given."},
            "bindToCurrentThread": {"type": "boolean", "description": "true: runs go to this thread. false: each run starts a new thread. For a new task true in this thread's own project; a change keeps it."},
            "freshSession": {"type": "boolean", "description": "true: runs share one thread, each in a fresh session."},
            "sendMode": {"type": "string", "enum": ["queue", "auto"], "description": "While the thread works, queue waits for its turn to end; auto steers the turn."},
            "clientRequestId": request_property(),
        }),
        &[],
    )
}

pub(super) fn list_schema() -> Value {
    object(
        json!({
            "projectId": {"type": "string", "description": "Only the tasks of this project. This thread's own unless given; all of them outside a thread."},
            "scheduledTaskId": {"type": "string", "description": "Only this task, with its prompt."},
        }),
        &[],
    )
}

pub(super) fn one_schema() -> Value {
    object(json!({"scheduledTaskId": task_property()}), &["scheduledTaskId"])
}

pub(super) fn run_schema() -> Value {
    object(json!({"taskId": task_property()}), &["taskId"])
}

/// A call of the task methods, which names a task where the others name a thread.
fn ask_task(call: &Call, method: &str, params: Value) -> Result<Value, Fail> {
    ask(call, method, params).map_err(|fail| match fail {
        Fail::Tool { code: "thread_not_found", .. } => Fail::tool("task_not_found", "This computer has no scheduled task with that id. agent_list_scheduled_tasks names the ones it has."),
        other => other,
    })
}

fn task_id<'a>(arguments: &'a Args, key: &str) -> Result<Option<&'a str>, Fail> {
    match opt_text(arguments, key)? {
        Some(id) if id.is_empty() || id.len() > MAX_ID_CHARS || !id.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_') => {
            Err(bad(format!("`{key}` is a scheduled task's id, from agent_list_scheduled_tasks.")))
        }
        id => Ok(id),
    }
}

/// Refuses a field of `named` the app would not read.
fn only(fields: &Map<String, Value>, named: &str, known: &[&str]) -> Result<(), Fail> {
    match fields.keys().find(|key| !known.contains(&key.as_str())) {
        Some(key) => Err(bad(format!("{named} takes no `{}`.", plain(key, 40)))),
        None => Ok(()),
    }
}

/// A part of a webhook schedule: none when it was left out, and null when it is to be removed.
fn part<'a>(schedule: &'a Map<String, Value>, key: &str) -> Result<Option<Option<&'a Map<String, Value>>>, Fail> {
    match schedule.get(key) {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(Value::Object(fields)) => Ok(Some(Some(fields))),
        Some(_) => Err(bad(format!("`{key}` is an object, or null to remove it."))),
    }
}

/// What a schedule sets: the app's trigger, its time zone and the file of a signature's secret.
#[derive(Debug, PartialEq)]
struct Schedule {
    trigger: Value,
    zone: Option<String>,
    secret_file: Option<String>,
}

fn filter_of(filter: &Value) -> Result<Value, Fail> {
    let wrong = || bad("A filter is {path, op, value}: `op` is equals, notEquals, startsWith, in or exists; `value` is text, a list of texts for in, and left out for exists.");
    let fields = filter.as_object().ok_or_else(wrong)?;
    only(fields, "A filter", &["path", "op", "value"])?;
    let (path, op) = (text(fields, "path")?, text(fields, "op")?);
    let (_, name) = OPS.iter().find(|(shown, _)| *shown == op).ok_or_else(wrong)?;
    let values = match (op, given(fields, "value")) {
        ("exists", None) => json!([]),
        ("in", Some(Value::Array(values))) if values.iter().all(Value::is_string) => json!(values),
        ("equals" | "notEquals" | "startsWith", Some(Value::String(value))) => json!([value]),
        _ => return Err(wrong()),
    };
    Ok(json!({"path": path, "op": name, "values": values}))
}

/// The schedule asked for, as the app takes it. `stored`: the trigger the task has, which what a webhook schedule leaves
/// out is taken from.
fn schedule_of(asked: &Value, stored: &Value) -> Result<Schedule, Fail> {
    let parsed;
    let asked = match asked {
        // Some clients send an object argument as text.
        Value::String(text) => {
            parsed = serde_json::from_str::<Value>(text).map_err(|_| bad(FORMS))?;
            &parsed
        }
        other => other,
    };
    let fields = asked.as_object().ok_or_else(|| bad(FORMS))?;
    let missing = |key: &str| bad(format!("This schedule needs `{key}`. {FORMS}"));
    let zone = || Ok::<_, Fail>(opt_text(fields, "timeZone")?.map(str::to_string));
    let plain = |trigger: Value, zone: Option<String>| Ok(Schedule { trigger, zone, secret_file: None });
    let named = "This schedule";
    match text(fields, "type")? {
        "interval" => {
            only(fields, named, &["type", "everyMs"])?;
            let every = given(fields, "everyMs").ok_or_else(|| missing("everyMs"))?.as_u64().ok_or_else(|| bad("`everyMs` is a whole number of milliseconds, 60000 or more."))?;
            plain(json!({"type": "interval", "every_ms": every}), None)
        }
        "fixed_time" => {
            only(fields, named, &["type", "timeOfDay", "weekdays", "timeZone"])?;
            let time = opt_text(fields, "timeOfDay")?.ok_or_else(|| missing("timeOfDay"))?;
            let days = given(fields, "weekdays").cloned().unwrap_or_else(|| json!([]));
            if !days.as_array().is_some_and(|days| days.len() <= 7 && days.iter().all(|day| day.as_u64().is_some_and(|day| day <= 6))) {
                return Err(bad("`weekdays` lists days from 0 for Sunday to 6 for Saturday."));
            }
            plain(json!({"type": "fixed_time", "time_of_day": time, "weekdays": days}), zone()?)
        }
        "cron" => {
            only(fields, named, &["type", "cron", "timeZone"])?;
            plain(json!({"type": "cron", "cron": opt_text(fields, "cron")?.ok_or_else(|| missing("cron"))?}), zone()?)
        }
        "once" => {
            only(fields, named, &["type", "runAt"])?;
            let at = opt_text(fields, "runAt")?.ok_or_else(|| missing("runAt"))?.trim().parse::<jiff::Timestamp>().ok().and_then(|at| u64::try_from(at.as_millisecond()).ok());
            plain(json!({"type": "once", "run_at": at.ok_or_else(|| bad("`runAt` is an ISO date and time with an offset, such as 2027-01-31T09:00:00+01:00."))?}), None)
        }
        "webhook" => {
            only(fields, named, &["type", "signature", "dedupe", "filters"])?;
            let stored = if stored["type"] == "webhook" { stored.clone() } else { json!({}) };
            let mut secret_file = None;
            let signature = match part(fields, "signature")? {
                None => stored["signature"].clone(),
                Some(None) => Value::Null,
                Some(Some(signature)) => {
                    only(signature, "`signature`", &["header", "encoding", "prefix", "secretFile"])?;
                    let encoding = opt_text(signature, "encoding")?.unwrap_or("hex");
                    if !matches!(encoding, "hex" | "base64") {
                        return Err(bad("`encoding` is hex or base64."));
                    }
                    secret_file = opt_text(signature, "secretFile")?.map(str::to_string);
                    if secret_file.is_none() && stored["signature"].is_null() {
                        return Err(bad(
                            "A new signature needs `secretFile`: ask for the secret with request_secret and give the file it answers with. Without request_secret the user types it in Settings → Scheduled tasks.",
                        ));
                    }
                    json!({"header": text(signature, "header")?, "encoding": encoding, "prefix": opt_text(signature, "prefix")?.unwrap_or_default()})
                }
            };
            let (replay, coalesce, window) = match part(fields, "dedupe")? {
                None => (stored["replay_key"].clone(), stored["coalesce_key"].clone(), stored["coalesce_window_seconds"].clone()),
                Some(None) => Default::default(),
                Some(Some(dedupe)) => {
                    only(dedupe, "`dedupe`", &["replayKey", "coalesceKey", "coalesceWindowSeconds"])?;
                    let window = given(dedupe, "coalesceWindowSeconds")
                        .map(|window| window.as_u64().filter(|window| (10..=3600).contains(window)).ok_or_else(|| bad("`coalesceWindowSeconds` is 10 to 3600.")))
                        .transpose()?;
                    (json!(opt_text(dedupe, "replayKey")?), json!(opt_text(dedupe, "coalesceKey")?), json!(window))
                }
            };
            let filters = match fields.get("filters") {
                None => stored["filters"].as_array().cloned().unwrap_or_default(),
                Some(Value::Null) => Vec::new(),
                Some(Value::Array(filters)) => filters.iter().map(filter_of).collect::<Result<_, _>>()?,
                Some(_) => return Err(bad("`filters` is a list.")),
            };
            let trigger = json!({"type": "webhook", "signature": signature, "replay_key": replay, "coalesce_key": coalesce, "coalesce_window_seconds": window, "filters": filters});
            Ok(Schedule { trigger, zone: None, secret_file })
        }
        _ => Err(bad(FORMS)),
    }
}

/// A task's trigger in the form a schedule is given in.
fn shown_schedule(task: &Value) -> Value {
    let trigger = &task["trigger"];
    let mut shown = match trigger["type"].as_str().unwrap_or_default() {
        "interval" => json!({"type": "interval", "everyMs": trigger["every_ms"]}),
        "fixed_time" => json!({"type": "fixed_time", "timeOfDay": trigger["time_of_day"], "weekdays": trigger["weekdays"]}),
        "cron" => json!({"type": "cron", "cron": trigger["cron"]}),
        "once" => json!({"type": "once", "runAt": trigger["run_at"].as_u64().map(iso)}),
        "opened" | "pull_request" | "thread" => trigger.clone(),
        _ => {
            let filters = trigger["filters"].as_array().into_iter().flatten().map(|filter| {
                let op = OPS.iter().find(|(_, name)| filter["op"] == *name).map(|(shown, _)| *shown).unwrap_or_default();
                match op {
                    "exists" => json!({"path": filter["path"], "op": op}),
                    "in" => json!({"path": filter["path"], "op": op, "value": filter["values"]}),
                    _ => json!({"path": filter["path"], "op": op, "value": filter["values"][0]}),
                }
            });
            let mut shown = json!({"type": "webhook", "signature": trigger["signature"], "filters": filters.collect::<Vec<_>>()});
            let dedupe: Map<String, Value> = [("replayKey", "replay_key"), ("coalesceKey", "coalesce_key"), ("coalesceWindowSeconds", "coalesce_window_seconds")]
                .into_iter()
                .filter(|(_, name)| !trigger[*name].is_null())
                .map(|(key, name)| (key.to_string(), trigger[name].clone()))
                .collect();
            if !dedupe.is_empty() {
                shown["dedupe"] = Value::Object(dedupe);
            }
            shown
        }
    };
    if matches!(trigger["type"].as_str(), Some("fixed_time" | "cron")) && task["time_zone"].as_str().is_some_and(|zone| !zone.is_empty()) {
        shown["timeZone"] = task["time_zone"].clone();
    }
    shown
}

fn time(ms: &Value) -> Value {
    json!(ms.as_u64().map(iso))
}

pub(crate) fn shown(task: &Value, whole: bool) -> Value {
    let queued = task["last_status"] == "queued";
    let mut shown = json!({
        "scheduledTaskId": task["id"],
        "title": task["title"],
        "enabled": task["enabled"],
        "projectId": task["project"].as_str().filter(|project| !project.is_empty()),
        "boundThreadId": task["thread"],
        "freshSession": task["thread_mode"] == "fresh_session",
        "sendMode": task["send_mode"],
        "schedule": shown_schedule(task),
        "nextRunAt": time(&task["next_run_at"]),
        "lastRunStatus": if queued { json!("running") } else { task["last_status"].clone() },
        "lastRunQueued": queued,
    });
    if whole {
        shown["prompt"] = task["prompt"].clone();
    }
    if task["trigger"]["type"] == "webhook" {
        shown["webhookSignature"] = json!(if task["has_secret"] == true { "set" } else { "none" });
    }
    if let Some(blocked) = task["blocked"].as_str() {
        shown["blocked"] = json!(blocked);
    }
    shown
}

pub(super) fn save(call: &Call, arguments: &Args) -> Result<Value, Fail> {
    let task = task_id(arguments, "scheduledTaskId")?;
    let (project, scratch) = (opt_text(arguments, "projectId")?, opt_bool(arguments, "scratch")? == Some(true));
    let prompt = bounded(arguments, "prompt", MAX_MESSAGE_CHARS)?;
    let title = bounded(arguments, "title", MAX_TITLE_CHARS)?.map(|title| title.split_whitespace().collect::<Vec<_>>().join(" "));
    let send = opt_text(arguments, "sendMode")?;
    if send.is_some_and(|send| !matches!(send, "queue" | "auto")) {
        return Err(bad("`sendMode` is queue or auto."));
    }
    let asked = given(arguments, "schedule");
    match (task, project, scratch) {
        (Some(_), Some(_), _) | (Some(_), _, true) => return Err(bad("A task stays in its project. Delete it and make one there instead.")),
        (_, Some(_), true) => return Err(bad("Give `projectId` or `scratch`, not both.")),
        (None, ..) if prompt.is_none() || asked.is_none() => return Err(bad("A new scheduled task needs `prompt` and `schedule`.")),
        _ => {}
    }
    if let Some(project) = project
        && !projects(call)?.iter().any(|known| known["projectId"] == json!(project))
    {
        return Err(no_project());
    }
    let stored = match task.filter(|_| asked.is_some()) {
        Some(task) => ask_task(call, "tasks", json!({"task": task}))?[0]["trigger"].clone(),
        None => Value::Null,
    };
    let mut wanted = json!({
        "task": task,
        "title": title,
        "prompt": prompt,
        "project": if scratch { Some("") } else { project },
        "bind": opt_bool(arguments, "bindToCurrentThread")?,
        "fresh": opt_bool(arguments, "freshSession")?,
        "send_mode": send,
        "enabled": opt_bool(arguments, "enabled")?,
    });
    if let Some(asked) = asked {
        let schedule = schedule_of(asked, &stored)?;
        (wanted["trigger"], wanted["time_zone"], wanted["secret_file"]) = (schedule.trigger, json!(schedule.zone), json!(schedule.secret_file));
    }
    if task.is_none() && given(arguments, "clientRequestId").is_some() {
        wanted["key"] = json!(request_key(call, arguments, &["schedule"])?);
    }
    let saved = ask_task(call, "task_save", wanted)?;
    let mut answer = shown(&saved["task"], true);
    if let Some(url) = saved["url"].as_str() {
        answer["webhookUrl"] = json!(url);
    }
    Ok(answer)
}

pub(super) fn list(call: &Call, arguments: &Args) -> Result<Value, Fail> {
    let task = task_id(arguments, "scheduledTaskId")?;
    let listed = ask_task(call, "tasks", json!({"task": task, "project": opt_text(arguments, "projectId")?}))?;
    let tasks: Vec<Value> = listed.as_array().into_iter().flatten().map(|one| shown(one, task.is_some())).collect();
    Ok(json!({"tasks": tasks}))
}

pub(super) fn delete(call: &Call, arguments: &Args) -> Result<Value, Fail> {
    let task = task_id(arguments, "scheduledTaskId")?;
    ask_task(call, "task_delete", json!({"task": task}))?;
    Ok(json!({"scheduledTaskId": task, "deleted": true}))
}

pub(super) fn run(call: &Call, arguments: &Args) -> Result<Value, Fail> {
    let task = task_id(arguments, "taskId")?;
    let started = ask_task(call, "task_run", json!({"task": task}))?;
    let (run, after) = (&started["run"], &started["task"]);
    Ok(json!({
        "taskId": task,
        "threadId": run["session"],
        "lastRunStatus": match run["status"].as_str().unwrap_or_default() {
            "succeeded" | "quiet" => "succeeded",
            "failed" | "cancelled" | "skipped" => "failed",
            _ => "running",
        },
        "lastRunQueued": run["status"] == "queued",
        "lastRunError": run["error"],
        "runCount": after["run_count"],
        "nextRunAt": time(&after["next_run_at"]),
    }))
}
