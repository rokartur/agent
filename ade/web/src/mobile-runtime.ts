// The paired device's parts, made once by mobile-main.tsx before the first render, and the hooks the screens read
// them through.
import { useEffect, useRef, useState, useSyncExternalStore } from "react";
import type { CrashLog } from "./mobile-crash";
import type { MobileIpc } from "./mobile-ipc";
import type { Filing, LocalDraft, Offline, Queued } from "./mobile-offline";
import type { Me, Transport } from "./mobile-transport";

export type Certificate = "trusted" | "untrusted" | "unknown";

export type Runtime = {
  transport: Transport;
  offline: Offline;
  ipc: MobileIpc;
  crash: CrashLog;
  /** The hashed name of the bundle, which tells two builds apart. */
  build: string;
  /** Whether this browser trusts the computer's certificate, as the service worker's registration told. */
  certificate: Certificate;
  /** The pairing code the opening link carried, already taken out of the address. */
  code: string | null;
  /** Whether the saved state lasts past a reload: false where the browser keeps no site data. */
  durable: boolean;
};

let current: Runtime | null = null;
const watchers = new Set<() => void>();

export function setRuntime(next: Runtime) {
  current = next;
  for (const watcher of watchers) watcher();
}

export function runtime(): Runtime {
  if (!current) throw new Error("The mobile app started without its runtime.");
  return current;
}

/** Changes a field of the runtime that the page learns late, such as the certificate's trust. */
export function updateRuntime(change: Partial<Runtime>) {
  setRuntime({ ...runtime(), ...change });
}

export function useRuntime(): Runtime {
  return useSyncExternalStore(
    (watcher) => {
      watchers.add(watcher);
      return () => void watchers.delete(watcher);
    },
    runtime,
    runtime,
  );
}

export function useConnection() {
  const { transport } = useRuntime();
  return useSyncExternalStore(transport.watch, () => transport.connection);
}

/** The computer this device is paired with, also while it cannot be reached. */
export function useKnown(): Me | null {
  const { transport } = useRuntime();
  return useSyncExternalStore(transport.watch, () => transport.known);
}

/** When the shown answer of `method(args)` was saved on this device, while it is not the computer's current one. */
export function useStaleAt(method: string, args: unknown) {
  const { ipc } = useRuntime();
  const key = JSON.stringify(args);
  return useSyncExternalStore(ipc.watchStale, () => ipc.staleAt(method, JSON.parse(key) as unknown));
}

const pairingWatchers = new Set<() => void>();

/** Asks the app to show the pairing screen, as Settings → Pair again does. */
export function requestPairing() {
  for (const watcher of pairingWatchers) watcher();
}

export function onPairingRequest(watcher: () => void) {
  pairingWatchers.add(watcher);
  return () => void pairingWatchers.delete(watcher);
}

/** Whether session `id` is private, so that nothing of it stays on this device. */
export function useIsPrivate(id: string) {
  const { ipc } = useRuntime();
  return useSyncExternalStore(ipc.watchPrivate, () => ipc.isPrivate(id));
}

/** Reads `load` again whenever the device's queue, drafts or kept files change, or `key` does. */
function useOfflineValue<T>(load: (offline: Offline) => Promise<T>, initial: T, key: string) {
  const { offline } = useRuntime();
  const [value, setValue] = useState<T>(initial);
  const loader = useRef(load);
  loader.current = load;
  useEffect(() => {
    let active = true;
    const read = () =>
      void loader.current(offline).then(
        (next) => active && setValue(next),
        () => {},
      );
    read();
    const stop = offline.watch(read);
    return () => {
      active = false;
      stop();
    };
  }, [offline, key]);
  return value;
}

/** The messages waiting for computer `host`, in order; only session `session`'s when given. */
export function useOutbox(host: string | undefined, session?: string): Queued[] {
  return useOfflineValue(
    async (offline) => {
      if (!host) return [];
      const items = await offline.queued(host);
      return session ? items.filter((item) => item.session === session) : items;
    },
    [],
    `${host}\0${session ?? ""}`,
  );
}

/** What was filed on this device and waits for computer `host`. */
export function useFilings(host: string | undefined): Filing[] {
  return useOfflineValue(async (offline) => (host ? offline.filings(host) : []), [], `${host}`);
}

export function useLocalDraft(host: string | undefined, session: string): LocalDraft | undefined {
  return useOfflineValue(
    async (offline) => (host ? offline.draft(host, session) : undefined),
    undefined,
    `${host}\0${session}`,
  );
}

/** How the connection reads to a person, short. */
export function connectionLabel(connection: Transport["connection"]) {
  switch (connection.state) {
    case "online":
      return "Connected";
    case "connecting":
    case "starting":
      return "Connecting…";
    case "offline":
      return "Offline";
    case "unpaired":
      return "Not paired";
  }
}

const MINUTES: Record<string, number> = { m: 1, h: 60, d: 1440 };

/** A list row's "now", "5m", "3h" or "2d" as it reads `minutes` after the computer said it. */
export function aged(said: string, minutes: number) {
  const total = (Number.parseInt(said) || 0) * (MINUTES[said.at(-1)!] ?? 0) + minutes;
  if (total < 1) return "now";
  if (total < 60) return `${total}m`;
  if (total < 1440) return `${Math.floor(total / 60)}h`;
  return `${Math.floor(total / 1440)}d`;
}

/** "just now", "5 min ago", "3 h ago", "2 d ago". */
export function ago(at: number, now = Date.now()) {
  const minutes = Math.floor((now - at) / 60_000);
  if (minutes < 1) return "just now";
  if (minutes < 60) return `${minutes} min ago`;
  const hours = Math.floor(minutes / 60);
  if (hours < 48) return `${hours} h ago`;
  return `${Math.floor(hours / 24)} d ago`;
}
