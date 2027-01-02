// The providers page and the usage-limit banner: the types `ade/host/src/providers.rs` serializes, written by hand
// like the worktrees module's, and the logic both share. Nothing here calls the backend or renders, so it runs in
// unit tests. Models are never listed here: they come from the agents through `provider_status`.
import type { Limit_Serialize as Limit, Limits_Serialize as Limits, SessionReply } from "./bindings";
import { msg, translate } from "./internationalization";

export type { Limit, Limits };

/** How the window runs a provider's agent. */
export type RunPath = "codex" | "acp" | "copilot" | "terminal" | "agent_serve";
/** Where a provider's models come from. */
export type ModelSource = "codex" | "copilot" | "fx" | "kiro" | "session" | "agent_cli" | "none";
export type Health = "unknown" | "ready" | "warning" | "error" | "disabled" | "missing";
export type AuthState = "unknown" | "signed_in" | "signed_out";
export type FailoverMode = "off" | "ask" | "auto";
export type AllLimited = "wait" | "stop" | "fallback";
export type AuthAction = "login" | "logout";

/** A variable an agent's settings add: where its value comes from, never the value. */
export interface EnvVar {
  name: string;
  source: "keychain" | "1password" | "value" | (string & {});
  /** The name says it holds a secret: a new value must be a `keychain:` or `op://` reference. */
  secret: boolean;
}

export interface ProviderEntry {
  accent?: string;
  project_enabled?: Record<string, boolean>;
  id: string;
  name: string;
  /** T3's driver for the same provider, when T3 has one. */
  t3: string | null;
  custom: boolean;
  /** The window offers it: Agent and Antigravity, or every one with `providers.showAll`. Older hosts do not say. */
  offered?: boolean;
  run: RunPath;
  /** What `start_session` and `switch_agent` take: the agent's settings and account apply at its start. */
  command: string[];
  /** What then runs, with the settings' command and arguments. */
  runs: string[];
  program: string;
  /** Where the program is; null when it is not installed. */
  path: string | null;
  install: string;
  enabled: boolean;
  accounts_supported: boolean;
  /** In failover order. */
  accounts: string[];
  /** New sessions start under it; empty is the agent's own login. */
  default_account: string;
  can_login: boolean;
  can_logout: boolean;
  login_methods: string[];
  models: ModelSource;
  env: EnvVar[];
  note: string;
}

export interface FailoverPolicy {
  mode: FailoverMode;
  when_all_limited: AllLimited;
  /** After an automatic switch, send the prompt the limit stopped once more. */
  resume: boolean;
  /** The provider id a session falls back to; empty for none. */
  fallback: string;
}

export interface ProvidersView {
  providers: ProviderEntry[];
  failover: FailoverPolicy;
  providers_locked: boolean;
  agents_locked: boolean;
  max_mode: string;
}

export interface Auth {
  state: AuthState;
  method: string;
  email: string;
  plan: string;
}

export interface Model {
  id: string;
  name: string;
  description: string;
  default: boolean;
  efforts: string[];
  default_effort: string;
}

export interface Step {
  name: string;
  ok: boolean;
  detail: string;
}

export interface ProviderStatus {
  id: string;
  account: string;
  /** Milliseconds since the Unix epoch. */
  checked_at: number;
  health: Health;
  headline: string;
  version: string;
  auth: Auth;
  models: Model[];
  limits: Limits | null;
  steps: Step[];
}

export type ProviderChange =
  | { type: "enable"; id: string; enabled: boolean }
  | { type: "add_account"; id: string; name: string }
  | { type: "remove_account"; id: string; name: string }
  | { type: "default_account"; id: string; name: string }
  | { type: "move_account"; id: string; name: string; to: number }
  | { type: "add_custom"; name: string; command: string[] }
  | { type: "remove_custom"; name: string }
  | { type: "failover"; policy: FailoverPolicy }
  | { type: "set_env"; id: string; name: string; value: string }
  | { type: "remove_env"; id: string; name: string }
  | { type: "reset"; id: string };

/** Closes a sign-in's dialog ignores: the browser of an OAuth sign-in takes the focus, and a press beside the dialog is
 * no request to end a sign-in half done. Its close button and Escape still close it. */
export const KEEPS_SIGN_IN_OPEN = new Set(["outside-press", "window-blur", "focus-out"]);

/** The agent's own CLI for an app terminal: it holds no secret. */
export interface TerminalCommand {
  command: string[];
  title: string;
  hint: string;
}

