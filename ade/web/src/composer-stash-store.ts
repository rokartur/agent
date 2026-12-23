// The window's stash of drafts. The list is written to the page's storage so a restart keeps it; the files of a
// stashed draft stay in memory, because the app reads an attachment back only while it is in a session's draft.
// A draft of a private session, and a side question, are kept in memory only: nothing of them is written anywhere.
import { useSyncExternalStore } from "react";
import {
  boundToHost,
  parseStash,
  serializeStash,
  stashAdd,
  stashRemove,
  type StashEntry,
  type StashedFile,
} from "./composer-stash";

export const STASH_STORAGE_KEY = "ade:composer-stash:v1";

const FILE_LIFETIME = 24 * 60 * 60 * 1000;

type Storage = { getItem(key: string): string | null; setItem(key: string, value: string): void };

/** A side question is never stored, as `drafts.ts` never saves one. */
const sideQuestion = (text: string) => /^\s*\/btw(?:\s|$)/iu.test(text);

export function createStashStore(storage: Storage | null, now: () => number = Date.now) {
  let list: StashEntry[] = read();
  const files = new Map<string, File[]>();
  const timers = new Map<string, ReturnType<typeof setTimeout>>();
  function release(id: string) {
    files.delete(id);
    clearTimeout(timers.get(id));
    timers.delete(id);
  }
  function available(entry: StashEntry) {
    if (now() - entry.at >= FILE_LIFETIME) release(entry.id);
    return files.get(entry.id);
  }
  const memoryOnly = new Set<string>();
  const listeners = new Set<() => void>();
  let serial = 0;

  function read() {
    try {
      return parseStash(storage?.getItem(STASH_STORAGE_KEY) ?? null);
    } catch {
      // Storage can be blocked: the stash then lives as long as the window.
      return [];
    }
  }

  function commit(next: StashEntry[]) {
    list = next;
    try {
      storage?.setItem(STASH_STORAGE_KEY, serializeStash(next.filter((entry) => !memoryOnly.has(entry.id))));
    } catch {
      // As above.
    }
    for (const listener of listeners) listener();
  }

  return {
    list: () => list,
    subscribe(listener: () => void) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    /** Sets a draft aside. `private` keeps it out of storage; the result says why it was not stashed, if so. */
    add(draft: {
      text: string;
      files: File[];
      session: string;
      environment?: string;
      private: boolean;
    }): string | null {
      serial += 1;
      const entry: StashEntry = {
        id: `stash-${now().toString(36)}-${serial}`,
        text: draft.text,
        files: draft.files.map((file): StashedFile => ({ name: file.name, size: file.size, type: file.type })),
        session: draft.session,
        ...(boundToHost(draft) && draft.environment ? { environment: draft.environment } : {}),
        at: now(),
      };
      const added = stashAdd(list, entry);
      if (added.list === list) return added.problem;
      if (draft.private || sideQuestion(draft.text)) memoryOnly.add(entry.id);
      if (draft.files.length) {
        files.set(entry.id, draft.files);
        if (typeof window !== "undefined") {
          timers.set(
            entry.id,
            setTimeout(() => {
              release(entry.id);
              list = [...list];
              for (const listener of listeners) listener();
            }, FILE_LIFETIME),
          );
        }
      }
      commit(added.list);
      return null;
    },
    /** Takes an entry out: it leaves the stash, and its files are returned when the window still holds them. */
    take(id: string): { entry: StashEntry; files: File[] | null } | null {
      const entry = list.find((item) => item.id === id);
      if (!entry) return null;
      const held = available(entry) ?? null;
      release(id);
      memoryOnly.delete(id);
      commit(stashRemove(list, id));
      return { entry, files: entry.files.length ? held : [] };
    },
    remove(id: string) {
      if (!list.some((item) => item.id === id)) return;
      release(id);
      memoryOnly.delete(id);
      commit(stashRemove(list, id));
    },
    /** Whether the window still holds the files of an entry that has some. */
    hasFiles: (id: string) => {
      const entry = list.find((item) => item.id === id);
      return !!entry && !!available(entry);
    },
  };
}

function pageStorage(): Storage | null {
  try {
    // Only a page has the stash's storage; elsewhere (a test, a worker) the name may exist and do nothing.
    return typeof window === "undefined" ? null : window.localStorage;
  } catch {
    return null;
  }
}

/** The stash of this window. */
export const stash = createStashStore(pageStorage());

const none: StashEntry[] = [];

export function useStash() {
  return useSyncExternalStore(stash.subscribe, stash.list, () => none);
}
