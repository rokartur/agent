// The rules behind the project script editor: what the form sends, what it refuses before asking Rust, how a review
// reads, and that the shapes it expects are the ones Rust's contract fixture holds.
import { describe, expect, test } from "vitest";
import contract from "../../tauri/src/project_settings/contract.json";
import {
  PREVIEW_KEYS,
  SCRIPT_INPUT_KEYS,
  SCRIPT_KEYS,
  SNAPSHOT_KEYS,
  SOURCE_KEYS,
  approvalNote,
  changeFor,
  diffMark,
  emptyForm,
  fieldsOf,
  formFromScript,
  formToInput,
  isDirty,
  needsFreshReview,
  reviewButton,
  sortEffects,
  sourceNote,
  validateForm,
  type Form,
  type ScriptView,
  type Source,
} from "./project-settings-model";

const view = (over: Partial<ScriptView> = {}): ScriptView => ({
  id: "test",
  name: "Test",
  command: "bun test",
  icon: "play",
  run_on_worktree_create: false,
  wait_for_setup: false,
  run_on_settle: false,
  stop_on_settle: false,
  preview_url: null,
  auto_open_preview: false,
  source: "t3.json",
  fields: "full",
  approval: null,
  ...over,
});

const form = (over: Partial<Form> = {}): Form => ({ ...emptyForm(), name: "Lint", command: "bun lint", ...over });
const ctx = (scripts: ScriptView[] = [], editing: ScriptView | null = null) => ({ scripts, editing, max: 50 });

describe("what the form sends", () => {
  test("trims text, and keeps a wait only for a create script and an auto-open only with an address", () => {
    expect(
      formToInput(
        form({ name: "  Dev ", command: " bun dev\n", previewUrl: "  ", autoOpenPreview: true, waitForSetup: true }),
      ),
    ).toEqual({
      name: "Dev",
      command: "bun dev",
      icon: "play",
      run_on_worktree_create: false,
      wait_for_setup: false,
      run_on_settle: false,
      stop_on_settle: false,
      preview_url: null,
      auto_open_preview: false,
    });
    const full = formToInput(
      form({
        runOnWorktreeCreate: true,
        waitForSetup: true,
        runOnSettle: true,
        stopOnSettle: true,
        icon: "debug",
        previewUrl: " http://localhost:5173 ",
        autoOpenPreview: true,
      }),
    );
    expect(full).toMatchObject({
      run_on_worktree_create: true,
      wait_for_setup: true,
      run_on_settle: true,
      stop_on_settle: true,
      icon: "debug",
      preview_url: "http://localhost:5173",
      auto_open_preview: true,
    });
  });

  test("builds the three changes Rust reviews", () => {
    const script = formToInput(form());
    expect(changeFor({ kind: "add" }, script)).toEqual({ kind: "add", script });
    expect(changeFor({ kind: "update", id: "lint" }, script)).toEqual({ kind: "update", id: "lint", script });
    expect(changeFor({ kind: "delete", id: "lint" }, script)).toEqual({ kind: "delete", id: "lint" });
  });

  test("an action is shown in the form as it is stored, and edited only when something differs", () => {
    const stored = view({
      run_on_worktree_create: true,
      wait_for_setup: true,
      preview_url: "http://x.test",
      auto_open_preview: true,
      icon: "build",
    });
    const shown = formFromScript(stored);
    expect(shown).toEqual({
      name: "Test",
      command: "bun test",
      icon: "build",
      runOnWorktreeCreate: true,
      waitForSetup: true,
      runOnSettle: false,
      stopOnSettle: false,
      previewUrl: "http://x.test",
      autoOpenPreview: true,
    });
    expect(isDirty(shown, shown)).toBe(false);
    expect(isDirty({ ...shown, command: "bun test " }, shown)).toBe(false);
    expect(isDirty({ ...shown, command: "bun t" }, shown)).toBe(true);
    expect(isDirty(form(), emptyForm())).toBe(true);
    expect(isDirty(emptyForm(), emptyForm())).toBe(false);
  });

  test("an action of agent.json offers a name and a command only, and says why", () => {
    expect(fieldsOf(view())).toEqual({ extra: true, reason: null });
    const basic = fieldsOf(view({ source: "agent.json", fields: "basic" }));
    expect(basic.extra).toBe(false);
    expect(basic.reason).toContain("t3.json");
    expect(fieldsOf(null)).toEqual({ extra: true, reason: null });
  });
});

