// Settings → Tools: what the page derives from the view Rust sends, kept apart from React so it can be tested. The
// form never holds a secret it did not get typed: a hidden value stays a marker until the user replaces it, and the
// save sends "keep" for it, so Rust copies the stored value without it passing through the page.
import { msg, translate } from "./internationalization";
import type {
  FoundServer,
  McpArgInput,
  McpSaveInput,
  McpScope,
  McpServerRow,
  McpSpecView,
  PluginSettingValue,
  SkillRow,
} from "./tool-settings-ipc";

/** What an argument line holding a hidden value shows; keeping the line keeps the value. */
export const HIDDEN = "••••";

export type Transport = "stdio" | "http";

export type PairDraft = {
  /** Stable key for React and focus, not saved. */
  id: number;
  name: string;
  value: string;
  /** The stored value is hidden: an empty `value` keeps it, typing replaces it. */
  saved: boolean;
};

export type ServerDraft = {
  name: string;
  scope: McpScope;
  transport: Transport;
  command: string;
  /** One argument per line; a line of `HIDDEN` keeps the hidden argument in that order. */
  args: string;
  cwd: string;
  url: string;
  /** The stored URL is masked: unchanged, it is kept. */
  urlHidden: boolean;
  env: PairDraft[];
  headers: PairDraft[];
  enabled: boolean;
  /** A command server starts with the thread, not at the first use of its tools. */
  eager: boolean;
  /** Keys the form does not edit, kept on save. */
  extraKeys: string[];
};

let nextPairId = 1;

export function pairDraft(name = "", value = "", saved = false): PairDraft {
  return { id: nextPairId++, name, value, saved };
}

export function emptyDraft(scope: McpScope): ServerDraft {
  return {
    name: "",
    scope,
    transport: "stdio",
    command: "",
    args: "",
    cwd: "",
    url: "",
    urlHidden: false,
    env: [],
    headers: [],
    enabled: true,
    eager: false,
    extraKeys: [],
  };
}

/** The form for an existing entry, or for a server found in another agent's config. */
export function draftFromSpec(name: string, scope: McpScope, spec: McpSpecView): ServerDraft {
  return {
    name,
    scope,
    transport: spec.transport === "http" ? "http" : "stdio",
    command: spec.command,
    args: spec.args.map((arg) => (arg.hidden ? HIDDEN : arg.value)).join("\n"),
    cwd: spec.cwd,
    url: spec.url,
    urlHidden: spec.url_hidden,
    env: spec.env.map((pair) => pairDraft(pair.name, pair.value, pair.hidden)),
    headers: spec.headers.map((pair) => pairDraft(pair.name, pair.value, pair.hidden)),
    enabled: spec.enabled,
    eager: spec.eager,
    extraKeys: spec.extra_keys,
  };
}

/** A found server starts as a new entry: nothing it hid is kept, so hidden values must be typed. */
export function draftFromFound(found: FoundServer, scope: McpScope): ServerDraft {
  const draft = draftFromSpec(found.name, scope, found.draft);
  return {
    ...draft,
    url: found.draft.url_hidden ? "" : draft.url,
    urlHidden: false,
    env: draft.env.map((pair) => ({ ...pair, saved: false })),
    headers: draft.headers.map((pair) => ({ ...pair, saved: false })),
    extraKeys: [],
  };
}

export type DraftProblem = { field: "name" | "command" | "url" | "pairs"; message: string };

const NAME = /^[A-Za-z0-9_-]{1,48}$/;

