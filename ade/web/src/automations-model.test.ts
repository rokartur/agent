// The words and checks of the scheduled tasks and workflows pages: a form becomes the draft Rust saves and a saved
// task becomes the same form again, a mistake is named before the round trip, and a run is listed where it belongs.
import { describe, expect, test } from "vitest";
import type { Question, Run, Task, Trigger } from "./automations-ipc";
import {
  choiceForDigit,
  curlExample,
  describeOffset,
  describeTrigger,
  draftOf,
  emptyForm,
  filterForm,
  formOf,
  formProblem,
  localInput,
  moveSelection,
  needsYou,
  openQuestion,
  placeholders,
  relativeTime,
  runDetail,
  splitInterval,
  workflowFileName,
  workflowTemplate,
  type TaskForm,
} from "./automations-model";

const NOW = new Date(2026, 11, 20, 12, 0, 0).getTime();
const MINUTE = 60_000;

const form = (patch: Partial<TaskForm> = {}): TaskForm => ({
  ...emptyForm("/work/site"),
  title: "Morning check",
  prompt: "Check CI",
  ...patch,
});

function task(trigger: Trigger, patch: Partial<Task> = {}): Task {
  return {
    id: "task-1",
    title: "Morning check",
    prompt: "Check CI",
    enabled: true,
    trigger,
    project: "/work/site",
    command: [],
    thread: null,
    thread_mode: "new_thread",
    send_mode: "queue",
    workflow: null,
    concurrency: null,
    created_at: NOW,
    updated_at: NOW,
    anchor: NOW,
    last_run_at: null,
    last_status: "never",
    last_error: null,
    run_count: 0,
    next_run_at: null,
    blocked: null,
    has_secret: false,
    active_runs: 0,
    time_zone: "",
    bot: "",
    source: "",
    skip_missed: false,
    postponed: null,
    ...patch,
  };
}

function run(patch: Partial<Run> = {}): Run {
  return {
    id: "run-1",
    task: "",
    title: "review",
    workflow: "review.js",
    cause: "manual",
    status: "running",
    bot: "",
    project: "/work/site",
    command: [],
    session: "s1",
    prompt: "",
    created_at: NOW - 10 * MINUTE,
    started_at: NOW - 10 * MINUTE,
    ended_at: null,
    error: null,
    attempts: 1,
    retry_at: null,
    key: null,
    question: null,
    reason: null,
    delivery: null,
    ...patch,
  };
}

const question = (patch: Partial<Question> = {}): Question => ({
  id: "7",
  title: "Ship 1.2?",
  choices: [
    { value: "Ship", description: "", require_reason: false },
    { value: "Hold", description: "Wait a day", require_reason: true },
  ],
  links: [],
  kind: null,
  field: "decision",
  reason_field: "decision_typed",
  asked_at: NOW - MINUTE,
  expires_at: null,
  kind_label: null,
  answered_at: null,
  answer: null,
  reason: null,
  ...patch,
});

describe("a schedule in words", () => {
  test("names the largest unit that divides an interval", () => {
    expect(splitInterval(2 * 3_600_000)).toEqual({ every: 2, unit: "hours" });
    expect(splitInterval(90 * MINUTE)).toEqual({ every: 90, unit: "minutes" });
    expect(splitInterval(86_400_000)).toEqual({ every: 1, unit: "days" });
    expect(describeTrigger({ type: "interval", every_ms: 3_600_000 })).toBe("Every hour");
    expect(describeTrigger({ type: "interval", every_ms: 15 * MINUTE })).toBe("Every 15 minutes");
  });

  test("reads the days of a fixed time", () => {
    const at = (weekdays: number[]) => describeTrigger({ type: "fixed_time", time_of_day: "09:00", weekdays });
    expect(at([])).toBe("Daily at 09:00");
    expect(at([5, 1, 3, 2, 4])).toBe("Weekdays at 09:00");
    expect(at([0, 6])).toBe("Weekends at 09:00");
    expect(at([0, 1, 3])).toBe("Mon, Wed, Sun at 09:00");
    expect(describeTrigger({ type: "cron", cron: "0 9 * * 1-5" })).toBe("Cron 0 9 * * 1-5");
    expect(describeTrigger({ type: "once", run_at: NOW })).toBe("Once, 20 Dec 2026, 12:00");
  });

  test("says what a webhook checks", () => {
    const hook: Trigger = {
      type: "webhook",
      signature: { header: "x-hub-signature-256", encoding: "hex", prefix: "sha256=" },
      replay_key: null,
      coalesce_key: null,
      coalesce_window_seconds: null,
      filters: [{ path: "headers.x-github-event", op: "equals", values: ["push"] }],
    };
    expect(describeTrigger(hook)).toBe("Webhook, signed, 1 filter");
    expect(describeTrigger({ ...hook, signature: null, filters: [] })).toBe("Webhook");
  });

  test("times are relative while they are near, and dates after a week", () => {
    expect(relativeTime(NOW + 20_000, NOW)).toBe("in a moment");
    expect(relativeTime(NOW - 20_000, NOW)).toBe("just now");
    expect(relativeTime(NOW + 5 * MINUTE, NOW)).toBe("in 5 min");
    expect(relativeTime(NOW - 2 * 3_600_000, NOW)).toBe("2 h ago");
    expect(relativeTime(NOW + 3 * 86_400_000, NOW)).toBe("in 3 d");
    expect(relativeTime(NOW - 9 * 86_400_000, NOW)).toBe("11 Dec 2026, 12:00");
    expect([describeOffset(0), describeOffset(120), describeOffset(-210)]).toEqual(["UTC", "UTC+2", "UTC-3:30"]);
  });
});

