// What the update pill and the About section show for each update state, as plain functions with tests of their own.
// The words follow T3 Code's update pill and track switch; the channel names are the Agent CLI's.
import { relativeTime } from "./diagnostics-model";
import { interpolate, msg, type Translate } from "./internationalization";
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
  { value: "latest", label: msg("Stable"), description: msg("Releases only. The Agent CLI follows the same track.") },
  {
    value: "pre-release",
    label: msg("Pre-release"),
    description: msg(
      "Betas, release candidates and releases, as soon as they are out. The Agent CLI follows the same track.",
    ),
  },
  {
    value: "off",
    label: msg("Off"),
    description: msg("Agent and the CLI stop checking on their own. Check for Updates still finds stable releases."),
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
export function pillView(
  state: UpdateState | null,
  dismissed: string | null = null,
  t: Translate = interpolate,
): PillView | null {
  if (!state) return null;
  const version = String(state.downloaded_version ?? state.available_version);
  switch (state.status) {
    case "available":
      return {
        tone: "ready",
        label: t("Update"),
        title: t("Agent {version} is available", { version }),
        detail:
          state.error_step === "download"
            ? state.message
            : t("You have {version}.", { version: state.current_version }),
        primary: "download",
        percent: null,
      };
    case "downloading": {
      const percent = Math.floor(state.download_percent ?? 0);
      return {
        tone: "progress",
        label: `${percent}%`,
        title: t("Downloading Agent {version}", { version }),
        detail: t("Agent keeps running while it downloads."),
        primary: "cancel",
        percent,
      };
    }
    case "verifying":
      return {
        tone: "progress",
        label: t("Checking"),
        title: t("Checking the signature of Agent {version}", { version }),
        detail: null,
        primary: null,
        percent: 100,
      };
    case "downloaded":
      return {
        tone: "ready",
        label: t("Restart"),
        title: t("Restart to update to Agent {version}", { version }),
        detail:
          state.error_step === "install"
            ? state.message
            : t("Running agent serve sessions keep going while Agent restarts, and the window reopens where you were."),
        primary: "restart",
        percent: null,
      };
    case "installing":
      return {
        tone: "progress",
        label: t("Restarting"),
        title: t("Installing Agent {version}", { version }),
        detail: null,
        primary: null,
        percent: null,
      };
    case "error":
      if (state.error_step === "check") return notice(state, dismissed, t);
      return {
        tone: state.refused ? "error" : "warning",
        label: state.refused ? t("Refused") : t("Update failed"),
        title: state.refused ? t("Agent refused the update") : t("The update did not finish"),
        detail: state.message,
        primary: state.can_retry ? "retry" : "dismiss",
        percent: null,
      };
    default:
      return notice(state, dismissed, t);
  }
}

/** A one-time notice after a start: an install that did not take, or a version put back. */
function notice(state: UpdateState, dismissed: string | null, t: Translate): PillView | null {
  const version = state.rolled_back_from ?? state.not_applied_version;
  if (!version || !state.message || dismissed === state.message) return null;
  return {
    tone: "warning",
    label: state.rolled_back_from ? t("Restored") : t("Not updated"),
    title: state.rolled_back_from
      ? t("Agent {version} did not start", { version })
      : t("The update to {version} did not take", { version }),
    detail: state.message,
    primary: "dismiss",
    percent: null,
  };
}

export const ACTION_LABELS: Record<PillAction, string> = {
  download: msg("Download"),
  cancel: msg("Cancel"),
  restart: msg("Restart"),
  retry: msg("Try again"),
  dismiss: msg("Dismiss"),
};

/** The line under the version in Settings → About. */
export function statusLine(state: UpdateState | null, now: number, t: Translate): string {
  if (!state) return t("Current version of the application.");
  const version = state.downloaded_version ?? state.available_version ?? "";
  switch (state.status) {
    case "disabled":
      return t(state.message ?? "Automatic updates are not available in this build.");
    case "idle":
      return (
        state.message ??
        (state.channel === "off" ? t("Automatic checks are off.") : t("Current version of the application."))
      );
    case "checking":
      return t("Checking for updates…");
    case "up-to-date":
      return state.checked_at === null
        ? t("Current version of the application.")
        : t("Up to date. Checked {time}.", { time: relativeTime(now - state.checked_at, t).label });
    case "available":
      return state.message ?? t("Agent {version} is available.", { version });
    case "downloading":
      return t("Downloading Agent {version}: {percent}%.", {
        version,
        percent: Math.floor(state.download_percent ?? 0),
      });
    case "verifying":
      return t("Checking the signature of Agent {version}…", { version });
    case "downloaded":
      return state.message ?? t("Agent {version} is ready. Installing it restarts the app.", { version });
    case "installing":
      return t("Installing Agent {version}…", { version });
    case "error":
      return state.message ?? t("The update did not finish.");
  }
}

/** What a switch to `to` will do, for the confirmation before it is saved. */
export function switchNotice(state: UpdateState, to: Channel, t: Translate): string {
  const prerelease = state.current_version.includes("-");
  if (to === "latest" && prerelease)
    return t(
      "Agent keeps {version} until a stable release is newer. It never installs an older version, so your threads and settings stay as they are.",
      { version: state.current_version },
    );
  if (to === "latest" && state.downloaded_version?.includes("-"))
    return t("The downloaded pre-release {version} is dropped. Agent then checks the stable track.", {
      version: state.downloaded_version,
    });
  if (to === "pre-release")
    return t(
      "Pre-releases come out more often and can have rough edges. Agent checks the pre-release track right away.",
    );
  if (to === "off")
    return t(
      "Agent and the Agent CLI stop checking on their own. Check for Updates in this section still finds stable releases.",
    );
  return t("Agent checks the stable track right away.");
}

/** The seconds a restart waits, so Later can stop it. */
export const RESTART_DELAY = 5;

export function countdownLabel(secondsLeft: number, t: Translate = interpolate): string {
  return secondsLeft <= 0 ? t("Restarting…") : t("Restarting in {seconds}s", { seconds: secondsLeft });
}

/** Settings → About's CLI row: its line and whether its button starts or stops. */
export function cliLine(state: CliUpdate | null, t: Translate): { text: string; running: boolean } {
  if (!state || state.status === "idle")
    return { text: t("Runs agent update for the CLI that agent serve uses."), running: false };
  if (state.status === "running")
    return {
      text: state.version_before
        ? t("Updating the agent CLI from {version}…", { version: state.version_before })
        : t("Updating the agent CLI…"),
      running: true,
    };
  return { text: state.message ?? t("The CLI update ended."), running: false };
}
