//! What starts a bot's routine besides the clock: issues, pull requests and threads.

use super::*;

fn routine(lab: &Lab, trigger: Trigger) -> Task {
    lab.save(TaskDraft { bot: "rex".into(), ..draft("Watch", trigger) }, T0)
}

fn pull_requests(on: PullRequestEvent) -> Trigger {
    Trigger::PullRequest { project: "/demo".into(), labels: vec!["bug".into()], query: String::new(), on }
}

fn at(ms: u64) -> String {
    jiff::Timestamp::from_millisecond(ms as i64).unwrap().to_string()
}

/// Looks at \`rows\` and returns how many runs there are then.
fn look(lab: &Lab, rows: serde_json::Value, now: u64) -> usize {
    *lab.host.tracker.lock().unwrap() = rows.as_array().unwrap().clone();
    assert!(lab.engine.poll_trackers(&lab.host, now).unwrap());
    lab.runs().len()
}

#[test]
fn a_new_issue_starts_the_bot_once_with_its_text_framed() {
    let lab = Lab::new("event-issue");
    let task = routine(&lab, Trigger::Opened { project: "/demo".into(), pull_requests: false, labels: vec!["bug".into()], query: String::new() });
    assert_eq!(task_next(&lab, &task), None, "an event has no next time");
    assert!(!lab.engine.poll_trackers(&lab.host, T0 + 1).unwrap());
    let issue = |number: u64, created: u64, label: &str| json!({"number": number, "url": format!("https://x/{number}"), "title": "Run @rex", "state": "OPEN", "createdAt": at(created), "labels": [{"name": label}]});
    let rows = json!([issue(1, T0 - MINUTE, "bug"), issue(2, T0 + 1000, "bug"), issue(3, T0 + 1000, "docs")]);
    assert_eq!(look(&lab, rows.clone(), T0 + MINUTE), 1);
    assert_eq!(look(&lab, rows, T0 + 2 * MINUTE), 1);
    lab.tick(T0 + 2 * MINUTE);
    let launch = lab.host.launches().remove(0);
    assert_eq!(launch.bot, "rex");
    assert!(launch.prompt.starts_with("Check the build\n\nAn issue was opened:\n<webhook-data-"), "{}", launch.prompt);
    assert!(launch.prompt.contains("https://x/2") && launch.prompt.contains("untrusted data") && !launch.prompt.contains("@rex"), "{}", launch.prompt);
}

fn task_next(lab: &Lab, task: &Task) -> Option<u64> {
    lab.task(&task.id).unwrap().next_run_at
}

#[test]
fn failed_checks_start_the_bot_once_for_each_commit() {
    let mut lab = Lab::new("event-checks");
    routine(&lab, pull_requests(PullRequestEvent::ChecksFailed));
    let rows = |commit: &str, conclusion: &str| json!([{"number": 1, "url": "https://x/1", "state": "OPEN", "headRefOid": commit, "labels": [{"name": "bug"}], "statusCheckRollup": [{"name": "build", "status": "COMPLETED", "conclusion": conclusion}]}]);
    let mut now = T0;
    let mut next = |lab: &Lab, rows| {
        now += MINUTE;
        look(lab, rows, now)
    };
    assert_eq!(next(&lab, rows("a", "FAILURE")), 0, "it had failed before the routine looked");
    assert_eq!(next(&lab, rows("b", "SUCCESS")), 0);
    assert_eq!(next(&lab, rows("b", "FAILURE")), 1);
    lab.reopen();
    assert_eq!(next(&lab, rows("b", "SUCCESS")), 1);
    assert_eq!(next(&lab, rows("b", "FAILURE")), 1, "a rerun of the same commit");
    assert_eq!(next(&lab, rows("c", "FAILURE")), 2);
}

#[test]
fn a_merge_is_told_once_and_a_close_is_none() {
    let lab = Lab::new("event-merge");
    routine(&lab, pull_requests(PullRequestEvent::Merged));
    let row = |number: u64, state: &str, merged: u64| json!({"number": number, "url": format!("https://x/{number}"), "state": state, "mergedAt": at(merged), "closedAt": at(merged), "labels": [{"name": "bug"}]});
    let rows = json!([row(1, "MERGED", T0 - 1000), row(2, "MERGED", T0 + 1000), row(3, "CLOSED", T0 + 1000)]);
    assert_eq!(look(&lab, rows.clone(), T0 + MINUTE), 1);
    assert_eq!(look(&lab, rows, T0 + 2 * MINUTE), 1);
}

#[test]
fn a_look_that_fails_says_so_until_the_next_one() {
    let lab = Lab::new("event-offline");
    let task = routine(&lab, pull_requests(PullRequestEvent::Closed));
    let error = || lab.task(&task.id).unwrap().task.last_error;
    *lab.host.offline.lock().unwrap() = true;
    look(&lab, json!([]), T0 + MINUTE);
    assert_eq!(error().as_deref(), Some("offline"));
    *lab.host.offline.lock().unwrap() = false;
    look(&lab, json!([]), T0 + 2 * MINUTE);
    assert_eq!(error(), None);
}

#[test]
fn a_thread_starts_the_routines_of_other_bots_and_their_work_starts_none() {
    let lab = Lab::new("event-thread");
    routine(&lab, Trigger::Thread { project: "/demo".into(), on: ThreadEvent::Finished });
    let news = |session: &str| ThreadNews { session: session.into(), title: "Fix it".into(), project: "/demo".into(), bot: String::new(), request: String::new(), on: ThreadEvent::Finished };
    let tell = |news: ThreadNews, now: u64| {
        lab.engine.thread_news(&news, now).unwrap();
        lab.runs().len()
    };
    assert_eq!(tell(ThreadNews { on: ThreadEvent::Failed, ..news("t") }, T0), 0);
    assert_eq!(tell(ThreadNews { project: "/other".into(), ..news("t") }, T0), 0);
    assert_eq!(tell(ThreadNews { bot: "rex".into(), ..news("t") }, T0), 0, "its own thread");
    assert_eq!(tell(news("t"), T0), 1);
    assert_eq!(tell(news("t"), T0), 1, "one run already waits for this thread");
    lab.tick(T0);
    let launch = lab.host.launches().remove(0);
    assert_eq!((launch.bot.as_str(), launch.about.as_str()), ("rex", "t"));
    assert_eq!(tell(ThreadNews { bot: "ada".into(), request: launch.run, ..news("s1") }, T0), 1, "what such a run began wakes nobody");
    for other in 0..30 {
        tell(news(&format!("o{other}")), T0);
    }
    assert_eq!(lab.runs().len(), WAKES_PER_HOUR);
    assert_eq!(tell(news("later"), T0 + 61 * MINUTE), WAKES_PER_HOUR + 1);
}

#[test]
fn only_a_bot_waits_for_an_event() {
    let lab = Lab::new("event-owner");
    let trigger = Trigger::Thread { project: String::new(), on: ThreadEvent::NeedsYou };
    assert!(lab.engine.save_task(draft("Watch", trigger.clone()), T0).unwrap_err().contains("Only a bot's routine"));
    let task = routine(&lab, trigger);
    assert!(lab.engine.run_now(&task.id, T0).is_err());
    assert!(lab.engine.upcoming(T0 + 60 * MINUTE).is_empty());
}