describe("the task form", () => {
  test("a new task runs daily at nine in a new session of the chat's project", () => {
    expect(formProblem(form(), NOW)).toBeNull();
    expect(draftOf(form({ title: " Morning check ", time: "9:05", weekdays: [3, 1] }))).toEqual({
      id: null,
      title: "Morning check",
      prompt: "Check CI",
      trigger: { type: "fixed_time", time_of_day: "09:05", weekdays: [1, 3] },
      project: "/work/site",
      command: [],
      thread: null,
      thread_mode: "new_thread",
      send_mode: "queue",
      workflow: null,
      concurrency: null,
      secret: null,
      time_zone: "",
      bot: "",
      source: "",
      skip_missed: false,
      enabled: null,
    });
  });

  test("names the first mistake, in reading order", () => {
    const problem = (patch: Partial<TaskForm>) => formProblem(form(patch), NOW)?.field;
    expect(problem({ title: " " })).toBe("title");
    expect(problem({ prompt: "" })).toBe("prompt");
    expect(problem({ prompt: "", workflow: "review.js" }), "a workflow needs no prompt").toBeUndefined();
    expect(problem({ kind: "interval", every: "0" })).toBe("every");
    expect(problem({ kind: "interval", every: "1.5" })).toBe("every");
    expect(problem({ time: "25:00" })).toBe("time");
    expect(problem({ kind: "cron", cron: "0 9 * *" })).toBe("cron");
    expect(problem({ kind: "once", runAt: "" })).toBe("runAt");
    expect(problem({ kind: "once", runAt: localInput(NOW - MINUTE) })).toBe("runAt");
    expect(problem({ kind: "once", runAt: localInput(NOW + 5 * MINUTE) })).toBeUndefined();
    expect(problem({ threadMode: "continue" })).toBe("thread");
    expect(problem({ threadMode: "continue", thread: "s1" })).toBeUndefined();
    expect(problem({ concurrency: "65" })).toBe("concurrency");
  });

  test("an interval and a one-time task become their triggers", () => {
    expect(draftOf(form({ kind: "interval", every: "15", unit: "minutes" })).trigger).toEqual({
      type: "interval",
      every_ms: 15 * MINUTE,
    });
    const at = NOW + 3_600_000;
    expect(draftOf(form({ kind: "once", runAt: localInput(at) })).trigger).toEqual({ type: "once", run_at: at });
    expect(draftOf(form({ kind: "cron", cron: " 0  9 * * 1-5 " })).trigger).toEqual({
      type: "cron",
      cron: "0 9 * * 1-5",
    });
  });

  test("only a session that goes on is steered; a fresh context and a new session wait", () => {
    const bound = draftOf(form({ threadMode: "continue", thread: "s1", sendMode: "auto", concurrency: "2" }));
    expect([bound.thread, bound.thread_mode, bound.send_mode, bound.concurrency]).toEqual([
      "s1",
      "continue",
      "auto",
      2,
    ]);
    const fresh = draftOf(form({ threadMode: "fresh_session", thread: "s1", sendMode: "auto" }));
    expect([fresh.thread, fresh.thread_mode, fresh.send_mode]).toEqual(["s1", "fresh_session", "queue"]);
    const loose = draftOf(form({ threadMode: "new_thread", thread: "s1", sendMode: "auto" }));
    expect([loose.thread, loose.send_mode]).toEqual([null, "queue"]);
  });

  test("a webhook form checks its keys, window, filters and secret before Rust does", () => {
    const hook = (patch: Partial<TaskForm>) => formProblem(form({ kind: "webhook", ...patch }), NOW)?.field;
    expect(hook({})).toBeUndefined();
    expect(hook({ signed: true }), "a signature needs a secret").toBe("secret");
    expect(hook({ signed: true, hasSecret: true }), "a saved secret is kept").toBeUndefined();
    expect(hook({ signed: true, secret: "s3", signatureHeader: " " })).toBe("signatureHeader");
    expect(hook({ replayKey: "constant" })).toBe("replayKey");
    expect(hook({ coalesceKey: "{{body.pr}}", coalesceWindow: "5" })).toBe("coalesceWindow");
    expect(hook({ coalesceKey: "", coalesceWindow: "5" }), "the window counts only with a key").toBeUndefined();
    expect(hook({ filters: [filterForm({ path: "event", value: "push" })] })).toBe("filters");
    expect(hook({ filters: [filterForm({ path: "headers.x-github-event", value: "" })] })).toBe("filters");
    expect(hook({ filters: [filterForm({ path: "body.draft", op: "exists" })] })).toBeUndefined();
    expect(hook({ filters: Array.from({ length: 17 }, () => filterForm({ path: "body.a", op: "exists" })) })).toBe(
      "filters",
    );
  });

  test("a webhook draft carries the secret only when one was typed, and splits a list of values", () => {
    const draft = draftOf(
      form({
        kind: "webhook",
        signed: true,
        secret: " s3cret ",
        replayKey: "{{headers.x-github-delivery}}",
        coalesceKey: "{{body.pull_request.number}}",
        coalesceWindow: "90",
        filters: [
          filterForm({ path: "body.action", op: "is_one_of", value: "opened, reopened ,," }),
          filterForm({ path: "body.draft", op: "exists", value: "left over" }),
        ],
      }),
    );
    expect(draft.secret).toBe("s3cret");
    expect(draft.trigger).toEqual({
      type: "webhook",
      signature: { header: "x-hub-signature-256", encoding: "hex", prefix: "sha256=" },
      replay_key: "{{headers.x-github-delivery}}",
      coalesce_key: "{{body.pull_request.number}}",
      coalesce_window_seconds: 90,
      filters: [
        { path: "body.action", op: "is_one_of", values: ["opened", "reopened"] },
        { path: "body.draft", op: "exists", values: [] },
      ],
    });
    expect(draftOf(form({ kind: "webhook", signed: false, secret: "typed, then switched off" })).secret).toBeNull();
    expect(draftOf(form({ kind: "interval", secret: "left from a webhook" })).secret).toBeNull();
  });

  test("a saved task opens as the form that saves it unchanged", () => {
    const triggers: Trigger[] = [
      { type: "interval", every_ms: 2 * 3_600_000 },
      { type: "fixed_time", time_of_day: "07:30", weekdays: [1, 5] },
      { type: "cron", cron: "*/5 * * * *" },
      { type: "once", run_at: NOW + 3_600_000 },
      {
        type: "webhook",
        signature: { header: "x-sig", encoding: "base64", prefix: "" },
        replay_key: "{{body.id}}",
        coalesce_key: "{{body.pr}}",
        coalesce_window_seconds: 30,
        filters: [{ path: "body.action", op: "is_one_of", values: ["opened", "reopened"] }],
      },
    ];
    for (const trigger of triggers) {
      const saved = task(trigger, { thread: "s1", thread_mode: "continue", send_mode: "auto", concurrency: 3 });
      const opened = formOf(saved, trigger.type === "webhook");
      expect(formProblem(opened, NOW), trigger.type).toBeNull();
      const draft = draftOf(opened);
      expect(draft.trigger, trigger.type).toEqual(trigger);
      expect([draft.id, draft.thread, draft.thread_mode, draft.send_mode, draft.concurrency, draft.secret]).toEqual([
        "task-1",
        "s1",
        "continue",
        "auto",
        3,
        null,
      ]);
    }
  });

  test("finds the request values a prompt names", () => {
    expect(
      placeholders("PR {{ body.pull_request.number }} by {{headers.x-user}}: {{body}} {{query.ref}} {{request}}"),
    ).toEqual(["body.pull_request.number", "headers.x-user", "body", "query.ref", "request"]);
    expect(placeholders("{{name}} and {{ body.a }} and {{body.a}}")).toEqual(["body.a"]);
  });
});

