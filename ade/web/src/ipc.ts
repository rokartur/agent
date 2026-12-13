import { Channel, invoke } from "@tauri-apps/api/core";
import type {
  LaunchInfo_Serialize as LaunchInfo,
  Layout_Serialize,
  Node,
  SessionInfo_Serialize,
  Tab,
  Update_Serialize,
} from "./bindings";

export type Update = Update_Serialize;
export type Layout = Layout_Serialize;
export type SessionInfo = SessionInfo_Serialize;
export type { Node, Tab };

// shortcut: argument names are typed here by hand; tauri-specta generates them once a Tauri 3 alpha ships
// tauri-apps/tauri#15326.
export const appVersion = () => invoke<string>("version");

export const launchInfo = () => invoke<LaunchInfo>("launch");

export const reportFirstPaint = () => invoke("first_paint", { userAgent: navigator.userAgent });

/** The OS accent as `#rrggbb`; null where the OS names none. */
export const systemAccent = () => invoke<string | null>("system_accent");

export const finishBench = (report: unknown) => invoke("finish_bench", { report });

/** A bench phase boundary, where `bench/run.ts` samples the app's CPU time and RSS. */
export const mark = (name: string) => invoke("mark", { name });

/** Delivers the window's agent events, at most one batch per frame. A second call replaces the first. */
export function subscribe(onUpdates: (updates: Update[]) => void) {
  const channel = new Channel<Update[]>();
  channel.onmessage = onUpdates;
  return invoke("subscribe", { channel });
}

export const startSession = (command: string[], cwd: string) => invoke<number>("start_session", { command, cwd });

/** Resolves with ACP's stop reason when the turn ends. */
export const sendPrompt = (session: number, text: string) => invoke<string>("send_prompt", { session, text });

export const cancelTurn = (session: number) => invoke("cancel_turn", { session });

export const answer = (session: number, request: unknown, answer: unknown) =>
  invoke("answer", { session, request, answer });

export const closeSession = (session: number) => invoke("close_session", { session });

/** Starts `command` in a PTY as terminal `id`; its output arrives as raw bytes, at most one message per frame. */
export function openTerminal(
  id: number,
  command: string[],
  cols: number,
  rows: number,
  onOutput: (bytes: ArrayBuffer) => void,
) {
  const output = new Channel<ArrayBuffer>();
  output.onmessage = onOutput;
  return invoke("term_open", { id, command, cols, rows, output });
}

export const writeTerminal = (id: number, data: string) => invoke("term_write", { id, data });

export const closeTerminal = (id: number) => invoke("term_close", { id });

/** The saved layout made fit to show, or the default one. */
export const loadLayout = () => invoke<Layout>("layout");

export const saveLayout = (layout: Layout) => invoke("save_layout", { layout });

/** The sessions not archived, the most recently updated first. */
export const sessions = () => invoke<SessionInfo[]>("sessions");

/** Shows `tab` in a window of its own; it comes back as a `popped_in` event when that window closes. */
export const popOut = (tab: Tab, title: string) => invoke("pop_out", { tab, title });

/** Whether a turn runs: quitting then waits for a held key. */
export const working = () => invoke<boolean>("working");

export const quit = () => invoke("quit");
