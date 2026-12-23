import { invoke } from "@tauri-apps/api/core";
import { expect, test, vi } from "vitest";
import { agentDefaults, agentQueue, recordForAgent } from "./agent-browsers";
import { DEFAULT_BROWSER_PREFERENCES } from "./browser-prefs";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(async () => undefined) }));
vi.mock("@tauri-apps/api/webview", () => ({ getCurrentWebview: vi.fn() }));

test("WEB-11: a recording that cannot start tells the agent why, instead of leaving it to wait", async () => {
  vi.stubGlobal("document", { createElement: () => ({ getContext: () => null }) });
  try {
    recordForAgent("5f0c", 50 * 1024 * 1024);
    expect(invoke).toHaveBeenCalledExactlyOnceWith("agent_browser_action", {
      id: "5f0c",
      action: { kind: "unrecorded", error: "WebM recording is unavailable in this browser." },
    });
  } finally {
    vi.unstubAllGlobals();
  }
});

test("WEB-11: agents' tabs start as this device's Settings say, in any profile it has", () => {
  const work = { id: "profile-work", name: "Work" };
  expect(
    agentDefaults({ ...DEFAULT_BROWSER_PREFERENCES, defaultZoom: 1.5, profiles: [work], defaultProfileId: work.id }),
  ).toEqual({
    viewport: { kind: "fill" },
    zoom: 1.5,
    appearance: "system",
    profiles: [{ id: "default", name: "Default" }, { id: "incognito", name: "Incognito" }, work],
    defaultProfileId: work.id,
  });
});

test("WEB-11: whoever shows an agent's view next waits for who showed it before", () => {
  expect(agentQueue("5f0c")).toBe(agentQueue("5f0c"));
  expect(agentQueue("5f0c")).not.toBe(agentQueue("6a1d"));
});
