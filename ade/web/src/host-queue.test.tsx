import { describe, expect, test } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import type { QueuedMessage } from "./client-access-bindings";
import { HostQueueList } from "./host-queue.tsx";

const message = (over: Partial<QueuedMessage> = {}): QueuedMessage => ({
  id: "mcp-1",
  text: "Then lint",
  from: "Example Assistant",
  held: false,
  error: "",
  ...over,
});
const draw = (messages: QueuedMessage[], error = "") =>
  renderToStaticMarkup(<HostQueueList messages={messages} error={error} onSend={() => {}} onCancel={() => {}} />);

describe("messages an outside app left for a session (EXT-06)", () => {
  test("nothing waits: nothing is drawn", () => {
    expect(draw([])).toBe("");
    expect(draw([], "too late")).toBe("");
  });

  test("each says whose it is and can be sent on or removed", () => {
    const html = draw([message(), message({ id: "mcp-2", text: "Then commit", from: "This computer" })]);
    expect(html).toContain('aria-label="2 waiting from outside"');
    expect(html).toContain("From Example Assistant");
    expect(html).toContain('aria-label="Send the message from This computer now"');
    expect(html).toContain('aria-label="Remove the message from Example Assistant"');
    expect(html).not.toContain("Paused");
  });

  test("a held queue says so, and a refused message says why", () => {
    const html = draw([message({ held: true, error: "The agent stopped." })], "That message is no longer there.");
    expect(html).toContain("Paused");
    expect(html).toContain("The agent stopped.");
    expect(html).toContain("That message is no longer there.");
  });
});
