// The words and checks of the scheduled tasks and workflows pages: a form becomes the draft Rust saves and a saved
// task becomes the same form again, a mistake is named before the round trip, and a run is listed where it belongs.
import { describe, expect, test } from "vitest";
import {
  describeTrigger,
  draftOf,
  emptyForm,
  filterForm,
  formProblem,
  shownDays,
  TASK_TEMPLATES,
  toggleDay,
  workflowFileName,
  workflowTemplate,
  workspaceOf,
  type TaskForm,
} from "./automations-model";

const form = (patch: Partial<TaskForm> = {}): TaskForm => ({
  ...emptyForm("/work/site"),
  title: "Morning check",
  prompt: "Check CI",
  ...patch,
});

describe("the task form", () => {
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

  test("a form without days shows all of them on, and its last day stays", () => {
    expect(shownDays([])).toHaveLength(7);
    expect(toggleDay([], 0)).toEqual([1, 2, 3, 4, 5, 6]);
    expect(toggleDay([1, 2], 3)).toEqual([1, 2, 3]);
    expect(toggleDay([1], 1)).toEqual([1]);
  });

  test("each example runs when its badge says", () => {
    const said = TASK_TEMPLATES.map((template) => {
      const filled = form({ ...template.form, title: template.title, prompt: template.description });
      expect(formProblem(filled, 0)).toBeNull();
      return [template.badge, describeTrigger(draftOf(filled).trigger)];
    });
    for (const [badge, schedule] of said) expect(schedule).toBe(badge);
  });
});

describe("where a new thread works", () => {
  const named = form({
    workspace: { mode: "existing", path: " /work/site-2 " },
    model: "gpt-5.5",
    effort: "high",
  });

  test("the draft names the checkout and the model, and leaves them to the thread a task goes on in", () => {
    expect(draftOf(named)).toMatchObject({
      workspace: { mode: "existing", path: "/work/site-2" },
      model: "gpt-5.5",
      effort: "high",
    });
    expect(draftOf({ ...named, threadMode: "continue", thread: "s1" })).toMatchObject({
      workspace: null,
      model: "",
      effort: "",
    });
    expect(draftOf({ ...named, project: "" }).workspace).toBeNull();
    expect(draftOf({ ...named, command: ["agent", "serve", "--on", "studio"] }).workspace).toBeNull();
    expect(draftOf(form()).workspace).toBeNull();
  });

  test("a task on another computer starts with the model of that computer", () => {
    const picked = { ...named, model: "gpt-5.5", effort: "high" };
    expect(draftOf(picked)).toMatchObject({ model: "gpt-5.5", effort: "high" });
    const remote = draftOf({ ...picked, command: ["agent", "serve", "--on", "studio"] });
    expect(remote).toMatchObject({ model: "", effort: "" });
  });

  test("a checkout without a path stops the form, unless nothing would use it", () => {
    const empty = { ...named, workspace: workspaceOf("existing") };
    expect(formProblem(empty, 0)?.field).toBe("workspace");
    expect(formProblem({ ...empty, project: "" }, 0)).toBeNull();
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
});
