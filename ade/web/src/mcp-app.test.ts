import { describe, expect, it } from "vitest";
import {
  MCP_APP_DOCUMENT_MESSAGE,
  clampMcpAppHeight,
  isMcpAppResource,
  mcpAppContentSecurityPolicy,
  mcpAppDocument,
  mcpAppOfHtml,
  mcpAppsOfCall,
  mcpAppStyleVariables,
  mcpToolNames,
  readMcpAppCsp,
} from "./mcp-app";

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

  it("keeps at most 32 origins of a kind", () => {
    const many = Array.from({ length: 40 }, (_, ix) => `https://h${ix}.example.com`);
    expect(readMcpAppCsp({ connectDomains: many })?.connectDomains).toHaveLength(32);
  });
});

describe("mcpAppContentSecurityPolicy", () => {
  it("blocks every undeclared origin, the app's own included", () => {
    expect(mcpAppContentSecurityPolicy(undefined)).toBe(
      "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data: blob:; font-src data:; media-src data: blob:; connect-src 'none'; frame-src blob:; object-src 'none'; base-uri 'none'; form-action 'none'",
    );
    expect(
      mcpAppContentSecurityPolicy({
        connectDomains: ["https://api.example.com"],
        resourceDomains: ["https://cdn.example.com"],
        frameDomains: ["https://embed.example.com"],
        baseUriDomains: ["https://base.example.com"],
      }),
    ).toBe(
      "default-src 'none'; script-src 'unsafe-inline' https://cdn.example.com; style-src 'unsafe-inline' https://cdn.example.com; img-src data: blob: https://cdn.example.com; font-src data: https://cdn.example.com; media-src data: blob: https://cdn.example.com; connect-src https://api.example.com; frame-src blob: https://embed.example.com; object-src 'none'; base-uri https://base.example.com; form-action 'none'",
    );
  });

  it("gives the policy the preview server repeats as a header", () => {
    // ade/tauri/src/local_page/app_document.rs expects the same string for the same declaration.
    const csp = readMcpAppCsp({
      connectDomains: ["https://api.example.com"],
      resourceDomains: ["https://cdn.example.com", "http://localhost:9"],
      frameDomains: ["https://embed.example.com"],
    });
    expect(mcpAppContentSecurityPolicy(csp)).toBe(
      "default-src 'none'; script-src 'unsafe-inline' https://cdn.example.com; style-src 'unsafe-inline' https://cdn.example.com; img-src data: blob: https://cdn.example.com; font-src data: https://cdn.example.com; media-src data: blob: https://cdn.example.com; connect-src https://api.example.com; frame-src blob: https://embed.example.com; object-src 'none'; base-uri 'none'; form-action 'none'",
    );
  });
});

describe("mcpAppDocument", () => {
  it("puts the policy first and the document bootstrap before any script of the app", () => {
    const html = "<!DOCTYPE html><html><head><script>app()</script></head><body>x</body></html>";
    const document = mcpAppDocument(html, undefined, "proof-1");
    expect(document.startsWith('<!DOCTYPE html><meta http-equiv="Content-Security-Policy" content="default-src')).toBe(
      true,
    );
    const bootstrap = document.indexOf(MCP_APP_DOCUMENT_MESSAGE);
    const cookie = document.indexOf("document.cookie");
    const theme = document.indexOf("ade-color-scheme");
    const app = document.indexOf("app()");
    expect(bootstrap).toBeGreaterThan(0);
    expect(bootstrap).toBeLessThan(cookie);
    expect(cookie).toBeLessThan(theme);
    expect(theme).toBeLessThan(app);
    expect(document).toContain('proof:"proof-1"');
  });

  it("adds a doctype to a fragment and keeps a proof from closing the script", () => {
    const document = mcpAppDocument("<p>hi</p>", { connectDomains: ["https://api.example.com"] }, "</script><b>");
    expect(document.startsWith('<!doctype html><meta http-equiv="Content-Security-Policy"')).toBe(true);
    expect(document).toContain("connect-src https://api.example.com");
    expect(document).not.toContain("</script><b>");
    expect(document.endsWith("<p>hi</p>")).toBe(true);
  });

  it("escapes the policy as an attribute", () => {
    const document = mcpAppDocument("<p>x</p>", undefined, "p");
    expect(document).toMatch(/content="[^"<]*'none'[^"<]*"/);
  });
});

describe("clampMcpAppHeight", () => {
  it("keeps the frame between 80 and 2000 pixels", () => {
    expect(clampMcpAppHeight(Number.NaN)).toBe(320);
    expect(clampMcpAppHeight(Number.POSITIVE_INFINITY)).toBe(320);
    expect(clampMcpAppHeight(10)).toBe(80);
    expect(clampMcpAppHeight(5000)).toBe(2000);
    expect(clampMcpAppHeight(123.6)).toBe(124);
  });
});