export interface AccountLimits {
  name: string;
  current: boolean;
  limits: Limits | null;
  limited: boolean;
  /** Seconds since the Unix epoch; 0 when unknown. */
  resets_at: number;
}

export type Suggestion =
  | { type: "switch_model"; model: string }
  | { type: "none" }
  | { type: "switch_account"; account: string }
  | { type: "wait"; until: number }
  | { type: "switch_agent"; name: string; command: string[] }
  | { type: "stop" };

export interface SessionLimits {
  session: string;
  agent: string;
  account: string;
  /** An Agent CLI session: the CLI switches its accounts itself, through `/account`. */
  agent_cli: boolean;
  /** The session runs `agent serve`: `/account`, `/model` and `/usage` reach its CLI through `sessionAction`. */
  slash_commands: boolean;
  accounts_supported: boolean;
  /** Codex on the account's ChatGPT connection: `limits` names no window. */
  chatgpt: boolean;
  limits: Limits | null;
  seq: number;
  /** Seconds since the Unix epoch; 0 when unknown. */
  resets_at: number;
  running: boolean;
  accounts: AccountLimits[];
  policy: FailoverPolicy;
  suggestion: Suggestion;
}

/** The chat's session when the providers page was opened from one. */
export interface SessionLink {
  id: string;
  /** The agent it runs, by the name the providers list gives it. */
  agent: string;
  account: string;
  agentCli: boolean;
  /** It runs `agent serve`: `/account`, `/model` and `/usage` reach its CLI. */
  slashCommands: boolean;
  running: boolean;
}

export function sessionLink(limits: SessionLimits | undefined): SessionLink | null {
  if (!limits) return null;
  return {
    id: limits.session,
    agent: limits.agent,
    account: limits.account,
    agentCli: limits.agent_cli,
    slashCommands: limits.slash_commands,
    running: limits.running,
  };
}

export type Done =
  | { type: "switched_model"; model: string }
  | { type: "nothing"; reason: string }
  | { type: "switched_account"; from: string; to: string }
  | { type: "switched_agent"; name: string };

/** The prompt a usage limit stopped before its turn ended well. */
export interface Resend {
  text: string;
  attachments: string[];
  /** What its turn did before the limit that a second run may do twice, one line each; empty when it only looked. */
  actions: string[];
  /** A new draft waits in the session's composer. Sending the prompt again leaves it as it is. */
  draft: boolean;
}

export interface FailoverOutcome {
  done: Done;
  /** The stopped prompt, for the window to send once more right away: nothing of its turn could happen twice. */
  resend: Resend | null;
  /** The stopped prompt, sent once more only when the user confirms it: its turn acted, or a new draft waits. */
  confirm: Resend | null;
  limits: SessionLimits;
}

/** The providers the window offers, Agent first. The rest of `view` is there for the threads they began. */
export function offeredProviders(view: ProvidersView | undefined) {
  if (!view || view.providers.every((entry) => entry.offered !== false)) return view?.providers ?? [];
  const offered = view.providers.filter((entry) => entry.offered !== false);
  return offered.sort((a, b) => Number(b.id === "agent-serve") - Number(a.id === "agent-serve"));
}

/** The agents a session can start, in the same shape as `agents_on_path`: on, installed, any way the window runs
 * them. */
export function providerAgents(view: ProvidersView, project?: string): { name: string; command: string[] }[] {
  return view.providers
    .filter(
      (entry) => (project ? (entry.project_enabled?.[project] ?? entry.enabled) : entry.enabled) && entry.path !== null,
    )
    .map((entry) => ({ name: entry.name, command: entry.command }));
}

export type Tone = "neutral" | "success" | "info" | "warning" | "danger";

export const HEALTH: Record<Health, { label: string; tone: Tone }> = {
  unknown: { label: msg("Not checked"), tone: "neutral" },
  ready: { label: msg("Ready"), tone: "success" },
  warning: { label: msg("Needs attention"), tone: "warning" },
  error: { label: msg("Error"), tone: "danger" },
  disabled: { label: msg("Off"), tone: "neutral" },
  missing: { label: msg("Not installed"), tone: "neutral" },
};

export const RUN_PATH: Record<RunPath, string> = {
  codex: msg("Codex app server"),
  acp: "Agent Client Protocol",
  copilot: msg("GitHub Copilot's own server"),
  terminal: msg("Runs in a terminal"),
  agent_serve: msg("Built into this app"),
};