describe("what is refused before Rust is asked", () => {
  test("a name and a command are needed", () => {
    expect(validateForm(form({ name: "  " }), ctx())).toEqual({ field: "name", message: "A name is required." });
    expect(validateForm(form({ command: "\n " }), ctx())).toEqual({
      field: "command",
      message: "A command is required.",
    });
    expect(validateForm(form(), ctx())).toBeNull();
  });

  test("a name has no line breaks, at most 128 characters, and is not another action's, whatever its case", () => {
    expect(validateForm(form({ name: "a\nb" }), ctx())?.field).toBe("name");
    expect(validateForm(form({ name: "n".repeat(129) }), ctx())?.field).toBe("name");
    expect(validateForm(form({ name: "n".repeat(128) }), ctx())).toBeNull();
    const other = view({ id: "lint", name: "Lint" });
    expect(validateForm(form({ name: "LINT" }), ctx([other]))?.message).toContain("already called");
    expect(validateForm(form({ name: "LINT" }), ctx([other], other))).toBeNull();
  });

  test("a value the action already has is not held to a limit it was written without", () => {
    const long = "x".repeat(9000);
    const stored = view({ command: long, name: "n".repeat(200), preview_url: "localhost:3000" });
    const shown = formFromScript(stored);
    expect(validateForm(shown, ctx([stored], stored))).toBeNull();
    expect(validateForm({ ...shown, command: long + "y" }, ctx([stored], stored))?.field).toBe("command");
    expect(validateForm({ ...shown, previewUrl: "ftp://x" }, ctx([stored], stored))?.field).toBe("previewUrl");
  });

  test("an address is http or https and has no spaces", () => {
    for (const url of ["localhost:3000", "ftp://x", "http://a b", "javascript:alert(1)", "https://"]) {
      expect(validateForm(form({ previewUrl: url }), ctx())?.field, url).toBe("previewUrl");
    }
    expect(validateForm(form({ previewUrl: "https://example.test:8443/a?b=1" }), ctx())).toBeNull();
    expect(validateForm(form({ previewUrl: "  " }), ctx())).toBeNull();
  });

  test("a project holds fifty actions", () => {
    const many = Array.from({ length: 50 }, (_, n) => view({ id: `s${n}`, name: `s${n}` }));
    expect(validateForm(form(), ctx(many))?.message).toContain("50");
    expect(validateForm(form({ name: "s1" }), ctx(many, many[1]))).toBeNull();
  });
});

