import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, expect, test, vi } from "vitest";
import type { LiveThread } from "./thread";
import { ThreadNow } from "./thread-now";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(), Channel: vi.fn() }));
afterEach(() => vi.unstubAllGlobals());

function shown(page: string) {
  vi.stubGlobal("window", { __TAURI_INTERNALS__: { metadata: { currentWindow: { label: page } } } });
  const client = new QueryClient();
  client.setQueryData(["thread-goal", "s1"], { status: "paused", objective: "Ship 1.5", used: "" });
  const current = { thread: { rows: [], offline: false, failed: false }, working: false } as unknown as LiveThread;
  return renderToStaticMarkup(
    <QueryClientProvider client={client}>
      <ThreadNow id="s1" current={current} connected canForce={false} stopping={null} />
    </QueryClientProvider>,
  );
}

test("a paired device asks the agent for no goal, as the computer refuses its commands", () => {
  expect(shown("main")).toContain("Ship 1.5");
  expect(shown("mobile")).toBe("");
});
