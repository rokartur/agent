// The rules behind the project script editor, without the window: the form and what it sends, what it refuses before
// Rust is asked (Rust refuses the same, and has the last word), and how a review and a file read. Pure, so they test
// without a backend.

import type { IconName } from "../icons";
import { interpolate, msg, type Translate } from "./internationalization";
import type {
  Change,
  DiffLine,
  Effect,
  Icon,
  Preview,
  ScriptInput,
  ScriptView,
  Snapshot,
  Source,
} from "./project-settings-ipc";

export type { Change, DiffLine, Effect, Icon, Preview, ScriptInput, ScriptView, Snapshot, Source };

// The keys the page reads from each result, held against Rust's fixture by a test.
export const SNAPSHOT_KEYS = [
  "kind",
  "folder",
  "project",
  "revision",
  "sources",
  "scripts",
  "warnings",
  "max_scripts",
  "write_blocked",
  "setup",
  "cleanup",
  "worktree",
  "layout_error",
] as const;
export const SCRIPT_KEYS = [
  "id",
  "name",
  "command",
  "icon",
  "run_on_worktree_create",
  "wait_for_setup",
  "run_on_settle",
  "stop_on_settle",
  "preview_url",
  "auto_open_preview",
  "source",
  "fields",
  "approval",
] as const;
export const SOURCE_KEYS = ["file", "path", "state", "detail", "scripts", "reformats"] as const;
export const PREVIEW_KEYS = [
  "token",
  "file",
  "path",
  "creates_file",
  "unchanged",
  "diff",
  "effects",
  "needs_acknowledgement",
  "expires_in_ms",
] as const;
export const SCRIPT_INPUT_KEYS = [
  "name",
  "command",
  "icon",
  "run_on_worktree_create",
  "wait_for_setup",
  "run_on_settle",
  "stop_on_settle",
  "preview_url",
  "auto_open_preview",
] as const;

export const ICONS: { id: Icon; label: string; glyph: IconName }[] = [
  { id: "play", label: msg("Play"), glyph: "play" },
  { id: "test", label: msg("Test"), glyph: "circle-check" },
  { id: "lint", label: msg("Lint"), glyph: "search" },
  { id: "configure", label: msg("Configure"), glyph: "settings-2" },
  { id: "build", label: msg("Build"), glyph: "building-2" },
  { id: "debug", label: msg("Debug"), glyph: "square-terminal" },
];
export const actionGlyph = (icon: string): IconName => ICONS.find(({ id }) => id === icon)?.glyph ?? "play";

const NAME_MAX = 128;
const COMMAND_MAX = 8192;
const URL_MAX = 2048;

/** The form: text as typed, switches as set. */
export type Form = {
  name: string;
  command: string;
  icon: string;
  runOnWorktreeCreate: boolean;
  waitForSetup: boolean;
  runOnSettle: boolean;
  stopOnSettle: boolean;
  previewUrl: string;
  autoOpenPreview: boolean;
};

export type Problem = { field: "name" | "command" | "previewUrl" | "form"; message: string };

export const emptyForm = (): Form => ({
  name: "",
  command: "",
  icon: "play",
  runOnWorktreeCreate: false,
  waitForSetup: false,
  runOnSettle: false,
  stopOnSettle: false,
  previewUrl: "",
  autoOpenPreview: false,
});

export const formFromScript = (script: ScriptView): Form => ({
  name: script.name,
  command: script.command,
  icon: script.icon,
  runOnWorktreeCreate: script.run_on_worktree_create,
  waitForSetup: script.wait_for_setup,
  runOnSettle: script.run_on_settle,
  stopOnSettle: script.stop_on_settle,
  previewUrl: script.preview_url ?? "",
  autoOpenPreview: script.auto_open_preview,
});

/** What Rust is sent: trimmed, and with no option that means nothing without another (waiting needs a create script,
 *  opening the preview needs an address). */
export function formToInput(form: Form): ScriptInput {
  const url = form.previewUrl.trim();
  return {
    name: form.name.trim(),
    command: form.command.trim(),
    icon: form.icon,
    run_on_worktree_create: form.runOnWorktreeCreate,
    wait_for_setup: form.runOnWorktreeCreate && form.waitForSetup,
    run_on_settle: form.runOnSettle,
    stop_on_settle: form.stopOnSettle,
    preview_url: url === "" ? null : url,
    auto_open_preview: url !== "" && form.autoOpenPreview,
  };
}