export const MODEL_SOURCE: Record<ModelSource, string> = {
  codex: msg("Codex lists its models."),
  copilot: msg("GitHub Copilot lists the models of the signed-in account."),
  fx: msg("fx lists the models of its backends."),
  kiro: msg("Kiro lists the models of the signed-in account."),
  session: msg("The agent names its models when a thread starts. Load models starts it once to read them."),
  agent_cli: msg("Agent keeps its own models: /model in an Agent thread."),
  none: msg("The agent picks its model in its own terminal."),
};

/** The empty account is the agent's own config directory, as `~/.codex`. */
export const accountLabel = (name: string) => name || translate("Default login");

/** The buttons of a CLI's sign-in methods, as T3 words them. */
export function methodLabel(method: string): string {
  const labels: Record<string, string> = {
    device: msg("Sign in with a device code"),
    claudeai: msg("Sign in with Claude.ai"),
    console: msg("Sign in with the Anthropic Console"),
    sso: msg("Sign in with SSO"),
  };
  return labels[method] ? translate(labels[method]) : translate("Sign in with {method}", { method });
}

/** One line of what a probe found of the sign-in. */
export function authText(auth: Auth | undefined): string {
  if (!auth) return translate("Not checked yet");
  switch (auth.state) {
    case "signed_in": {
      let who = translate("Signed in");
      if (auth.email) who = translate("Signed in as {name}", { name: auth.email });
      else if (auth.method) who = translate("Signed in with {method}", { method: auth.method });
      return auth.plan ? `${who} · ${auth.plan}` : who;
    }
    case "signed_out":
      return translate("Not signed in");
    case "unknown":
      return translate("The CLI does not say whether it is signed in");
  }
}

/** The account the detail shows: the one picked while it is still listed, else the default for new sessions. */
export function shownAccount(entry: ProviderEntry, picked: string | undefined): string {
  if (picked !== undefined && (picked === "" || entry.accounts.includes(picked))) return picked;
  return entry.default_account;
}

/** The line the list shows under a provider's name: the probe's, else what settings and `PATH` already say. A check
 * that failed (`failure`) says so instead of waiting for one. */
export function rowStatus(
  entry: ProviderEntry,
  status: ProviderStatus | undefined,
  failure = "",
): { text: string; health: Health } {
  if (!entry.enabled) return { text: translate("Turned off"), health: "disabled" };
  if (entry.path === null) return { text: translate("Not installed"), health: "missing" };
  if (status) return { text: translate(status.headline), health: status.health };
  if (failure) return { text: failure, health: "error" };
  return { text: translate("Checking…"), health: "unknown" };
}

/** Where a variable's value comes from, as the page names it. */
export function sourceLabel(variable: EnvVar): string {
  if (variable.source === "keychain") return translate("Keychain");
  if (variable.source === "1password") return "1Password";
  return variable.secret ? translate("Plain value: move it to the Keychain") : translate("Value");
}

/** A model's reasoning efforts, its default marked: "Reasoning: low, medium (default), high". */
export function effortsText(model: Model): string {
  if (model.efforts.length === 0) return "";
  const efforts = model.efforts.map((effort) =>
    effort === model.default_effort ? translate("{effort} (default)", { effort }) : effort,
  );
  return `${translate("Reasoning")}: ${efforts.join(", ")}`;
}

/** The fill of a limit bar: past 80 % it warns, at 100 % the limit is reached. */
export function limitTone(used: number): Tone {
  if (used >= 100) return "danger";
  if (used >= 80) return "warning";
  return "neutral";
}

/** "5-hour window" for `5h`, as the agents name their windows. */
export function windowName(window: string): string {
  const match = /^(\d+)([mhd])$/.exec(window);
  if (!match) return window ? translate("{name} window", { name: window }) : translate("Window");
  const named = {
    m: msg("{count}-minute window"),
    h: msg("{count}-hour window"),
    d: msg("{count}-day window"),
  }[match[2] as "m" | "h" | "d"];
  return translate(named, { count: match[1] });
}

