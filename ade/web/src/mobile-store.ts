// What the phone keeps between visits (MOB-02, MOB-04): cached reads, drafts and queued messages as JSON values, and
// attachment bytes as blobs. IndexedDB in the browser; a Map in tests and where the browser keeps no site data.

export type Stored<T = unknown> = { value: T; at: number; size: number };

export interface MobileStore {
  /** Whether values survive a reload: false for the in-memory fallback. */
  readonly durable: boolean;
  get<T>(key: string): Promise<Stored<T> | undefined>;
  set(key: string, value: unknown, at?: number): Promise<void>;
  delete(key: string): Promise<void>;
  /** The keys that start with `prefix`, in key order. */
  keys(prefix: string): Promise<string[]>;
  putBlob(id: string, blob: Blob): Promise<void>;
  getBlob(id: string): Promise<Blob | undefined>;
  deleteBlob(id: string): Promise<void>;
  /** How much is kept: JSON characters and blob bytes. */
  usage(): Promise<{ entries: number; bytes: number }>;
  /** Removes the keys that start with `prefix` (every key for ""), and with "" every blob. */
  clear(prefix: string): Promise<void>;
}

const sizeOf = (value: unknown) => {
  try {
    return JSON.stringify(value)?.length ?? 0;
  } catch {
    return 0;
  }
};

/** A store that lasts as long as the page. */
export function memoryStore(now: () => number = Date.now): MobileStore {
  const values = new Map<string, Stored>();
  const blobs = new Map<string, Blob>();
  return {
    durable: false,
    async get<T>(key: string) {
      return values.get(key) as Stored<T> | undefined;
    },
    async set(key, value, at = now()) {
      // A structured clone, as IndexedDB keeps it: a later change to the object does not reach the stored copy.
      values.set(key, { value: structuredClone(value), at, size: sizeOf(value) });
    },
    async delete(key) {
      values.delete(key);
    },
    async keys(prefix) {
      return [...values.keys()].filter((key) => key.startsWith(prefix)).sort();
    },
    async putBlob(id, blob) {
      blobs.set(id, blob);
    },
    async getBlob(id) {
      return blobs.get(id);
    },
    async deleteBlob(id) {
      blobs.delete(id);
    },
    async usage() {
      let bytes = 0;
      for (const stored of values.values()) bytes += stored.size;
      for (const blob of blobs.values()) bytes += blob.size;
      return { entries: values.size + blobs.size, bytes };
    },
    async clear(prefix) {
      // A Map may lose entries while its keys are walked: the walk skips the ones deleted.
      for (const key of values.keys()) if (key.startsWith(prefix)) values.delete(key);
      if (!prefix) blobs.clear();
    },
  };
}

const DATABASE = "agent-mobile";
const VALUES = "values";
const BLOBS = "blobs";

function request<T>(req: IDBRequest<T>) {
  return new Promise<T>((resolve, reject) => {
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error ?? new Error("The browser refused to keep data for this site."));
  });
}

/** The IndexedDB store, or null where the browser refuses one (some private modes, a blocked database). */
export async function indexedStore(now: () => number = Date.now): Promise<MobileStore | null> {
  if (typeof indexedDB === "undefined") return null;
  let db: IDBDatabase;
  try {
    const open = indexedDB.open(DATABASE, 1);
    open.onupgradeneeded = () => {
      open.result.createObjectStore(VALUES);
      open.result.createObjectStore(BLOBS);
    };
    db = await request(open);
  } catch {
    return null;
  }
  const store = (name: string, mode: IDBTransactionMode) => db.transaction(name, mode).objectStore(name);
  const range = (prefix: string) => (prefix ? IDBKeyRange.bound(prefix, prefix + "\uffff") : undefined);
  return {
    durable: true,
    async get<T>(key: string) {
      return (await request(store(VALUES, "readonly").get(key))) as Stored<T> | undefined;
    },
    async set(key, value, at = now()) {
      await request(store(VALUES, "readwrite").put({ value, at, size: sizeOf(value) } satisfies Stored, key));
    },
    async delete(key) {
      await request(store(VALUES, "readwrite").delete(key));
    },
    async keys(prefix) {
      return (await request(store(VALUES, "readonly").getAllKeys(range(prefix)))).map(String);
    },
    async putBlob(id, blob) {
      await request(store(BLOBS, "readwrite").put(blob, id));
    },
    async getBlob(id) {
      return (await request(store(BLOBS, "readonly").get(id))) as Blob | undefined;
    },
    async deleteBlob(id) {
      await request(store(BLOBS, "readwrite").delete(id));
    },
    async usage() {
      const values = (await request(store(VALUES, "readonly").getAll())) as Stored[];
      const blobs = (await request(store(BLOBS, "readonly").getAll())) as Blob[];
      const bytes =
        values.reduce((sum, stored) => sum + stored.size, 0) + blobs.reduce((sum, blob) => sum + blob.size, 0);
      return { entries: values.length + blobs.length, bytes };
    },
    async clear(prefix) {
      const values = store(VALUES, "readwrite");
      if (prefix) await request(values.delete(range(prefix)!));
      else {
        await request(values.clear());
        await request(store(BLOBS, "readwrite").clear());
      }
    },
  };
}
