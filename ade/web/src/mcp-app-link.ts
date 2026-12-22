// Binds an MCP App's bridge to one document of its frame, after T3 Code's mcpAppDocumentLink.ts. The document's first
// script (mcp-app.ts) posts the proof the preview server put in it with a private port; the host answers only over
// that port, and acts on a message only once the document confirms it is still the one that sent it. A frame that
// navigates elsewhere, or a document without the proof, stops the app.

import { MCP_APP_DOCUMENT_MESSAGE, MCP_APP_DOCUMENT_TIMEOUT_MS } from "./mcp-app";

const MAX_UNCONFIRMED_MESSAGES = 256;

export type McpAppStop = "missing" | "navigated";

type Scope = Pick<Window, "addEventListener" | "removeEventListener"> & { location: { origin: string } };
type Frame = Pick<HTMLIFrameElement, "contentWindow" | "addEventListener" | "removeEventListener">;

export type McpAppLink = { dispose: () => void; post: (message: unknown) => void };

export function attachMcpAppLink(
  frame: Frame,
  proof: string,
  deliver: (data: unknown) => void,
  onStop: (reason: McpAppStop) => void,
  scope: Scope = window,
  onEscape?: () => void,
): McpAppLink {
  let port: MessagePort | undefined;
  let disposed = false;
  let loaded = false;
  let handshake: ReturnType<typeof setTimeout> | undefined;
  let nextProbe = 0;
  const unconfirmed = new Map<number, unknown>();

  const dispose = () => {
    disposed = true;
    clearTimeout(handshake);
    scope.removeEventListener("message", receive);
    frame.removeEventListener("load", onLoad);
    if (port !== undefined) {
      port.onmessage = null;
      port.close();
      port = undefined;
    }
    unconfirmed.clear();
  };
  const stop = (reason: McpAppStop) => {
    dispose();
    onStop(reason);
  };
  function receive(event: Event) {
    const message = event as MessageEvent;
    if (disposed || message.source === null || message.source !== frame.contentWindow) return;
    const ports = message.ports ?? [];
    if (port === undefined) {
      const data = message.data as { ade?: unknown; proof?: unknown } | null;
      const candidate = ports[0];
      if (data?.ade !== MCP_APP_DOCUMENT_MESSAGE || data.proof !== proof || ports.length !== 1 || !candidate) {
        for (const transferred of ports) transferred.close();
        stop("missing");
        return;
      }
      clearTimeout(handshake);
      port = candidate;
      port.onmessage = (reply: MessageEvent) => {
        if (disposed) return;
        const answer = reply.data as { closed?: unknown; alive?: unknown; escape?: unknown } | null;
        if (answer?.closed === true) {
          stop("navigated");
          return;
        }
        if (answer?.escape === true) {
          onEscape?.();
          return;
        }
        const probe = answer?.alive;
        if (typeof probe !== "number" || !unconfirmed.has(probe)) return;
        const data = unconfirmed.get(probe);
        unconfirmed.delete(probe);
        deliver(data);
      };
      return;
    }
    if (unconfirmed.size >= MAX_UNCONFIRMED_MESSAGES) return;
    unconfirmed.set(nextProbe, message.data);
    port.postMessage({ alive: nextProbe++ });
  }
  function onLoad() {
    if (loaded) {
      stop(port === undefined ? "missing" : "navigated");
    } else if (port === undefined) {
      // The bootstrap's message and the frame's load event come in either order.
      handshake = setTimeout(() => stop("missing"), MCP_APP_DOCUMENT_TIMEOUT_MS);
    }
    loaded = true;
  }

  scope.addEventListener("message", receive);
  frame.addEventListener("load", onLoad);
  return {
    dispose,
    post: (message) => port?.postMessage({ message, origin: scope.location.origin }),
  };
}
