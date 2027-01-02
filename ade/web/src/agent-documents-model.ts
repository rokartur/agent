import { invoke } from "@tauri-apps/api/core";
import type { AgentDocument, AgentDocumentChange_Serialize as AgentDocumentChange, AgentDocuments } from "./bindings";
import { holdEditorQuit } from "./editor-drafts";
import { localeStore } from "./internationalization";

export type { AgentDocument, AgentDocuments };

export const listDocuments = (project: string | null) => invoke<AgentDocuments>("agent_documents", { project });
export const readDocument = (project: string | null, path: string) =>
  invoke<string | null>("agent_document_text", { project, path });
/** Resolves to the path of the file it changed. */
export const changeDocument = (project: string | null, change: AgentDocumentChange) =>
  invoke<string>("agent_document_change", { project, change });

/** `source` is the file's text when the edit began, null for a file that was missing. */
export type Draft = { project: string | null; source: string | null; text: string };

// Unsaved text outlives a switch to another file and a closed Settings, so quit waits for it.
let drafts: ReadonlyMap<string, Draft> = new Map();
let release: (() => void) | undefined;
const listeners = new Set<() => void>();

export const getDrafts = () => drafts;

export function subscribeDrafts(listener: () => void) {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export function setDraft(path: string, draft: Draft | null) {
  const next = new Map(drafts);
  if (draft) next.set(path, draft);
  else next.delete(path);
  drafts = next;
  if (!drafts.size) {
    release?.();
    release = undefined;
  } else {
    release ??= holdEditorQuit(async () => {
      throw new Error(
        localeStore.get().translate("Save or discard in Settings, Skills and instructions: {names}", {
          names: [...drafts.keys()].join(", "),
        }),
      );
    });
  }
  for (const listener of listeners) listener();
}
