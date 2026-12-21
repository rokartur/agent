// WIN-12..14: the custom frontend's picker, its trust step, the shell's bar and the page for a frontend that is gone.
import { QueryClient } from "@tanstack/react-query";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import {
  FRAME_SANDBOX,
  frameKey,
  FrontendBar,
  FrontendPickerBody,
  FrontendTrustBody,
  FrontendUnavailable,
  selectionLabel,
  SERVER_PLACEHOLDER,
  trustTitle,
  TRUST_WARNING,
} from "./desktop-frontend";
import { cacheFrontend, FRONTEND_STATE_KEY, type Selection, type Trust } from "./desktop-ipc";

const noop = () => {};

/** The buttons of a markup, in order: each one's text, with " (disabled)" where it cannot be used. */
function buttons(html: string): string[] {
  return [...html.matchAll(/<button([^>]*)>(.*?)<\/button>/g)].map(
    ([, attributes = "", inner = ""]) =>
      `${inner.replace(/<[^>]+>/g, "")}${/\sdisabled=""/.test(attributes) ? " (disabled)" : ""}`,
  );
}
const folder: Selection = { kind: "directory", directory: "/work/agent/ade/web/dist" };
const server: Selection = { kind: "server", server: "http://studio:5173", public_key: "MCowBQYDK2VwAyEA" };
const trust: Trust = {
  changed: false,
  server: "http://studio:5173",
  plain_http: false,
  fingerprint: "a1b2 c3d4 e5f6 0718 293a 4b5c",
};

describe("the frame", () => {
  test("a late retry result cannot hide the error or reopen a restored frontend", () => {
    const client = new QueryClient();
    const retry = {
      saved: folder,
      url: "http://127.0.0.1:8080/",
      generation: 2,
      unavailable: false,
      fingerprint: null,
    };
    const failed = { ...retry, unavailable: true };
    const restored = { ...retry, generation: 3, url: null, saved: null };
    cacheFrontend(client, failed);
    cacheFrontend(client, retry);
    expect(client.getQueryData(FRONTEND_STATE_KEY)).toEqual(failed);
    cacheFrontend(client, restored);
    cacheFrontend(client, failed);
    expect(client.getQueryData(FRONTEND_STATE_KEY)).toEqual(restored);
    client.clear();
  });
  test("may run scripts but can neither replace the window nor open another", () => {
    const allowed = FRAME_SANDBOX.split(" ");
    expect(allowed).toEqual(["allow-scripts", "allow-same-origin", "allow-forms", "allow-modals"]);
    for (const token of [
      "allow-top-navigation",
      "allow-top-navigation-by-user-activation",
      "allow-popups",
      "allow-popups-to-escape-sandbox",
      "allow-downloads",
    ]) {
      expect(allowed).not.toContain(token);
    }
  });

  test("loads again for each generation of the same address", () => {
    const url = "http://127.0.0.1:49152/";
    expect(frameKey({ url, generation: 2 })).not.toBe(frameKey({ url, generation: 3 }));
    expect(frameKey({ url, generation: 2 })).toBe(frameKey({ url, generation: 2 }));
  });
});

