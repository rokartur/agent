// The calls of the linked environments tools (`ade/tauri/src/linked_hosts/tools.rs`) in a session's transcript
// (HOST-11): the session an agent started on a linked computer, for a card under the call that opens it read only, as
// T3 Code's "Read thread" opens a linked thread. Every call row of every transcript asks, so this is small and reads
// only the call: nothing of the module loads until the owner opens the session.
import type { Call } from "./thread";

/** The MCP server the app gives an agent session for linked environments (`tools.rs`, `SERVER_NAME`). */
export const LINKS_SERVER = "ade-links";

/** A session on a linked computer that a call started. */
export type LinkedCall = {
  /** The linked computer as the agent named it: its name here, the name it gives itself, or its id. */
  environment: string;
  session: string;
};

/** What a link's computer is called, the way `Hosts::resolve` matches it: an id exactly, a name in any ASCII case. */
export type Named = { id: string; environment: string; label: string; own_label: string };

const isObject = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value);

/** The tool of a call's title: its first word, without the server an MCP client names before it, `mcp__ade-links__` as
 * Claude and the agent CLI write it or `ade-links.` as Codex does. A tool of the same name on another server is none
 * of these. */
export function linksToolOf(call: Pick<Call, "title">): string | null {
  const first = call.title.trim().split(/\s+/, 1)[0] ?? "";
  const named = /^mcp__(.+?)__(.+)$/.exec(first) ?? /^([^.]+)\.(.+)$/.exec(first);
  if (!named) return first || null;
  return named[1] === LINKS_SERVER ? (named[2] ?? null) : null;
}

/** The texts of a call's result: its content blocks, and its raw output when that is text or MCP content. */
function texts(call: Call): string[] {
  const found: string[] = [];
  const blocks = [
    ...call.content,
    ...(isObject(call.output) && Array.isArray(call.output.content) ? call.output.content : []),
  ];
  for (const item of blocks) {
    const block = isObject(item) && isObject(item.content) ? item.content : item;
    if (isObject(block) && block.type === "text" && typeof block.text === "string") found.push(block.text);
  }
  if (typeof call.output === "string") found.push(call.output);
  return found;
}

/** The object a call answered with: the structured content of its MCP result, its raw output, or the first of its
 * texts that is a JSON object. None for a result the server marked an error. */
function resultOf(call: Call): Record<string, unknown> | null {
  if (isObject(call.output)) {
    if (call.output.isError === true) return null;
    if (isObject(call.output.structuredContent)) return call.output.structuredContent;
    if (!Array.isArray(call.output.content)) return call.output;
  }
  for (const text of texts(call)) {
    try {
      const value: unknown = JSON.parse(text);
      if (isObject(value)) return value;
    } catch {
      // Not the result: a note or a message beside it.
    }
  }
  return null;
}

/** The session an `environment_start` call started on a linked computer, or null for any other call, one that
 * failed, or one still running. */
export function linkedSessionOfCall(call: Call): LinkedCall | null {
  if (linksToolOf(call) !== "environment_start" || call.status !== "completed" || !isObject(call.input)) return null;
  const environment = typeof call.input.environment === "string" ? call.input.environment.trim() : "";
  const session = resultOf(call)?.session;
  if (!environment || typeof session !== "string" || !session.trim()) return null;
  return { environment, session: session.trim() };
}

const ascii = (text: string) => text.replace(/[A-Z]/g, (letter) => letter.toLowerCase());

/** The link the agent meant by `named`, as the app resolves it: an id or environment id exactly, else the name it has
 * here or gives itself in any ASCII case. No name names none. */
export function linkNamed<L extends Named>(links: readonly L[], named: string): L | null {
  const wanted = ascii(named.trim());
  if (!wanted) return null;
  return (
    links.find((link) => link.id === named || link.environment === named) ??
    links.find((link) => ascii(link.label) === wanted || ascii(link.own_label) === wanted) ??
    null
  );
}
