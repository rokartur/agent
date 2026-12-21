// Home widgets (MOB-07, MOB-08) as T3's contract (packages/contracts/src/homeWidget.ts): an agent writes a widget's
// title and elements on the computer; this device shows the widgets the user placed on Home, sends ticks and counter
// changes back, and builds one widget itself, Subscription usage, from the computer's usage limits. An element this
// version does not know, or one that breaks the limits, keeps its place and shows nothing, so the indices the edits
// name stay those of the computer's widget.
import type { UsageLimits } from "./usage-ipc";

export type Tone = "primary" | "secondary" | "accent" | "success" | "warning" | "danger";
export type WidgetText = {
  type: "text";
  text: string;
  style?: "title" | "body" | "caption" | "metric";
  tone?: Tone;
};
export type WidgetGauge = { type: "gauge"; label: string; value: number; valueText?: string; tone?: Tone };
export type WidgetListItem = { text: string; detail?: string; done?: boolean };
export type WidgetList = { type: "list"; items: WidgetListItem[]; toggleable?: boolean };
export type WidgetAction =
  | { type: "url"; url: string }
  | { type: "prompt"; text: string }
  | { type: "runTask"; scheduledTaskId: string };
export type WidgetButton = { type: "button"; label: string; action: WidgetAction; tone?: Tone };
export type WidgetCounter = { type: "counter"; label: string; value: number; step?: number; tone?: Tone };
export type WidgetRow = { type: "row"; items: (WidgetText | WidgetGauge | WidgetButton)[] };
/** What a newer computer may write and this version cannot show. */
export type WidgetUnknown = { type: "unknown" };
export type WidgetElement =
  | WidgetText
  | WidgetGauge
  | WidgetList
  | WidgetRow
  | WidgetButton
  | WidgetCounter
  | WidgetUnknown;
export type Widget = {
  id: string;
  title: string;
  elements: WidgetElement[];
  threadId?: string;
  createdAt: string;
  updatedAt: string;
};

export type ItemEdit = { element: number; item: number; text: string; done: boolean };
export type CounterEdit = { element: number; label: string; value: number };
export type Edits = { items: ItemEdit[]; counters: CounterEdit[] };

const TONES = new Set(["primary", "secondary", "accent", "success", "warning", "danger"]);
const STYLES = new Set(["title", "body", "caption", "metric"]);
const UNKNOWN: WidgetUnknown = { type: "unknown" };

type Raw = Record<string, unknown>;
const isRaw = (value: unknown): value is Raw => !!value && typeof value === "object" && !Array.isArray(value);

/** Text as the contract allows it: trimmed, not empty, at most `max` characters. */
function text(value: unknown, max = 200): string | null {
  if (typeof value !== "string") return null;
  const trimmed = value.trim();
  return trimmed && trimmed.length <= max ? trimmed : null;
}
const tone = (value: unknown) => (typeof value === "string" && TONES.has(value) ? (value as Tone) : undefined);

function action(value: unknown): WidgetAction | null {
  if (!isRaw(value)) return null;
  if (value.type === "url") {
    const url = typeof value.url === "string" ? value.url : "";
    return /^https:\/\/\S+$/.test(url) && url.length <= 2000 ? { type: "url", url } : null;
  }
  if (value.type === "prompt") {
    const prompt = text(value.text);
    return prompt ? { type: "prompt", text: prompt } : null;
  }
  if (value.type === "runTask" && typeof value.scheduledTaskId === "string" && value.scheduledTaskId) {
    return { type: "runTask", scheduledTaskId: value.scheduledTaskId };
  }
  return null;
}

function leaf(value: Raw): WidgetText | WidgetGauge | WidgetButton | null {
  if (value.type === "text") {
    const body = text(value.text);
    if (!body) return null;
    const style = typeof value.style === "string" && STYLES.has(value.style) ? value.style : undefined;
    return { type: "text", text: body, ...(style ? { style: style as WidgetText["style"] } : {}), ...toned(value) };
  }
  if (value.type === "gauge") {
    const label = text(value.label);
    const fill = value.value;
    if (!label || typeof fill !== "number" || !Number.isFinite(fill) || fill < 0 || fill > 1) return null;
    const valueText = text(value.valueText);
    return { type: "gauge", label, value: fill, ...(valueText ? { valueText } : {}), ...toned(value) };
  }
  if (value.type === "button") {
    const label = text(value.label, 40);
    const act = action(value.action);
    return label && act ? { type: "button", label, action: act, ...toned(value) } : null;
  }
  return null;
}

function toned(value: Raw) {
  const color = tone(value.tone);
  return color ? { tone: color } : {};
}

