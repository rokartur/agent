// `~/.agents/app/keybindings.json` as the window reads and writes it: the app's `keybinding_file`,
// `write_keybinding_file` and `open_keybinding_file`, and its `keybindings-changed` event after any change on disk,
// as T3 Code's server watches its file. An app without them, older or the paired phone, still lists the keys of the
// object through `keybindings`, and the shortcut sheet then saves through its `set_keybinding`.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useQuery, useQueryClient, type QueryClient } from "@tanstack/react-query";
import { useEffect } from "react";
import { translate } from "./internationalization";
import { keybindings } from "./ipc";
import { documentText, keyState, unreadableState, type Edit, type KeyState, type RuleContext } from "./keys-rules";

export type KeyFile = {
  /** The file's path, which the editor shows; empty where the app does not say. */
  path: string;
  /** The text, or null when there is no file. */
  text: string | null;
  /** Why the file could not be read: the defaults apply meanwhile, and nothing is written over it. */
  error?: string | null;
  /** Read through the older `keybindings` command, which reports the object's plain keys and cannot write rules. */
  legacy?: boolean;
};

export const KEY_FILE_QUERY = ["keybinding-file"] as const;

/** The start of the app's answer when the file changed since the editor read it. */
export const CHANGED_ON_DISK = "keybindings.json changed on disk";

/** keybindings.json now. */
export async function readKeyFile(): Promise<KeyFile> {
  try {
    return await invoke<KeyFile>("keybinding_file");
  } catch (failure) {
    try {
      return { path: "", text: JSON.stringify(await keybindings()), legacy: true };
    } catch {
      throw failure;
    }
  }
}

/** The rules and problems of `file`, the defaults while it is not read yet. */
export function stateOfFile(file: KeyFile | undefined, context: RuleContext): KeyState {
  if (file?.error) return unreadableState(file.error, context);
  return keyState(file?.text ?? null, context);
}

/**
 * Writes `value` in place of the text the editor read, `expected`. The app compares that text with the file under its
 * lock and refuses when the file changed meanwhile, so an edit made by hand is never lost; it answers the new file.
 */
export function writeKeyFile(expected: string | null, value: unknown) {
  return invoke<KeyFile>("write_keybinding_file", { expected, text: documentText(value) });
}

/**
 * Applies `edit` to keybindings.json as it is on disk now, and shows the result at once. When the file changes between
 * the read and the write, as an editor saving it, the edit is made again on the new file; a second change is an error.
 */
export async function editKeyFile(client: QueryClient, context: RuleContext, edit: (state: KeyState) => Edit) {
  for (let attempt = 0; ; attempt += 1) {
    const file = await readKeyFile();
    if (file.legacy)
      throw new Error(
        translate("This version of Agent cannot save keyboard shortcuts with conditions. Edit keybindings.json."),
      );
    const next = edit(stateOfFile(file, context));
    if (!next.ok) throw new Error(next.error);
    try {
      const saved = await writeKeyFile(file.text, next.value);
      client.setQueryData(KEY_FILE_QUERY, saved);
      return saved;
    } catch (failure) {
      if (attempt === 0 && String(failure).includes(CHANGED_ON_DISK)) continue;
      await client.invalidateQueries({ queryKey: KEY_FILE_QUERY });
      throw failure;
    }
  }
}

/** Opens keybindings.json in the editor the system has for it, writing an empty object first where there is none. */
export function openKeyFile() {
  return invoke<void>("open_keybinding_file");
}

/** keybindings.json, read once and again after every change the app reports. */
export function useKeyFile() {
  return useQuery({ queryKey: KEY_FILE_QUERY, queryFn: readKeyFile, staleTime: Infinity });
}

/**
 * Reads keybindings.json again whenever the app reports a change on disk, and whenever the window gets the focus back,
 * which covers a file saved while the app could not watch it.
 */
export function useKeyFileReload() {
  const client = useQueryClient();
  useEffect(() => {
    const reload = () => void client.invalidateQueries({ queryKey: KEY_FILE_QUERY });
    let stop: (() => void) | undefined;
    let gone = false;
    listen("keybindings-changed", reload)
      .then((unlisten) => (gone ? unlisten() : (stop = unlisten)))
      .catch(() => {});
    window.addEventListener("focus", reload);
    return () => {
      gone = true;
      stop?.();
      window.removeEventListener("focus", reload);
    };
  }, [client]);
}
