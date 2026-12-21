// The MCP App frame's pure parts and its notices rendered to a string. The frame, the served document and the bridge
// over a real origin run in the app, where mcp-app.e2e.ts drives them.
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import { frameSource, mcpAppHostContext, McpAppNotice, newProof, stoppedCopy } from "./mcp-app-frame.tsx";

const noop = () => {};
const text = (markup: string) =>
  markup
    .replace(/<[^>]+>/g, " ")
    .replace(/&#x27;/g, "'")
    .replace(/\s+/g, " ");

describe("the frame (MCP-01, MCP-02)", () => {
  test("a proof is 128 random bits, never the same twice", () => {
    let next = 0;
    const counting = (bytes: Uint8Array) => bytes.forEach((_, index) => (bytes[index] = next++));
    expect(newProof(counting)).toBe("000102030405060708090a0b0c0d0e0f");
    expect(newProof()).toMatch(/^[0-9a-f]{32}$/);
    expect(newProof()).not.toBe(newProof());
  });

  test("the frame asks for the document with the color scheme to draw in", () => {
    const id = "0123456789abcdef0123456789abcdef";
    expect(frameSource(`http://127.0.0.1:4100/${id}`, true)).toBe(`http://127.0.0.1:4100/${id}?ade-color-scheme=dark`);
    expect(frameSource(`http://127.0.0.1:4100/${id}`, false)).toBe(
      `http://127.0.0.1:4100/${id}?ade-color-scheme=light`,
    );
  });

  test("the host tells the app its theme, its room and only the modes ADE has", () => {
    const inline = mcpAppHostContext({
      dark: true,
      theme: { "--background": "#000", "--foreground": "#fff" },
      mode: "inline",
      width: 640.4,
      height: 0,
      locale: "pl-PL",
      timeZone: "Europe/Warsaw",
    });
    expect(inline).toEqual({
      theme: "dark",
      styles: {
        variables: {
          "--color-background-primary": "#000",
          "--color-text-inverse": "#000",
          "--color-background-inverse": "#fff",
          "--color-text-primary": "#fff",
        },
      },
      displayMode: "inline",
      availableDisplayModes: ["inline", "fullscreen"],
      containerDimensions: { width: 640, maxHeight: 2000 },
      platform: "desktop",
      locale: "pl-PL",
      timeZone: "Europe/Warsaw",
      deviceCapabilities: { touch: false, hover: true },
    });
    const full = mcpAppHostContext({ dark: false, theme: {}, mode: "fullscreen", width: 1200, height: 800 });
    expect(full.theme).toBe("light");
    expect(full.containerDimensions).toEqual({ width: 1200, height: 800 });
    expect(full).not.toHaveProperty("locale");
  });
});

describe("an app that is not running (MCP-04)", () => {
  test("says why, with a way back", () => {
    expect(stoppedCopy("missing")).toBe("The app's page did not start.");
    expect(stoppedCopy("navigated")).toBe("The app left its page.");
    expect(stoppedCopy("failed", "no route")).toBe("The app could not start: no route");
    const left = renderToStaticMarkup(
      <McpAppNotice phase={{ kind: "stopped", reason: "navigated" }} server="demo" onReload={noop} />,
    );
    expect(left).toContain('role="alert"');
    expect(text(left)).toContain("The app left its page.");
    expect(text(left)).toContain("Reload app");
    const closed = renderToStaticMarkup(<McpAppNotice phase={{ kind: "closed" }} server="demo" onReload={noop} />);
    expect(closed).toContain('role="status"');
    expect(text(closed)).toContain("Show app");
    const starting = renderToStaticMarkup(<McpAppNotice phase={{ kind: "starting" }} server="demo" onReload={noop} />);
    expect(text(starting)).toContain("Starting demo…");
  });
});
