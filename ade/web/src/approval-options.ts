// Which answers of a permission request are its two buttons and which stand in the menu beside them, by what is asked,
// and the keys that give them.
import { msg } from "./internationalization";
import { pushHooks } from "./push-hooks";

type Option = { kind: string; id: string; name: string };

const order = ["allow_once", "allow_always", "reject_once"];
/** The CLI's keys for its first three options. */
const letters: Record<string, string> = { y: "1", a: "2", n: "3" };

/** The option `agent` adds for a window: its answer says what to do instead. While it is offered, the agent also reads
 * a note with any other option. */
export const REJECT_WITH_NOTE = "reject_with_note";

/** The options for a place with no field for a note. */
export const withoutNote = <T extends { id: string }>(options: T[]) => options.filter((o) => o.id !== REJECT_WITH_NOTE);

/** T3 Code's answers: one that declines, one that approves this once, and the rest behind the ellipsis. */
export function splitOptions<T extends Option>(options: readonly T[]) {
  const decline = options.find((option) => option.kind === "reject_once" && option.id !== REJECT_WITH_NOTE);
  const approve = options.find((option) => option.kind === "allow_once");
  return { decline, approve, more: options.filter((option) => option !== decline && option !== approve) };
}

const APPROVE = /^(allow|allow once|approve|accept|yes)$/i;
const REFUSE = /^(reject|reject once|deny|decline|no)$/i;

/** T3 Code's word for an answer the agent gave a plain name; any other name is the agent's. */
export function optionName({ kind, id, name }: Option) {
  if (kind === "allow_once" && APPROVE.test(name)) return msg("Approve");
  if (kind === "reject_once" && REFUSE.test(name)) return msg("Decline");
  return name || id;
}

/** What a permission request is for, from the kind of its tool call in ACP. */
export function approvalLabel(tool: unknown) {
  if (pushHooks(tool)) return msg("Push hooks approval");
  const { kind, rawInput } = (tool ?? {}) as { kind?: unknown; rawInput?: { command?: unknown } };
  if (kind === "execute" || typeof rawInput?.command === "string") return msg("Command approval");
  if (kind === "edit" || kind === "delete" || kind === "move") return msg("File change approval");
  if (kind === "read" || kind === "search") return msg("File read approval");
  return msg("App permission approval");
}

export type PermissionPress = {
  key: string;
  repeat: boolean;
  /** The request came less than a moment ago: the key may have been meant for something else. */
  settling: boolean;
  /** Where the keys go: an answer's button by its option, the ellipsis, the card itself, or the thread around it. */
  on: { option: string } | "more" | "card" | "thread";
};

export type PermissionAct = { choose: string } | { note: string } | { step: 1 | -1 } | { scroll: 1 | -1 } | "nothing";

/** What a key pressed at an open request does; null leaves the key to the page. */
export function permissionAct(options: readonly Option[], press: PermissionPress): PermissionAct | null {
  const { on, repeat, settling } = press;
  const key = letters[press.key.toLowerCase()] ?? press.key;
  // The thread keeps its own keys: only the letters and digits are the request's there.
  if (on === "thread" && !["1", "2", "3", "4"].includes(key)) return null;
  if (key === "PageUp" || key === "PageDown") return { scroll: key === "PageDown" ? 1 : -1 };
  const noted = options.some((option) => option.id === REJECT_WITH_NOTE);
  if (noted && key === "4") return repeat ? "nothing" : { note: REJECT_WITH_NOTE };
  if (noted && key === "Tab" && on !== "more") {
    if (repeat) return "nothing";
    return { note: typeof on === "object" ? on.option : options[0].id };
  }
  if (key === "ArrowUp" || key === "ArrowLeft") return { step: -1 };
  // The ellipsis opens its menu with these.
  if (on === "more" && (key === "ArrowDown" || key === "Enter")) return null;
  if (key === "ArrowDown" || key === "ArrowRight") return { step: 1 };
  if (!["Escape", "1", "2", "3", "Enter"].includes(key)) return null;
  if (repeat || (settling && key !== "3" && key !== "Escape")) return "nothing";
  if (key === "Enter" && typeof on === "object") return { choose: on.option };
  const kind = key === "Enter" ? "allow_once" : order[key === "Escape" ? 2 : Number(key) - 1];
  const option = options.find((option) => option.kind === kind);
  return option ? { choose: option.id } : "nothing";
}
