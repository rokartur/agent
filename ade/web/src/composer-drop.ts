// Files and folders dropped on a conversation, or beside every other target, join the draft of its composer.
import { isTauri } from "@tauri-apps/api/core";
import { useEffect, type RefObject } from "react";
import { notify } from "./add-project-toasts";
import { attachToComposer } from "./composer-attachments";
import { droppedPaths, hasFiles, sortDropped } from "./file-drop";
import { browse } from "./project-sources-ipc";

export async function attachDropped(session: string, event: DragEvent) {
  const { files, folders } = sortDropped(event.dataTransfer!);
  attachToComposer(session, files);
  if (!folders.length) return;
  const paths = isTauri() ? await droppedPaths(event) : [];
  const read = await Promise.allSettled(paths.map((path) => browse(path, null)));
  const found = paths.filter((_, at) => {
    const listing = read[at]!;
    return listing.status === "fulfilled" && !listing.value.missing;
  });
  if (found.length) attachToComposer(session, [], found);
  else notify({ type: "warning", title: "Could not read the dropped folder." });
}

/** Whether the conversation `chat` takes the files of `event`: they are over it, or over nothing else that takes them. */
export function takesFiles(event: DragEvent, chat: Element) {
  if (!hasFiles(event) || event.defaultPrevented) return false;
  const under = event.target instanceof Element ? event.target.closest(".chat-body") : null;
  if (under) return under === chat;
  // The thread in front takes them. The tabs of the other threads stay mounted, hidden and inert.
  return !!chat.closest('[data-tab-content^="chat"]') && !chat.closest("[hidden][inert]");
}

/** Takes what is dropped for the composer in `root`, and tells `setDropping` while files are over its conversation. */
export function useFileDrops(
  root: RefObject<HTMLElement | null>,
  session: string,
  setDropping: (dropping: boolean) => void,
) {
  useEffect(() => {
    const takes = (event: DragEvent) => {
      const chat = root.current?.closest(".chat-body");
      return !!chat && takesFiles(event, chat);
    };
    let depth = 0;
    let idle: ReturnType<typeof setTimeout> | undefined;
    const enter = () => void depth++;
    const leave = () => {
      depth = Math.max(0, depth - 1);
      if (!depth) setDropping(false);
    };
    const end = () => {
      clearTimeout(idle);
      depth = 0;
      setDropping(false);
    };
    const over = (event: DragEvent) => {
      const ours = takes(event);
      setDropping(ours);
      // A row that is replaced under the pointer never sends its dragleave, so `depth` alone can stay above 0.
      clearTimeout(idle);
      idle = setTimeout(end, 1000);
      if (!ours) return;
      event.preventDefault();
      event.dataTransfer!.dropEffect = "copy";
    };
    const drop = (event: DragEvent) => {
      if (!takes(event)) return;
      event.preventDefault();
      void attachDropped(session, event);
    };
    const abort = new AbortController();
    const { signal } = abort;
    document.addEventListener("dragenter", enter, { capture: true, signal });
    document.addEventListener("dragleave", leave, { capture: true, signal });
    document.addEventListener("drop", end, { capture: true, signal });
    // On the document: after React's own handlers, and before `watchFileDrops` refuses at the window what is left.
    document.addEventListener("dragover", over, { signal });
    document.addEventListener("drop", drop, { signal });
    return () => {
      clearTimeout(idle);
      abort.abort();
    };
  }, [root, session, setDropping]);
}