export function element(value: unknown): WidgetElement {
  if (!isRaw(value)) return UNKNOWN;
  const simple = leaf(value);
  if (simple) return simple;
  if (value.type === "list") {
    if (!Array.isArray(value.items) || value.items.length > 8) return UNKNOWN;
    const items: WidgetListItem[] = [];
    for (const raw of value.items) {
      if (!isRaw(raw)) return UNKNOWN;
      const body = text(raw.text);
      if (!body) return UNKNOWN;
      const detail = text(raw.detail);
      items.push({
        text: body,
        ...(detail ? { detail } : {}),
        ...(typeof raw.done === "boolean" ? { done: raw.done } : {}),
      });
    }
    return { type: "list", items, ...(value.toggleable === true ? { toggleable: true } : {}) };
  }
  if (value.type === "row") {
    if (!Array.isArray(value.items) || value.items.length < 1 || value.items.length > 4) return UNKNOWN;
    const items = value.items.map((item) => (isRaw(item) ? leaf(item) : null));
    if (items.some((item) => !item)) return UNKNOWN;
    return { type: "row", items: items as WidgetRow["items"] };
  }
  if (value.type === "counter") {
    const label = text(value.label);
    const count = value.value;
    const step = value.step;
    if (!label || !Number.isSafeInteger(count)) return UNKNOWN;
    if (step !== undefined && (!Number.isSafeInteger(step) || (step as number) <= 0)) return UNKNOWN;
    return {
      type: "counter",
      label,
      value: count as number,
      ...(step !== undefined ? { step: step as number } : {}),
      ...toned(value),
    };
  }
  return UNKNOWN;
}

/** One widget of the computer's list, or null when it lacks what every widget has. */
export function widget(value: unknown): Widget | null {
  if (!isRaw(value)) return null;
  const id = typeof value.id === "string" && value.id ? value.id : null;
  const title = typeof value.title === "string" ? value.title.trim() : "";
  if (!id || !title || !Array.isArray(value.elements)) return null;
  return {
    id,
    title: title.slice(0, 60),
    elements: value.elements.map(element),
    ...(typeof value.threadId === "string" && value.threadId ? { threadId: value.threadId } : {}),
    createdAt: typeof value.createdAt === "string" ? value.createdAt : "",
    updatedAt: typeof value.updatedAt === "string" ? value.updatedAt : "",
  };
}

/** The computer's `widgets_list` answer, skipping what cannot be read. */
export function parseWidgets(value: unknown): Widget[] {
  const list = isRaw(value) && Array.isArray(value.widgets) ? value.widgets : [];
  return list.map(widget).filter((item): item is Widget => !!item);
}

/**
 * `edits` on `widget`, as the computer applies them: a tick reaches an item of a toggleable list that keeps its text
 * and place, a count a counter that keeps its label and place. Others are skipped, as T3's "taps on ones the agent
 * removed, renamed or moved are skipped".
 */
export function applyEdits(current: Widget, edits: Edits): { widget: Widget; applied: number } {
  const elements = current.elements.map((item) =>
    item.type === "list" ? { ...item, items: item.items.map((entry) => ({ ...entry })) } : { ...item },
  ) as WidgetElement[];
  let applied = 0;
  for (const edit of edits.items) {
    const target = elements[edit.element];
    const entry = target?.type === "list" && target.toggleable === true ? target.items[edit.item] : undefined;
    if (!entry || entry.text !== edit.text) continue;
    entry.done = edit.done;
    applied++;
  }
  for (const edit of edits.counters) {
    const target = elements[edit.element];
    if (target?.type !== "counter" || target.label !== edit.label) continue;
    target.value = edit.value;
    applied++;
  }
  return { widget: { ...current, elements }, applied };
}

/** Taps not yet on the computer, the last one per place: an item by `element.item`, a counter by `element`, as T3's
 * phone keys them. */
export function mergeEdits(older: Edits, newer: Edits): Edits {
  const items = new Map(older.items.map((edit) => [`${edit.element}.${edit.item}`, edit]));
  for (const edit of newer.items) items.set(`${edit.element}.${edit.item}`, edit);
  const counters = new Map(older.counters.map((edit) => [edit.element, edit]));
  for (const edit of newer.counters) counters.set(edit.element, edit);
  return { items: [...items.values()], counters: [...counters.values()] };
}

export const NO_EDITS: Edits = { items: [], counters: [] };
export const isEmpty = (edits: Edits) => !edits.items.length && !edits.counters.length;

