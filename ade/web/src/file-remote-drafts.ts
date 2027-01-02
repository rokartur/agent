import { holdEditorQuit } from "./editor-drafts";
import { translate } from "./internationalization";

// Remote text must never reach the local draft store. Independent tabs can
// edit one file. Only a detached, unsaved buffer is eligible for recovery.
type Buffer = {
  id: number;
  scope: string;
  text: string;
  save?: () => Promise<void>;
  release: () => void;
};
const pending = new Set<Buffer>();
const listeners = new Set<() => void>();
let version = 0;
let sequence = 0;
export const remoteDraftVersion = () => version;
export function subscribeRemoteDrafts(listener: () => void) {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}
function changed() {
  version++;
  for (const listener of listeners) listener();
}

function discard(buffer: Buffer) {
  pending.delete(buffer);
  buffer.release();
  buffer.text = "";
  buffer.save = undefined;
  changed();
}

/** A closed recovery dialog must not keep an old copy of the text or be
 * able to discard a newer edit in the same file. Each detach gets a new id. */
export function pendingRemoteDrafts(scope?: string) {
  return Array.from(pending)
    .filter((b) => (scope === undefined || b.scope === scope) && !b.save)
    .map((buffer) => {
      const { id } = buffer;
      const current = () => pending.has(buffer) && !buffer.save && buffer.id === id;
      return {
        id,
        reveal: () => (current() ? buffer.text : null),
        discard: () => {
          if (current()) discard(buffer);
        },
      };
    });
}

export function openRemoteDraft(scope: string, save: () => Promise<void>, resumeId?: number) {
  let buffer = Array.from(pending).find((b) => b.id === resumeId && b.scope === scope && !b.save);
  if (buffer) {
    buffer.save = save;
    changed();
  }
  const copy = async (text: string | null) => {
    if (text === null) {
      if (buffer) discard(buffer);
      buffer = undefined;
    } else if (buffer) buffer.text = text;
    else {
      const current: Buffer = { id: 0, scope, text, save, release: () => {} };
      current.release = holdEditorQuit(async () => {
        await current.save?.();
        if (pending.has(current))
          throw new Error(
            translate(
              "An unsaved remote edit remains in this window. Reopen the file to save it or review the unsaved edit here.",
            ),
          );
      });
      pending.add(current);
      buffer = current;
    }
  };
  return {
    text: buffer?.text ?? null,
    copy: Object.assign(copy, {
      commit: async (text: string, write: () => Promise<void>) => {
        if (!buffer || buffer.text !== text) return false;
        await write();
        return true;
      },
    }),
    detach: () => {
      if (buffer) {
        buffer.id = ++sequence;
        buffer.save = undefined;
        changed();
      }
      buffer = undefined;
    },
  };
}
