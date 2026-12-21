import { afterEach, describe, expect, it, vi } from "vitest";
import { MCP_APP_DOCUMENT_MESSAGE } from "./mcp-app";
import { attachMcpAppLink, type McpAppStop } from "./mcp-app-link";

// Node's MessageChannel delivers on a later turn of the event loop.
const settle = () => new Promise<void>((resolve) => setTimeout(resolve, 20));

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
  it("delivers an app's message only after its document confirms it is still alive", async () => {
    const { link, delivered, stops, fromApp } = setup();
    const document = channel();
    const probes: unknown[] = [];
    document.port1.onmessage = (event) => {
      probes.push(event.data);
      if (event.data && "alive" in event.data) document.port1.postMessage({ alive: event.data.alive });
    };
    fromApp({ ade: MCP_APP_DOCUMENT_MESSAGE, proof: "proof-1" }, [document.port2]);
    fromApp({ jsonrpc: "2.0", id: 1, method: "ping" });
    await settle();
    expect(probes).toEqual([{ alive: 0 }]);
    expect(delivered).toEqual([{ jsonrpc: "2.0", id: 1, method: "ping" }]);
    link.post({ jsonrpc: "2.0", id: 1, result: {} });
    await settle();
    expect(probes.at(-1)).toEqual({ message: { jsonrpc: "2.0", id: 1, result: {} }, origin: "http://tauri.localhost" });
    expect(stops).toEqual([]);
    link.dispose();
  });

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

  it("stops the app when its document goes away or the frame loads another one", async () => {
    const closed = setup();
    const document = channel();
    closed.fromApp({ ade: MCP_APP_DOCUMENT_MESSAGE, proof: "proof-1" }, [document.port2]);
    document.port1.postMessage({ closed: true });
    await settle();
    expect(closed.stops).toEqual(["navigated"]);

    const reloaded = setup();
    const second = channel();
    reloaded.frame.dispatchEvent(new Event("load"));
    reloaded.fromApp({ ade: MCP_APP_DOCUMENT_MESSAGE, proof: "proof-1" }, [second.port2]);
    reloaded.frame.dispatchEvent(new Event("load"));
    expect(reloaded.stops).toEqual(["navigated"]);
  });

  it("stops an app whose document never says hello within five seconds of loading", () => {
    vi.useFakeTimers();
    const { frame, stops } = setup();
    frame.dispatchEvent(new Event("load"));
    vi.advanceTimersByTime(4999);
    expect(stops).toEqual([]);
    vi.advanceTimersByTime(1);
    expect(stops).toEqual(["missing"]);
  });

  it("holds at most 256 messages the document has not confirmed", async () => {
    const { fromApp, link } = setup();
    const document = channel();
    const probes: unknown[] = [];
    document.port1.onmessage = (event) => probes.push(event.data);
    fromApp({ ade: MCP_APP_DOCUMENT_MESSAGE, proof: "proof-1" }, [document.port2]);
    for (let ix = 0; ix < 300; ix++) fromApp({ jsonrpc: "2.0", method: "ui/notifications/size-changed" });
    await settle();
    expect(probes).toHaveLength(256);
    link.dispose();
  });
});
