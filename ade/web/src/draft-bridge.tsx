import { type UploadOptions, UploadError, usePromptInput } from "@rokartur/ui/prompt-input";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { devicePreferences } from "./settings-store";
import { prepareForPrompt } from "./composer-image";
import { expandPastes, pastesOf } from "./composer-pastes";
import { DraftWriter, type Draft } from "./drafts";
import { draftAttachment, saveAttachment, saveDraft } from "./ipc";

// The UI library owns the File objects. A restored preview already has a blob on disk.
const restored = new WeakMap<File, string>();
export async function upload(
  id: string,
  file: File,
  checkSize: (prepared: File) => string | null,
  options?: UploadOptions,
) {
  const path = restored.get(file);
  if (path) return path;
  try {
    const prepared = await prepareForPrompt(file, devicePreferences.get().resizeImageAttachments);
    const problem = prepared !== file && checkSize(prepared);
    if (problem) throw new Error(problem);
    return await saveAttachment(id, prepared, options);
  } catch (reason) {
    const message = String(reason);
    throw new UploadError(message, { retryable: !/^Private (threads|sessions) accept/.test(message) });
  }
}

const mime: Record<string, string> = {
  png: "image/png",
  jpg: "image/jpeg",
  jpeg: "image/jpeg",
  webp: "image/webp",
  gif: "image/gif",
  wav: "audio/wav",
  mp3: "audio/mpeg",
  m4a: "audio/mp4",
  mp4: "video/mp4",
  webm: "video/webm",
  mov: "video/quicktime",
};

async function reopen(id: string, path: string) {
  const bytes = await draftAttachment(id, path);
  const name = path.split(/[\\/]/).at(-1) ?? "file";
  const file = new File([bytes], name, {
    type: mime[name.split(".").at(-1)?.toLowerCase() ?? ""] ?? "application/octet-stream",
  });
  restored.set(file, path);
  return file;
}

type Props = { id: string; initial: Draft; onError: (message: string) => void; fresh?: boolean; held?: Draft };

/** A single writer for the committed text and uploads. Mount once per session, or after a confirmed rewind. */
export function DraftBridge({ id, initial, onError, fresh, held }: Props) {
  const { text, files, addFiles } = usePromptInput();
  const add = useRef(addFiles);
  add.current = addFiles;
  const [start] = useState(initial);
  const [loading, setLoading] = useState(start.paths.length > 0);
  const [writer] = useState(
    () =>
      new DraftWriter(
        start,
        async (next, previous) => {
          await saveDraft(id, next.text, next.paths, previous.text, previous.paths, {
            previous: !!previous.fresh,
            value: !!next.fresh,
          });
          onError("");
        },
        (error) => onError(String(error)),
      ),
  );
  useEffect(() => {
    if (!start.paths.length) return;
    let active = true;
    // Bound the number of simultaneous IPC reads when restoring a batch of large files.
    async function restore() {
      const files: File[] = [];
      for (const path of start.paths) {
        if (!active) break;
        files.push(await reopen(id, path));
      }
      return files;
    }
    void restore().then(
      (files) => {
        if (!active) return;
        add.current(files);
        setLoading(false);
      },
      (error: unknown) => {
        if (active) onError(String(error));
      },
    );
    return () => {
      active = false;
    };
  }, [id, start, onError]);
  useLayoutEffect(() => {
    const paths = loading
      ? start.paths
      : files.flatMap((file) => {
          const path = restored.get(file.file) ?? file.result;
          return typeof path === "string" ? [path] : [];
        });
    // PromptInput clears the field optimistically. Keep the unsubmitted text and
    // uploads until the new session acknowledges them, even on navigation or quit.
    const detached = window.location.hash.startsWith("#/pop-out?");
    writer.update(
      held ?? { text: expandPastes(text, pastesOf(id)), paths, fresh },
      detached ? "immediate" : "deferred",
    );
  }, [id, text, files, loading, start, writer, fresh, held]);
  useLayoutEffect(
    () => () => {
      void writer.flush().catch((error: unknown) => onError(String(error)));
    },
    [writer, onError],
  );
  return null;
}