/**
 * The taps the computer would still apply to `current` (T3's `unsyncedHomeWidgetEdits`). One on an element an agent
 * moved, renamed or made fixed is gone, as the computer would skip it. With `exceptShown`, one `current` already
 * shows has landed.
 */
export function unsyncedEdits(current: Widget, edits: Edits, exceptShown: boolean): Edits {
  return {
    items: edits.items.filter(({ element, item, text: body, done }) => {
      const target = current.elements[element];
      const shown = target?.type === "list" && target.toggleable === true ? target.items[item] : undefined;
      return shown?.text === body && !(exceptShown && (shown.done ?? false) === done);
    }),
    counters: edits.counters.filter(({ element, label, value }) => {
      const target = current.elements[element];
      return target?.type === "counter" && target.label === label && !(exceptShown && target.value === value);
    }),
  };
}

/**
 * One widget's waiting taps after the device reads the computer's list, as T3's sync pass settles them. `current` is
 * the widget in that list (undefined: not in it), `live` that the list came from the computer just now rather than a
 * saved copy, `from` the version the last send of these taps returned (null after a failed send, which may still have
 * landed). Only a live list as new as the send confirms a tap: it drops the taps it shows or has no place for, so the
 * widget never steps back to an older value. What it does not show yet is sent again; values are absolute.
 * `caughtUp`: the list is as new as the last send, which needs no remembering any more.
 */
export function settleTaps(
  current: Widget | undefined,
  edits: Edits,
  from: string | null | undefined,
  live: boolean,
): { drop: boolean; send: Edits | null; caughtUp: boolean } {
  if (!current) return { drop: live, send: null, caughtUp: false };
  // Versions are the computer's ISO times, which only grow, so they compare as strings.
  const caughtUp = from === undefined || (from !== null && current.updatedAt >= from);
  const fresh = caughtUp && live;
  const unsynced = unsyncedEdits(current, edits, fresh);
  if (isEmpty(unsynced)) return { drop: fresh, send: null, caughtUp };
  return { drop: false, send: unsynced, caughtUp };
}

/** The version `widget_apply_edits` answered with: none when it applied nothing, every tap being moot. */
export function versionOf(answer: unknown): string | undefined {
  return isRaw(answer) && typeof answer.updatedAt === "string" ? answer.updatedAt : undefined;
}

/** What a widget holds, in one line, as T3's settings list says it. */
export function widgetSummary(widget: Widget): string {
  const label = (item: WidgetElement): string => {
    switch (item.type) {
      case "text":
        return item.text;
      case "gauge":
      case "button":
        return item.label;
      case "counter":
        return `${item.label} ${item.value}`;
      case "list":
        return item.items.map((entry) => entry.text).join(", ");
      case "row":
        return item.items.map(label).join(" · ");
      case "unknown":
        return "";
    }
  };
  return widget.elements.map(label).filter(Boolean).join(" · ");
}

/** "in 3 h", "in 2 d", "soon": when a limit's window starts over. */
export function resetsIn(resetsAt: number, now: number) {
  if (!resetsAt) return "";
  const minutes = Math.round((resetsAt * 1000 - now) / 60_000);
  if (minutes <= 1) return "resets soon";
  if (minutes < 60) return `resets in ${minutes} min`;
  const hours = Math.round(minutes / 60);
  if (hours < 48) return `resets in ${hours} h`;
  return `resets in ${Math.round(hours / 24)} d`;
}

export const USAGE_ID = "usage";

/** The Subscription usage widget, built here from what the computer's agents last reported. */
export function usageWidget(limits: UsageLimits | undefined, now: number, readAt?: number): Widget {
  const elements: WidgetElement[] = [];
  for (const group of limits?.groups ?? []) {
    for (const window of group.windows) {
      if (elements.length >= 12) break;
      if (window.used === null) continue;
      const used = Math.max(0, Math.min(100, window.used));
      const reset = resetsIn(window.resets_at, now);
      elements.push({
        type: "gauge",
        label: `${group.title} · ${window.window}`.slice(0, 200),
        value: used / 100,
        valueText: `${Math.round(used)}%${reset ? ` · ${reset}` : ""}`,
        tone: used >= 90 ? "danger" : used >= 70 ? "warning" : "success",
      });
    }
  }
  if (!elements.length) {
    elements.push({
      type: "text",
      text: limits ? "No agent has reported its limits yet." : "Usage shows once the computer answers.",
      style: "caption",
    });
  }
  const when = new Date(readAt ?? limits?.read_at ?? now).toISOString();
  return { id: USAGE_ID, title: "Subscription usage", elements, createdAt: when, updatedAt: when };
}
