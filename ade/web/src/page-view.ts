// The CLI's Page tool (ADR 0003): HTML the agent writes, served by the session's server and opened in the user's
// browser. In ADE it opens in the browser tab; the call's row shows the page and, for a waited page, its answer.

import { translate } from "./internationalization";
import type { Call } from "./thread";

export type PageCall = {
  title: string;
  /** The page's address on the session's server, once the call reports it. */
  url: string | null;
  /** Where the session keeps the page's HTML. */
  saved: string | null;
  /** The names of the mocks, when the page asks the user to pick one. */
  mocks: string[];
  /** The agent waits for the page to answer. */
  waiting: boolean;
  /** What the page or the user answered. */
  answer: string | null;
  failed: string | null;
};

const isObject = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value);

const SENT = /^Sent (\S+) to the user's browser, saved as (.+?)\.$/;
const WAITING = /^waiting for (\S+), Esc cancels$/;

const webUrl = (url: string | undefined) => (url && /^https?:\/\/[^\s/]+\//i.test(url) ? url : null);

export function texts(call: Call): string[] {
  const found: string[] = [];
  for (const item of call.content) {
    const block = isObject(item) && isObject(item.content) ? item.content : item;
    if (isObject(block) && block.type === "text" && typeof block.text === "string") found.push(block.text);
  }
  if (typeof call.output === "string") found.push(call.output);
  return found;
}

/** The page a `Page` call sent, or null for any other call. */
export function pageOfCall(call: Call): PageCall | null {
  if (!/^Page(?: |$)/.test(call.title) || !isObject(call.input)) return null;
  const input = call.input;
  if (typeof input.title !== "string" || (typeof input.html !== "string" && !Array.isArray(input.mocks))) return null;
  const mocks = Array.isArray(input.mocks)
    ? input.mocks.flatMap((mock) => (isObject(mock) && typeof mock.name === "string" ? [mock.name] : []))
    : [];
  let url: string | null = null;
  let saved: string | null = null;
  let answer: string | null = null;
  const lines = texts(call).join("\n").split("\n");
  for (const [ix, line] of lines.entries()) {
    const sent = SENT.exec(line);
    if (sent) {
      url = webUrl(sent[1]);
      saved = sent[2] ?? null;
      answer =
        lines
          .slice(ix + 1)
          .join("\n")
          .trim() || null;
      break;
    }
    const waiting = WAITING.exec(line);
    if (waiting) url = webUrl(waiting[1]);
  }
  const running = call.status !== "completed" && call.status !== "failed";
  const failed = call.status === "failed" ? lines.join("\n").trim() || translate("The page could not be sent.") : null;
  return {
    title: input.title,
    url,
    saved,
    mocks,
    waiting: running && input.wait === true,
    answer: failed ? null : answer,
    failed,
  };
}
