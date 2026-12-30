import { afterEach, describe, expect, it, vi } from "vitest";
import {
  McpAppRefusal,
  makeMcpAppHost,
  type McpAppDownload,
  type McpAppHostContext,
  type McpAppHostOptions,
} from "./mcp-app-host";

const context = (theme: "light" | "dark", displayMode: "inline" | "fullscreen"): McpAppHostContext => ({
  theme,
  styles: { variables: { "--color-background-primary": theme === "dark" ? "#000" : "#fff" } },
  displayMode,
  availableDisplayModes: ["inline", "fullscreen"],
  containerDimensions: { width: 600, maxHeight: 2000 },
  platform: "desktop",
});

const flush = () => new Promise<void>((resolve) => setTimeout(resolve, 0));
/** A `ui/message` request from the app, and a text block of one. */
const uiMessage = (id: number, params: object) => ({ jsonrpc: "2.0", id, method: "ui/message", params });
const textBlock = (text: string) => ({ type: "text", text });

type Sent = Record<string, unknown> & { id?: unknown; method?: string; params?: unknown; result?: unknown };

function setup(overrides: Partial<McpAppHostOptions> = {}) {
  const sent: Sent[] = [];
  let theme: "light" | "dark" = "dark";
  let mode: "inline" | "fullscreen" = "inline";
  const host = makeMcpAppHost({
    csp: { connectDomains: ["https://api.weather.example"] },
    hostVersion: "0.1.0",
    post: (message) => sent.push(message as Sent),
    hostContext: () => context(theme, mode),
    openLink: async () => undefined,
    sendMessage: async () => undefined,
    downloadFile: async () => undefined,
    requestDisplayMode: async (next) => {
      mode = next === "fullscreen" ? "fullscreen" : "inline";
      return mode;
    },
    onRequestTeardown: () => undefined,
    onSizeChanged: () => undefined,
    ...overrides,
  });
  return { host, sent, setTheme: (next: "light" | "dark") => (theme = next) };
}

const initialize = (host: ReturnType<typeof makeMcpAppHost>, appCapabilities: Record<string, unknown> = {}) => {
  host.receive({ jsonrpc: "2.0", id: "init", method: "ui/initialize", params: { appCapabilities } });
  host.receive({ jsonrpc: "2.0", method: "ui/notifications/initialized" });
};

afterEach(() => void vi.useRealTimers());

