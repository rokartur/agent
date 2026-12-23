import { isTauri } from "@tauri-apps/api/core";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { usePromptInput } from "@rokartur/ui/prompt-input";
import { useEffect, useRef } from "react";
import { browse, pickFolder } from "./project-sources-ipc";

const localOnly = "Local folders cannot be attached to a remote session. Choose a folder on that host instead.";

/** Attach a directory by reference. Do not enumerate its contents into the upload queue. */
export function useComposerFolder(session: string | undefined, remote: boolean, notice: (message: string) => void) {
  const prompt = usePromptInput();
  const current = useRef(prompt);
  current.current = prompt;
  const owner = useRef<object | null>(null);
  useEffect(() => {
    const token = {};
    owner.current = token;
    if (!session || !isTauri())
      return () => {
        owner.current = null;
      };
    // A renderer-only drop exposes a name but no absolute path. Let the native
    // bridge supply it first. If the OS cannot, ask the user to confirm the folder.
    const wrap = current.current.groupRef.current?.closest<HTMLElement>(".composer-wrap");
    let fallback: ReturnType<typeof setTimeout> | undefined;
    const drop = (event: DragEvent) => {
      const items = Array.from(event.dataTransfer?.items ?? []);
      if (!items.some((item) => item.webkitGetAsEntry?.()?.isDirectory)) return;
      event.preventDefault();
      event.stopPropagation();
      if (remote) return notice(localOnly);
      clearTimeout(fallback);
      fallback = setTimeout(() => {
        if (owner.current === token) void choose();
      }, 500);
    };
    wrap?.addEventListener("drop", drop, true);
    // As the window: once it holds a browser tab too, Tauri tells only the window of a drop, not its page.
    const stop = getCurrentWebviewWindow()
      .listen<{ paths: string[]; position: { x: number; y: number } }>("tauri://drag-drop", async ({ payload }) => {
        const { x, y } = payload.position;
        const at = document.elementFromPoint(x / window.devicePixelRatio, y / window.devicePixelRatio);
        if (!at || !current.current.groupRef.current?.closest(".composer-wrap")?.contains(at)) return;
        clearTimeout(fallback);
        const folders = await Promise.all(
          payload.paths.map(async (path) => {
            try {
              return (await browse(path, null)).missing ? null : path;
            } catch {
              return null;
            }
          }),
        );
        const paths = folders.filter((path): path is string => path !== null);
        if (owner.current !== token || !paths.length) return;
        if (remote) return notice(localOnly);
        append(paths);
      })
      .catch(() => undefined);
    return () => {
      owner.current = null;
      clearTimeout(fallback);
      wrap?.removeEventListener("drop", drop, true);
      void stop.then((unlisten) => unlisten?.());
    };
  }, [session, remote, notice]);

  function append(paths: string[]) {
    if (!paths.length) return;
    if (paths.some((path) => /[\0\r\n]/u.test(path)))
      return notice("This folder name cannot be inserted into a message.");
    const input = current.current;
    const refs = paths.map((path) => "@" + path).join(" ");
    const next = input.text + (input.text && !/\s$/u.test(input.text) ? " " : "") + refs + " ";
    input.setText(next);
    input.setCaret(next.length);
    input.announce(paths.length === 1 ? "Folder attached." : "Folders attached.");
    notice("");
  }

  return choose;

  async function choose() {
    if (remote) return notice(localOnly);
    const token = owner.current;
    try {
      const folder = await pickFolder(null);
      if (folder && token && owner.current === token) append([folder]);
    } catch {
      if (owner.current === token) notice("Could not open the folder chooser.");
    }
  }
}