type Entry = Record<string, unknown>;

/** The entries of `defaultProjectScripts`; null for text that is not a list of actions. */
export function actionEntries(text: string): Entry[] | null {
  if (!text.trim()) return [];
  try {
    const list: unknown = JSON.parse(text);
    const isEntry = (entry: unknown): entry is Entry =>
      typeof entry === "object" && entry !== null && "name" in entry && "command" in entry;
    return Array.isArray(list) && list.every(isEntry) ? list : null;
  } catch {
    return null;
  }
}

/** An entry as the list and the form read an action; `at` stands in for the id Rust gives it. */
export const scriptOfEntry = (entry: Entry, at: number): ScriptView => ({
  id: String(at),
  name: String(entry.name),
  command: String(entry.command),
  icon: typeof entry.icon === "string" ? entry.icon : "play",
  run_on_worktree_create: entry.runOnWorktreeCreate === true,
  wait_for_setup: entry.runOnWorktreeCreate === true && entry.async === false,
  run_on_settle: entry.runOnSettle === true,
  stop_on_settle: entry.stopOnSettle === true,
  preview_url: typeof entry.previewUrl === "string" ? entry.previewUrl : null,
  auto_open_preview: entry.autoOpenPreview === true,
  source: "",
  fields: "full",
  approval: null,
});

/** `entry` with what the form says, in the words of t3.json; the keys the form does not know stay. */
export function entryOfForm(form: Form, entry: Entry = {}): Entry {
  const input = formToInput(form);
  const next: Entry = { ...entry, name: input.name, command: input.command, icon: input.icon };
  const set = (key: string, on: boolean, value: unknown = true) => {
    if (on) next[key] = value;
    else delete next[key];
  };
  set("runOnWorktreeCreate", input.run_on_worktree_create);
  set("async", input.wait_for_setup, false);
  set("runOnSettle", input.run_on_settle);
  set("stopOnSettle", input.stop_on_settle);
  set("previewUrl", input.preview_url !== null, input.preview_url);
  set("autoOpenPreview", input.auto_open_preview);
  return next;
}

export type Mode = { kind: "add" } | { kind: "update"; id: string } | { kind: "delete"; id: string };

export function changeFor(mode: Mode, script: ScriptInput): Change {
  switch (mode.kind) {
    case "add":
      return { kind: "add", script };
    case "update":
      return { kind: "update", id: mode.id, script };
    case "delete":
      return { kind: "delete", id: mode.id };
  }
}

/** Whether the form differs from where it started; trailing blanks do not count. */
export const isDirty = (form: Form, initial: Form): boolean =>
  JSON.stringify(formToInput(form)) !== JSON.stringify(formToInput(initial));

/** What the form can edit for `script`: an action of agent.json holds a name and a command only. */
export function fieldsOf(script: ScriptView | null): { extra: boolean; reason: string | null } {
  if (script?.fields !== "basic") return { extra: true, reason: null };
  return {
    extra: false,
    reason: msg(
      "This action lives in agent.json, which holds a name and a command only. Add it to t3.json to choose an icon, run it on worktree creation or settle, or open a preview.",
    ),
  };
}

/** A control character: below a space, or DEL. Counted by code point instead of by a pattern, so no range of them has to
 *  be written into a regular expression. */
const hasControl = (text: string): boolean =>
  [...text].some((c) => (c.codePointAt(0) ?? 0) < 32 || c.codePointAt(0) === 127);

function validUrl(url: string): boolean {
  const rest = url.startsWith("https://") ? url.slice(8) : url.startsWith("http://") ? url.slice(7) : null;
  return (
    rest !== null &&
    rest !== "" &&
    !rest.startsWith("/") &&
    url.length <= URL_MAX &&
    !/\s/u.test(url) &&
    !hasControl(url)
  );
}

