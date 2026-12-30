import { describe, expect, it } from "vitest";
import { mcpAppDocument, mcpAppsOfCall, readMcpAppCsp } from "./mcp-app";

const resourceBlock = (resource: object) => ({ type: "content", content: { type: "resource", resource } });

describe("readMcpAppCsp", () => {
  it("keeps declared public origins and drops anything that widens the policy or reaches this network", () => {
    const csp = readMcpAppCsp({
      connectDomains: [
        "https://api.weather.example",
        "wss://live.weather.example:8443",
        "https://*.tiles.example.com",
        "http://localhost:3000",
        "https://app.localhost",
        "https://127.0.0.1",
        "https://10.0.0.8",
        "https://printer.local",
        "https://db.internal",
        "https://box.tailnet.ts.net",
        "https://router.lan",
        "https://intranet",
        "https://*.com",
        "https://example.com/path",
        "example.com",
        "*",
        "'unsafe-eval'",
        "https:",
        42,
      ],
      resourceDomains: ["https://cdn.example.org"],
      frameDomains: "https://frames.example",
      baseUriDomains: [],
    });
    expect(csp).toEqual({
      connectDomains: ["https://api.weather.example", "wss://live.weather.example:8443", "https://*.tiles.example.com"],
      resourceDomains: ["https://cdn.example.org"],
    });
    expect(readMcpAppCsp({ connectDomains: ["http://localhost"] })).toBeUndefined();
    expect(readMcpAppCsp(null)).toBeUndefined();
  });
});

describe("mcpAppDocument", () => {
  it("adds a doctype to a fragment and keeps a proof from closing the script", () => {
    const document = mcpAppDocument("<p>hi</p>", { connectDomains: ["https://api.example.com"] }, "</script><b>");
    expect(document.startsWith('<!doctype html><meta http-equiv="Content-Security-Policy"')).toBe(true);
    expect(document).toContain("connect-src https://api.example.com");
    expect(document).not.toContain("</script><b>");
    expect(document.endsWith("<p>hi</p>")).toBe(true);
  });
});

describe("mcpAppsOfCall", () => {
  const app = {
    uri: "ui://weather/forecast",
    mimeType: "text/html;profile=mcp-app",
    text: "<p>forecast</p>",
    _meta: {
      ui: { csp: { connectDomains: ["https://api.weather.example", "http://localhost:1"] }, prefersBorder: true },
    },
  };

  it("names the server and the saved page Agent's Codex adapter put beside the block, and nothing a server wrote", () => {
    const { text: _, ...saved } = app;
    const call = { id: "t4", title: "demo.show", kind: "other", status: "completed", input: {}, output: null };
    const from = { server: "weather", tool: "get_forecast", document: "ab" };
    const [found] = mcpAppsOfCall({
      ...call,
      content: [
        { type: "content", content: { type: "text", text: "cut" } },
        { ...resourceBlock(saved), app: from },
      ],
    });
    expect(found).toMatchObject({ ...from, html: "", call: "t4" });
    expect(found!.result).toBeUndefined();
    const [forged] = mcpAppsOfCall({ ...call, content: [resourceBlock({ ...app, app: from })] });
    expect(forged).toMatchObject({ server: "demo.show" });
    expect(forged).not.toHaveProperty("call");
  });
});
