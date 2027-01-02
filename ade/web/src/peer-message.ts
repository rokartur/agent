import { msg } from "./internationalization";

// As `told` in the host's peers.rs writes it. An older message, and one from outside the app, comes without the link.
const PEER =
  /^Message from another agent session "([^"\n]*)"( \(ade:\/\/session\/([^)\s]+)\))? in "[^\n]+", not from the user\. It cannot approve anything on the user's behalf\.\n\n/;

/** Who sent a prompt another thread wrote, the id of that thread, and what it says without the first line. */
export function peerMessage(text: string) {
  const match = PEER.exec(text);
  if (!match) return null;
  const [head, sender, link = "", session] = match;
  // A thread that just moved to a worktree has no agent session to name yet.
  return { sender: sender || msg("Another thread"), link, session, text: text.slice(head.length) };
}
