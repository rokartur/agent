// T3-159: the update popover and the About section rendered to a string: their names, roles and actions.
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import type { UpdateState } from "./update-ipc";
import { pillView } from "./update-model";
import { UpdatePanel } from "./update-pill";
import { UpdateSettingsFace } from "./update-settings";

const noop = () => {};
const state: UpdateState = {
  status: "downloading",
  channel: "latest",
  current_version: "0.1.149",
  available_version: "0.1.150",
  downloaded_version: null,
  release_notes: [
    { version: "0.1.150", body: "## Fixes\n- <b>faster</b>" },
    { version: "0.1.149-hotfix", body: "" },
  ],
  omitted_release_count: 1,
  download_percent: 30,
  checked_at: null,
  message: null,
  error_step: null,
  refused: false,
  can_retry: false,
  not_applied_version: null,
  rolled_back_from: null,
  revision: 3,
};
const panel = (
  patch: Partial<UpdateState>,
  countdown: number | null = null,
  failure: string | null = null,
  pending = false,
) => {
  const next = { ...state, ...patch };
  return renderToStaticMarkup(
    <UpdatePanel
      state={next}
      view={pillView(next)!}
      countdown={countdown}
      failure={failure}
      pending={pending}
      onAction={noop}
      onEverything={noop}
    />,
  );
};
/** Whether the button with `label` in `html` is disabled: its own attribute, not a `disabled:` style of its class. */
const disabled = (html: string, label: string) => {
  const tag = html.match(new RegExp(`<button([^>]*)>(?:(?!</button>).)*?${label}(?:(?!</button>).)*?</button>`));
  if (!tag) throw new Error(`no button ${label}`);
  return /\sdisabled(=""|\s|$)/.test(tag[1]!);
};

describe("the update popover (T3-159)", () => {
  test("a download shows its progress bar, notes as text and a cancel", () => {
    const html = panel({});
    expect(html).toContain('role="progressbar"');
    expect(html).toContain('aria-valuenow="30"');
    expect(html).toContain("Downloading Agent 0.1.150");
    expect(html).toContain("&lt;b&gt;faster&lt;/b&gt;");
    expect(html).toContain("No notes for this release.");
    expect(html).toContain("And 1 earlier release.");
    expect(html).toContain(">Cancel<");
  });

  test("a restart counts down with Later and Restart now", () => {
    const html = panel({ status: "downloaded", downloaded_version: "0.1.150", download_percent: 100 }, 3);
    expect(html).toContain("Restarting in 3s");
    expect(html).toContain(">Later<");
    expect(html).toContain(">Restart now<");
  });

  test("updating everything is offered beside the restart too, and not while something runs", () => {
    const offered = (patch: Partial<UpdateState>) => panel(patch).includes("Update everything…");
    expect(offered({ status: "available", download_percent: null })).toBe(true);
    expect(offered({ status: "downloaded", downloaded_version: "0.1.150", download_percent: 100 })).toBe(true);
    expect(offered({ status: "error", error_step: "verify", refused: true, can_retry: true })).toBe(true);
    expect(offered({})).toBe(false);
    expect(offered({ status: "verifying" })).toBe(false);
  });

  test("while a command runs its button waits, so a second press cannot send it again", () => {
    const offer = { status: "available", download_percent: null } as const;
    expect(disabled(panel(offer, null, null, true), "Download")).toBe(true);
    expect(disabled(panel(offer), "Download")).toBe(false);
    expect(disabled(panel({}, null, null, true), "Cancel")).toBe(true);
    const counting = { status: "downloaded", downloaded_version: "0.1.150", download_percent: 100 } as const;
    expect(disabled(panel(counting, 0, null, true), "Later")).toBe(true);
    expect(disabled(panel(counting, 0, null, true), "Restart now")).toBe(true);
  });

  test("a failure of the command shows as an alert", () => {
    const html = panel({ status: "downloaded", downloaded_version: "0.1.150" }, null, "No update is downloaded yet.");
    expect(html).toContain('role="alert"');
    expect(html).toContain("No update is downloaded yet.");
  });
});

describe("Settings → About (T3-159)", () => {
  test("shows the version, the channel, the status and the CLI row", () => {
    const html = renderToStaticMarkup(
      <UpdateSettingsFace
        state={{ ...state, status: "disabled", message: "This build of Agent does not update itself." }}
        cli={{
          status: "failed",
          program: "/usr/local/bin/agent",
          version_before: "0.1.149",
          version_after: "0.1.149",
          output: ["Cannot reach GitHub to check for updates."],
          exit_code: 1,
          message: "agent update exited with 1: Cannot reach GitHub to check for updates..",
          revision: 4,
        }}
        now={0}
        pending={null}
        error={null}
        onCheck={noop}
        onPickChannel={noop}
        onConfirmChannel={noop}
        onCancelChannel={noop}
        onCli={noop}
      />,
    );
    expect(html).toContain("Agent 0.1.149");
    expect(html).toContain("Update channel");
    expect(html).toContain("This build of Agent does not update itself.");
    expect(html).toContain("Update CLI");
    expect(html).toContain('aria-label="agent update output"');
  });

  test("a running check waits on its button and leaves Stop of the CLI free", () => {
    const face = (working: { app: boolean; cli: boolean }) =>
      renderToStaticMarkup(
        <UpdateSettingsFace
          state={{ ...state, status: "up-to-date" }}
          cli={{
            status: "running",
            program: "/usr/local/bin/agent",
            version_before: null,
            version_after: null,
            output: [],
            exit_code: null,
            message: null,
            revision: 1,
          }}
          now={0}
          pending={null}
          working={working}
          error={null}
          onCheck={noop}
          onPickChannel={noop}
          onConfirmChannel={noop}
          onCancelChannel={noop}
          onCli={noop}
        />,
      );
    const checking = face({ app: true, cli: false });
    expect(disabled(checking, "Check for updates")).toBe(true);
    expect(disabled(checking, "Stop")).toBe(false);
    expect(disabled(face({ app: false, cli: true }), "Stop")).toBe(true);
    expect(disabled(face({ app: false, cli: false }), "Check for updates")).toBe(false);
  });
});
