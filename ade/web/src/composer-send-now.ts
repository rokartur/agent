import type { SessionAction } from "./bindings";
import type { QueuedEntry } from "./composer-queue";
import { dispatchQueue, queueOf } from "./composer-queue-store";

type Send = (action: SessionAction, text: string) => Promise<unknown>;

export const reasonOf = (error: unknown) => (error instanceof Error ? error.message : String(error));

/** Sends `text` into the running turn, or behind the messages that already wait at the server. */
export async function followUpInto(send: Send, action: SessionAction, text: string) {
  try {
    await send(action, text);
  } catch (error) {
    // Only a definitive refusal before execution is safe to enqueue. Never replay a network failure.
    if (
      (action !== "steer" && action !== "follow_up") ||
      reasonOf(error) !== "A message is already waiting. Queue this one to keep them in order."
    )
      throw error;
    await send("queue", text);
  }
}

/**
 * Sends everything that waits in the window's queue `id`, and then `message`, into the running turn at once.
 *
 * Each message leaves the queue as its own call starts, so one the user removes, edits or sends alone meanwhile does not
 * go from here too. One that was refused is back at the front with the reason, and `message` stays with the caller.
 */
export async function sendAllWaiting<F>(
  id: string,
  message: string,
  send: Send,
  mayGo: (entry: QueuedEntry<F>) => boolean,
) {
  let sent = false;
  for (const waiting of queueOf<F>(id).entries) {
    const queue = queueOf<F>(id);
    const entry = queue.entries.find((item) => item.id === waiting.id);
    if (!entry || queue.editing?.id === entry.id || !mayGo(entry)) continue;
    dispatchQueue<F>(id, { type: "take", id: entry.id });
    try {
      await followUpInto(send, "steer", entry.text);
      sent = true;
    } catch (error) {
      dispatchQueue<F>(id, { type: "restore", entry, error: reasonOf(error) });
      throw error;
    }
  }
  try {
    await send("send_now", message);
  } catch (error) {
    // An older Agent CLI has no `send_now`. It took what waited as steering, and takes the draft the same way.
    const older = reasonOf(error) === "Unknown session control. Reconnect with a compatible Agent version.";
    if (!older || !(sent || message.trim())) throw error;
    if (message.trim()) await followUpInto(send, "steer", message);
  }
}
