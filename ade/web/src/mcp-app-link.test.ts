import { afterEach, describe, expect, it, vi } from "vitest";
import { MCP_APP_DOCUMENT_MESSAGE } from "./mcp-app";
import { attachMcpAppLink, type McpAppStop } from "./mcp-app-link";

function setup() {
  const scope = Object.assign(new EventTarget(), { location: { origin: "http://tauri.localhost" } });
  const appWindow = {};
  const frame = Object.assign(new EventTarget(), { contentWindow: appWindow });
  const delivered: unknown[] = [];
  const stops: McpAppStop[] = [];
  const link = attachMcpAppLink(
    frame as unknown as HTMLIFrameElement,
    "proof-1",
    (data) => delivered.push(data),
    (reason) => stops.push(reason),
    scope as unknown as Window,
  );
  const fromApp = (data: unknown, ports: MessagePort[] = [], source: unknown = appWindow) =>
    scope.dispatchEvent(Object.assign(new Event("message"), { data, ports, source }));
  return { scope, frame, link, delivered, stops, fromApp };
}

const channels: MessageChannel[] = [];
const channel = () => {
  const made = new MessageChannel();
  channels.push(made);
  return made;
};

afterEach(() => {
  for (const made of channels.splice(0)) {
    made.port1.close();
    made.port2.close();
  }
  vi.useRealTimers();
});

describe("attachMcpAppLink", () => {
  it("stops an app whose document has no proof, or another one", () => {
    const wrong = setup();
    const document = channel();
    wrong.fromApp({ ade: MCP_APP_DOCUMENT_MESSAGE, proof: "guess" }, [document.port2]);
    expect(wrong.stops).toEqual(["missing"]);
    const plain = setup();
    plain.fromApp({ jsonrpc: "2.0", method: "ui/notifications/initialized" });
    expect(plain.stops).toEqual(["missing"]);
  });

  it("ignores messages from any window but the frame's", () => {
    const { stops, delivered, fromApp, link } = setup();
    fromApp({ ade: MCP_APP_DOCUMENT_MESSAGE, proof: "proof-1" }, [], {});
    fromApp({ ade: MCP_APP_DOCUMENT_MESSAGE, proof: "proof-1" }, [], null);
    expect(stops).toEqual([]);
    expect(delivered).toEqual([]);
    link.dispose();
  });
});