describe("runs", () => {
  const asked = run({ id: "asked", status: "waiting", question: question() });
  const answered = run({ id: "answered", status: "waiting", question: question({ answered_at: NOW }) });
  const paused = run({ id: "paused", status: "paused", created_at: NOW - 30 * MINUTE });
  const held = run({ id: "held", status: "held", created_at: NOW - 20 * MINUTE });

  test("the ones that need the user are listed oldest first", () => {
    expect(
      needsYou([run(), asked, answered, held, paused, run({ status: "failed" })]).map((found) => found.id),
    ).toEqual(["paused", "held", "asked"]);
    expect(openQuestion(asked)?.title).toBe("Ship 1.2?");
    expect(openQuestion(answered)).toBeNull();
    expect(openQuestion(run({ status: "succeeded", question: question() })), "an ended run asks nothing").toBeNull();
  });

  test("a line says why a run waits, what went wrong, or when it ended", () => {
    expect(runDetail(asked, NOW)).toBe("Ship 1.2?");
    expect(
      runDetail(run({ status: "queued", attempts: 1, retry_at: NOW + 5 * MINUTE, error: "No answer." }), NOW),
    ).toBe("Attempt 2 in 5 min. No answer.");
    expect(
      runDetail(
        {
          ...run({ status: "queued", attempts: 0, retry_at: NOW + 5 * MINUTE, error: "Down" }),
          checkpoint: { retry: { tries: { work: 2 } } },
        },
        NOW,
      ),
    ).toBe("Attempt 3 in 5 min. Down");
    expect(runDetail(run({ status: "failed", error: "The turn was stopped." }), NOW)).toBe("The turn was stopped.");
    expect(runDetail(run({ status: "skipped", reason: "Missed by 2 h." }), NOW)).toBe("Missed by 2 h.");
    expect(runDetail(run({ status: "queued", started_at: null }), NOW)).toBe("Waits to start");
    expect(runDetail(run({ status: "queued" }), NOW)).toBe("Waits behind the session's turn");
    expect(runDetail(run({ status: "succeeded", ended_at: NOW - 3 * MINUTE }), NOW)).toBe("Ended 3 min ago");
    expect(runDetail(run(), NOW)).toBe("Started 10 min ago");
  });

  test("J, K and the arrows move the selection and stop at the ends", () => {
    expect(moveSelection(-1, "j", 3)).toBe(0);
    expect(moveSelection(0, "j", 3)).toBe(1);
    expect(moveSelection(2, "ArrowDown", 3)).toBe(2);
    expect(moveSelection(0, "k", 3)).toBe(0);
    expect(moveSelection(2, "ArrowUp", 3)).toBe(1);
    expect([moveSelection(1, "Home", 3), moveSelection(1, "End", 3)]).toEqual([0, 2]);
    expect(moveSelection(1, "x", 3)).toBe(1);
    expect(moveSelection(7, "k", 3), "a selection past a shorter list").toBe(1);
    expect(moveSelection(0, "j", 0)).toBe(-1);
  });

  test("a digit picks the choice it numbers, and nothing for a form the session answers", () => {
    expect(choiceForDigit(question(), "1")).toBe("Ship");
    expect(choiceForDigit(question(), "2")).toBe("Hold");
    expect(choiceForDigit(question(), "3")).toBeNull();
    expect(choiceForDigit(question(), "0")).toBeNull();
    expect(choiceForDigit(question({ field: null, choices: [] }), "1")).toBeNull();
  });
});

