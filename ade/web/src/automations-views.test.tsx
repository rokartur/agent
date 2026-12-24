// The scheduled tasks section and the Workflows page rendered to a string: what the user reads for each state Rust
// can send, which controls exist and which are off. No address token and no secret is in the markup unless asked for.
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import type { AutomationsView, Definition, Delivery, Question, Run, Task, Trigger } from "./automations-ipc";
import { emptyForm, type TaskForm } from "./automations-model";
import { AddressFace, DeliveryList, RunList, TaskFields, TasksFace, nextRunText } from "./automations-tasks.tsx";
import { LabsFace, WorkflowsFace, type Pick, type WorkflowTab } from "./automations-workflows.tsx";

const NOW = new Date(2026, 11, 20, 12, 0, 0).getTime();
const MINUTE = 60_000;
const noop = () => {};
const html = (node: Parameters<typeof renderToStaticMarkup>[0]) => renderToStaticMarkup(node);
const text = (markup: string) =>
  markup
    .replace(/<[^>]+>/g, " ")
    .replace(/&#x27;/g, "'")
    .replace(/&quot;/g, '"')
    .replace(/&amp;/g, "&")
    .replace(/\s+/g, " ");

/** The buttons of a rendered string: their attributes, their visible text and whether they are off. */
function buttons(markup: string) {
  return [...markup.matchAll(/<button\b([^>]*)>([\s\S]*?)<\/button>/g)].map((found) => ({
    attrs: found[1] ?? "",
    text: (found[2] ?? "").replace(/<[^>]+>/g, "").trim(),
    disabled: /\sdisabled=""/.test(found[1] ?? ""),
  }));
}
const button = (markup: string, label: string) => buttons(markup).find((found) => found.text === label);

const HOOK: Trigger = {
  type: "webhook",
  signature: null,
  replay_key: null,
  coalesce_key: null,
  coalesce_window_seconds: null,
  filters: [],
};

function task(patch: Partial<Task> = {}): Task {
  return {
    id: "task-1",
    title: "Morning check",
    prompt: "Check CI",
    enabled: true,
    trigger: { type: "fixed_time", time_of_day: "09:00", weekdays: [1, 2, 3, 4, 5] },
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
    next_run_at: NOW + 21 * 60 * MINUTE,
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

function view(tasks: Task[], patch: Partial<AutomationsView> = {}): AutomationsView {
  return {
    tasks,
    settings: { webhooks: false, port: 0, workflows: false, skipped_runs_kept: 500 },
    listener: { running: false, origin: null, error: null },
    webhook_denial: null,
    utc_offset_minutes: 60,
    revision: 1,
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
    prompt: "the branch release/1.2",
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

function tasks(shown: AutomationsView | undefined, patch: Partial<Parameters<typeof TasksFace>[0]> = {}) {
  return html(
    <TasksFace
      view={shown}
      loadError={null}
      failure={null}
      now={NOW}
      expanded={null}
      runsOf={() => <p>RUNS</p>}
      onDismiss={noop}
      onNew={noop}
      onEdit={noop}
      onDelete={noop}
      onAddress={noop}
      onDeliveries={noop}
      onExpand={noop}
      onEnable={noop}
      onRun={noop}
      onPostpone={noop}
      onSkip={noop}
      onWebhooks={noop}
      {...patch}
    />,
  );
}

describe("Settings → Scheduled tasks", () => {
  test("with no task it says what a task is, when tasks run, and that webhooks are off", () => {
    const markup = tasks(view([]));
    const read = text(markup);
    expect(read).toContain("Tasks run while Agent is open, on this computer's time (UTC+1)");
    expect(read).toContain("No tasks yet.");
    expect(read).toContain("Listens on 127.0.0.1 only");
    expect(markup).toMatch(/<p class="automations-status">Off<\/p>/);
    expect(button(markup, "New task")?.disabled).toBe(false);
  });

  test("managed webhook policy explains a disabled listener", () => {
    const markup = tasks(view([], { webhook_denial: "Orchard (https://example.org/help) turned webhook tasks off." }));
    expect(text(markup).replaceAll(/\s+(?=\))|(?<=\()\s+/g, "")).toContain(
      "Orchard (https://example.org/help) turned webhook tasks off.",
    );
    expect(markup).toContain('href="https://example.org/help"');
    expect(markup).toMatch(/<button[^>]*aria-label="Receive webhooks on this computer"[^>]*disabled/);
  });

  test("before Rust answered there is nothing to switch, and a file that does not read is said so", () => {
    const loading = tasks(undefined);
    expect(button(loading, "New task")?.disabled).toBe(true);
    expect(loading).not.toContain("Receive webhooks");
    const broken = text(tasks(undefined, { loadError: "tasks.json does not read: expected value at line 1." }));
    expect(broken).toContain("The tasks could not be read");
    expect(broken).toContain("Nothing runs and nothing is overwritten until the file reads.");
  });

  test("a task shows its schedule, its next run and what its last run became", () => {
    const failed = task({
      last_status: "failed",
      last_error: "The turn ended with an error. Open the session to see it.",
      last_run_at: NOW - 3 * 60 * MINUTE,
      run_count: 4,
      active_runs: 2,
    });
    const markup = tasks(view([failed]));
    const read = text(markup);
    expect(read).toContain("Weekdays at 09:00 · site");
    expect(read).toContain("Next in 21 h, 21 Dec 2026, 09:00");
    expect(read).toContain("Last run failed");
    expect(read).toContain("2 runs active");
    expect(read).toContain("Ran 3 h ago · 4 in all");
    expect(read).toContain("The turn ended with an error.");
    expect(button(markup, "Run now")?.disabled).toBe(false);
    expect(buttons(markup).map((found) => found.text)).not.toContain("Address");
    expect(markup).toMatch(/role="switch"[^>]*aria-checked="true"|aria-checked="true"[^>]*role="switch"/);
  });

  test("a scheduled task's next run can be moved or left out, and the runs ahead are listed", () => {
    const next = task({});
    const markup = tasks(view([next]), {
      upcoming: Array.from({ length: 12 }, (_, day) => ({ task: next.id, at: NOW + day * 86_400_000 })),
    });
    for (const name of ["Postpone…", "Skip next"]) expect(button(markup, name)?.disabled, name).toBe(false);
    expect(text(markup)).toMatch(new RegExp("Upcoming runs.*" + next.title + ".*More runs follow in the next 7 days."));
    const paused = tasks(view([task({ enabled: false })]));
    for (const name of ["Postpone…", "Skip next"]) expect(button(paused, name)?.disabled, name).toBe(true);
    expect(text(paused)).not.toContain("Upcoming runs");
    expect(button(tasks(view([task({ trigger: HOOK, next_run_at: null })])), "Skip next")).toBeUndefined();
  });

  test("a paused, a spent and a blocked task say why nothing is next", () => {
    expect(nextRunText(task({ enabled: false }), NOW)).toBe("Paused");
    expect(nextRunText(task({ trigger: { type: "once", run_at: NOW - MINUTE }, next_run_at: null }), NOW)).toBe(
      "Has run",
    );
    const blocked = task({
      trigger: HOOK,
      next_run_at: null,
      blocked: 'Webhooks are off. Turn on "Receive webhooks on this computer" to run it.',
    });
    expect(nextRunText(blocked, NOW)).toContain("Webhooks are off.");
    expect(nextRunText({ ...blocked, blocked: null }, NOW)).toBe("Runs when a request arrives");
    const markup = tasks(view([blocked]));
    expect(text(markup)).toContain("Off. Webhook tasks do not run until it is on.");
    expect(button(markup, "Run now")?.disabled, "a webhook task runs from a request").toBe(true);
    expect(button(markup, "Address")).toBeDefined();
    expect(button(markup, "Deliveries")).toBeDefined();
  });

  test("the listener says where it listens, or why it does not, and never shows a task's address", () => {
    const on = { webhooks: true, port: 4100, workflows: false, skipped_runs_kept: 500 };
    const listening = tasks(
      view([task({ trigger: HOOK, next_run_at: null })], {
        settings: on,
        listener: { running: true, origin: "http://127.0.0.1:4100", error: null },
      }),
    );
    expect(text(listening)).toContain("Listening at http://127.0.0.1:4100");
    expect(listening).not.toContain("/hooks/");
    const failed = tasks(
      view([], { settings: on, listener: { running: false, origin: null, error: "Port 4100 is in use." } }),
    );
    expect(failed).toMatch(/<p role="alert"[^>]*>Not listening\. Port 4100 is in use\.<\/p>/);
  });

  test("the runs of an open task sit under it, and a change that failed is said over the list", () => {
    const markup = tasks(view([task(), task({ id: "task-2", title: "Other" })]), {
      expanded: "task-2",
      failure: "Saving the task failed. Give the task a name.",
    });
    expect(markup.match(/RUNS/g)).toHaveLength(1);
    expect(markup.indexOf("RUNS")).toBeGreaterThan(markup.indexOf("Other"));
    expect(text(markup)).toContain("Nothing was changed Saving the task failed. Give the task a name.");
    expect(
      buttons(markup)
        .filter((found) => found.text === "Runs")
        .map((found) => /aria-expanded="true"/.test(found.attrs)),
    ).toEqual([false, true]);
  });

  test("runs offer their session, and only the ones that have not ended can be stopped", () => {
    const markup = html(
      <RunList
        runs={[
          run({ id: "a", status: "running" }),
          run({ id: "b", status: "queued", session: null, started_at: null }),
          run({ id: "c", status: "failed", error: "The turn was stopped.", ended_at: NOW, attempts: 3 }),
        ]}
        now={NOW}
        label="Runs of Morning check"
        empty="It has not run yet."
        openSession={noop}
        onCancel={noop}
      />,
    );
    expect(markup).toContain('aria-label="Runs of Morning check"');
    expect(buttons(markup).map((found) => found.text)).toEqual(["Open session", "Stop", "Cancel", "Open session"]);
    expect(text(markup)).toContain("attempt 3");
    expect(text(markup)).toContain("The turn was stopped.");
    expect(
      text(
        html(
          <RunList runs={[]} now={NOW} label="Runs" empty="It has not run yet." openSession={noop} onCancel={noop} />,
        ),
      ),
    ).toContain("It has not run yet.");
  });

  function fields(form: TaskForm, patch: Partial<Parameters<typeof TaskFields>[0]> = {}) {
    return html(
      <TaskFields form={form} problem={null} session={undefined} definitions={[]} change={noop} {...patch} />,
    );
  }

  test("the form shows the fields of the chosen schedule only", () => {
    const base = { ...emptyForm("/work/site"), title: "T", prompt: "P" };
    const fixed = text(fields(base));
    expect(fixed).toContain("No day picked: every day.");
    expect(fixed).not.toContain("Cron expression");
    expect(fixed).not.toContain("Signing secret");
    expect(text(fields({ ...base, kind: "cron" }))).toContain("Cron expression");
    expect(text(fields({ ...base, kind: "interval" }))).toContain("Unit");
    const days = fields({ ...base, weekdays: [1, 3] });
    expect(
      buttons(days)
        .filter((found) => /aria-pressed="true"/.test(found.attrs))
        .map((found) => found.text),
    ).toEqual(["Mon", "Wed"]);
    expect(
      text(
        fields({ ...base, kind: "fixed_time" }, { problem: { field: "time", message: "Use HH:MM, such as 09:30." } }),
      ),
    ).toContain("Use HH:MM, such as 09:30.");
  });

  test("a webhook form explains the request values, and never shows a saved secret", () => {
    const hook: TaskForm = {
      ...emptyForm(undefined),
      title: "T",
      prompt: "PR {{body.number}}",
      kind: "webhook",
      signed: true,
      hasSecret: true,
    };
    const markup = fields(hook);
    expect(text(markup)).toContain("Filled from each request: body.number.");
    expect(text(markup)).toContain("marked as data from outside");
    expect(markup).toMatch(/type="password"/);
    expect(markup).toContain("Saved. Type a new one to replace it");
    expect(text(markup)).toContain("No filter: every request that arrives runs it.");
    expect(text(fields({ ...hook, signed: false }))).not.toContain("Signing secret");
  });

  test("a task bound to a session offers the open one, and workflows only when there are any", () => {
    const base = { ...emptyForm("/work/site"), title: "T", prompt: "P" };
    const open = { id: "s1", title: "Release notes" };
    const bound = fields({ ...base, threadMode: "continue", thread: "s1" }, { session: open });
    expect(text(bound)).toContain("Uses the open session, Release notes.");
    expect(text(bound)).toContain("While the session is working");
    expect(text(bound)).not.toContain("Project folder");
    const fresh = text(fields({ ...base, threadMode: "fresh_session", thread: "s1" }, { session: open }));
    expect(fresh).toContain("the run waits for its turn to end");
    expect(button(bound, "Use the open session")).toBeUndefined();
    const other = fields({ ...base, threadMode: "continue", thread: "s0" }, { session: open });
    expect(button(other, "Use the open session")).toBeDefined();
    expect(text(fields(base))).not.toContain("Workflow");
    const definition: Definition = {
      file: "review.js",
      name: "Review",
      description: "",
      phases: [],
      problem: null,
      hash: "h",
      modified: NOW,
    };
    expect(text(fields(base, { definitions: [definition] }))).toContain("Workflow");
  });

  test("an address is shown with what it accepts, and replacing it asks first", () => {
    const address = { path: "/hooks/abc123", url: "http://127.0.0.1:4100/hooks/abc123", has_secret: false };
    const face = (patch: Partial<Parameters<typeof AddressFace>[0]> = {}) =>
      html(
        <AddressFace
          address={address}
          confirming={false}
          failure={null}
          onCopy={noop}
          onAskRotate={noop}
          onKeep={noop}
          onRotate={noop}
          {...patch}
        />,
      );
    const plain = face();
    expect(plain).toContain("<code>http://127.0.0.1:4100/hooks/abc123</code>");
    expect(text(plain)).toContain("No signature is checked: the address alone starts the task.");
    expect(plain).toContain("curl -X POST");
    expect(button(plain, "Replace the address…")).toBeDefined();
    expect(button(plain, "Replace the address")).toBeUndefined();
    const signed = face({ address: { ...address, has_secret: true } });
    expect(text(signed)).toContain("one without a valid signature is refused");
    expect(signed, "an unsigned example would only be refused").not.toContain("curl");
    const confirming = face({ confirming: true });
    expect(text(confirming)).toContain("The old address stops working at once.");
    expect(button(confirming, "Replace the address")).toBeDefined();
    const off = text(face({ address: { ...address, url: null } }));
    expect(off).toContain("Webhooks are off, so nothing listens.");
    expect(off).toContain("/hooks/abc123");
  });

  test("deliveries say what became of each request", () => {
    const delivery = (patch: Partial<Delivery>): Delivery => ({
      id: "d1",
      task: "task-1",
      at: NOW - 2 * MINUTE,
      outcome: "accepted",
      detail: "",
      method: "POST",
      query: "",
      headers: ["content-type: application/json", "authorization: [redacted]"],
      body: '{"number":7}',
      truncated: false,
      prompt: "PR 7",
      run: "run-1",
      ...patch,
    });
    const markup = html(
      <DeliveryList
        now={NOW}
        deliveries={[
          delivery({}),
          delivery({
            id: "d2",
            outcome: "bad_signature",
            detail: "The signature does not match.",
            prompt: null,
            run: null,
            truncated: true,
          }),
          delivery({
            id: "d3",
            outcome: "filtered",
            detail: "Filter 1 did not match.",
            prompt: null,
            run: null,
            body: "",
          }),
        ]}
      />,
    );
    const read = text(markup);
    expect(read).toContain("Accepted POST 2 min ago");
    expect(read).toContain("Bad signature The signature does not match.");
    expect(read).toContain("Filtered out Filter 1 did not match.");
    expect(read).toContain("authorization: [redacted]");
    expect(read).toContain("Prompt it became PR 7");
    expect(read).toContain("Body, first part");
    expect(read).toContain("Empty");
    expect(text(html(<DeliveryList now={NOW} deliveries={[]} />))).toContain("No request has arrived yet.");
  });
});

describe("the Workflows page", () => {
  const review: Definition = {
    file: "review.js",
    name: "Review",
    description: "Reviews a branch",
    phases: ["Read", "Judge"],
    problem: null,
    hash: "h1",
    modified: NOW,
  };
  const broken: Definition = {
    ...review,
    file: "draft.js",
    name: "",
    description: "",
    phases: [],
    problem: "The script does not start with export const meta.",
  };

  function page(runs: Run[], tab: WorkflowTab, patch: Partial<Parameters<typeof WorkflowsFace>[0]> = {}) {
    return html(
      <WorkflowsFace
        settings={{ webhooks: false, port: 0, workflows: true, skipped_runs_kept: 500 }}
        runs={runs}
        definitions={[review, broken]}
        tab={tab}
        selected={null}
        pick={null}
        now={NOW}
        onTab={noop}
        onSelect={noop}
        onPick={noop}
        onAnswer={noop}
        onResume={noop}
        onCancel={noop}
        onOpenSession={noop}
        onTurnOn={noop}
        onImport={noop}
        onNew={noop}
        onEdit={noop}
        onStart={noop}
        onDelete={noop}
        {...patch}
      />,
    );
  }

  const asked = run({ id: "asked", title: "release", status: "waiting", question: question() });
  const paused = run({
    id: "paused",
    title: "nightly",
    status: "paused",
    session: null,
    reason: "Workflows were turned off.",
  });
  const done = run({ id: "done", title: "old", status: "succeeded", ended_at: NOW - 5 * MINUTE });

  test("while workflows are off it says nothing starts, and no definition can run", () => {
    const off = { webhooks: false, port: 0, workflows: false, skipped_runs_kept: 500 };
    const markup = page([], "definitions", { settings: off });
    expect(text(markup)).toContain("Workflows are off");
    expect(text(markup)).toContain("runs that were waiting are held, not lost");
    expect(button(markup, "Turn on")).toBeDefined();
    expect(
      buttons(markup)
        .filter((found) => found.text === "Run")
        .every((found) => found.disabled),
    ).toBe(true);
    expect(text(page([], "definitions"))).not.toContain("Workflows are off");
  });

  test("the tabs count what needs the user, and each list says when it is empty", () => {
    const markup = page([done, asked, paused], "needs");
    expect(
      buttons(markup)
        .filter((found) => /role="tab"/.test(found.attrs))
        .map((found) => [found.text, /aria-selected="true"/.test(found.attrs)]),
    ).toEqual([
      ["Needs you (2)", true],
      ["All runs", false],
      ["Definitions", false],
    ]);
    expect([...markup.matchAll(/data-run="([^"]+)"/g)].map((found) => found[1])).toEqual(["paused", "asked"]);
    expect([...page([done, asked, paused], "runs").matchAll(/data-run="([^"]+)"/g)].map((found) => found[1])).toEqual([
      "done",
      "asked",
      "paused",
    ]);
    expect(text(page([done], "needs"))).toContain("Nothing waits for you.");
    expect(text(page([], "runs"))).toContain("No run yet. Start one from Definitions.");
    expect(text(page([], "runs", { definitions: [] }))).toContain("Save a workflow under Definitions, then start it.");
  });

  test("a channel wait shows only step labels, and a pending retry can resume now", () => {
    const sample = run({
      id: "work",
      status: "waiting",
      checkpoint: {
        tags: ["release", "test"],
        subject: "issue/42",
        history: { prepare: { hidden: "do not print" }, approve: true },
        name: "build",
        wait: { channel: "CI" },
      },
    });
    const shown = text(page([sample], "runs", { selected: "work" }));
    expect(shown).toContain("Waiting for channel CI");
    expect(shown).toContain("issue/42");
    expect(shown).toContain("release, test");
    expect(shown).toContain("prepare → approve");
    expect(shown).not.toContain("do not print");
    expect(text(page([sample], "needs"))).toContain("Nothing waits for you.");
    expect(
      button(page([{ ...sample, status: "queued", retry_at: NOW + MINUTE }], "runs", { selected: "work" }), "Resume"),
    ).toBeDefined();
  });

  test("the selected run's question lists its choices by number, and an answer needs a pick", () => {
    const markup = page([asked], "needs", { selected: "asked" });
    expect(markup).toMatch(/role="option" aria-selected="true" data-run="asked"/);
    const read = text(markup);
    expect(read).toContain("Ship 1.2?");
    expect(read).toContain("Wait a day");
    expect(read).toContain("Add a note, if you like");
    expect(button(markup, "Send answer")?.disabled).toBe(true);
    expect(button(markup, "Decline to answer")?.disabled).toBe(false);
    expect(button(markup, "Stop run")).toBeDefined();
    expect(button(markup, "Open session")).toBeDefined();
    expect(read).toContain("pick an answer");
  });

  test("a question says what kind it is and when the run goes on without an answer", () => {
    const timed = {
      ...asked,
      question: { ...asked.question!, kind_label: "Release gate", expires_at: NOW + MINUTE },
    };
    const read = text(page([timed], "needs", { selected: "asked" }));
    expect(read).toContain("Release gate");
    expect(read).toMatch(/Without an answer by .+, the run goes on\./);
    expect(text(page([asked], "needs", { selected: "asked" }))).not.toContain("Without an answer by");
  });

  test("a choice that asks for a reason is sent only with one", () => {
    const picked = (pick: Pick) => page([asked], "needs", { selected: "asked", pick });
    const ship = picked({ run: "asked", choice: "Ship", reason: "" });
    expect(button(ship, "Send answer")?.disabled).toBe(false);
    expect(buttons(ship).filter((found) => /aria-pressed="true"/.test(found.attrs))).toHaveLength(1);
    const hold = picked({ run: "asked", choice: "Hold", reason: " " });
    expect(text(hold)).toContain("Reason");
    expect(button(hold, "Send answer")?.disabled).toBe(true);
    expect(button(picked({ run: "asked", choice: "Hold", reason: "no changelog" }), "Send answer")?.disabled).toBe(
      false,
    );
    expect(
      button(picked({ run: "another", choice: "Ship", reason: "" }), "Send answer")?.disabled,
      "a pick for another run",
    ).toBe(true);
  });

  test("a form the run cannot answer is left to its session, and a paused run can be resumed", () => {
    const form = run({
      id: "form",
      status: "waiting",
      question: question({ field: null, reason_field: null, choices: [] }),
    });
    const markup = page([form], "needs", { selected: "form" });
    expect(text(markup)).toContain("Answer it in the run's session.");
    expect(button(markup, "Send answer")).toBeUndefined();
    const held = page([paused], "needs", { selected: "paused" });
    expect(text(held)).toContain("Workflows were turned off.");
    expect(button(held, "Resume")).toBeDefined();
    expect(button(held, "Cancel run")).toBeDefined();
    expect(button(held, "Open session"), "it never got a session").toBeUndefined();
    const ended = page([done], "runs", { selected: "done" });
    expect(button(ended, "Stop run") ?? button(ended, "Cancel run")).toBeUndefined();
    expect(text(ended)).toContain("the branch release/1.2");
  });

  test("definitions show what the script says about itself, and one that does not read cannot run", () => {
    const markup = page([], "definitions");
    const read = text(markup);
    expect(read).toContain("Review Reviews a branch · Read → Judge review.js");
    expect(read).toContain("It cannot run. The script does not start with export const meta.");
    expect(
      buttons(markup)
        .filter((found) => found.text === "Run")
        .map((found) => found.disabled),
    ).toEqual([false, true]);
    expect(button(markup, "New workflow")).toBeDefined();
    expect(text(page([], "definitions", { definitions: [] }))).toContain("No workflow is saved yet.");
  });

  test("Labs has the switch and how many skipped runs are kept", () => {
    const on = html(
      <LabsFace
        settings={{ webhooks: false, port: 0, workflows: true, skipped_runs_kept: 500 }}
        failure={null}
        onChange={noop}
      />,
    );
    expect(on).toMatch(/value="500"/);
    expect(text(on)).toContain("While this is off no run starts.");
    const off = html(
      <LabsFace
        settings={{ webhooks: false, port: 0, workflows: false, skipped_runs_kept: 500 }}
        failure="At most 10000 skipped runs are kept."
        onChange={noop}
      />,
    );
    expect(off).toMatch(/<input[^>]*disabled=""/);
    expect(off).toMatch(/<p role="alert"[^>]*>At most 10000 skipped runs are kept\.<\/p>/);
  });
});
