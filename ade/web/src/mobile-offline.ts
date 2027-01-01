// Work made on the phone while the computer cannot be reached (MOB-02) and what it last showed (MOB-04). Everything is
// keyed by the computer's id, so a queue waits for the computer it was written for: a pairing with another computer
// on the same address leaves it alone.
import type { Section } from "./ipc";
import type { MobileStore } from "./mobile-store";

/** A message sent without a connection, waiting to go out in order. */
export type Queued = {
  key: string;
  /** Sent along as `send_prompt`'s `key`: the computer takes a message once, however often an answer is lost. */
  id: string;
  host: string;
  session: string;
  text: string;
  /** Attachment paths as the computer names them, or `offline/<id>/<name>` for bytes kept only here. */
  attachments: string[];
  at: number;
  state: "waiting" | "sending" | "failed";
  problem: string;
};

/** A draft written without a connection; `previous` is the one the computer last confirmed. */
export type LocalDraft = {
  host: string;
  session: string;
  text: string;
  paths: string[];
  previous: string;
  previousPaths: string[];
  /** A plain save from empty lost its answer, or this edit clears exactly that save. */
  interrupted?: { previous: string };
  at: number;
  /** Why the computer refused it: its draft changed meanwhile. Both stay until the user picks one. */
  conflict?: string;
};

/** A session filed without a connection, waiting to be told to the computer. One a session: the last one counts. */
export type Filing = {
  host: string;
  session: string;
  /** Where it goes; null keeps the section it has. */
  section: Section | null;
  archived: boolean;
  /** Where the computer had it, so that filing it back there cancels the change. */
  from: { section: Section; archived: boolean };
  /** The row's `version` then: the computer leaves a session alone that changed since. */
  seen: string;
  at: number;
  /**
   * The change as it was first sent, once it was: its answer may be lost and the computer have done it. Sent again
   * under the same key, it is not done twice and says how to undo it.
   */
  sent?: { key: string; section: Section | null; archived: boolean };
};

export const OFFLINE_PREFIX = "offline/";

export function isOfflinePath(path: string) {
  return path.startsWith(OFFLINE_PREFIX);
}

/** The file name an offline path keeps as its last segment, as the draft bridge reads it. */
export function offlineName(path: string) {
  return path.split("/").slice(2).join("/") || "file";
}

/** A random hex id. `crypto.randomUUID` needs a secure context, which a LAN address over HTTP is not. */
export function randomId() {
  const bytes = new Uint8Array(12);
  crypto.getRandomValues(bytes);
  return [...bytes].map((byte) => byte.toString(16).padStart(2, "0")).join("");
}

/** A stable text for a call's arguments, so the same read finds the same saved answer. */
export function argsKey(args: unknown): string {
  const sorted = (value: unknown): unknown => {
    if (Array.isArray(value)) return value.map(sorted);
    if (value && typeof value === "object")
      return Object.fromEntries(
        Object.keys(value as Record<string, unknown>)
          .sort()
          .map((key) => [key, sorted((value as Record<string, unknown>)[key])]),
      );
    return value;
  };
  return JSON.stringify(sorted(args ?? {}));
}

/** How many saved reads of session transcripts stay; older ones go first. */
const RECORDS_KEPT = 30;

export type Offline = ReturnType<typeof createOffline>;

