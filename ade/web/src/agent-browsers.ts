// The tabs agents open in the browser they share with the user: ade/tauri/src/browser/automation.rs drives them, the
// window shows them as tabs of its dock or in the floating preview, and records them when an agent asks.
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { useEffect, useRef, useState } from "react";
import type { BrowserAppearance, BrowserState } from "./browser-ipc";
import { stopListening } from "./browser-ipc";
import { allProfiles, browserPreferences, useBrowserPreferences, type BrowserPreferences } from "./browser-prefs";
import { recordTab } from "./browser-recording";
import type { ViewportSetting } from "./browser-viewport";

/** A dialog of the page, which waits for an answer: `alert`, `confirm`, `prompt` or `beforeunload`. */
export type AgentDialog = { type: string; message: string; defaultValue: string };

/** What the window knows of an agent's tab beside its `BrowserState`. */
export type AgentBrowser = {
  tab: string;
  session: string;
  /** The user opened the tab beside the session's conversation, and its agent has looked at it. */
  byUser: boolean;
  profile: string;
  /** The user has the tab: the agent may look but not act. */
  human: boolean;
  generation: number;
  dialog: AgentDialog | null;
  viewport: ViewportSetting;
};

export type AgentBrowserAction =
  | { kind: "control"; human: boolean }
  | { kind: "dialog"; accept: boolean; promptText: string | null }
  | { kind: "viewport"; setting: ViewportSetting }
  | { kind: "unrecorded"; error: string };

type Defaults = {
  viewport: ViewportSetting;
  zoom: number;
  appearance: BrowserAppearance;
  profiles: { id: string; name: string }[];
  defaultProfileId: string;
};

export const agentBrowserState = (id: string) => invoke<BrowserState>("agent_browser_state", { id });
export const agentBrowserAction = (id: string, action: AgentBrowserAction) =>
  invoke<void>("agent_browser_action", { id, action });

/** What a new tab of an agent starts with, as this device's Settings say. */
export const agentDefaults = (preferences: BrowserPreferences): Defaults => ({
  viewport: preferences.defaultViewport,
  zoom: preferences.defaultZoom,
  appearance: preferences.defaultAppearance,
  profiles: allProfiles(preferences).map(({ id, name }) => ({ id, name })),
  defaultProfileId: preferences.defaultProfileId,
});

const queues = new Map<string, { current: Promise<void> }>();
/**
 * The line of requests for an agent's native view, one for the whole window: the view outlives the component that shows
 * it, so what the next one asks comes after what the last one did.
 */
export function agentQueue(id: string) {
  const queue = queues.get(id) ?? { current: Promise.resolve() };
  queues.set(id, queue);
  return queue;
}

/** A video an agent asked for, and how it ends. */
const recordings = new Map<string, { stop: () => void }>();
const reason = (cause: unknown) => (cause instanceof Error ? cause.message : String(cause));

/** Records tab `id` for its agent, which gets the file; T3 Code draws the pointer and no clicks or keys in these too. */
export function recordForAgent(id: string, limit: number) {
  const failed = (cause: unknown) => {
    recordings.delete(id);
    void agentBrowserAction(id, { kind: "unrecorded", error: reason(cause) }).catch(() => undefined);
  };
  if (recordings.has(id)) return;
  try {
    const fps = browserPreferences.get().browserRecordingFrameRate;
    const recording = recordTab(id, { fps, cursor: true, clicks: false, shortcuts: false }, () => undefined, {
      // The encoder still writes what it holds once it is told to stop.
      limit: limit - 1024 * 1024,
      save: async (video) => {
        await invoke<void>("agent_browser_recorded", video, { headers: { tab: id } });
        return id;
      },
    });
    recordings.set(id, recording);
    recording.saved.then((saved) => {
      if (saved === null) failed("No frames were captured. Nothing was saved.");
      else recordings.delete(id);
    }, failed);
  } catch (cause) {
    failed(cause);
  }
}

/** A tab an agent wants the user to see. */
export type Revealed = Pick<AgentBrowser, "tab" | "session" | "profile">;

/**
 * The tabs agents have in this window. `reveal` hears of each one an agent wants seen.
 */
export function useAgentBrowsers(reveal: (tab: Revealed) => void): readonly AgentBrowser[] {
  const [tabs, setTabs] = useState<readonly AgentBrowser[]>([]);
  const preferences = useBrowserPreferences();
  const heard = useRef(0);
  const show = useRef(reveal);
  show.current = reveal;
  useEffect(() => {
    const webview = getCurrentWebview();
    const listeners = [
      webview.listen<AgentBrowser[]>("agent-browsers", ({ payload }) => {
        heard.current += 1;
        setTabs(payload);
        for (const id of queues.keys()) if (!payload.some((tab) => tab.tab === id)) queues.delete(id);
        for (const [id, recording] of recordings) if (!payload.some((tab) => tab.tab === id)) recording.stop();
      }),
      webview.listen<Revealed>("agent-browser-show", ({ payload }) => show.current(payload)),
      webview.listen<{ tab: string; on: boolean; limit?: number }>("agent-browser-record", ({ payload }) => {
        if (payload.on) recordForAgent(payload.tab, payload.limit ?? Infinity);
        else recordings.get(payload.tab)?.stop();
      }),
    ];
    return () => listeners.forEach(stopListening);
  }, []);
  useEffect(() => {
    const asked = heard.current;
    void invoke<AgentBrowser[]>("agent_browsers", { defaults: agentDefaults(preferences) }).then(
      // What an event said meanwhile is newer.
      (known) => heard.current === asked && setTabs(known),
      () => undefined,
    );
  }, [preferences]);
  return tabs;
}
