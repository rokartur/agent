import { invoke } from "@tauri-apps/api/core";
import { notify } from "./add-project-toasts";
import type { Translate } from "./internationalization";
import { errorText } from "./project-sources-ipc";

/** A copy is usually done before a notice could be read. */
const NOTICE_MS = 300;
let copies = 0;

/** Puts a file of the session's folder itself on the system clipboard (`copy_file.rs`), to paste in another app. */
export async function copyFile(session: string, path: string, t: Translate) {
  const id = `copy-file:${++copies}`;
  const timer = setTimeout(() => notify({ id, type: "loading", title: t("Copying file…") }), NOTICE_MS);
  try {
    await invoke<void>("copy_session_file", { id: session, path });
    notify({ id, type: "success", title: t("File copied") });
  } catch (error) {
    notify({
      id,
      type: "error",
      title: t("Could not copy file"),
      description: errorText(error, t("Please try again.")),
    });
  } finally {
    clearTimeout(timer);
  }
}

/** The same for an attachment of a message. */
export const copyAttachmentFile = (path: string) => invoke<void>("copy_attachment_file", { path });
