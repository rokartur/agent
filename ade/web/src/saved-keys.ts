// The private files a draft names (`pasted_keys.rs`): made for a pasted key and for a secret the user adds.
import { invoke } from "@tauri-apps/api/core";
import { savedKeys } from "./pasted-keys";

// The files no message has carried off yet. Only these go with their chip: an agent may still read any other.
const unsent = new Set<string>();

async function kept(saving: Promise<string>) {
  const path = await saving;
  unsent.add(path);
  return path;
}

/** Saves `value` to a private file on this computer; resolves with its path. */
export const secureKey = (session: string, value: string) =>
  kept(invoke("secure_pasted_key", new TextEncoder().encode(value), { headers: { "agent-session": session } }));

/** The same for the value that a `keychain:` or `op://` reference names, which this window never sees. */
export const secureReference = (id: string, name: string, reference: string) =>
  kept(invoke("secure_secret_reference", { id, name, reference }));

/** A message left the composer: the agent may read the files it names until they expire. */
export function keysSent(message: string) {
  for (const { path } of savedKeys(message)) unsent.delete(path);
}

/** Deletes the file of a key taken out of the draft, unless a message named it. */
export async function forgetKey(path: string) {
  if (unsent.delete(path)) await invoke("forget_pasted_key", { key: path.slice(-32) });
}
