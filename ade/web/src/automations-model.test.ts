// The words and checks of the scheduled tasks and workflows pages: a form becomes the draft Rust saves and a saved
// task becomes the same form again, a mistake is named before the round trip, and a run is listed where it belongs.
import { describe, expect, test } from "vitest";
import { draftOf, emptyForm, filterForm, workflowFileName, workflowTemplate, type TaskForm } from "./automations-model";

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