describe("the picker", () => {
  const picker = (more: Partial<Parameters<typeof FrontendPickerBody>[0]> = {}) =>
    renderToStaticMarkup(
      <FrontendPickerBody
        source=""
        error=""
        busy={false}
        onSource={noop}
        onBrowse={noop}
        onCancel={noop}
        onSubmit={noop}
        {...more}
      />,
    );

  test("asks for a development server or a build folder, in T3 Code's words", () => {
    const html = picker();
    expect(html).toContain("Agent will load this frontend at startup. Switch back anytime from View.");
    expect(html).toContain("Development server URL or build folder");
    expect(html).toContain(`placeholder="${SERVER_PLACEHOLDER}"`);
    expect(buttons(html)).toEqual(["Browse…", "Cancel", "Trust and Use (disabled)"]);
    expect(html).toMatch(/<button[^>]*type="submit"/);
  });

  test("says what is true of Agent's frame, not T3 Code's claim of full access", () => {
    const html = picker();
    expect(html).toContain("Only use code you trust.");
    expect(html).toContain(TRUST_WARNING.replace("'", "&#x27;"));
    expect(TRUST_WARNING).toMatch(/cannot read your sessions, files or settings and cannot run commands/);
    expect(html).not.toMatch(/run commands with your permissions/);
  });

  test("cannot be submitted empty or while it works, and shows why a source was refused", () => {
    expect(buttons(picker({ source: "  " }))).toEqual(["Browse…", "Cancel", "Trust and Use (disabled)"]);
    expect(buttons(picker({ source: "/work/dist" }))).toEqual(["Browse…", "Cancel", "Trust and Use"]);
    expect(buttons(picker({ source: "/work/dist", busy: true }))).toEqual([
      "Browse… (disabled)",
      "Cancel (disabled)",
      "Trust and Use (disabled)",
    ]);
    const refused = picker({
      source: "/work/empty",
      error: "Enter the full path to a build folder containing index.html.",
    });
    expect(refused).toContain("Enter the full path to a build folder containing index.html.");
    expect(refused).toContain('value="/work/empty"');
  });
});

describe("the trust step", () => {
  const step = (shown: Trust, error = "") =>
    renderToStaticMarkup(<FrontendTrustBody trust={shown} error={error} busy={false} onCancel={noop} onTrust={noop} />);

  test("shows the server and its fingerprint to compare with the terminal", () => {
    expect(trustTitle(trust)).toBe("Trust this frontend server?");
    const html = step(trust);
    expect(html).toContain("http://studio:5173");
    expect(html).toContain("a1b2 c3d4 e5f6 0718 293a 4b5c");
    expect(html).toContain("Compare this fingerprint with the one printed in the server terminal.");
    expect(html).not.toContain("Plain HTTP");
    expect(buttons(html)).toEqual(["Cancel", "Trust and Use"]);
  });

  test("says when the identity changed, and when the network can read the traffic", () => {
    expect(trustTitle({ ...trust, changed: true })).toBe("The frontend server identity has changed");
    expect(step({ ...trust, plain_http: true })).toContain("Plain HTTP can expose your code and hot reload traffic");
    expect(step(trust, "The choice could not be saved.")).toMatch(/role="alert"[^>]*>The choice could not be saved\./);
  });
});

describe("over a custom frontend", () => {
  test("the shell's bar names what is loaded and always offers the way back", () => {
    const html = renderToStaticMarkup(
      <FrontendBar
        saved={server}
        fingerprint="a1b2 c3d4 e5f6 0718 293a 4b5c"
        problem=""
        busy={false}
        onRestore={noop}
      />,
    );
    expect(html).toContain("Custom frontend");
    expect(html).toContain("http://studio:5173 · a1b2 c3d4 e5f6 0718 293a 4b5c");
    expect(buttons(html)).toEqual(["Use bundled frontend"]);
    expect(html).toContain("data-tauri-drag-region");
    const failed = renderToStaticMarkup(
      <FrontendBar
        saved={folder}
        fingerprint={null}
        problem="The choice could not be removed."
        busy
        onRestore={noop}
      />,
    );
    expect(failed).toMatch(/role="alert"[^>]*>The choice could not be removed\./);
    expect(selectionLabel(folder)).toBe("/work/agent/ade/web/dist");
  });

  test("a frontend that is gone says what to do for its kind, and offers both ways on", () => {
    const gone = (saved: Selection) =>
      renderToStaticMarkup(<FrontendUnavailable saved={saved} busy={false} onRetry={noop} onRestore={noop} />);
    expect(gone(server)).toContain("Custom frontend unavailable");
    expect(gone(server)).toContain("Check the dev server, then try again.");
    expect(gone(server)).toContain("http://studio:5173");
    expect(gone(folder)).toContain("Build the web app into this folder. The window reloads when index.html appears.");
    expect(gone(folder)).toContain("/work/agent/ade/web/dist");
    for (const html of [gone(server), gone(folder)]) {
      expect(buttons(html)).toEqual(["Try again", "Use bundled frontend"]);
    }
  });
});