/** When `resetsAt` (seconds) comes, from `now` (milliseconds): "resets in 2 h 5 min"; empty when unknown. */
export function formatReset(resetsAt: number, now: number): string {
  if (!resetsAt) return "";
  const minutes = Math.ceil((resetsAt * 1000 - now) / 60_000);
  if (minutes <= 0) return translate("resets now");
  const hours = Math.floor(minutes / 60);
  const days = Math.floor(hours / 24);
  let time = `${minutes} min`;
  if (days > 0) time = hours % 24 ? `${days} d ${hours % 24} h` : `${days} d`;
  else if (hours > 0) time = minutes % 60 ? `${hours} h ${minutes % 60} min` : `${hours} h`;
  return translate("resets in {time}", { time });
}

/** "checked 3 min ago" for the time of a probe. */
export function formatChecked(checkedAt: number, now: number): string {
  const seconds = Math.max(0, Math.round((now - checkedAt) / 1000));
  if (seconds < 60) return translate("checked just now");
  const minutes = Math.round(seconds / 60);
  const time = minutes < 60 ? `${minutes} min` : `${Math.round(minutes / 60)} h`;
  return translate("checked {time} ago", { time });
}

/** The used percent shown for a window: whole, between 0 and 100. A percent JSON cannot carry (NaN) arrives as null. */
export const usedPercent = (limit: Limit) => Math.min(100, Math.max(0, Math.round(limit.used ?? 0)));

/** What the banner says the session can do next. */
export function suggestionText(suggestion: Suggestion, now: number): string {
  switch (suggestion.type) {
    case "switch_account":
      return translate("Switch to {name}", { name: accountLabel(suggestion.account) });
    case "switch_model":
      return translate("Switch to model {model}", { model: suggestion.model });
    case "switch_agent":
      return translate("Switch to {name}", { name: suggestion.name });
    case "wait":
      return suggestion.until
        ? translate("Every account is limited: {reset}", { reset: formatReset(suggestion.until, now) })
        : translate("Every account is limited.");
    case "stop":
      return translate("Every account is limited.");
    case "none":
      return "";
  }
}

/** What the banner says once the failover ran: where the session moved, or why it stayed. */
export function outcomeText(outcome: FailoverOutcome): string {
  switch (outcome.done.type) {
    case "switched_account":
      return movedText(outcome.done.to) + resumeText(outcome);
    case "switched_model":
      return translate("Switched to model {model}.", { model: outcome.done.model }) + resumeText(outcome);
    case "switched_agent":
      return (
        translate("Moved to {name}: the next prompt carries the conversation so far.", { name: outcome.done.name }) +
        resumeText(outcome)
      );
    case "nothing":
      return outcome.done.reason;
  }
}

/** What the banner says once the thread moved to another account of its agent. */
export const movedText = (account: string) =>
  translate("Moved to {name}: the next prompt runs there.", { name: accountLabel(account) });

/** What becomes of the prompt the limit stopped, after a switch. */
function resumeText(outcome: FailoverOutcome): string {
  if (outcome.resend) return ` ${translate("Sending the prompt the limit stopped once more.")}`;
  if (outcome.confirm) return ` ${translate("The prompt the limit stopped goes once more only if you confirm it.")}`;
  return "";
}

/** How many actions of a stopped turn the banner lists before it counts the rest. */
export const ACTIONS_LISTED = 4;

/** The actions of a stopped turn as the banner lists them: the first few, then how many more there are. */
export function listedActions(actions: string[]): string[] {
  const more = actions.length - ACTIONS_LISTED;
  return more > 0 ? [...actions.slice(0, ACTIONS_LISTED), translate("and {count} more", { count: more })] : actions;
}

/** Why the window asks before it sends the stopped prompt once more; the actions follow the first line. */
export function confirmLines(resend: Resend): string[] {
  const lines: string[] = [];
  if (resend.actions.length > 0) {
    lines.push(
      translate("Its turn already did this before the limit stopped it, and sending it again may do it twice:"),
    );
  }
  if (resend.draft) lines.push(translate("A new draft waits in the composer. Sending this prompt leaves it as it is."));
  return lines;
}

/** The stopped prompt as the banner quotes it: its first line, or what it attached. */
export function promptLine(resend: Resend): string {
  const line = resend.text
    .split("\n")
    .map((part) => part.trim())
    .find(Boolean);
  if (line) return line;
  return resend.attachments.length === 1
    ? translate("One attachment")
    : translate("{count} attachments", { count: resend.attachments.length });
}

/** The message of a refused command: Tauri rejects with the command's own error text. */
export function failureText(failure: unknown): string {
  return failure instanceof Error ? failure.message : String(failure);
}

