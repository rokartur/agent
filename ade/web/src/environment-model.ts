// What the environments page says about a host, a job and a weight, kept apart from React so it can be tested alone.
// Rust decides what is valid and what runs; this only words what Rust reported.
import type { EnvironmentsView, HostView, JobEvent, LocalView } from "./environment-ipc";
import { msg, translate, type Translate } from "./internationalization";

export type Tone = "neutral" | "success" | "info" | "warning" | "danger";
export type Status = { label: string; tone: Tone; detail: string };

/** One line on a host's state, the most useful fact first. */
export function hostStatus(host: HostView, checked: boolean, t: Translate): Status {
  if (host.kind !== "tailnet") {
    const facts = host.facts;
    if (!facts) return { label: t("Not checked"), tone: "neutral", detail: t("Check it to see what it runs.") };
    if (!facts.agent)
      return { label: t("No agent"), tone: "warning", detail: t("Set it up to install agent and its listener.") };
    if (!facts.tailscale)
      return {
        label: t("No Tailscale"),
        tone: "warning",
        detail: t("Threads reach a computer over your tailnet. Start Tailscale there, then check again."),
      };
    return { label: t("Checked"), tone: "info", detail: facts.agent };
  }
  if (!checked)
    return { label: t("Not asked yet"), tone: "neutral", detail: t("Refresh asks Tailscale and the computer.") };
  if (!host.online)
    return {
      label: t("Offline"),
      tone: "neutral",
      detail: host.saved ? t("Kept in the list while it is offline.") : t("It left the tailnet."),
    };
  if (host.listener.kind === "up") {
    const { sessions, busy } = host.listener;
    return {
      label: t("Ready"),
      tone: "success",
      detail: sessions
        ? t("Threads running: {sessions}, working: {busy}.", { sessions, busy })
        : t("No thread runs there."),
    };
  }
  if (host.listener.kind === "down")
    return {
      label: t("Not accepting"),
      tone: "warning",
      detail: t("Online, but its listener did not answer: {reason}", { reason: host.listener.reason }),
    };
  return { label: t("Online"), tone: "info", detail: "" };
}

/** Whether this computer accepts threads, and the one thing to do when it does not. */
export function localStatus(local: LocalView, platform: string, t: Translate): Status {
  const backend = local.tailscale;
  if (!backend)
    return { label: t("Not asked yet"), tone: "neutral", detail: t("Refresh reads Tailscale and the listener.") };
  if (backend.kind === "missing")
    return {
      label: t("Tailscale not installed"),
      tone: "neutral",
      detail: t(
        "Threads move between your computers over Tailscale. Install it to use other computers or to accept threads here.",
      ),
    };
  if (backend.kind === "stopped")
    return {
      label: t("Tailscale is {state}", { state: backend.state }),
      tone: "warning",
      detail: t("Start Tailscale, then refresh."),
    };
  if (backend.kind === "failed") return { label: t("Tailscale failed"), tone: "danger", detail: backend.reason };
  if (local.tagged)
    return {
      label: t("Tagged device"),
      tone: "warning",
      detail: t(
        "A tagged computer belongs to the tailnet, not to you: its listener admits no one and no listener admits it.",
      ),
    };
  const service = local.service;
  const { port } = local;
  if (service.kind === "running")
    return local.listening
      ? {
          label: t("Accepting threads"),
          tone: "success",
          detail: t("Listener runs, pid {pid}, on port {port}.", { pid: service.pid, port }),
        }
      : {
          label: t("Starting"),
          tone: "warning",
          detail: t(
            "The listener runs, pid {pid}, and does not answer on port {port} yet. Refresh in a moment, or read its log.",
            { pid: service.pid, port },
          ),
        };
  if (local.listening)
    return {
      label: t("Accepting threads"),
      tone: "warning",
      detail: t("A listener started by hand answers on port {port}. It stops with its terminal.", { port }),
    };
  if (service.kind === "unsupported" || platform === "windows")
    return {
      label: t("Not accepting"),
      tone: "neutral",
      detail: t(
        "On Windows run `agent serve --tailnet` in a terminal that stays open. This computer can still use the others.",
      ),
    };
  if (service.kind === "stopped" || service.kind === "not_loaded")
    return {
      label: t("Listener stopped"),
      tone: "warning",
      detail: t("Installed, not running. Restart it, or set it up again."),
    };
  if (service.kind === "failed") return { label: t("Listener failed"), tone: "danger", detail: service.reason };
  return { label: t("Not accepting"), tone: "neutral", detail: t("No other computer can start a thread here.") };
}

