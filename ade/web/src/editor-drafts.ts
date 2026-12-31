import { readEditorDraft, saveEditorDraft } from "./ipc";
import { tellUnsaved } from "./unsaved";

// The editor's recovery copies, apart from CodeMirror: quit flushes them whether or not the editor ever loaded
// (file-editor.tsx loads with the first file opened for editing).

const recoveryWrites = new Set<() => Promise<void>>();
const tellWrites = () => tellUnsaved("editor", recoveryWrites.size > 0);
tellWrites();

/** A host-owned edit has no local disk copy. Quit must wait for its host acknowledgement. */
export function holdEditorQuit(flush: () => Promise<void>) {
  recoveryWrites.add(flush);
  tellWrites();
  return () => {
    recoveryWrites.delete(flush);
    tellWrites();
  };
}

/** Quit can race the last keystroke. A failed copy stays available for Retry. */
export async function flushEditorDrafts() {
  await Promise.all([...recoveryWrites].map((write) => write()));
}

// Send the first edit immediately. While it is in flight, coalesce keystrokes into
// the latest copy. A discard waits for any earlier write and checks its revision.
export function recoveryWriter(session: string, path: string, draft: Awaited<ReturnType<typeof readEditorDraft>>) {
  let revision = draft?.revision ?? null;
  let stored = draft?.text ?? null;
  let latest = stored;
  let pending = Promise.resolve();
  const flush = async () => {
    if (stored !== latest) {
      const text = latest;
      try {
        revision = await saveEditorDraft(session, path, revision, text);
      } catch (error) {
        // A discard applies only to our revision. If another window already
        // replaced it, leave that copy alone and release our pending write.
        if (text !== null || (await readEditorDraft(session, path))?.revision === revision) throw error;
        revision = null;
      }
      stored = text;
    }
    if (stored === latest) {
      recoveryWrites.delete(write);
      tellWrites();
    }
  };
  const write = () => {
    pending = pending.then(flush, flush);
    return pending;
  };
  const copy = (text: string | null) => {
    latest = text;
    recoveryWrites.add(write);
    tellWrites();
    return write();
  };
  // Keep our own next keystroke behind the disk write. Its revision check
  // would otherwise mistake our new draft for a competing editor's change.
  const commit = (text: string, save: (revision: string) => Promise<void>) => {
    let committed = false;
    pending = pending.then(async () => {
      if (text !== latest || text !== stored || revision === null) return;
      await save(revision);
      committed = true;
    });
    return pending.then(() => committed);
  };
  return Object.assign(copy, { commit });
}
