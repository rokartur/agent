// What the environments page says about a host, a job and a weight, kept apart from React so it can be tested alone.
// Rust decides what is valid and what runs; this only words what Rust reported.
import type { EnvironmentsView, HostView, JobEvent, LocalView } from "./environment-ipc";

export type Tone = "neutral" | "success" | "info" | "warning" | "danger";
export type Status = { label: string; tone: Tone; detail: string };

/** One line on a host's state, the most useful fact first. */
export function hostStatus(host: HostView, checked: boolean): Status {
  if (host.kind !== "tailnet") {
    const facts = host.facts;
    if (!facts) return { label: "Not checked", tone: "neutral", detail: "Check it to see what it runs." };
    if (!facts.agent)
      return { label: "No agent", tone: "warning", detail: "Set it up to install agent and its listener." };
    if (!facts.tailscale)
      return {
        label: "No Tailscale",
        tone: "warning",
        detail: "Sessions reach a computer over your tailnet. Start Tailscale there, then check again.",
      };
    return { label: "Checked", tone: "info", detail: facts.agent };
  }
  if (!checked) return { label: "Not asked yet", tone: "neutral", detail: "Refresh asks Tailscale and the host." };
  if (!host.online)
    return {
      label: "Offline",
      tone: "neutral",
      detail: host.saved ? "Kept in the list while it is offline." : "It left the tailnet.",
    };
  if (host.listener.kind === "up") {
    const { sessions, busy } = host.listener;
    return {
      label: "Ready",
      tone: "success",
      detail: sessions ? `${sessions} running${busy ? `, ${busy} working` : ""}` : "No session runs there.",
    };
  }
  if (host.listener.kind === "down")
    return {
      label: "Not accepting",
      tone: "warning",
      detail: `Online, but its listener did not answer: ${host.listener.reason}`,
    };
  return { label: "Online", tone: "info", detail: "" };
}

/** Whether this computer accepts sessions, and the one thing to do when it does not. */
export function localStatus(local: LocalView, platform: string): Status {
  const backend = local.tailscale;
  if (!backend) return { label: "Not asked yet", tone: "neutral", detail: "Refresh reads Tailscale and the listener." };
  if (backend.kind === "missing")
    return {
      label: "Tailscale not installed",
      tone: "neutral",
      detail:
        "Sessions move between your computers over Tailscale. Install it to use other computers or to accept sessions here.",
    };
  if (backend.kind === "stopped")
    return { label: `Tailscale is ${backend.state}`, tone: "warning", detail: "Start Tailscale, then refresh." };
  if (backend.kind === "failed") return { label: "Tailscale failed", tone: "danger", detail: backend.reason };
  if (local.tagged)
    return {
      label: "Tagged device",
      tone: "warning",
      detail:
        "A tagged computer belongs to the tailnet, not to you: its listener admits no one and no listener admits it.",
    };
  const service = local.service;
  if (service.kind === "running")
    return local.listening
      ? {
          label: "Accepting sessions",
          tone: "success",
          detail: `Listener runs, pid ${service.pid}, on port ${local.port}.`,
        }
      : {
          label: "Starting",
          tone: "warning",
          detail: `The listener runs, pid ${service.pid}, and does not answer on port ${local.port} yet. Refresh in a moment, or read its log.`,
        };
  if (local.listening)
    return {
      label: "Accepting sessions",
      tone: "warning",
      detail: `A listener started by hand answers on port ${local.port}. It stops with its terminal.`,
    };
  if (service.kind === "unsupported" || platform === "windows")
    return {
      label: "Not accepting",
      tone: "neutral",
      detail:
        "On Windows run `agent serve --tailnet` in a terminal that stays open. This computer can still use the others.",
    };
  if (service.kind === "stopped" || service.kind === "not_loaded")
    return {
      label: "Listener stopped",
      tone: "warning",
      detail: "Installed, not running. Restart it, or set it up again.",
    };
  if (service.kind === "failed") return { label: "Listener failed", tone: "danger", detail: service.reason };
  return { label: "Not accepting", tone: "neutral", detail: "No other computer can start a session here." };
}

export const WEIGHTS = [
  { value: 100, label: "Prefer" },
  { value: 50, label: "Normal" },
  { value: 25, label: "Less often" },
  { value: 0, label: "Manual only" },
] as const;

/** `studio prefer · mini manual only`, the computers whose weight is not Normal; empty when all are. */
export function weightSummary(view: EnvironmentsView): string {
  const rows = [{ label: "This computer", weight: view.local.weight }, ...view.hosts.filter((host) => host.name)];
  return rows
    .filter((row) => row.weight !== 50)
    .map((row) => `${row.label} ${WEIGHTS.find((weight) => weight.value === row.weight)?.label.toLowerCase() ?? ""}`)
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
    return "Use the machine name `tailscale status` shows, such as studio: letters, digits and hyphens.";
  if (["local", "auto"].includes(trimmed.toLowerCase())) return `${trimmed} is reserved.`;
  return "";
}

export function targetProblem(target: string): string {
  const trimmed = target.trim();
  if (!trimmed) return "";
  if (trimmed.startsWith("-") || !/^[A-Za-z0-9._\-@:[\]%+]{1,255}$/.test(trimmed) || /^@|@$/.test(trimmed))
    return "Use an alias from ~/.ssh/config or user@host.";
  return "";
}

/** `3 min ago` for when the hosts were last asked. */
export function ago(then: number, now: number): string {
  const seconds = Math.max(0, Math.round((now - then) / 1000));
  if (seconds < 45) return "just now";
  const minutes = Math.round(seconds / 60);
  if (minutes < 60) return `${minutes} min ago`;
  const hours = Math.round(minutes / 60);
  return hours < 24 ? `${hours} h ago` : `${Math.round(hours / 24)} d ago`;
}

/** The hosts a session can start on or move to, ready ones first. */
export function startable(view: EnvironmentsView): HostView[] {
  const rank = (host: HostView) => (host.listener.kind === "up" ? 0 : host.online ? 1 : 2);
  return view.hosts.filter((host) => host.name).sort((a, b) => rank(a) - rank(b) || a.label.localeCompare(b.label));
}
