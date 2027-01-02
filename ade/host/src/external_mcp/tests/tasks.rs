//! The scheduled task tools and the groups of agent_thread_organize: what an agent sends and what it reads back.

use super::*;

/// A webhook task as the app answers it.
fn hook() -> Value {
    json!({
        "id": "task-1", "title": "On push", "prompt": "Look at {{body}}", "enabled": true, "project": "/projects/web", "thread": null, "thread_mode": "new_thread", "send_mode": "queue",
        "trigger": {
            "type": "webhook", "signature": {"header": "x-hub-signature-256", "encoding": "hex", "prefix": "sha256="}, "replay_key": "{{body.id}}", "coalesce_key": null, "coalesce_window_seconds": null,
            "filters": [{"path": "body.action", "op": "is_one_of", "values": ["opened", "closed"]}],
        },
        "time_zone": "", "next_run_at": null, "last_status": "never", "blocked": null, "has_secret": true, "run_count": 0,
    })
}

fn daily() -> Value {
    json!({
        "id": "task-2", "title": "Check the build", "prompt": "Check the build", "enabled": true, "project": "", "thread": "open", "thread_mode": "continue", "send_mode": "queue",
        "trigger": {"type": "fixed_time", "time_of_day": "09:00", "weekdays": []}, "time_zone": "Europe/Warsaw", "next_run_at": NOW, "last_status": "queued", "blocked": null, "has_secret": false, "run_count": 3,
    })
}

fn canned(bench: &Bench, method: &str, mut answer: impl FnMut(&Value) -> Value + Send + 'static) {
    bench.fake.world.lock().unwrap().canned.insert(method.into(), Box::new(move |params| Ok(Reply::Json(answer(params)))));
}

fn tasks<'a>(bench: &'a Bench, token: &'a str) -> impl Fn(&str, Value) -> Value + 'a {
    move |name: &str, arguments: Value| bench.rpc(token, "tools/call", json!({"name": name, "arguments": arguments}))["result"].clone()
}

fn last(bench: &Bench, method: &str) -> Value {
    bench.fake.calls().into_iter().rfind(|(name, _)| name == method).unwrap_or_else(|| panic!("{method} was not called")).1
}

#[test]
fn a_daily_task_is_made_and_the_agent_reads_its_next_run() {
    let bench = bench();
    canned(&bench, "task_save", |_| json!({"task": daily(), "url": null}));
    let token = bench.fake.paired(OPERATE);
    let call = tasks(&bench, &token);
    let schedule = json!({"type": "fixed_time", "timeOfDay": "09:00", "timeZone": "Europe/Warsaw"});
    // T3 Code's name for the tool, and the schedule as text, as some clients send an object.
    let made = call("schedule_task", json!({"prompt": "Check the build", "schedule": schedule.to_string(), "clientRequestId": "r1"}));
    assert_eq!(made["isError"], false, "{made}");
    let answer = &made["structuredContent"];
    assert_eq!((&answer["scheduledTaskId"], &answer["nextRunAt"], &answer["boundThreadId"]), (&json!("task-2"), &json!("2027-01-15T08:00:00.000Z"), &json!("open")));
    assert_eq!(answer["schedule"], json!({"type": "fixed_time", "timeOfDay": "09:00", "weekdays": [], "timeZone": "Europe/Warsaw"}));
    assert_eq!((&answer["lastRunStatus"], &answer["lastRunQueued"]), (&json!("running"), &json!(true)));
    let sent = last(&bench, "task_save");
    assert_eq!((&sent["trigger"], &sent["time_zone"]), (&json!({"type": "fixed_time", "time_of_day": "09:00", "weekdays": []}), &json!("Europe/Warsaw")));
    assert!(sent["key"].as_str().unwrap().starts_with("mcp-") && sent["enabled"].is_null());
}

#[test]
fn an_edit_sends_only_what_changes_and_keeps_the_webhook_parts_left_out() {
    let bench = bench();
    canned(&bench, "tasks", |_| json!([hook()]));
    canned(&bench, "task_save", |_| json!({"task": hook(), "url": null}));
    let token = bench.fake.paired(OPERATE);
    let call = tasks(&bench, &token);
    let paused = call("agent_schedule_task", json!({"scheduledTaskId": "task-1", "enabled": false}));
    assert_eq!((&paused["isError"], &paused["structuredContent"]["webhookSignature"]), (&json!(false), &json!("set")));
    assert!(paused["structuredContent"].get("webhookUrl").is_none());
    let sent = last(&bench, "task_save");
    assert_eq!((&sent["enabled"], &sent["prompt"], sent.get("trigger"), sent.get("key")), (&json!(false), &Value::Null, None, None));

    // What a list shows can be sent back, and a part left out is the stored one.
    let listed = call("agent_list_scheduled_tasks", json!({}))["structuredContent"]["tasks"][0].clone();
    assert!(listed.get("prompt").is_none(), "only the one task asked for comes with its prompt");
    for schedule in [listed["schedule"].clone(), json!({"type": "webhook"})] {
        let saved = call("agent_schedule_task", json!({"scheduledTaskId": "task-1", "schedule": schedule}));
        assert_eq!(saved["isError"], false, "{saved}");
        assert_eq!(last(&bench, "task_save")["trigger"], hook()["trigger"]);
    }
    call("agent_schedule_task", json!({"scheduledTaskId": "task-1", "schedule": {"type": "webhook", "signature": null, "dedupe": null, "filters": []}}));
    let cleared = last(&bench, "task_save")["trigger"].clone();
    assert!(cleared["signature"].is_null() && cleared["replay_key"].is_null() && cleared["filters"] == json!([]));
}