/** The first thing the Rust side would refuse, said where the field is. `taken` are names already in the file. */
export function draftProblem(draft: ServerDraft, taken: readonly string[], editing: boolean): DraftProblem | null {
  const name = draft.name.trim();
  if (!NAME.test(name) || name.includes("__"))
    return { field: "name", message: msg("Use up to 48 letters, digits, - and _, without __.") };
  if (taken.includes(name)) return { field: "name", message: msg("This file already has a server with this name.") };
  if (draft.transport === "stdio" && !draft.command.trim())
    return { field: "command", message: msg("Enter the command that starts the server.") };
  if (draft.transport === "http") {
    const url = draft.url.trim();
    if (!(editing && draft.urlHidden && url === draft.url) && !/^(https?:\/\/|\$\{)/.test(url))
      return { field: "url", message: url ? msg("Enter an http:// or https:// URL.") : msg("Enter the server's URL.") };
  }
  const pairs = draft.transport === "http" ? draft.headers : draft.env;
  const names = pairs.map((pair) => pair.name.trim());
  if (names.some((pairName) => !pairName))
    return { field: "pairs", message: msg("Give each one a name, or remove it.") };
  if (new Set(names).size !== names.length) return { field: "pairs", message: msg("A name is listed twice.") };
  if (pairs.some((pair) => !pair.saved && pair.value === "" && !editing))
    return { field: "pairs", message: msg("Enter a value, or remove it.") };
  return null;
}

/** The argument lines as the save sends them: a `HIDDEN` line keeps the next hidden argument of the entry. */
export function argInputs(lines: string, spec: McpSpecView | null): McpArgInput[] {
  const hidden = (spec?.args ?? []).flatMap((arg, index) => (arg.hidden ? [index] : []));
  let next = 0;
  return lines
    .split("\n")
    .map((line) => line.replace(/\r$/, ""))
    .filter((line) => line.trim() !== "")
    .map((line): McpArgInput => {
      if (line === HIDDEN && next < hidden.length) return { kind: "keep", index: hidden[next++] };
      return { kind: "set", value: line };
    });
}

export function saveInput(
  draft: ServerDraft,
  project: string | undefined,
  original: { scope: McpScope; name: string; spec: McpSpecView } | null,
): McpSaveInput {
  const pairs = (list: PairDraft[]) =>
    list.map((pair) => ({ name: pair.name.trim(), value: pair.saved && pair.value === "" ? null : pair.value }));
  const urlKept = !!original && draft.urlHidden && draft.url === original.spec.url;
  return {
    project: project ?? null,
    scope: draft.scope,
    original: original && { scope: original.scope, name: original.name },
    name: draft.name.trim(),
    transport: draft.transport,
    command: draft.command.trim(),
    args: draft.transport === "stdio" ? argInputs(draft.args, original?.spec ?? null) : [],
    cwd: draft.transport === "stdio" ? draft.cwd.trim() : "",
    env: draft.transport === "stdio" ? pairs(draft.env) : [],
    url: draft.transport === "http" ? (urlKept ? null : draft.url.trim()) : null,
    headers: draft.transport === "http" ? pairs(draft.headers) : [],
    enabled: draft.enabled,
    eager: draft.transport === "stdio" && draft.eager,
  };
}

export type Tone = "neutral" | "success" | "info" | "warning" | "danger";

type ServerState = {
  label: string;
  tone: Tone;
  detail: string;
  values?: Record<string, string>;
  /** Nothing to say: the server is on and wants nothing. */
  quiet?: boolean;
};

/** The row's state in words, most pressing first, as T3's server rows put it. */
export function serverState(row: McpServerRow): ServerState {
  if (row.error) return { label: msg("Not supported"), tone: "danger", detail: row.error };
  if (row.approval && !row.approval.approved)
    return {
      label: msg("Needs approval"),
      tone: "warning",
      detail: msg("The project's files choose what this server runs. It stays off until you approve this entry."),
    };
  if (!row.file_enabled)
    return { label: msg("Off in its file"), tone: "neutral", detail: msg('Its file sets "enabled": false.') };
  if (row.project_off)
    return {
      label: msg("Off in this project"),
      tone: "neutral",
      detail: msg("The project's .agents/mcp.json turns it off."),
    };
  if (row.disabled) return { label: msg("Off"), tone: "neutral", detail: msg("Turned off in disabled_mcp.") };
  if (row.missing_env.length)
    return {
      label: msg("Missing variables"),
      tone: "warning",
      detail: msg("Not set in this app's environment: {names}. The CLI sends them as empty text."),
      values: { names: row.missing_env.join(", ") },
    };
  if (row.signed_in)
    return { label: msg("Signed in"), tone: "success", detail: msg("A login is stored in ~/.agents/mcp-auth.json.") };
  return { label: msg("On"), tone: "success", detail: msg("Threads get it when they start."), quiet: true };
}

/** A server that cannot start as it is, or that waits for the user's yes. */
export function needsAttention(row: McpServerRow): boolean {
  const { tone } = serverState(row);
  return tone === "warning" || tone === "danger";
}

export const SCOPE_LABEL: Record<McpScope, string> = {
  global: "~/.agents/mcp.json",
  project: ".mcp.json",
  project_agents: ".agents/mcp.json",
};

export function isProjectScope(scope: McpScope): boolean {
  return scope !== "global";
}

/** Rows of one search, by name, description, path or repo. */
export function matchesSkill(skill: SkillRow, query: string): boolean {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  const text = `${skill.name} ${skill.description} ${skill.source ?? ""}`.toLowerCase();
  return words.every((word) => text.includes(word));
}

export function skillState(skill: SkillRow): { label: string; tone: Tone } {
  if (skill.profiles.length && !skill.enabled) return { label: msg("Profile off"), tone: "neutral" };
  if (skill.profiles.length) return { label: msg("Profile on"), tone: "info" };
  if (skill.disabled) return { label: msg("Hidden"), tone: "neutral" };
  return { label: msg("On"), tone: "success" };
}

export function pluginValueText(value: PluginSettingValue): string {
  if (value.kind === "hidden") return "";
  return String(value.value);
}

/** Splits a comma or space list, as the LSP extension and root fields take it. */
export function listOf(text: string): string[] {
  return text
    .split(/[\s,]+/)
    .map((item) => item.trim())
    .filter(Boolean);
}

/** The project folder's last part, for headings. */
export function folderName(path: string): string {
  return (
    path
      .replace(/[\\/]+$/, "")
      .split(/[\\/]/)
      .pop() || path
  );
}

export function errorText(error: unknown): string {
  if (typeof error === "string" && error.trim()) return error;
  if (error instanceof Error && error.message.trim()) return error.message;
  return translate("It failed without saying why.");
}