/** What Rust would refuse, said before it is asked. A value the action already has is not held to a limit. */
export function validateForm(
  form: Form,
  context: { scripts: ScriptView[]; editing: ScriptView | null; max: number },
  t: Translate = interpolate,
): Problem | null {
  const { scripts, editing } = context;
  if (!editing && scripts.length >= context.max) {
    return {
      field: "form",
      message: t("A project holds at most {max} actions; delete one first.", { max: context.max }),
    };
  }
  const input = formToInput(form);
  if (input.name === "") return { field: "name", message: t("A name is required.") };
  if (input.command === "") return { field: "command", message: t("A command is required.") };
  if (editing?.name !== input.name) {
    if (hasControl(input.name))
      return { field: "name", message: t("The name cannot contain line breaks or other control characters.") };
    if ([...input.name].length > NAME_MAX)
      return { field: "name", message: t("The name is longer than {max} characters.", { max: NAME_MAX }) };
    if (scripts.some((script) => script.id !== editing?.id && script.name.toLowerCase() === input.name.toLowerCase())) {
      return {
        field: "name",
        message: t("Another action is already called {name}. Pick a different name.", { name: input.name }),
      };
    }
  }
  if (editing?.command !== input.command && [...input.command].length > COMMAND_MAX) {
    return {
      field: "command",
      message: t("The command is longer than {max} characters. Put it in a script file and run that.", {
        max: COMMAND_MAX,
      }),
    };
  }
  if (input.preview_url !== null && editing?.preview_url !== input.preview_url && !validUrl(input.preview_url)) {
    return {
      field: "previewUrl",
      message: t("The preview URL must be an http:// or https:// address without spaces."),
    };
  }
  return null;
}

const ORDER = { danger: 0, warning: 1, info: 2 } as const;

/** Dangers first, then warnings, then the rest; Rust's order inside each group. */
export const sortEffects = (effects: Effect[]): Effect[] =>
  [...effects].sort((a, b) => ORDER[a.level] - ORDER[b.level]);

export function diffMark(line: DiffLine): { mark: string; label: string } {
  switch (line.kind) {
    case "add":
      return { mark: "+", label: msg("added") };
    case "remove":
      return { mark: "−", label: msg("removed") };
    case "skip":
      return { mark: "…", label: msg("skipped") };
    default:
      return { mark: " ", label: msg("unchanged") };
  }
}

export function reviewButton(
  preview: Pick<Preview, "creates_file" | "unchanged" | "needs_acknowledgement">,
  mode: Mode,
): string {
  if (preview.unchanged) return msg("Nothing to save");
  if (preview.needs_acknowledgement) return msg("Delete action");
  if (preview.creates_file) return msg("Create t3.json and save");
  return mode.kind === "add" ? msg("Save action") : msg("Save changes");
}

/** A save that cannot go on from the same review: the files moved, or the review is gone. The draft stays; the page
 *  reads again and asks for a new review. */
export const needsFreshReview = (message: string): boolean => /changed since|review is gone/i.test(message);

/** Where a script stands with the approval its exact text needs, or null when it runs only when the user runs it. */
export function approvalNote(script: ScriptView): string | null {
  if (!script.approval) return null;
  const { of, approved } = script.approval;
  if (of === "setup")
    return approved
      ? msg("its setup script is approved")
      : msg("its setup script is not approved yet; it does not run until you approve that exact text");
  if (of === "command")
    return approved
      ? msg("its command is approved")
      : msg("its command is not approved yet; it does not run until you approve that exact text");
  return approved
    ? msg("its command and setup script are approved")
    : msg("its command and setup script are not approved yet; they do not run until you approve that exact text");
}

export function sourceNote(source: Source, t: Translate = interpolate): string {
  switch (source.state) {
    case "absent":
      return t("Not there yet; the first action you add creates it.");
    case "ok": {
      const count = source.scripts === 1 ? t("1 action") : t("{count} actions", { count: source.scripts });
      return source.reformats ? `${count} · ${t("saving rewrites its layout")}` : count;
    }
    default:
      return source.detail ?? t("Agent cannot read this file.");
  }
}

/** A snapshot that cannot be saved to, in a sentence; null when it can. */
export const blockedReason = (snapshot: Snapshot): string | null => snapshot.write_blocked;