#[test]
fn a_schedule_that_does_not_read_is_refused_before_the_app_hears_of_it() {
    let bench = bench();
    let token = bench.fake.paired(OPERATE);
    let call = tasks(&bench, &token);
    for schedule in [
        json!("every day"),
        json!({"type": "daily"}),
        json!({"type": "interval"}),
        json!({"type": "interval", "everyMs": 60_000, "jitter": 1}),
        json!({"type": "fixed_time", "timeOfDay": "09:00", "weekdays": [7]}),
        json!({"type": "once", "runAt": "2027-02-30T09:00:00Z"}),
        json!({"type": "once", "runAt": "2027-02-20T09:00:00"}),
        json!({"type": "webhook", "filters": [{"path": "body.a", "op": "exists", "value": "x"}]}),
        json!({"type": "webhook", "signature": {"header": "x-signature"}}),
        json!({"type": "webhook", "signature": {"header": "x-signature", "secret": "hunter2"}}),
    ] {
        let refused = call("agent_schedule_task", json!({"prompt": "Look", "schedule": schedule}));
        assert_eq!((&refused["isError"], &refused["structuredContent"]["code"]), (&json!(true), &json!("invalid_request")), "{schedule}");
        assert!(!refused.to_string().contains("hunter2"));
    }
    for arguments in [json!({"prompt": "Look"}), json!({"scheduledTaskId": "../x", "enabled": true}), json!({"scheduledTaskId": "task-1", "projectId": "/projects/web"})] {
        assert_eq!(call("agent_schedule_task", arguments.clone())["isError"], true, "{arguments}");
    }
    assert!(bench.fake.calls().iter().all(|(method, _)| method != "task_save"));
    let when = call("agent_schedule_task", json!({"prompt": "Look", "schedule": {"type": "once", "runAt": "2027-01-15T10:00+01:00"}}));
    assert_eq!(last(&bench, "task_save")["trigger"], json!({"type": "once", "run_at": NOW + 3_600_000}), "{when}");
}

#[test]
fn a_reader_lists_tasks_and_changes_none() {
    let bench = bench();
    canned(&bench, "tasks", |_| json!([daily()]));
    canned(&bench, "task_delete", |_| Value::Null);
    canned(&bench, "task_run", |_| json!({"task": daily(), "run": {"session": "open", "status": "running", "error": null}}));
    let (reader, operator) = (bench.fake.paired(READ), bench.fake.paired(OPERATE));
    let read = tasks(&bench, &reader);
    assert_eq!(read("list_scheduled_tasks", json!({"scheduledTaskId": "task-2"}))["structuredContent"]["tasks"][0]["prompt"], "Check the build");
    for (name, arguments) in [
        ("agent_schedule_task", json!({"scheduledTaskId": "task-2", "enabled": false})),
        ("agent_delete_scheduled_task", json!({"scheduledTaskId": "task-2"})),
        ("agent_run_scheduled_task_now", json!({"taskId": "task-2"})),
    ] {
        assert_eq!(read(name, arguments)["structuredContent"]["code"], "capability_denied", "{name}");
    }
    let act = tasks(&bench, &operator);
    assert_eq!(act("agent_delete_scheduled_task", json!({"scheduledTaskId": "task-2"}))["structuredContent"], json!({"scheduledTaskId": "task-2", "deleted": true}));
    let run = act("run_scheduled_task_now", json!({"taskId": "task-2"}))["structuredContent"].clone();
    assert_eq!((&run["threadId"], &run["lastRunStatus"], &run["runCount"]), (&json!("open"), &json!("running"), &json!(3)));
}

#[test]
fn a_thread_joins_and_leaves_a_group_and_the_list_says_which_it_is_in() {
    let bench = bench();
    let group = json!({"id": "g1", "name": "Release", "icon": "iconly:rocket", "color": "teal"});
    let shown = group.clone();
    canned(&bench, "group_session", move |params| json!({"group": if params["group"].is_null() { Value::Null } else { shown.clone() }}));
    let row = |id: &str| json!({"id": id, "title": id, "status": "idle", "section": "active", "archived": false, "nested": false});
    let rows = json!({"groups": [{"rows": [row("a"), row("b")]}]});
    canned(&bench, "sidebar", move |_| rows.clone());
    let token = bench.fake.paired(OPERATE);
    let call = tasks(&bench, &token);
    let plain = call("agent_thread_list", json!({}))["structuredContent"].clone();
    assert!(plain.get("groups").is_none() && plain["threads"][0].get("group").is_none(), "groups are off");
    let listed = json!({"enabled": true, "groups": [group], "threads": {"a": "g1"}});
    canned(&bench, "thread_groups", move |_| listed.clone());
    let list = call("agent_thread_list", json!({}))["structuredContent"].clone();
    assert_eq!((&list["threads"][0]["group"], &list["threads"][1]["group"], &list["groups"]), (&group, &Value::Null, &json!([group])));

    let joined = call("agent_thread_organize", json!({"threadId": "b", "action": "group", "group": {"name": "Release", "icon": "iconly:rocket", "color": "teal"}}));
    assert_eq!(joined["structuredContent"]["group"], group);
    assert_eq!(last(&bench, "group_session"), json!({"id": "b", "group": {"name": "Release", "icon": "iconly:rocket", "color": "teal"}}));
    assert_eq!(call("agent_thread_organize", json!({"threadId": "b", "action": "ungroup"}))["structuredContent"]["group"], Value::Null);
    for arguments in [json!({"threadId": "b", "action": "group"}), json!({"threadId": "b", "action": "pin", "group": {"id": "g1"}})] {
        assert_eq!(call("agent_thread_organize", arguments)["structuredContent"]["code"], "invalid_request");
    }
}
