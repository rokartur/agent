import { msg } from "./internationalization";
import type { Draft, Question } from "./question";
import type { QuestionAttachment } from "./question-files";
import { onRecords } from "./live";

/** Request ids are local to an agent session. A changed form cannot reuse the previous answers. */
export type Address = { owner: string; requestKey: string; signature: string };
type Progress = {
  index: number;
  drafts: Record<string, Draft>;
  collapsed: boolean;
  attachments?: QuestionAttachment[];
};
type Listener = (progress: Progress) => void;
export type DraftMessage =
  | { kind: "read" | "forget"; address: Address }
  | { kind: "copy" | "save"; address: Address; progress: Progress };
type Pending = { kind: string; request?: unknown; answer?: unknown };

const key = (address: Address) => JSON.stringify([address.owner, address.requestKey]);
const sameRequest = (a: Address, b: Address) => a.owner === b.owner && a.requestKey === b.requestKey;

/** In memory only. The main window keeps listening while the tab is detached, so closing the popup needs no final
 * asynchronous write. A form opened after the last edit can request a copy. A late copy never replaces local input. */
export class QuestionDrafts {
  private entries = new Map<string, { address: Address; progress: Progress; stop?: () => void }>();
  private listeners = new Map<Address, Listener>();
  private post: (message: DraftMessage) => void;
  private watch?: typeof onRecords;

  constructor(post: (message: DraftMessage) => void = () => {}, watch?: typeof onRecords) {
    this.post = post;
    this.watch = watch;
  }

  read(address: Address) {
    const saved = this.entries.get(key(address));
    return saved?.address.signature === address.signature ? saved.progress : undefined;
  }

  subscribe(address: Address, listener: Listener) {
    const old = this.entries.get(key(address));
    if (old && old.address.signature !== address.signature) this.forget(old.address);
    this.listeners.set(address, listener);
    if (!this.read(address)) this.post({ kind: "read", address });
    return () => {
      this.listeners.delete(address);
    };
  }

  save(address: Address, questions: Question[], state: Progress) {
    // Whitelist the non-secret fields. Even a secret choice, its aside text and the typed marker stay in the form.
    const fields = questions.filter((q) => !q.secret && Object.hasOwn(state.drafts, q.id));
    const drafts = Object.fromEntries(fields.map((q) => [q.id, state.drafts[q.id]]));
    const retype = questions.findIndex((q) => q.secret && Object.hasOwn(state.drafts, q.id));
    const index = retype < 0 ? state.index : Math.min(state.index, retype);
    const progress: Progress = { index, drafts, collapsed: state.collapsed && retype < 0 };
    const attachments = state.attachments?.filter(({ question }) => {
      const field = questions[question];
      return field?.typed && !field.secret && !field.format && field.kind !== "number";
    });
    if (attachments?.length) progress.attachments = attachments;
    this.publish(address, progress);
  }

  private publish(address: Address, progress: Progress) {
    this.store(address, progress);
    // BroadcastChannel only notifies other windows. A split can show this session twice in the current window.
    for (const [other, listener] of this.listeners) {
      if (other !== address && sameRequest(other, address) && other.signature === address.signature) listener(progress);
    }
    this.post({ kind: "save", address, progress });
  }

  /** Upload tickets live for one connection. Keep the File, but require an explicit retry. */
  interrupt(address: Address, ids?: ReadonlySet<string>) {
    const saved = this.read(address);
    if (!saved?.attachments?.some((item) => item.state !== "error" && (!ids || ids.has(item.id)))) return;
    const attachments = saved.attachments.map((item) => {
      if (item.state === "error" || (ids && !ids.has(item.id))) return item;
      return {
        id: item.id,
        file: item.file,
        question: item.question,
        state: "error" as const,
        error: msg("Upload interrupted. Upload again."),
      };
    });
    this.publish({ ...address }, { ...saved, attachments });
  }

  private store(address: Address, progress: Progress) {
    const id = key(address);
    const old = this.entries.get(id);
    const stop =
      old?.stop ??
      this.watch?.(address.owner, (records) => {
        for (const { event } of records) {
          if (event.type === "link" && !event.up) this.interrupt(address);
          if (
            event.type === "replay" ||
            event.type === "turn_end" ||
            event.type === "turn_start" ||
            (event.type === "answered" && JSON.stringify(event.request) === address.requestKey)
          ) {
            this.forget(address);
            return;
          }
        }
      });
    this.entries.set(id, { address, progress, stop });
  }

  private remove(address: Address) {
    if (!this.read(address)) return;
    this.entries.get(key(address))?.stop?.();
    this.entries.delete(key(address));
  }

  forget(address: Address) {
    if (!this.read(address)) return;
    this.remove(address);
    this.post({ kind: "forget", address });
  }

  /** Also handle refetches where the agent answered in a different client while this window was disconnected. */
  reconcile(owner: string, rows: Pending[]) {
    for (const { address } of this.entries.values()) {
      if (address.owner !== owner) continue;
      const active = rows.some(
        (row) => row.kind === "question" && row.answer === null && JSON.stringify(row.request) === address.requestKey,
      );
      if (!active) this.forget(address);
    }
  }

  receive(message: DraftMessage) {
    const { address } = message;
    if (message.kind === "forget") return this.remove(address);
    const saved = this.read(address);
    if (message.kind === "read") {
      if (saved) this.post({ kind: "copy", address, progress: saved });
      return;
    }
    const listeners = [...this.listeners].filter(([other]) => sameRequest(other, address));
    // The new form may still be empty when an edit to the previous schema arrives from a popup.
    if (listeners.some(([other]) => address.signature !== other.signature)) return;
    if (message.kind === "copy" && (saved || !listeners.length)) return;
    if (message.kind !== "save" && message.kind !== "copy") return;
    if (this.entries.has(key(address)) && !saved) return;
    this.store(address, message.progress);
    for (const [, listener] of listeners) listener(message.progress);
  }
}

// No disk storage or renderer-to-backend payload. Other origins and sandboxed tool frames cannot join this channel.
const channel =
  typeof window !== "undefined" && typeof BroadcastChannel !== "undefined"
    ? new BroadcastChannel("ade-pending-questions")
    : undefined;
export const questionDrafts = new QuestionDrafts((message) => channel?.postMessage(message), onRecords);
if (channel) channel.onmessage = ({ data }: MessageEvent<DraftMessage>) => questionDrafts.receive(data);
