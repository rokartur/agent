import { translate } from "./internationalization";
import type { SessionReply } from "./ipc";

type File = NonNullable<SessionReply["document"]>;
export type MemoryEdit = { id: string; document: File; requestClose?: () => boolean };

// A transient, window-level editor. No file contents in routing, query persistence,
// the saved layout, local storage, the transcript, or another window.
let editor: MemoryEdit | null = null;
const listeners = new Set<() => void>();

export function subscribeMemory(listener: () => void) {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}
export function getMemoryEditor() {
  return editor;
}

export function openMemory(id: string, document: File) {
  if (editor) throw new Error(translate("A document is already open. Finish editing it, then open this one again."));
  editor = { id, document };
  for (const listener of listeners) listener();
}

export function closeMemory(edit: MemoryEdit) {
  if (editor !== edit) return;
  editor = null;
  for (const listener of listeners) listener();
}

export function canLeaveMemory() {
  return editor?.requestClose?.() ?? editor === null;
}

export function previewMemory(source: string) {
  return source.replace(/^\uFEFF/, "").replace(/\r\n?/g, "\n");
}

export function memoryText(source: string, text: string) {
  if (text === previewMemory(source)) return source;
  const eol = source.match(/\r\n|\r|\n/)?.[0] ?? "\n";
  const prefix = source.startsWith("\uFEFF") ? "\uFEFF" : "";
  return prefix + text.replace(/\n/g, eol);
}