describe("workflows and addresses", () => {
  test("a name becomes the file a new workflow is saved as", () => {
    expect(workflowFileName("Nightly triage")).toBe("nightly-triage.js");
    expect(workflowFileName(" review.js ")).toBe("review.js");
    expect(workflowFileName(" Nightly triage.TS ")).toBe("nightly-triage.ts");
    expect(workflowTemplate("Nightly triage.ts")).toContain("export default workflow(");
    expect(workflowFileName(".ts")).toBe("");
    expect(workflowFileName("../../etc/passwd")).toBe("etc-passwd.js");
    expect(workflowFileName(".hidden")).toBe("hidden.js");
    expect(workflowFileName(" ./- ")).toBe("");
  });

  test("the starting script begins with the meta block the Workflow tool reads", () => {
    const script = workflowTemplate('Say "hi"');
    expect(script.startsWith("export const meta = {\n")).toBe(true);
    expect(script).toContain('name: "Say \\"hi\\"",');
    expect(script).toContain('phases: [{ title: "Work" }]');
  });

  test("the example request exists only while the listener runs", () => {
    expect(curlExample({ path: "/hooks/abc", url: null, has_secret: false })).toBeNull();
    expect(curlExample({ path: "/hooks/abc", url: "http://127.0.0.1:4100/hooks/abc", has_secret: false })).toBe(
      `curl -X POST 'http://127.0.0.1:4100/hooks/abc' -H 'Content-Type: application/json' -d '{"hello":"world"}'`,
    );
  });
});
