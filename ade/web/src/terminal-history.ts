import type { Terminal } from "@xterm/xterm";

export const HISTORY_LINES = 5_000;
const LIMIT = 8 * 1024 * 1024;
const HIDDEN_MS = 10 * 60 * 1000;
const DATABASE = "ade-terminal-history";
const STORE = "snapshots";

// IndexedDB gets only ciphertext at a random address. A non-exportable, per-snapshot key never leaves the PTY
// owner's JS realm. A popup, the next application launch or a different terminal cannot read an old record.
async function transaction<T>(operation: (store: IDBObjectStore) => IDBRequest<T>): Promise<T> {
  const db = await new Promise<IDBDatabase>((resolve, reject) => {
    const request = indexedDB.open(DATABASE, 1);
    request.onupgradeneeded = () => request.result.createObjectStore(STORE);
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });
  try {
    return await new Promise<T>((resolve, reject) => {
      const tx = db.transaction(STORE, "readwrite");
      const request = operation(tx.objectStore(STORE));
      tx.oncomplete = () => resolve(request.result);
      tx.onabort = () => reject(tx.error);
    });
  } finally {
    db.close();
  }
}

type Ticket = { id: string; key: CryptoKey; iv: Uint8Array<ArrayBuffer> };

async function save(bytes: Uint8Array<ArrayBuffer>): Promise<Ticket> {
  const id = crypto.randomUUID();
  const key = await crypto.subtle.generateKey({ name: "AES-GCM", length: 256 }, false, ["encrypt", "decrypt"]);
  const iv = crypto.getRandomValues(new Uint8Array(12));
  const sealed = await crypto.subtle.encrypt({ name: "AES-GCM", iv }, key, bytes);
  await transaction((store) => store.put(sealed, id));
  return { id, key, iv };
}

async function read({ id, key, iv }: Ticket) {
  const sealed: unknown = await transaction((store) => store.get(id));
  if (!(sealed instanceof ArrayBuffer) || sealed.byteLength > LIMIT) throw new Error("Missing terminal history");
  return new Uint8Array(await crypto.subtle.decrypt({ name: "AES-GCM", iv }, key, sealed));
}
function discard(ticket: Ticket) {
  void transaction((store) => store.delete(ticket.id)).catch(() => {
    // The unique key is dropped even if the store has become unavailable.
  });
}

/** Serialize parsed cells only. Keep the newest complete rows within the byte budget, including the GCM tag. */
export function boundedScreen(serialize: (lines: number) => string) {
  const encoder = new TextEncoder();
  for (let lines = HISTORY_LINES; lines > 0; lines = Math.floor(lines / 2)) {
    const bytes = encoder.encode(serialize(lines));
    if (bytes.byteLength + 16 <= LIMIT) return bytes;
  }
  return undefined;
}

export class TerminalHistory {
  private timer?: ReturnType<typeof setTimeout>;
  private hidden = false;
  private disposed = false;
  private generation = 0;
  private saved?: { ticket: Ticket; offset: number };
  private restoring?: Promise<void>;
  constructor(
    private term: Terminal,
    private serialize: (lines: number) => string,
    private ready: (value: boolean) => void,
    private failed: () => void,
    private storage = { save, read, discard },
  ) {}

  setHidden(hidden: boolean) {
    if (this.disposed || hidden === this.hidden) return;
    this.hidden = hidden;
    if (hidden) this.schedule();
    else void this.wake();
  }

  private schedule() {
    if (!this.hidden || this.timer || this.disposed || this.saved || this.restoring) return;
    this.timer = setTimeout(() => {
      this.timer = undefined;
      const generation = this.generation;
      // Drain xterm's asynchronous parser, then abandon the snapshot if output races the disk write.
      this.term.write("", () => void this.suspend(generation));
    }, HIDDEN_MS);
  }

  private async suspend(generation: number) {
    try {
      if (this.disposed || !this.hidden || this.generation !== generation) return;
      const buffer = this.term.buffer.active;
      if (buffer.type !== "normal" || !buffer.baseY) return;
      const offset = buffer.baseY - buffer.viewportY;
      const bytes = boundedScreen(this.serialize);
      if (!bytes) return;
      const ticket = await this.storage.save(bytes);
      if (this.disposed || !this.hidden || this.generation !== generation) {
        this.storage.discard(ticket);
        return;
      }
      this.saved = { ticket, offset };
      this.term.options.scrollback = 0;
      this.ready(false);
    } catch {
      // Private profiles or a full disk may refuse storage. Keep the live buffer.
    } finally {
      this.schedule();
    }
  }

  /** Keep the normal output path synchronous. During a restore, enqueue each live chunk after the same barrier. */
  wake(): Promise<void> | undefined {
    this.generation++;
    if (!this.hidden) {
      clearTimeout(this.timer);
      this.timer = undefined;
    }
    const saved = this.saved;
    if (!saved) return this.restoring;
    this.saved = undefined;
    this.restoring = this.restore(saved.ticket, saved.offset);
    return this.restoring;
  }

  private async restore(ticket: Ticket, offset: number) {
    try {
      const screen = await this.storage.read(ticket);
      if (this.disposed) return;
      this.term.options.scrollback = HISTORY_LINES;
      this.term.options.disableStdin = true;
      this.term.reset();
      await new Promise<void>((resolve) => this.term.write(screen, resolve));
      if (!this.disposed) this.term.scrollToLine(Math.max(0, this.term.buffer.active.baseY - offset));
    } catch {
      if (!this.disposed) this.failed();
    } finally {
      this.storage.discard(ticket);
      this.restoring = undefined;
      if (!this.disposed) {
        this.term.options.scrollback = HISTORY_LINES;
        this.term.options.disableStdin = false;
        this.ready(true);
        this.schedule();
      }
    }
  }

  dispose() {
    this.disposed = true;
    clearTimeout(this.timer);
    if (this.saved) this.storage.discard(this.saved.ticket);
    this.saved = undefined;
  }
}
