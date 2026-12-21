// A Home Screen widget an agent set (MOB-07, MOB-08), read from its call as T3 reads its home-widget row: a finished
// `WidgetSet` call of the CLI, or `agent_widget_set` of Agent's MCP server, whose answer names the widget it saved.
// `widgets-card.tsx` draws its card.

import type { Call } from "./thread";

/** The widget a call saved: its id, and its title when the answer gave one. */
export type WidgetCall = { id: string; title: string };

/** How long an id may be to be one; T3 bounds the ids it reads from a tool's answer too. */
const MAX_ID = 200;

const isObject = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value);

/** The tool a call ran, by its title's first word, without the `mcp__<server>__` an MCP client puts before it. */
const toolOf = (call: Call) => (call.title.split(" ", 1)[0] ?? "").replace(/^mcp__.+?__/, "");

/** The answers a call gave: its JSON output, and each text block, read as JSON. */
function answers(call: Call): unknown[] {
  const found: unknown[] = [];
  if (isObject(call.output)) found.push(call.output);
  const texts: string[] = typeof call.output === "string" ? [call.output] : [];
  for (const item of call.content) {
    const block = isObject(item) && isObject(item.content) ? item.content : item;
    if (isObject(block) && block.type === "text" && typeof block.text === "string") texts.push(block.text);
  }
  for (const text of texts) {
    try {
      found.push(JSON.parse(text));
    } catch {
      // Not an answer the tool gives; another block may be.
    }
  }
  return found;
}

/** The widget a finished call saved, or null for any other call, a failed or running one, or one that saved none. */
export function widgetOfCall(call: Call): WidgetCall | null {
  const tool = toolOf(call);
  if ((tool !== "WidgetSet" && tool !== "agent_widget_set") || call.status !== "completed") return null;
  for (const answer of answers(call)) {
    const widget = isObject(answer) && isObject(answer.widget) ? answer.widget : null;
    const id = typeof widget?.id === "string" ? widget.id.trim() : "";
    if (id && id.length <= MAX_ID) return { id, title: typeof widget?.title === "string" ? widget.title.trim() : "" };
  }
  return null;
}
