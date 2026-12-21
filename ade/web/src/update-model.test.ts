// T3-159: what the update pill and Settings → About show in each state of an update.
import { describe, expect, test } from "vitest";
import type { CliUpdate, UpdateState } from "./update-ipc";
import { ago, channelLabel, cliLine, countdownLabel, newer, pillView, statusLine, switchNotice } from "./update-model";

const base: UpdateState = {
  status: "idle",
  channel: "latest",
  current_version: "0.1.149",
  available_version: null,
  downloaded_version: null,
  release_notes: [],
  omitted_release_count: 0,
  download_percent: null,
  checked_at: null,
  message: null,
  error_step: null,
  refused: false,
  can_retry: false,
  not_applied_version: null,
  rolled_back_from: null,
  revision: 0,
};
const at = (patch: Partial<UpdateState>): UpdateState => ({ ...base, ...patch });
const cli = (patch: Partial<CliUpdate>): CliUpdate => ({
  status: "idle",
  program: null,
  version_before: null,
  version_after: null,
  output: [],
  exit_code: null,
  message: null,
  revision: 0,
  ...patch,
});

/** What the page shows after `arrivals`, in the order they reach it, through `newer` as the hooks apply them. */
function shown<T extends { revision: number }>(arrivals: T[]): T | null {
  return arrivals.reduce<T | null>((current, next) => newer(current, next), null);
}

describe("the sidebar pill (T3-159)", () => {
  test("stays away while nothing needs the user, and for a failed check", () => {
    for (const status of ["idle", "checking", "up-to-date", "disabled"] as const)
      expect(pillView(at({ status }))).toBeNull();
    expect(
      pillView(at({ status: "error", error_step: "check", message: "Cannot reach GitHub", can_retry: true })),
    ).toBeNull();
    expect(pillView(null)).toBeNull();
  });

  test("offers the download, then shows its progress with a cancel", () => {
    const offer = pillView(at({ status: "available", available_version: "0.1.150" }))!;
    expect([offer.label, offer.title, offer.primary]).toEqual(["Update", "Agent 0.1.150 is available", "download"]);
    const running = pillView(at({ status: "downloading", available_version: "0.1.150", download_percent: 41.7 }))!;
    expect([running.label, running.percent, running.primary]).toEqual(["41%", 41, "cancel"]);
    expect(pillView(at({ status: "verifying", available_version: "0.1.150" }))!.primary).toBeNull();
  });

  test("a cancelled download keeps the offer and says what happened", () => {
    const view = pillView(
      at({
        status: "available",
        available_version: "0.1.150",
        error_step: "download",
        message: "The download was cancelled. Nothing was installed.",
        can_retry: true,
      }),
    )!;
    expect([view.detail, view.primary]).toEqual(["The download was cancelled. Nothing was installed.", "download"]);
  });

  test("a ready update asks for the restart; a failed install keeps it with the reason", () => {
    const ready = pillView(at({ status: "downloaded", downloaded_version: "0.1.150" }))!;
    expect([ready.label, ready.primary]).toEqual(["Restart", "restart"]);
    const failed = pillView(
      at({
        status: "downloaded",
        downloaded_version: "0.1.150",
        error_step: "install",
        message: "Cannot move Agent.app aside",
      }),
    )!;
    expect([failed.detail, failed.primary]).toEqual(["Cannot move Agent.app aside", "restart"]);
  });

  test("a refused download is an error the user can retry, never install", () => {
    const view = pillView(
      at({
        status: "error",
        error_step: "verify",
        refused: true,
        can_retry: true,
        available_version: "0.1.150",
        message: "Refused the update, its signature is not Agent's. It was deleted; Agent 0.1.149 keeps running.",
      }),
    )!;
    expect([view.tone, view.label, view.primary]).toEqual(["error", "Refused", "retry"]);
  });

  test("after a start, a rolled back or not applied update shows once until dismissed", () => {
    const message = "Agent 0.1.150 did not start after the update, so Agent put 0.1.149 back.";
    const state = at({ rolled_back_from: "0.1.150", message });
    expect(pillView(state)!.title).toBe("Agent 0.1.150 did not start");
    expect(pillView(state, message)).toBeNull();
    expect(pillView(at({ not_applied_version: "0.1.150", message: "did not take" }))!.label).toBe("Not updated");
  });

  test("the restart countdown counts to Restarting", () => {
    expect([countdownLabel(5), countdownLabel(1), countdownLabel(0)]).toEqual([
      "Restarting in 5s",
      "Restarting in 1s",
      "Restarting…",
    ]);
  });
});

