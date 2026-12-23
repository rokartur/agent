// The browser tab's side of ade/tauri/src/browser.rs and local_page.rs. Tauri turns Rust's snake_case parameters into
// camelCase arguments; every event names its tab, and the window's own webview hears only its tabs' events.

import { invoke } from "@tauri-apps/api/core";
import type { UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import type {
  BrowserImportOutcome,
  BrowserImportSourceId,
  BrowserImportSources_Serialize as BrowserImportSources,
} from "./bindings";
import type { Address } from "./browser-address";
import type { McpAppCsp, McpAppToolResult } from "./mcp-app";

// The names are the Rust types', which ade/tauri/src/browser.rs exports for bindings.ts.

/** Where a tab's page sits in the window, in CSS pixels of the window's page. */
export type BrowserBounds = { x: number; y: number; width: number; height: number };
/** The colour scheme a tab's page sees: the app's, or one the user chose for the tab. */
export type BrowserAppearance = "system" | "light" | "dark";

/** Why the tab shows a notice: in place of the page when it failed, over it for a blocked address or a download. */
export type BrowserProblem =
  | { kind: "unreachable"; url: string }
  | { kind: "crashed"; url: string }
  | { kind: "blocked"; url: string }
  | { kind: "download"; url: string };

export type BrowserState = {
  tab: string;
  url: string;
  /** The address as the address bar shows it: the file's for a local page. */
  shown: string;
  title: string;
  loading: boolean;
  canGoBack: boolean;
  canGoForward: boolean;
  zoom: number;
  appearance: BrowserAppearance;
  picking: boolean;
  problem: BrowserProblem | null;
  /** Whether CEF holds the page's sound muted, as the browser itself says. */
  muted: boolean;
  /** Whether a media element of the page's document plays with sound. Muting the tab does not change it. */
  audible: boolean;
  /**
   * The address a new tab opens to show this page again, as the address bar has it: the page the tab is at, the one it
   * was opened for until that commits, or the one that failed to load. Null for a Page server's address, whose token is
   * never handed on.
   */
  location: string | null;
  /** Whether this build opens DevTools for the page. */
  devTools: boolean;
};

/** How a tab opens a page, beside where. */
export type BrowserOpening = {
  /** The page joins the recent ones: the user typed or chose it, rather than an agent sending it. */
  remember: boolean;
  /**
   * Mutes or unmutes the tab in the same call, so a new tab that is to be silent is so before its page can play. Without
   * it the sound stays as it is.
   */
  muted?: boolean | null;
  /** The zoom a new tab starts at. An open tab keeps its own. */
  zoom?: number | null;
  /** The colour scheme a new tab's pages see. An open tab keeps its own. */
  appearance?: BrowserAppearance | null;
  /**
   * The profile a new tab keeps its cookies, storage and cache in, by its id: "incognito" for one that keeps nothing,
   * the default profile when left out. An open tab stays in the profile it opened in.
   */
  profile?: string | null;
  /** The session whose conversation the user opened the page beside: its agent may look at the tab. */
  session?: string | null;
};

/**
 * The size a tab's page lays out at when that is not its view's own: in the view's pixels, which the page's zoom then
 * divides, and how much smaller than that the page is drawn so that it fits its view.
 */
export type BrowserViewport = { width: number; height: number; scale: number };

/** Where the element sits in its page's viewport, in CSS pixels. */
export type PickedBox = { x: number; y: number; width: number; height: number };

/** What the page says about the element the user picked, capped. */
export type PickedElement = {
  url: string;
  title: string;
  tag: string;
  selector: string;
  text: string;
  html: string;
  attributes: Record<string, string>;
  styles: Record<string, string>;
  rect: PickedBox;
};

/** The element the user picked, with the note the chat gets; or why there is none. */
export type BrowserPick =
  | { tab: string; element: PickedElement; note: string; name: string }
  | { tab: string; cancelled: true }
  | { tab: string; error: string };

/**
 * A key the page reported while it had focus: one of the tab's own commands, or one of the window's (`toggle`, `back`,
 * `forward`, `focusNext`, `focusPrevious`) that the tab presses again on the window's document.
 */
export type BrowserKey =
  | "find"
  | "address"
  | "reload"
  | "hardReload"
  | "zoomIn"
  | "zoomOut"
  | "zoomReset"
  | "toggle"
  | "back"
  | "forward"
  | "focusNext"
  | "focusPrevious";

/** A key the page reported while it had focus. */
export type BrowserKeyEvent = { tab: string; key: BrowserKey };

export type BrowserAction =
  | { kind: "back" }
  | { kind: "forward" }
  | { kind: "reload" }
  | { kind: "hardReload" }
  | { kind: "stop" }
  | { kind: "close" }
  | { kind: "focus" }
  | { kind: "zoom"; scale: number }
  | { kind: "appearance"; appearance: BrowserAppearance }
  | { kind: "mute"; muted: boolean }
  | { kind: "viewport"; viewport: BrowserViewport | null }
  | { kind: "clearCookies" }
  | { kind: "clearCache" }
  | { kind: "devTools" };

export type FindResult = { matches: number; active: number };
export type BrowserCapture = { name: string; data: string; width: number; height: number; url: string };
export type LocalServer = { port: number; command: string; pid?: number; started?: number };
export type RecentPage = { url: string; title: string; visited: number };
/** Where the frame loads a served MCP App document. */
export type McpAppDocument = { url: string };

export const STATE_EVENT = "browser-state";
export const PICK_EVENT = "browser-pick";
export const KEY_EVENT = "browser-key";

/** Opens tab `id` at `address`, or sends the open tab there. */
export const browserOpen = (id: string, address: Address, bounds: BrowserBounds, opening: BrowserOpening) =>
  invoke<void>("browser_open", { id, address, bounds, opening });
export const browserPlace = (id: string, bounds: BrowserBounds | null) => invoke<void>("browser_place", { id, bounds });
export const browserAction = (id: string, action: BrowserAction) => invoke<void>("browser_action", { id, action });
export const browserFind = (id: string, query: string, forward: boolean, next: boolean) =>
  invoke<FindResult>("browser_find", { id, query, forward, next });
export const browserPick = (id: string, on: boolean) => invoke<void>("browser_pick", { id, on });
export const browserCapture = (id: string) => invoke<BrowserCapture>("browser_capture", { id });
export const stopBrowserServer = (session: string, server: LocalServer) =>
  invoke<void>("stop_browser_server", { id: session, port: server.port, pid: server.pid, started: server.started });
export const browserServers = (session: string) => invoke<LocalServer[]>("browser_servers", { id: session });
export const browserRecent = () => invoke<RecentPage[]>("browser_recent");
export const browserForget = (url: string | null) => invoke<void>("browser_forget", { url });
/**
 * Deletes the cookies and empties the cache of profile `profile`; with `remove` the profile goes for good, and no tab
 * opens in it again.
 */
export const browserProfileClear = (profile: string, remove: boolean) =>
  invoke<void>("browser_profile_clear", { profile, remove });

/** The browsers cookies can be imported from, or the one asked for; none, and who said so, where a policy forbids it. */
export const browserImportSources = (only?: BrowserImportSourceId) =>
  invoke<BrowserImportSources>("browser_import_sources", { only: only ?? null });
/** Copies the cookies of `source`'s profile in `directory` into the browser profile `profile`. */
export const browserImportCookies = (source: BrowserImportSourceId, directory: string, profile: string) =>
  invoke<BrowserImportOutcome>("browser_import_cookies", { source, directory, profile });

/** Serves an MCP App's document (`mcpAppDocument` in mcp-app.ts) from 127.0.0.1 to a frame of this window. */
export const serveMcpApp = (html: string, csp: McpAppCsp | undefined) =>
  invoke<McpAppDocument>("mcp_app_document", { html, csp: csp ?? null });
/** Stops serving a document `serveMcpApp` gave this window. */
export const releaseMcpApp = (url: string) => invoke<void>("mcp_app_release", { url });
/** The page and the call's result a session's log names as `document` (ade/tauri/src/mcp_apps.rs). */
export const storedMcpApp = (document: string) =>
  invoke<{ html: string; result: McpAppToolResult }>("mcp_app_stored", { document });
/** A tool of `server`, when an app in session `id` may call it. */
export const mcpAppTool = (id: string, server: string, name: string) =>
  invoke<{ title: string | null; readOnly: boolean; tool: unknown }>("mcp_app_tool", { id, server, name });
/** Runs a tool of `server` for an app; one that is not read-only needs `approved`, the user's yes to this call. */
export const callMcpAppTool = (id: string, server: string, name: string, args: unknown, approved: boolean) =>
  invoke<McpAppToolResult>("mcp_app_call", { id, server, name, arguments: args, approved });
export const readMcpAppResource = (id: string, server: string, uri: string) =>
  invoke<{ contents?: unknown[] }>("mcp_app_read", { id, server, uri });
/** Replaces what the app of call `call` tells the agent with the next message; empty text takes it back. */
export const setMcpAppContext = (id: string, call: string, text: string) =>
  invoke<void>("mcp_app_context", { id, call, text });

/** Hears `event` for tab `tab` only, on this window's own webview. */
export function onTabEvent<T extends { tab: string }>(
  event: string,
  tab: string,
  handler: (payload: T) => void,
): Promise<UnlistenFn> {
  return getCurrentWebview().listen<T>(event, ({ payload }) => {
    if (payload.tab === tab) handler(payload);
  });
}

/** Stops a listener that may still be starting, once it has. */
export function stopListening(listener: Promise<UnlistenFn>) {
  void listener.then(
    (stop) => stop(),
    () => undefined,
  );
}