describe("makeMcpAppHost", () => {
  it("answers ui/initialize, then sends the tool input and result once the app says it is initialized", () => {
    const { host, sent } = setup();
    host.setToolCall({ arguments: { city: "Kraków" }, result: { content: [{ type: "text", text: "Sunny" }] } });
    host.receive({
      jsonrpc: "2.0",
      id: 1,
      method: "ui/initialize",
      params: { protocolVersion: "2026-01-26", appInfo: { name: "a", version: "1" } },
    });
    expect(sent).toHaveLength(1);
    expect(sent[0]).toMatchObject({
      id: 1,
      result: {
        protocolVersion: "2026-01-26",
        hostInfo: { name: "ade", version: "0.1.0" },
        hostContext: { theme: "dark", displayMode: "inline", platform: "desktop" },
      },
    });
    // Without an agent that connects apps it offers no tools, resources or model context, and never permissions.
    expect((sent[0]!.result as { hostCapabilities: unknown }).hostCapabilities).toEqual({
      openLinks: {},
      logging: {},
      message: { text: {} },
      downloadFile: {},
      sandbox: { csp: { connectDomains: ["https://api.weather.example"] } },
    });
    host.receive({ jsonrpc: "2.0", method: "ui/notifications/initialized", params: {} });
    expect(sent.slice(1)).toEqual([
      { jsonrpc: "2.0", method: "ui/notifications/tool-input", params: { arguments: { city: "Kraków" } } },
      {
        jsonrpc: "2.0",
        method: "ui/notifications/tool-result",
        params: { content: [{ type: "text", text: "Sunny" }] },
      },
    ]);
    host.receive({ jsonrpc: "2.0", method: "ui/notifications/initialized", params: {} });
    expect(sent).toHaveLength(3);
  });

  it("drops the null fields and unknown blocks the MCP Apps SDK rejects", () => {
    const { host, sent } = setup();
    initialize(host);
    host.setToolCall({
      arguments: [],
      result: {
        content: [{ type: "text", text: "t" }, { type: "image" }, { type: "mystery", text: "x" }],
        structuredContent: { time: "t" },
        _meta: null,
      },
    });
    expect(sent.find((m) => m.method === "ui/notifications/tool-input")?.params).toEqual({ arguments: {} });
    expect(sent.find((m) => m.method === "ui/notifications/tool-result")?.params).toEqual({
      content: [{ type: "text", text: "t" }],
      structuredContent: { time: "t" },
    });
  });

  it("sends a ui/message only as user text, and reports a refusal as a JSON-RPC error", async () => {
    const messages: string[] = [];
    const { host, sent } = setup({
      sendMessage: async (text) => {
        if (text === "no") throw new McpAppRefusal("Declined by the user.");
        messages.push(text);
      },
    });
    host.receive(uiMessage(1, { role: "user", content: textBlock("one") }));
    host.receive(uiMessage(2, { role: "user", content: [textBlock("two"), textBlock("lines")] }));
    host.receive(uiMessage(3, { role: "user", content: [{ type: "image", data: "x" }] }));
    host.receive(uiMessage(4, { role: "user", content: textBlock("  ") }));
    host.receive(uiMessage(5, { role: "assistant", content: textBlock("x") }));
    host.receive(uiMessage(6, { role: "user", content: textBlock("no") }));
    await flush();
    expect(messages).toEqual(["one", "two\nlines"]);
    expect(sent.find((m) => m.id === 1)?.result).toEqual({});
    for (const id of [3, 4, 5]) expect(sent.find((m) => m.id === id)?.error).toMatchObject({ code: -32602 });
    expect(sent.find((m) => m.id === 6)).toEqual({
      jsonrpc: "2.0",
      id: 6,
      error: { code: -32000, message: "Declined by the user." },
    });
  });

  it("opens only http(s) links", async () => {
    const opened: string[] = [];
    const { host, sent } = setup({ openLink: async (url) => void opened.push(url) });
    host.receive({ jsonrpc: "2.0", id: 1, method: "ui/open-link", params: { url: "javascript:alert(1)" } });
    host.receive({ jsonrpc: "2.0", id: 2, method: "ui/open-link", params: { url: "file:///etc/passwd" } });
    host.receive({ jsonrpc: "2.0", id: 3, method: "ui/open-link", params: { url: "https://example.com/a" } });
    await flush();
    expect(opened).toEqual(["https://example.com/a"]);
    expect(sent.find((m) => m.id === 1)?.error).toMatchObject({ code: -32602 });
    expect(sent.find((m) => m.id === 2)?.error).toMatchObject({ code: -32602 });
    expect(sent.find((m) => m.id === 3)?.result).toEqual({});
  });

  it("refuses what ADE does not offer apps, malformed messages and unknown methods", () => {
    const { host, sent } = setup();
    for (const [id, method] of [
      [1, "tools/call"],
      [2, "resources/read"],
      [3, "ui/update-model-context"],
      [4, "ui/unknown"],
      [5, "sampling/createMessage"],
    ] as const)
      host.receive({ jsonrpc: "2.0", id, method, params: { name: "refresh", uri: "ui://x" } });
    host.receive({ jsonrpc: "2.0", id: 6, method: "ping", params: { big: 1n } });
    host.receive({ jsonrpc: "1.0", id: 7, method: "ping" });
    host.receive("ping");
    expect(sent.map((message) => [message.id, (message.error as { code: number }).code])).toEqual([
      [1, -32601],
      [2, -32601],
      [3, -32601],
      [4, -32601],
      [5, -32601],
      [6, -32602],
    ]);
  });

  it("hands over the files an app saves under names a file system takes", async () => {
    const saved: McpAppDownload[][] = [];
    const { host, sent } = setup({ downloadFile: async (files) => void saved.push(files) });
    const ask = (id: number, contents: unknown) =>
      host.receive({ jsonrpc: "2.0", id, method: "ui/download-file", params: { contents } });
    ask(1, [
      { type: "resource", resource: { uri: "file:///a/../report.csv?x=1", mimeType: "text/csv", text: "a,b" } },
      { type: "resource", resource: { uri: "x", name: "../a:b\u0000.bin", blob: "AAE=" } },
      { type: "resource_link", uri: "ui://demo/full", name: "full.csv" },
    ]);
    for (const [id, contents] of [
      [2, []],
      [3, [{ type: "text", text: "x" }]],
      [4, [{ type: "resource", resource: { uri: "x", blob: "?" } }]],
    ] as const)
      ask(id, contents);
    await flush();
    expect(saved).toEqual([
      [
        { name: "report.csv", mimeType: "text/csv", bytes: new TextEncoder().encode("a,b") },
        { name: "..-a-b-.bin", bytes: new Uint8Array([0, 1]) },
        { name: "full.csv", uri: "ui://demo/full" },
      ],
    ]);
    for (const id of [2, 3, 4])
      expect(sent.find((message) => message.id === id)?.error).toMatchObject({ code: -32602 });
    const declined = setup({ downloadFile: () => Promise.reject(new McpAppRefusal("Declined by the user.")) });
    declined.host.receive({
      jsonrpc: "2.0",
      id: 1,
      method: "ui/download-file",
      params: { contents: [{ type: "resource_link", uri: "ui://demo/full" }] },
    });
    await flush();
    expect(declined.sent[0]?.result).toEqual({ isError: true });
  });
});
