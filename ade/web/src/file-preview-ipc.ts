import { invoke } from "@tauri-apps/api/core";
import type {
  EditorsInfo_Serialize as EditorsInfo,
  PreviewStat_Serialize as PreviewStat,
  OpenTarget_Serialize as OpenTarget,
  RemoteRead_Serialize as RemoteRead,
  RemoteWorkspace_Serialize as RemoteWorkspace,
  RevealKind,
} from "./bindings";

export type { EditorsInfo, PreviewStat, OpenTarget, RevealKind };

/** The most one `previewRead` returns. */
export const READ_LIMIT = 16 << 20;

export const previewStat = (id: string, path: string) => invoke<PreviewStat>("preview_stat", { id, path });

export const remoteWorkspace = (id: string) => invoke<RemoteWorkspace>("remote_workspace", { id });
export const remoteRead = (id: string, path: string, allowLarge: boolean) =>
  invoke<RemoteRead>("remote_read", { id, path, allowLarge });
export const remoteWrite = (id: string, path: string, revision: string, text: string) =>
  invoke<string>("remote_write", { id, path, revision, text });

const failedReads = new Set<string>();

/** Whether the last read of `path` failed. Its viewer then tries again at the next event (`fileVersion`). */
export const readFailed = (id: string, path: string) => failedReads.has(`${id}\0${path}`);

export async function noteRead<T>(id: string, path: string, read: Promise<T>) {
  const file = `${id}\0${path}`;
  const retry = failedReads.has(file);
  try {
    const content = await read;
    // A read of another page that began before the failure proves nothing about it.
    if (retry) failedReads.delete(file);
    return content;
  } catch (failure) {
    failedReads.add(file);
    throw failure;
  }
}

export const previewRead = async (id: string, path: string, offset: number, length: number) => {
  const read = invoke<ArrayBuffer>("preview_read", { id, path, offset, length: Math.min(length, READ_LIMIT) });
  return new Uint8Array(await noteRead(id, path, read));
};

export const previewSave = (id: string, path: string) => invoke<string>("preview_save", { id, path });

export const externalEditors = (refresh = false) => invoke<EditorsInfo>("external_editors", { refresh });

export const openInEditor = (id: string, target: OpenTarget) => invoke<void>("open_in_editor", { id, target });

/** `length` bytes from `offset`, in as many reads as the limit needs. */
export async function previewReadAll(id: string, path: string, size: number, signal?: AbortSignal) {
  const out = new Uint8Array(size);
  let at = 0;
  while (at < size) {
    if (signal?.aborted) throw new DOMException("Aborted", "AbortError");
    const chunk = await previewRead(id, path, at, Math.min(READ_LIMIT, size - at));
    if (chunk.length === 0) break;
    out.set(chunk.subarray(0, size - at), at);
    at += chunk.length;
  }
  return at === size ? out : out.subarray(0, at);
}