describe("isMcpAppResource", () => {
  it("knows an app by its profile or its ui:// address", () => {
    expect(isMcpAppResource({ mimeType: "text/html;profile=mcp-app", uri: "x" })).toBe(true);
    expect(isMcpAppResource({ mimeType: "text/html; profile=mcp-app", uri: "x" })).toBe(true);
    expect(isMcpAppResource({ mimeType: "text/html", uri: "ui://weather/forecast" })).toBe(true);
    expect(isMcpAppResource({ mimeType: "text/html", uri: "file:///tmp/a.html" })).toBe(false);
    expect(isMcpAppResource({ mimeType: "text/plain", uri: "ui://x" })).toBe(false);
  });
});

describe("mcpToolNames", () => {
  it("reads Claude Code's mcp__server__tool names and keeps any other title as both", () => {
    expect(mcpToolNames("mcp__weather__get_forecast")).toEqual({ server: "weather", tool: "get_forecast" });
    expect(mcpToolNames('mcp__claude_ai_Notion__search {"q":1}')).toEqual({
      server: "claude_ai_Notion",
      tool: "search",
    });
    expect(mcpToolNames("Forecast")).toEqual({ server: "Forecast", tool: "Forecast" });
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

  it("finds the app a tool call returned, with the call's input and result", () => {
    const apps = mcpAppsOfCall({
      id: "t1",
      title: "mcp__weather__get_forecast",
      kind: "other",
      status: "completed",
      input: { city: "Kraków" },
      content: [resourceBlock(app)],
      output: { content: [{ type: "text", text: "sunny" }], structuredContent: { celsius: 3 }, _meta: null },
    });
    expect(apps).toEqual([
      {
        key: "t1:ui://weather/forecast",
        uri: "ui://weather/forecast",
        html: "<p>forecast</p>",
        server: "weather",
        tool: "get_forecast",
        csp: { connectDomains: ["https://api.weather.example"] },
        prefersBorder: true,
        input: { city: "Kraków" },
        result: { content: [{ type: "text", text: "sunny" }], structuredContent: { celsius: 3 }, _meta: null },
      },
    ]);
  });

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

  it("gives a running call no result and turns text output into a text block", () => {
    const running = mcpAppsOfCall({
      id: "t2",
      title: "Forecast",
      kind: "other",
      status: "in_progress",
      input: {},
      content: [resourceBlock(app)],
      output: null,
    });
    expect(running[0]?.result).toBeUndefined();
    const done = mcpAppsOfCall({
      id: "t2",
      title: "Forecast",
      kind: "other",
      status: "completed",
      input: {},
      content: [resourceBlock(app), { type: "content", content: { type: "text", text: "sunny" } }],
      output: "sunny",
    });
    expect(done[0]?.result).toEqual({ content: [{ type: "text", text: "sunny" }] });
  });

  it("leaves plain HTML resources to the static frame", () => {
    expect(
      mcpAppsOfCall({
        id: "t3",
        title: "Render",
        kind: "other",
        status: "completed",
        input: {},
        content: [resourceBlock({ uri: "file:///tmp/a.html", mimeType: "text/html", text: "<p>a</p>" })],
        output: null,
      }),
    ).toEqual([]);
    expect(
      mcpAppsOfCall({
        id: "t4",
        title: "Render",
        kind: "other",
        status: "completed",
        input: {},
        content: [resourceBlock({ uri: "ui://x", mimeType: "text/html;profile=mcp-app" })],
        output: null,
      }),
    ).toEqual([]);
  });
});

describe("mcpAppOfHtml", () => {
  it("makes an app of a ui:// resource the agent sent in a message", () => {
    expect(mcpAppOfHtml("ui://board/view", "<p>b</p>")).toMatchObject({
      uri: "ui://board/view",
      server: "board",
      html: "<p>b</p>",
      input: {},
    });
    expect(mcpAppOfHtml("https://example.com/a.html", "<p>b</p>")).toBeNull();
  });
});

describe("mcpAppStyleVariables", () => {
  it("names the app's theme variables after the MCP Apps standard ones", () => {
    expect(
      mcpAppStyleVariables({
        "--background": "#111",
        "--foreground": "#eee",
        "--text-secondary": "#aaa",
        "--border": "#333",
        "--font-mono": "JetBrains Mono",
        "--accent": "",
      }),
    ).toEqual({
      "--color-background-primary": "#111",
      "--color-background-inverse": "#eee",
      "--color-text-primary": "#eee",
      "--color-text-secondary": "#aaa",
      "--color-text-inverse": "#111",
      "--color-border-primary": "#333",
      "--font-mono": "JetBrains Mono",
    });
  });
});
