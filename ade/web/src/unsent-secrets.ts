import { invoke } from "@tauri-apps/api/core";

/** The files saved for a message that has not gone: in memory, as a file nobody forgets is deleted after a day. */
const unsent = new Set<string>();
const removed = new Set<string>();

export const addedSecret = (path: string) => void unsent.add(path);

/** The message with these secrets goes: its agent reads their files from now on. */
export function sentSecrets(text: string) {
  for (const path of unsent) if (text.includes(path)) unsent.delete(path);
}

/** Sends the message `text`. One that is refused comes back to the field, where its secrets can still be taken out. */
export async function sendSecrets<T>(text: string, send: () => Promise<T>) {
  const going = [...unsent].filter((path) => text.includes(path));
  sentSecrets(text);
  try {
    return await send();
  } catch (error) {
    for (const path of going) unsent.add(path);
    throw error;
  }
}

/** Deletes the file of a secret taken out of a message that has not gone. A sent one stays for its agent. */
export async function forgetSecret(path: string) {
  if (!unsent.delete(path)) return;
  removed.add(path);
  await invoke<void>("forget_message_secret", { path });
}

/** Whether `text` names a secret whose file is deleted, as after an undo. */
export const namesForgottenSecret = (text: string) => [...removed].some((path) => text.includes(path));