describe("what a review says", () => {
  const effect = (level: "info" | "warning" | "danger", text: string) => ({ level, text });

  test("dangers come first, then warnings, then the rest, each group in the order Rust gave", () => {
    const sorted = sortEffects([
      effect("info", "a"),
      effect("danger", "b"),
      effect("warning", "c"),
      effect("info", "d"),
      effect("danger", "e"),
    ]);
    expect(sorted.map((entry) => entry.text)).toEqual(["b", "e", "c", "a", "d"]);
  });

  test("a diff line has a mark a reader and a screen reader can tell apart", () => {
    expect(diffMark({ kind: "add", text: "x" })).toEqual({ mark: "+", label: "added" });
    expect(diffMark({ kind: "remove", text: "x" })).toEqual({ mark: "−", label: "removed" });
    expect(diffMark({ kind: "same", text: "x" })).toEqual({ mark: " ", label: "unchanged" });
    expect(diffMark({ kind: "skip", text: "8 unchanged lines" })).toEqual({ mark: "…", label: "skipped" });
  });

  test("the button says what it does", () => {
    const base = { creates_file: false, unchanged: false, needs_acknowledgement: false };
    expect(reviewButton({ ...base }, { kind: "update", id: "a" })).toBe("Save changes");
    expect(reviewButton({ ...base }, { kind: "add" })).toBe("Save action");
    expect(reviewButton({ ...base, creates_file: true }, { kind: "add" })).toBe("Create t3.json and save");
    expect(reviewButton({ ...base, needs_acknowledgement: true }, { kind: "delete", id: "a" })).toBe("Delete action");
    expect(reviewButton({ ...base, unchanged: true }, { kind: "update", id: "a" })).toBe("Nothing to save");
  });

  test("a review or a read that went stale asks for a new review, not a retry", () => {
    for (const message of [
      "The project files changed since this page read them. Nothing was changed; reload the actions and review again.",
      "t3.json changed since you reviewed it. Nothing was changed; review the change again.",
      "That review is gone: it was already saved, closed or expired. Nothing was changed; review the change again.",
    ]) {
      expect(needsFreshReview(message), message).toBe(true);
    }
    expect(
      needsFreshReview("Cannot write /p/t3.json: Permission denied. The file is unchanged; fix that and save again."),
    ).toBe(false);
    expect(needsFreshReview("A name is required.")).toBe(false);
  });

  test("an approval is of an exact text, and a script nobody approved is told apart from one nobody needs to", () => {
    expect(approvalNote(view())).toBeNull();
    expect(approvalNote(view({ run_on_settle: true, approval: { approved: false, of: "command" } }))).toContain(
      "not approved",
    );
    expect(approvalNote(view({ run_on_settle: true, approval: { approved: true, of: "command" } }))).toContain(
      "approved",
    );
    expect(approvalNote(view({ run_on_worktree_create: true, approval: { approved: false, of: "setup" } }))).toContain(
      "setup",
    );
  });

  test("a file that Agent does not write says why in words", () => {
    const source = (state: Source["state"], detail: string | null = null): Source => ({
      file: "t3.json",
      path: "/p/t3.json",
      state,
      detail,
      scripts: 0,
      reformats: false,
    });
    expect(sourceNote(source("absent"))).toBe("Not there yet; the first action you add creates it.");
    expect(sourceNote(source("ok"))).toBe("0 actions");
    expect(sourceNote({ ...source("ok"), scripts: 1 })).toBe("1 action");
    expect(sourceNote({ ...source("ok"), scripts: 2, reformats: true })).toBe("2 actions · saving rewrites its layout");
    expect(sourceNote(source("broken", "t3.json is not valid JSON."))).toBe("t3.json is not valid JSON.");
    expect(sourceNote(source("unsafe", "t3.json is a link."))).toBe("t3.json is a link.");
  });
});

describe("the contract with Rust", () => {
  test("the page expects exactly the keys the fixture of the Rust side has", () => {
    expect(Object.keys(contract.snapshot).sort()).toEqual([...SNAPSHOT_KEYS].sort());
    expect(Object.keys(contract.snapshot.scripts[0]).sort()).toEqual([...SCRIPT_KEYS].sort());
    expect(Object.keys(contract.snapshot.sources[0]).sort()).toEqual([...SOURCE_KEYS].sort());
    expect(Object.keys(contract.preview).sort()).toEqual([...PREVIEW_KEYS].sort());
    expect(Object.keys(contract.change.update.script).sort()).toEqual([...SCRIPT_INPUT_KEYS].sort());
    expect(Object.keys(formToInput(emptyForm())).sort()).toEqual([...SCRIPT_INPUT_KEYS].sort());
  });

  test("the sample change is what changeFor builds", () => {
    expect(changeFor({ kind: "update", id: "test" }, contract.change.update.script)).toEqual(contract.change.update);
  });
});
