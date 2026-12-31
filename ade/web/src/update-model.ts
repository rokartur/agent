// What the update pill and the About section show for each update state, as plain functions with tests of their own.
// The words follow T3 Code's update pill and track switch; the channel names are the Agent CLI's.
import type { Channel, CliUpdate, UpdateState } from "./update-ipc";

export type PillAction = "download" | "cancel" | "restart" | "retry" | "dismiss";

export type PillTone = "progress" | "ready" | "warning" | "error";

export interface PillView {
  tone: PillTone;
  /** The pill's own words. */
  label: string;
  /** The popover's first line. */
  title: string;
  detail: string | null;
  primary: PillAction | null;
  /** Shows a progress bar at this percent. */
  percent: number | null;
}

export const CHANNELS: { value: Channel; label: string; description: string }[] = [
  { value: "latest", label: "Stable", description: "Releases only. The Agent CLI follows the same channel." },
  {
    value: "pre-release",
    label: "Pre-release",
    description:
      "Betas, release candidates and releases, as soon as they are out. The Agent CLI follows the same channel.",
  },
  {
    value: "off",
    label: "Off",
    description: "Agent and the CLI stop checking on their own. Check for updates still finds stable releases.",
  },
];

/**
 * The newer of the state shown and one that arrived, by the revision Rust counts up on every change: a command's answer
 * can reach the page after an event it came before, and must not take the newer state back.
 */
export function newer<T extends { revision: number }>(current: T | null, next: T): T {
  return current !== null && current.revision >= next.revision ? current : next;
}

export function channelLabel(channel: Channel): string {
  return CHANNELS.find((entry) => entry.value === channel)?.label ?? channel;
}

/** The pill in the sidebar footer, or null when there is nothing to act on. `dismissed` hides one message. */
export function pillView(state: UpdateState | null, dismissed: string | null = null): PillView | null {
  if (!state) return null;
  const version = state.downloaded_version ?? state.available_version;
  switch (state.status) {
    case "available":
      return {
        tone: "ready",
        label: "Update",
        title: `Agent ${version} is available`,
        detail: state.error_step === "download" ? state.message : `You have ${state.current_version}.`,
        primary: "download",
        percent: null,
      };
    case "downloading": {
      const percent = Math.floor(state.download_percent ?? 0);
      return {
        tone: "progress",
        label: `${percent}%`,
        title: `Downloading Agent ${version}`,
        detail: "Agent keeps running while it downloads.",
        primary: "cancel",
        percent,
      };
    }
    case "verifying":
      return {
        tone: "progress",
        label: "Checking",
        title: `Checking the signature of Agent ${version}`,
        detail: null,
        primary: null,
        percent: 100,
      };
    case "downloaded":
      return {
        tone: "ready",
        label: "Restart",
        title: `Restart to update to Agent ${version}`,
        detail:
          state.error_step === "install"
            ? state.message
            : "Running agent serve sessions keep going while Agent restarts, and the window reopens where you were.",
        primary: "restart",
        percent: null,
      };
    case "installing":
      return {
        tone: "progress",
        label: "Restarting",
        title: `Installing Agent ${version}`,
        detail: null,
        primary: null,
        percent: null,
      };
    case "error":
      if (state.error_step === "check") return notice(state, dismissed);
      return {
        tone: state.refused ? "error" : "warning",
        label: state.refused ? "Refused" : "Update failed",
        title: state.refused ? "Agent refused the update" : "The update did not finish",
        detail: state.message,
        primary: state.can_retry ? "retry" : "dismiss",
        percent: null,
      };
    default:
      return notice(state, dismissed);
  }
}

/** A one-time notice after a start: an install that did not take, or a version put back. */
function notice(state: UpdateState, dismissed: string | null): PillView | null {
  const version = state.rolled_back_from ?? state.not_applied_version;
  if (!version || !state.message || dismissed === state.message) return null;
  return {
    tone: "warning",
    label: state.rolled_back_from ? "Restored" : "Not updated",
    title: state.rolled_back_from ? `Agent ${version} did not start` : `The update to ${version} did not take`,
    detail: state.message,
    primary: "dismiss",
    percent: null,
  };
}

export const ACTION_LABELS: Record<PillAction, string> = {
  download: "Download",
  cancel: "Cancel",
  restart: "Restart",
  retry: "Try again",
  dismiss: "Dismiss",
};

/** The line under "Check for updates" in Settings → About. */
export function statusLine(state: UpdateState | null, now: number): string {
  if (!state) return "Reading the update state…";
  const version = state.downloaded_version ?? state.available_version;
  switch (state.status) {
    case "disabled":
      return state.message ?? "This build does not update itself.";
    case "idle":
      return state.message ?? (state.channel === "off" ? "Automatic checks are off." : "Not checked yet.");
    case "checking":
      return "Checking for updates…";
    case "up-to-date":
      return `Agent ${state.current_version} is up to date. Checked ${ago(state.checked_at, now)}.`;
    case "available":
      return state.message ?? `Agent ${version} is available.`;
    case "downloading":
      return `Downloading Agent ${version}: ${Math.floor(state.download_percent ?? 0)}%.`;
    case "verifying":
      return `Checking the signature of Agent ${version}…`;
    case "downloaded":
      return state.message ?? `Agent ${version} is ready. Restart to update.`;
    case "installing":
      return `Installing Agent ${version}…`;
    case "error":
      return state.message ?? "The update failed.";
  }
}

export function ago(at: number | null, now: number): string {
  if (at === null) return "never";
  const seconds = Math.max(0, Math.round((now - at) / 1000));
  if (seconds < 60) return "just now";
  const minutes = Math.round(seconds / 60);
  if (minutes < 60) return `${minutes} min ago`;
  const hours = Math.round(minutes / 60);
  if (hours < 48) return `${hours} h ago`;
  return `${Math.round(hours / 24)} days ago`;
}

/** What a switch from `from` to `to` will do, for the confirmation before it is saved. */
export function switchNotice(state: UpdateState, to: Channel): string {
  const prerelease = state.current_version.includes("-");
  if (to === "latest" && prerelease)
    return `Agent keeps ${state.current_version} until a stable release is newer. It never installs an older version, so your sessions and settings stay as they are.`;
  if (to === "latest" && state.downloaded_version?.includes("-"))
    return `The downloaded pre-release ${state.downloaded_version} is dropped. Agent then checks the stable channel.`;
  if (to === "pre-release")
    return "Pre-releases come out more often and can have rough edges. Agent checks the pre-release channel right away.";
  if (to === "off")
    return "Agent and the Agent CLI stop checking on their own. Check for updates in this section still finds stable releases.";
  return "Agent checks the stable channel right away.";
}

/** The seconds a restart waits, so Later can stop it. */
export const RESTART_DELAY = 5;

export function countdownLabel(secondsLeft: number): string {
  return secondsLeft <= 0 ? "Restarting…" : `Restarting in ${secondsLeft}s`;
}

/** Settings → About's CLI row: its line and whether its button starts or stops. */
export function cliLine(state: CliUpdate | null): { text: string; running: boolean } {
  if (!state || state.status === "idle")
    return { text: "Runs agent update for the CLI that agent serve uses.", running: false };
  if (state.status === "running")
    return {
      text: `Updating the agent CLI${state.version_before ? ` from ${state.version_before}` : ""}…`,
      running: true,
    };
  return { text: state.message ?? "The CLI update ended.", running: false };
}
