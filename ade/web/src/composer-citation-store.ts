// Where the quotes of this window's drafts came from. A quote is plain text in a draft; this is what turns it back
// into a chip that leads to its source, after a session switch, a stash, a paste or a restart. Only a key made of
// the quote (`citationKey`) and the source's session and row are kept, never the quoted text, and a private
// session's quote is kept in memory only.
import { citationKey, type QuoteSource } from "./composer-citations";

// v1 named rows by their count in the thread: read now, such an id can be another row's.
export const CITATIONS_STORAGE_KEY = "ade:composer-citations:v2";
/** The newest quotes are remembered; an older one is then only its text. */
export const MAX_REMEMBERED_QUOTES = 400;

type Storage = { getItem(key: string): string | null; setItem(key: string, value: string): void };

function isSource(value: unknown): value is QuoteSource {
  if (typeof value !== "object" || value === null) return false;
  const source = value as Record<string, unknown>;
  return (
    typeof source.session === "string" &&
    typeof source.row === "number" &&
    typeof source.turns === "number" &&
    (source.reply === undefined || typeof source.reply === "boolean")
  );
}

export function createCitationStore(storage: Storage | null) {
  // In the order they were quoted: a Map keeps it, and the oldest is the first to go.
  const sources = new Map<string, QuoteSource>(read());
  const memoryOnly = new Set<string>();

  function read(): [string, QuoteSource][] {
    try {
      const parsed: unknown = JSON.parse(storage?.getItem(CITATIONS_STORAGE_KEY) ?? "null");
      if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) return [];
      return Object.entries(parsed)
        .filter((entry): entry is [string, QuoteSource] => isSource(entry[1]))
        .slice(-MAX_REMEMBERED_QUOTES)
        .map(([key, { session, row, turns, reply }]) => [key, { session, row, turns, ...(reply ? { reply } : {}) }]);
    } catch {
      // Storage can be blocked or hold another version's value: the window then remembers from now on.
      return [];
    }
  }

  function write() {
    try {
      storage?.setItem(
        CITATIONS_STORAGE_KEY,
        JSON.stringify(Object.fromEntries([...sources].filter(([key]) => !memoryOnly.has(key)))),
      );
    } catch {
      // As above.
    }
  }

  return {
    /** Remembers where the quote with these lines came from. `persist` is false for a private session. */
    remember(markdown: string, source: QuoteSource, persist: boolean) {
      const key = citationKey(markdown);
      // Quoted again: it is the newest.
      sources.delete(key);
      sources.set(key, source);
      if (persist) memoryOnly.delete(key);
      else memoryOnly.add(key);
      for (const oldest of sources.keys()) {
        if (sources.size <= MAX_REMEMBERED_QUOTES) break;
        sources.delete(oldest);
        memoryOnly.delete(oldest);
      }
      write();
    },
    /** Where the quote with exactly these lines came from, or null for lines the window never quoted. */
    sourceOf(markdown: string): QuoteSource | null {
      return sources.get(citationKey(markdown)) ?? null;
    },
  };
}

function pageStorage(): Storage | null {
  try {
    // Only a page has storage; elsewhere (a test, a worker) the name may exist and do nothing.
    return typeof window === "undefined" ? null : window.localStorage;
  } catch {
    return null;
  }
}

/** The quotes of this window. */
export const citations = createCitationStore(pageStorage());