export const WEIGHTS = [
  { value: 100, label: msg("Prefer") },
  { value: 50, label: msg("Normal") },
  { value: 25, label: msg("Less often") },
  { value: 0, label: msg("Manual only") },
];

/** `studio prefer · mini manual only`, the computers whose weight is not Normal; empty when all are. */
export function weightSummary(view: EnvironmentsView, t: Translate): string {
  const rows = [{ label: t("This computer"), weight: view.local.weight }, ...view.hosts.filter((host) => host.name)];
  return rows
    .filter((row) => row.weight !== 50)
    .map((row) => {
      const weight = WEIGHTS.find((option) => option.value === row.weight);
      return weight ? `${row.label} ${t(weight.label).toLowerCase()}` : row.label;
    })
    .join(" · ");
}

export type OpenPrompt = { prompt: string; text: string; secret: boolean; confirm: boolean };
export type JobState = {
  lines: { seq: number; text: string; error: boolean }[];
  /** The questions `ssh` still waits on, oldest first. */
  prompts: OpenPrompt[];
  end: { ok: boolean; message: string } | null;
};

/** `known` with `more`, each event once and in order: a replay after a reload and the live events overlap. */
export function mergeJobEvents(known: JobEvent[], more: JobEvent[]): JobEvent[] {
  const bySeq = new Map(known.map((event) => [event.seq, event]));
  for (const event of more) bySeq.set(event.seq, event);
  return [...bySeq.values()].sort((a, b) => a.seq - b.seq);
}

/** What a job's events, in order, add up to. */
export function foldJob(events: JobEvent[]): JobState {
  const state: JobState = { lines: [], prompts: [], end: null };
  for (const event of events) {
    const update = event.update;
    if (update.kind === "line") state.lines.push({ seq: event.seq, text: update.text, error: update.error });
    else if (update.kind === "prompt")
      state.prompts.push({ prompt: update.prompt, text: update.text, secret: update.secret, confirm: update.confirm });
    else if (update.kind === "prompt_closed")
      state.prompts = state.prompts.filter((open) => open.prompt !== update.prompt);
    else {
      state.prompts = [];
      state.end = { ok: update.ok, message: update.message };
    }
  }
  return state;
}

/** What a field would be refused for, so the form says it before Rust does; Rust checks again. */
export function nameProblem(name: string): string {
  const trimmed = name.trim();
  if (!trimmed) return "";
  if (!/^[A-Za-z0-9]([A-Za-z0-9-]{0,61}[A-Za-z0-9])?$/.test(trimmed))
    return translate("Use the machine name `tailscale status` shows, such as studio: letters, digits and hyphens.");
  if (["local", "auto"].includes(trimmed.toLowerCase())) return translate("{name} is reserved.", { name: trimmed });
  return "";
}

export function targetProblem(target: string): string {
  const trimmed = target.trim();
  if (!trimmed) return "";
  if (trimmed.startsWith("-") || !/^[A-Za-z0-9._\-@:[\]%+]{1,255}$/.test(trimmed) || /^@|@$/.test(trimmed))
    return translate("Use an alias from ~/.ssh/config or user@host.");
  return "";
}

/** `3 min ago` for when the hosts were last asked. */
export function ago(then: number, now: number, t: Translate): string {
  const seconds = Math.max(0, Math.round((now - then) / 1000));
  if (seconds < 45) return t("just now");
  const minutes = Math.round(seconds / 60);
  if (minutes < 60) return t("{count} min ago", { count: minutes });
  const hours = Math.round(minutes / 60);
  return hours < 24 ? t("{count} h ago", { count: hours }) : t("{count} d ago", { count: Math.round(hours / 24) });
}

/** The hosts a session can start on or move to, ready ones first. */
export function startable(view: EnvironmentsView): HostView[] {
  const rank = (host: HostView) => (host.listener.kind === "up" ? 0 : host.online ? 1 : 2);
  return view.hosts.filter((host) => host.name).sort((a, b) => rank(a) - rank(b) || a.label.localeCompare(b.label));
}
