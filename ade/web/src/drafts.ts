import { tellUnsaved } from "./unsaved";

/** A confirmed copy and the latest edit. Only one write per composer may be in flight, including on quit. */
export type Draft = { text: string; paths: string[]; fresh?: boolean };
const pending = new Set<DraftWriter>();
const tellPending = () => tellUnsaved("drafts", pending.size > 0);
tellPending();

export async function flushDrafts() {
  await Promise.all([...pending].map((writer) => writer.flush()));
}

export function sameDraft(a: Draft, b: Draft) {
  return (
    !!a.fresh === !!b.fresh &&
    a.text === b.text &&
    a.paths.length === b.paths.length &&
    a.paths.every((path, i) => path === b.paths[i])
  );
}

export class DraftWriter {
  private saved: Draft;
  private latest: Draft;
  private timer?: ReturnType<typeof setTimeout>;
  private writing?: Promise<void>;
  private readonly save: (next: Draft, previous: Draft) => Promise<unknown>;
  private readonly failed: (error: unknown) => void;

  constructor(
    initial: Draft,
    save: (next: Draft, previous: Draft) => Promise<unknown>,
    failed: (error: unknown) => void,
  ) {
    this.saved = initial;
    this.latest = initial;
    this.save = save;
    this.failed = failed;
  }

  update(next: Draft, timing: "deferred" | "immediate" = "deferred") {
    // Side questions never enter the append-only log, including a flush
    // while the user is still typing. Preserve ordinary paths like /btw/file.
    if (/^\s*\/btw(?:\s|$)/i.test(next.text)) next = { ...next, text: "" };
    if (sameDraft(this.latest, next)) return;
    this.latest = next;
    pending.add(this);
    tellPending();
    // A native close can destroy a detached renderer before its timers or
    // pagehide run. Start IPC now. An in-flight flush drains the latest edit.
    if (timing === "immediate") {
      if (!this.writing) void this.flush().catch(this.failed);
      return;
    }
    // Bound the loss on a crash even while typing continuously. Normal quit flushes the last keystroke.
    this.timer ??= setTimeout(() => void this.flush().catch(this.failed), 120);
  }

  async flush(): Promise<void> {
    clearTimeout(this.timer);
    this.timer = undefined;
    if (this.writing) {
      await this.writing;
      return this.flush();
    }
    while (!sameDraft(this.saved, this.latest)) {
      const next = this.latest;
      try {
        this.writing = this.save(next, this.saved).then(() => {
          this.saved = next;
        });
        await this.writing;
      } finally {
        this.writing = undefined;
      }
    }
    pending.delete(this);
    tellPending();
  }
}