describe("Settings → About (T3-159)", () => {
  const now = 1_000_000_000;
  test("the status line follows the state, with when it last checked", () => {
    expect(statusLine(at({ status: "up-to-date", checked_at: now - 5 * 60_000 }), now)).toBe(
      "Agent 0.1.149 is up to date. Checked 5 min ago.",
    );
    expect(statusLine(at({ status: "disabled", message: "This build does not update itself." }), now)).toBe(
      "This build does not update itself.",
    );
    expect(statusLine(at({ status: "idle", channel: "off" }), now)).toBe("Automatic checks are off.");
    expect(statusLine(at({ status: "downloading", available_version: "0.1.150", download_percent: 99.9 }), now)).toBe(
      "Downloading Agent 0.1.150: 99%.",
    );
    expect(ago(null, now)).toBe("never");
    expect(ago(now - 3 * 3_600_000, now)).toBe("3 h ago");
  });

  test("a switch says that Agent never goes back to an older version", () => {
    expect(switchNotice(at({ current_version: "0.1.150-beta.1" }), "latest")).toContain(
      "keeps 0.1.150-beta.1 until a stable release is newer",
    );
    expect(switchNotice(at({ downloaded_version: "0.1.150-beta.2" }), "latest")).toContain("is dropped");
    expect(switchNotice(base, "off")).toContain("stop checking on their own");
    expect(channelLabel("pre-release")).toBe("Pre-release");
  });

  test("the CLI row runs, stops and reports agent update", () => {
    expect(cliLine(null).running).toBe(false);
    expect(cliLine(cli({ status: "running" }))).toEqual({ text: "Updating the agent CLI…", running: true });
    expect(cliLine(cli({ status: "running", version_before: "0.1.149" }))).toEqual({
      text: "Updating the agent CLI from 0.1.149…",
      running: true,
    });
    expect(cliLine(cli({ status: "failed", message: "agent update exited with 1: offline." })).text).toBe(
      "agent update exited with 1: offline.",
    );
  });
});

describe("answers and events that cross on their way (T3-159)", () => {
  // The download command answers with its start; its failure can reach the page first as an event.
  const offered = at({ status: "available", available_version: "0.1.150", revision: 2 });
  const started = at({ status: "downloading", available_version: "0.1.150", download_percent: 0, revision: 3 });
  const failed = at({
    status: "available",
    available_version: "0.1.150",
    error_step: "download",
    message: "The download has 2 bytes, the release declares 999999. It was removed; try again.",
    can_retry: true,
    revision: 4,
  });

  test("a download's start that arrives after its failure does not hide the failure", () => {
    for (const order of [
      [offered, started, failed],
      [offered, failed, started],
      [failed, offered, started],
    ])
      expect(shown(order)).toBe(failed);
    expect(pillView(shown([offered, failed, started]))!.detail).toBe(failed.message);
  });

  test("a cancel's answer that arrives after the stopped download keeps the stop", () => {
    const cancelAnswer = at({ ...started, download_percent: 40, revision: 9 });
    const stopped = at({ ...failed, message: "The download was cancelled. Nothing was installed.", revision: 10 });
    expect(shown([started, stopped, cancelAnswer])).toBe(stopped);
  });

  test("the first read never replaces an event that came before it", () => {
    expect(shown([at({ status: "checking", revision: 1 }), at({ status: "idle", revision: 0 })])!.status).toBe(
      "checking",
    );
  });

  test("the CLI start's answer and the stop's answer never take back its end", () => {
    const running = cli({ status: "running", program: "/usr/local/bin/agent", revision: 1 });
    const read = cli({ ...running, version_before: "0.1.149", revision: 2 });
    const updated = cli({ ...read, status: "updated", version_after: "0.1.150", exit_code: 0, revision: 5 });
    expect(shown([read, updated, running])).toBe(updated);
    expect(cliLine(shown([read, updated, running])).running).toBe(false);
    const stopped = cli({ ...read, status: "cancelled", message: "The CLI update was stopped.", revision: 6 });
    const settled = cli({ ...stopped, version_after: "0.1.149", revision: 7 });
    expect(shown([running, settled, stopped])).toBe(settled);
  });

  test("the same revision keeps what is shown, so nothing renders again", () => {
    const again = at({ ...offered });
    expect(newer(offered, again)).toBe(offered);
    expect(newer(null, offered)).toBe(offered);
  });
});