/** Why the stopped prompt was not sent again, under the banner's "not sent again": nothing retries it. */
export function resendFailed(failure: unknown): string {
  const why = failureText(failure).trim() || translate("The window refused it.");
  const said = /[.!?]$/.test(why) ? why : `${why}.`;
  return `${said} ${translate("It is not retried, so nothing runs twice, and your draft stays as it is.")}`;
}

/** The limit banner shows for the latest limits record that says a limit is reached, once the user has not hidden
 * it. */
export function bannerShows(limits: SessionLimits | undefined, dismissed: number): limits is SessionLimits {
  return !!limits?.limits?.reached && limits.seq > dismissed;
}

/** An account of Agent CLI's `/account` panel: `✓ openai · work · working`, picked with
 * `/account ["openai","work"]`. */
export interface CliAccount {
  provider: string;
  name: string;
  state: string;
  current: boolean;
  command: string;
}

export function cliAccounts(reply: SessionReply): CliAccount[] {
  const accounts: CliAccount[] = [];
  for (const choice of reply.choices ?? []) {
    if (!choice.command.startsWith("/account ")) continue;
    let picked: unknown;
    try {
      picked = JSON.parse(choice.command.slice("/account ".length));
    } catch {
      continue;
    }
    if (!Array.isArray(picked) || picked.length !== 2 || !picked.every((part) => typeof part === "string")) continue;
    const current = choice.label.startsWith("✓ ");
    const state = choice.label.split(" · ").at(-1) ?? "";
    accounts.push({ provider: picked[0], name: picked[1], state, current, command: choice.command });
  }
  return accounts;
}

/** A model of Agent CLI's `/model` panel, picked with its command. */
export interface CliChoice {
  label: string;
  command: string;
}

export function cliModels(reply: SessionReply): CliChoice[] {
  return (reply.choices ?? []).filter((choice) => choice.command.startsWith("/model "));
}

/** The arguments of a local ACP command, one a line, as T3's "Local ACP command" takes them: no shell, no quoting.
 * A line keeps its spaces, which can belong to the argument; a pasted Windows line ending does not. */
export function commandLines(program: string, args: string): string[] {
  const rest = args
    .split("\n")
    .map((line) => line.replace(/\r$/, ""))
    .filter((line) => line.trim() !== "");
  return [program.trim(), ...rest];
}

/** A provider's diagnostics for "Copy diagnostics". The window has already redacted the steps and written the home
 * folder as `~`; no variable's value is in the view. */
export function diagnostics(entry: ProviderEntry, status: ProviderStatus | undefined): string {
  const lines = [
    `${entry.name} (${entry.id}${entry.t3 ? `, T3 ${entry.t3}` : ""})`,
    `Runs: ${RUN_PATH[entry.run]} · ${entry.runs.join(" ")}`,
    `Program: ${entry.path ?? `${entry.program} is not on PATH`}`,
    `On: ${entry.enabled ? "yes" : "no"}`,
  ];
  if (status) {
    lines.push(
      `Account: ${status.account || "Default login"}`,
      `Health: ${HEALTH[status.health].label} · ${status.headline}`,
    );
    if (status.version) lines.push(`Version: ${status.version}`);
    lines.push(`Checked: ${new Date(status.checked_at).toISOString()}`);
    for (const step of status.steps) lines.push(`${step.ok ? "ok  " : "fail"} ${step.name}: ${step.detail}`);
  }
  return lines.join("\n");
}

/** The index a list key moves to among `count` rows, or null for another key. */
export function moveIndex(key: string, index: number, count: number): number | null {
  if (count === 0) return null;
  switch (key) {
    case "ArrowDown":
      return Math.min(count - 1, index + 1);
    case "ArrowUp":
      return Math.max(0, index - 1);
    case "Home":
      return 0;
    case "End":
      return count - 1;
    default:
      return null;
  }
}

/** The brand mark of a provider, from `ade/assets/brands`; undefined when there is none. */
export function brandOf(id: string): string | undefined {
  const marks: Record<string, string> = {
    codex: "openai",
    "codex-terminal": "openai",
    claudeAgent: "claude",
    "claude-terminal": "claude",
    cursor: "cursor",
    opencode: "opencode",
    gemini: "geminicli",
    antigravity: "gemini",
    qwen: "qwen",
    vibe: "mistral",
    agent: "agent",
    "agent-serve": "agent",
  };
  return marks[id];
}