export function createOffline(store: MobileStore, now: () => number = Date.now) {
  const watchers = new Set<() => void>();
  let counter = 0;
  const changed = () => {
    for (const watcher of watchers) watcher();
  };

  const queueKey = (host: string, at: number) =>
    `queue/${host}/${String(at).padStart(15, "0")}-${String(counter++).padStart(6, "0")}`;
  const draftKey = (host: string, session: string) => `draft/${host}/${session}`;
  const filingKey = (host: string, session: string) => `filing/${host}/${session}`;
  const cacheKey = (host: string, method: string, args: unknown) => `cache/${host}/${method}/${argsKey(args)}`;
  const recordsKey = (host: string, session: string) => `records/${host}/${session}`;
  const uploadedKey = (host: string, path: string) => `uploaded/${host}/${path}`;
  const uploadingKey = (host: string, path: string) => `uploading/${host}/${path}`;

  async function writeDraft(draft: Omit<LocalDraft, "at">, old: LocalDraft | undefined) {
    // A clear and a new edit can fall in the same millisecond. Only the matching reply may drop this edit.
    const next = { ...draft, at: Math.max(now(), (old?.at ?? -1) + 1) };
    if (next.conflict) delete next.interrupted;
    await store.set(draftKey(next.host, next.session), next);
    changed();
    return next;
  }

  return {
    store,
    watch(watcher: () => void) {
      watchers.add(watcher);
      return () => void watchers.delete(watcher);
    },

    async enqueue(
      host: string,
      session: string,
      text: string,
      attachments: string[],
      id = randomId(),
    ): Promise<Queued> {
      const at = now();
      const item: Queued = {
        key: queueKey(host, at),
        id,
        host,
        session,
        text,
        attachments,
        at,
        state: "waiting",
        problem: "",
      };
      await store.set(item.key, item, at);
      changed();
      return item;
    },
    /** The queue in the order it was written; only `host`'s when given. */
    async queued(host?: string): Promise<Queued[]> {
      const keys = await store.keys(host ? `queue/${host}/` : "queue/");
      const items = await Promise.all(keys.map(async (key) => (await store.get<Queued>(key))?.value));
      return items.filter((item): item is Queued => !!item);
    },
    async update(item: Queued) {
      await store.set(item.key, item, item.at);
      changed();
    },
    async remove(key: string) {
      const item = (await store.get<Queued>(key))?.value;
      await store.delete(key);
      if (item) await this.forgetBlobs(item.attachments, item.host);
      changed();
    },

    /** Keeps an attachment's bytes on the phone and names it with an offline path. */
    async keepBlob(blob: Blob, name: string): Promise<string> {
      const clean = name.replace(/[\\/]/g, "_") || "file";
      const path = `${OFFLINE_PREFIX}${randomId()}/${clean}`;
      await store.putBlob(path, blob);
      return path;
    },
    blob(path: string) {
      return store.getBlob(path);
    },
    /** Drops kept bytes that no queued message or draft still names. */
    async forgetBlobs(paths: string[], host: string) {
      const offline = paths.filter(isOfflinePath);
      if (!offline.length) return;
      const used = new Set<string>();
      for (const item of await this.queued(host)) for (const path of item.attachments) used.add(path);
      for (const key of await store.keys(`draft/${host}/`)) {
        for (const path of (await store.get<LocalDraft>(key))?.value.paths ?? []) used.add(path);
      }
      for (const path of offline) {
        if (used.has(path)) continue;
        await store.deleteBlob(path);
        await store.delete(uploadingKey(host, path));
        await store.delete(uploadedKey(host, path));
      }
    },
    /** The computer's path for an offline one already sent, so a retry does not send the bytes twice. */
    async uploaded(host: string, path: string) {
      return (await store.get<string>(uploadedKey(host, path)))?.value;
    },
    async setUploaded(host: string, path: string, remote: string) {
      await store.set(uploadedKey(host, path), remote);
      await store.delete(uploadingKey(host, path));
    },
    /** The computer's upload of an offline file that started and did not finish, to resume it. */
    async uploading(host: string, path: string) {
      return (await store.get<string>(uploadingKey(host, path)))?.value;
    },
    async setUploading(host: string, path: string, id: string) {
      await store.set(uploadingKey(host, path), id);
    },

    async draft(host: string, session: string) {
      return (await store.get<LocalDraft>(draftKey(host, session)))?.value;
    },
    /** Keeps a draft written offline; the first one keeps what the computer had confirmed before, and a conflict. */
    async keepDraft(draft: Omit<LocalDraft, "at">, plainText = false) {
      const old = await this.draft(draft.host, draft.session);
      const next = {
        ...draft,
        previous: old ? old.previous : draft.previous,
        previousPaths: old ? old.previousPaths : draft.previousPaths,
      };
      // The computer accepts an already empty draft as-is. Otherwise only the exact save that may have
      // landed can be cleared. A later edit still has the original confirmed base.
      if (plainText && !draft.text && old?.interrupted && old.text && draft.previous === old.text)
        next.interrupted = { previous: old.text };
      const conflict = draft.conflict ?? old?.conflict;
      if (conflict) next.conflict = conflict;
      else delete next.conflict;
      return writeDraft(next, old);
    },
    /** A late refusal must not restore a discarded draft or put a clear over text typed meanwhile. */
    async markDraftConflict({ host, session }: LocalDraft, conflict: string) {
      const latest = await this.draft(host, session);
      if (latest) await writeDraft({ ...latest, conflict }, latest);
    },
    async dropDraft(host: string, session: string) {
      await store.delete(draftKey(host, session));
      changed();
    },
    async drafts(host: string) {
      const keys = await store.keys(`draft/${host}/`);
      const drafts = await Promise.all(keys.map(async (key) => (await store.get<LocalDraft>(key))?.value));
      return drafts.filter((draft): draft is LocalDraft => !!draft);
    },

    async filing(host: string, session: string) {
      return (await store.get<Filing>(filingKey(host, session)))?.value;
    },
    async keepFiling(filing: Filing) {
      await store.set(filingKey(filing.host, filing.session), filing, filing.at);
      changed();
    },
    async dropFiling(host: string, session: string) {
      await store.delete(filingKey(host, session));
      changed();
    },
    /** The filings that wait for `host`, the oldest first. */
    async filings(host: string) {
      const keys = await store.keys(`filing/${host}/`);
      const filings = await Promise.all(keys.map(async (key) => (await store.get<Filing>(key))?.value));
      return filings.filter((filing): filing is Filing => !!filing).sort((a, b) => a.at - b.at);
    },

    /** The answer a read gave last time, with when it came. */
    async cached<T>(host: string, method: string, args: unknown) {
      const stored = await store.get<T>(
        method === "session_records"
          ? recordsKey(host, String((args as { id?: unknown }).id))
          : cacheKey(host, method, args),
      );
      return stored ? { value: stored.value, at: stored.at } : undefined;
    },
    async keep(host: string, method: string, args: unknown, value: unknown) {
      if (method !== "session_records") {
        await store.set(cacheKey(host, method, args), value);
        return;
      }
      await store.set(recordsKey(host, String((args as { id?: unknown }).id)), value);
      const keys = await store.keys(`records/${host}/`);
      if (keys.length <= RECORDS_KEPT) return;
      const dated = await Promise.all(keys.map(async (key) => ({ key, at: (await store.get(key))?.at ?? 0 })));
      dated.sort((a, b) => a.at - b.at);
      for (const { key } of dated.slice(0, dated.length - RECORDS_KEPT)) await store.delete(key);
    },
    /** Changes every saved answer to `method`, whatever arguments it was asked with; it stays as old as it was. */
    async reviseKept<T>(host: string, method: string, change: (value: T) => T) {
      for (const key of await store.keys(`cache/${host}/${method}/`)) {
        const kept = await store.get<T>(key);
        if (kept) await store.set(key, change(kept.value), kept.at);
      }
    },
    /** Forgets the saved reads (and with `everything` the queue, drafts and kept files too). */
    async clearCache(everything = false) {
      if (everything) await store.clear("");
      else {
        await store.clear("cache/");
        await store.clear("records/");
      }
      changed();
    },
  };
}
