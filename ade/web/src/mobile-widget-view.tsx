// Widgets on the paired device (MOB-07, MOB-08): the cards on Home, a session's own widgets above its conversation,
// the card of a widget an agent set in the conversation, and the taps on checklists and counters. A tap shows at once,
// waits on the device until a list from the computer shows it (T3's mobile sync), and reaches the computer's widget
// by the rule of T3's apply-edits (mobile-widgets.ts).
import { Button, buttonClass } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { useToastStack } from "@rokartur/ui/toast-stack";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { cn } from "cn";
import { useEffect, useMemo, useState, useSyncExternalStore } from "react";
import { Icon } from "./icon";
import { sendPrompt } from "./ipc";
import { TransportError, offers } from "./mobile-transport";
import { move, placedFor, prefs, unplace, place, usePrefs, USAGE_WIDGET } from "./mobile-prefs";
import { go } from "./mobile-routes";
import { ago, runtime, useIsPrivate, useKnown, useStaleAt } from "./mobile-runtime";
import { StaleNote, useMinute } from "./mobile-ui";
import {
  NO_EDITS,
  USAGE_ID,
  applyEdits,
  isEmpty,
  mergeEdits,
  parseWidgets,
  settleTaps,
  unsyncedEdits,
  usageWidget,
  versionOf,
  type Edits,
  type Widget,
  type WidgetButton,
  type WidgetElement,
  type WidgetGauge,
  type WidgetText,
} from "./mobile-widgets";
import { usageLimits } from "./usage-ipc";

export const WIDGETS_KEY = ["widgets"] as const;

/** The computer's widgets; empty while none were read. */
export function useWidgetList() {
  const known = useKnown();
  const client = useQueryClient();
  const list = useQuery({
    queryKey: WIDGETS_KEY,
    queryFn: async () => parseWidgets(await invoke("widgets_list")),
    // A computer that offers no widgets is not asked; Settings says so.
    enabled: offers(known, "widgets_list"),
  });
  const stale = useStaleAt("widgets_list", {});
  const host = known?.host.id ?? "";
  useEffect(() => {
    const widgets = list.data;
    if (!host || !widgets) return;
    const { ipc } = runtime();
    const check = () => void forgetPrivateWidgets(host, widgets, ipc.isPrivate);
    check();
    return ipc.watchPrivate(check);
  }, [host, list.data]);
  useEffect(() => {
    if (host && list.data)
      void settle(host, list.data, stale === null, () => void client.invalidateQueries({ queryKey: WIDGETS_KEY }));
  }, [host, list.data, stale, client]);
  return { list, stale };
}

/** The Subscription usage widget, built here from the computer's usage limits. */
export function useUsageWidget() {
  const limits = useQuery({ queryKey: ["usage-limits"], queryFn: usageLimits, refetchInterval: 60_000 });
  const now = useMinute();
  const stale = useStaleAt("usage_limits", {});
  const widget = usageWidget(limits.data, now);
  // Refused, not lost: the card says why (a pairing without the diagnostics permission) instead of waiting.
  const refused = !limits.data && limits.error instanceof TransportError && !limits.error.network;
  return {
    widget: refused
      ? { ...widget, elements: [{ type: "text" as const, text: String(limits.error), style: "caption" as const }] }
      : widget,
    stale,
    error: limits.error,
  };
}

// Taps not yet on the computer, by widget id, kept on the device under `taps/<host>/<id>`.
type Pending = Map<string, Edits>;
let pending: Pending = new Map();
let loadedFor = "";
const watchers = new Set<() => void>();
const timers = new Map<string, ReturnType<typeof setTimeout>>();
/** Widgets whose taps are on their way, so a list read meanwhile does not send them twice. */
const sending = new Set<string>();
/** Per widget, the version that shows the last send of its taps; null after a failed send (T3's `confirmFrom`). */
const confirmFrom = new Map<string, string | null>();
/** The last list settled, so the several views that read it settle it once. */
let settled: Widget[] | undefined;
/** Widgets of private sessions: their taps wait in memory only, never on the device. */
const memoryOnly = new Set<string>();

/** Keeps nothing of a private session's widgets: no stored taps, no place on Home. */
async function forgetPrivateWidgets(host: string, widgets: Widget[], isPrivate: (id: string) => boolean) {
  const secret = widgets.filter((widget) => widget.threadId && isPrivate(widget.threadId)).map((widget) => widget.id);
  if (!secret.length) return;
  for (const id of secret) memoryOnly.add(id);
  if (placedFor(prefs.getState(), host).some((id) => secret.includes(id))) {
    prefs.update((current) => ({
      placed: { ...current.placed, [host]: placedFor(current, host).filter((id) => !secret.includes(id)) },
    }));
  }
  const store = runtime().offline.store;
  for (const id of secret) await store.delete(`taps/${host}/${id}`);
}

function changed() {
  pending = new Map(pending);
  for (const watcher of watchers) watcher();
}

async function load(host: string) {
  if (loadedFor === host) return;
  loadedFor = host;
  const store = runtime().offline.store;
  const next: Pending = new Map();
  for (const key of await store.keys(`taps/${host}/`)) {
    const edits = (await store.get<Edits>(key))?.value;
    if (edits && !isEmpty(edits)) next.set(key.slice(`taps/${host}/`.length), edits);
  }
  pending = next;
  for (const watcher of watchers) watcher();
}

/** Writes widget `id`'s waiting taps to the device; never those of a private session's widget. */
async function save(host: string, id: string) {
  const edits = pending.get(id);
  const store = runtime().offline.store;
  if (memoryOnly.has(id) || !edits || isEmpty(edits)) await store.delete(`taps/${host}/${id}`);
  else await store.set(`taps/${host}/${id}`, edits);
}

/**
 * Sends `edits`, by default every tap waiting on widget `id`. They stay on the device until a list from the computer
 * shows them (`settle`): an answer can be lost on the way, and an agent can write the widget meanwhile.
 */
async function send(id: string, edits = pending.get(id)) {
  if (!edits || isEmpty(edits) || sending.has(id)) return;
  sending.add(id);
  try {
    const version = versionOf(await invoke("widget_apply_edits", { id, items: edits.items, counters: edits.counters }));
    if (version === undefined) confirmFrom.delete(id);
    else confirmFrom.set(id, version);
  } catch {
    // Offline, or refused for now: the taps wait, and go again once a list from the computer does not show them.
    confirmFrom.set(id, null);
  } finally {
    sending.delete(id);
  }
}

/**
 * T3's sync pass, on each list the device reads: drops the taps the list confirms or has no place for, and sends
 * again what a list from the computer does not show yet. A saved copy confirms nothing and sends nothing.
 */
async function settle(host: string, widgets: Widget[], live: boolean, refresh: () => void) {
  if (widgets === settled) return;
  settled = widgets;
  await load(host);
  const byId = new Map(widgets.map((widget) => [widget.id, widget]));
  let dropped = false;
  for (const [id, edits] of Array.from(pending)) {
    const { drop, send: again, caughtUp } = settleTaps(byId.get(id), edits, confirmFrom.get(id), live);
    if (caughtUp) confirmFrom.delete(id);
    if (drop) {
      pending.delete(id);
      confirmFrom.delete(id);
      dropped = true;
      void save(host, id);
    } else if (again && live && !timers.has(id)) {
      void send(id, again).then(refresh);
    }
  }
  if (dropped) changed();
}

export async function sendAllTaps() {
  const host = runtime().transport.known?.host.id;
  if (!host) return;
  await load(host);
  for (const id of Array.from(pending.keys())) await send(id);
}

function tap(host: string, id: string, edits: Edits, refresh: () => void) {
  pending.set(id, mergeEdits(pending.get(id) ?? NO_EDITS, edits));
  changed();
  void save(host, id);
  clearTimeout(timers.get(id));
  // Taps in a burst go together, as the phone's widget syncs them.
  timers.set(
    id,
    setTimeout(() => {
      timers.delete(id);
      void send(id).then(refresh);
    }, 600),
  );
}

function usePending(host: string) {
  useEffect(() => {
    if (host) void load(host);
  }, [host]);
  return useSyncExternalStore(
    (watcher) => {
      watchers.add(watcher);
      return () => void watchers.delete(watcher);
    },
    () => pending,
    () => pending,
  );
}

/** The placed widgets of Home; a placed widget the computer deleted is skipped and, once known gone, unplaced. */
export function HomeWidgets() {
  const known = useKnown();
  const host = known?.host.id ?? "";
  const state = usePrefs();
  const { list, stale } = useWidgetList();
  const usage = useUsageWidget();
  const placed = placedFor(state, host);
  const byId = useMemo(() => new Map((list.data ?? []).map((widget) => [widget.id, widget])), [list.data]);
  useEffect(() => {
    // Only the computer's own current list says a widget is gone; a saved copy may predate a new one.
    if (!host || !list.isSuccess || stale !== null) return;
    const gone = placed.filter((id) => id !== USAGE_WIDGET && !byId.has(id));
    if (gone.length) {
      prefs.update((current) => ({
        placed: { ...current.placed, [host]: placedFor(current, host).filter((id) => !gone.includes(id)) },
      }));
    }
  }, [host, list.isSuccess, stale, placed, byId]);
  const shown = placed.flatMap((id) => {
    if (id === USAGE_WIDGET) return [{ widget: usage.widget, stale: usage.stale }];
    const widget = byId.get(id);
    return widget ? [{ widget, stale }] : [];
  });
  if (!shown.length) return null;
  return (
    <section className="m-widgets" aria-label="Widgets">
      {shown.map(({ widget, stale: at }) => (
        <WidgetCard key={widget.id} widget={widget} host={host} stale={at} />
      ))}
    </section>
  );
}

/** What a card in the conversation shows of a widget, as T3's: the first elements, and the first items of a list. */
const PREVIEW_ELEMENTS = 5;
const PREVIEW_ITEMS = 4;

/**
 * A widget an agent set in a session, in its conversation: as it is now on the computer, with a way to place it on
 * Home (T3's thread HomeWidgetCard). The checklists and counters take taps on Home.
 */
export function ThreadWidgetCard({ id }: { id: string }) {
  const known = useKnown();
  const host = known?.host.id ?? "";
  const state = usePrefs();
  const { list } = useWidgetList();
  const widget = list.data?.find((each) => each.id === id);
  const placed = placedFor(state, host).includes(id);
  const secret = useIsPrivate(widget?.threadId ?? "");
  const missing = !offers(known, "widgets_list")
    ? `${known?.host.name ?? "The computer"} does not show its widgets to this device.`
    : list.isError && !list.data
      ? "This widget couldn't load. Check that the computer is reachable."
      : !list.data
        ? "Loading widget…"
        : "This widget was deleted.";
  return (
    <section className="m-widget m-thread-widget" aria-label="Home Screen widget" data-widget={id}>
      <p className="m-widget-kind">
        <Icon name="layout-dashboard" />
        Home Screen widget
      </p>
      {!widget ? (
        <p className="m-widget-when">{missing}</p>
      ) : (
        <>
          <h3 className="m-widget-title">{widget.title}</h3>
          <div className="m-widget-body">
            {widget.elements.slice(0, PREVIEW_ELEMENTS).map((element, position) => (
              <Element
                key={position}
                element={
                  element.type === "list" ? { ...element, items: element.items.slice(0, PREVIEW_ITEMS) } : element
                }
                position={position}
                widget={widget}
                onPrompt={() => undefined}
                preview
              />
            ))}
          </div>
          {secret ? (
            <p className="m-widget-when">Private session: this widget stays off Home.</p>
          ) : (
            <Button
              size="sm"
              variant={placed ? "ghost" : "secondary"}
              onClick={() =>
                prefs.update((current) => (placed ? unplace(current, host, id) : place(current, host, id)))
              }
            >
              {placed ? "On Home · Remove" : "Add to Home"}
            </Button>
          )}
        </>
      )}
    </section>
  );
}

/** A widget on Home, as T3's Home Screen widget: its taps show at once and wait here until the computer has them. */
export function WidgetCard({ widget, host, stale }: { widget: Widget; host: string; stale: number | null }) {
  const client = useQueryClient();
  const known = useKnown();
  const state = usePrefs();
  const taps = usePending(host);
  const { toast } = useToastStack();
  const [asking, setAsking] = useState<string | null>(null);
  // A pairing without the permission to operate reads widgets and taps none, as T3's phone without operate scope.
  const editable = widget.id !== USAGE_ID && offers(known, "widget_apply_edits");
  const edits = taps.get(widget.id) ?? NO_EDITS;
  const shown = editable ? applyEdits(widget, edits).widget : widget;
  const waiting = unsyncedEdits(widget, edits, false);
  const refresh = () => void client.invalidateQueries({ queryKey: WIDGETS_KEY });
  const secret = useIsPrivate(widget.threadId ?? "");
  const onTap = (next: Edits) => {
    if (secret) memoryOnly.add(widget.id);
    tap(host, widget.id, next, refresh);
  };
  const prompt = async (text: string) => {
    setAsking(null);
    if (!widget.threadId) return;
    try {
      await sendPrompt(widget.threadId, text);
      toast({ type: "success", title: "Sent to the session" });
      go({ name: "session", id: widget.threadId });
    } catch (error) {
      toast({ type: "error", title: "Could not send", description: String(error) });
    }
  };
  const list = placedFor(state, host);
  const index = list.indexOf(widget.id);
  return (
    <article className="m-widget" aria-labelledby={`widget-${widget.id}`} data-widget={widget.id}>
      <header className="m-widget-head">
        <h3 id={`widget-${widget.id}`} className="m-widget-title">
          {widget.threadId ? (
            <button type="button" onClick={() => go({ name: "session", id: widget.threadId! })}>
              {shown.title}
            </button>
          ) : (
            shown.title
          )}
        </h3>
        <div className="m-widget-tools">
          {index > 0 && (
            <Button
              variant="ghost"
              size="icon-sm"
              aria-label={`Move ${shown.title} up`}
              onClick={() => prefs.update((current) => move(current, host, widget.id, -1))}
            >
              <Icon name="chevron-up" />
            </Button>
          )}
          <Button
            variant="ghost"
            size="icon-sm"
            aria-label={`Remove ${shown.title} from Home`}
            onClick={() => prefs.update((current) => unplace(current, host, widget.id))}
          >
            <Icon name="close" />
          </Button>
        </div>
      </header>
      <StaleNote at={stale} what="this widget" />
      <div className="m-widget-body">
        {shown.elements.map((element, position) => (
          <Element
            key={position}
            element={element}
            position={position}
            widget={shown}
            onTap={editable ? onTap : undefined}
            onPrompt={(text) => setAsking(text)}
          />
        ))}
      </div>
      {editable && !isEmpty(waiting) && (
        <p className="m-widget-pending" role="status">
          {waiting.items.length + waiting.counters.length} change
          {waiting.items.length + waiting.counters.length === 1 ? "" : "s"} waiting for the computer
        </p>
      )}
      {widget.updatedAt && <p className="m-widget-when">Updated {ago(Date.parse(widget.updatedAt) || Date.now())}</p>}
      {asking !== null && (
        <Dialog open onOpenChange={(open) => !open && setAsking(null)}>
          <DialogPopup className="m-sheet">
            <DialogHeader title="Send to the session?" description={asking} />
            <DialogBody>
              <div className="m-form-actions">
                <Button variant="ghost" onClick={() => setAsking(null)}>
                  Cancel
                </Button>
                <Button variant="primary" onClick={() => void prompt(asking)}>
                  Send
                </Button>
              </div>
            </DialogBody>
          </DialogPopup>
        </Dialog>
      )}
    </article>
  );
}

function Element({
  element,
  position,
  widget,
  onTap,
  onPrompt,
  preview = false,
}: {
  element: WidgetElement;
  position: number;
  widget: Widget;
  onTap?: (edits: Edits) => void;
  onPrompt: (text: string) => void;
  /** Shown, not used: a button is its label. */
  preview?: boolean;
}) {
  switch (element.type) {
    case "text":
    case "gauge":
    case "button":
      return <Leaf element={element} widget={widget} onPrompt={onPrompt} preview={preview} />;
    case "row":
      return (
        <div className="m-widget-row">
          {element.items.map((item, index) => (
            <Leaf key={index} element={item} widget={widget} onPrompt={onPrompt} preview={preview} />
          ))}
        </div>
      );
    case "list":
      return (
        <ul className="m-widget-list">
          {element.items.map((item, index) => (
            <li key={index}>
              {element.toggleable && onTap ? (
                <button
                  type="button"
                  role="checkbox"
                  aria-checked={!!item.done}
                  className="m-widget-check"
                  onClick={() =>
                    onTap({
                      items: [{ element: position, item: index, text: item.text, done: !item.done }],
                      counters: [],
                    })
                  }
                >
                  <span className="m-check" data-done={item.done || undefined} aria-hidden>
                    {item.done && <Icon name="check" />}
                  </span>
                  <span className={cn(item.done && "m-done")}>{item.text}</span>
                  {item.detail && <span className="m-widget-detail">{item.detail}</span>}
                </button>
              ) : (
                <span className="m-widget-item">
                  {item.done !== undefined && (
                    <span
                      className="m-check"
                      data-done={item.done || undefined}
                      aria-label={item.done ? "Done" : "Not done"}
                    >
                      {item.done && <Icon name="check" />}
                    </span>
                  )}
                  <span className={cn(item.done && "m-done")}>{item.text}</span>
                  {item.detail && <span className="m-widget-detail">{item.detail}</span>}
                </span>
              )}
            </li>
          ))}
        </ul>
      );
    case "counter": {
      if (preview)
        return (
          <p className="m-widget-text" data-tone={element.tone}>
            {`${element.label} ${element.value}`}
          </p>
        );
      const step = element.step ?? 1;
      const set = (value: number) =>
        onTap?.({ items: [], counters: [{ element: position, label: element.label, value }] });
      return (
        <div className="m-widget-counter" data-tone={element.tone}>
          <span className="m-widget-label">{element.label}</span>
          <Button
            variant="secondary"
            size="icon-sm"
            aria-label={`Decrease ${element.label}`}
            disabled={!onTap}
            onClick={() => set(element.value - step)}
          >
            <Icon name="minus" />
          </Button>
          <output className="m-widget-count" aria-live="polite">
            <span key={element.value}>{element.value}</span>
          </output>
          <Button
            variant="secondary"
            size="icon-sm"
            aria-label={`Increase ${element.label}`}
            disabled={!onTap}
            onClick={() => set(element.value + step)}
          >
            <Icon name="plus" />
          </Button>
        </div>
      );
    }
    case "unknown":
      return null;
  }
}

const BUTTONS: Partial<Record<NonNullable<WidgetButton["tone"]>, "primary" | "danger">> = {
  primary: "primary",
  accent: "primary",
  danger: "danger",
};

function Leaf({
  element,
  widget,
  onPrompt,
  preview,
}: {
  element: WidgetText | WidgetGauge | WidgetButton;
  widget: Widget;
  onPrompt: (text: string) => void;
  preview: boolean;
}) {
  if (element.type === "text") {
    return (
      <p className="m-widget-text" data-style={element.style ?? "body"} data-tone={element.tone}>
        {element.text}
      </p>
    );
  }
  if (element.type === "gauge") {
    const percent = Math.round(element.value * 100);
    return (
      <div className="m-widget-gauge" data-tone={element.tone}>
        <div className="m-widget-gauge-text">
          <span>{element.label}</span>
          <span>{element.valueText ?? `${percent}%`}</span>
        </div>
        <div
          className="m-meter"
          role="meter"
          aria-label={element.label}
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={percent}
          aria-valuetext={element.valueText ?? `${percent}%`}
        >
          <span style={{ inlineSize: `${percent}%` }} />
        </div>
      </div>
    );
  }
  const variant = (element.tone && BUTTONS[element.tone]) ?? "secondary";
  if (preview) {
    return (
      <span className={cn(buttonClass({ variant }), "m-widget-button")} data-tone={element.tone}>
        {element.label}
      </span>
    );
  }
  const action = element.action;
  if (action.type === "url") {
    return (
      <a
        className={cn(buttonClass({ variant }), "press m-widget-button")}
        data-tone={element.tone}
        href={action.url}
        target="_blank"
        rel="noopener noreferrer"
      >
        {element.label}
        <Icon name="external-link" />
      </a>
    );
  }
  if (action.type === "prompt") {
    return (
      <Button
        variant={variant}
        className="m-widget-button"
        data-tone={element.tone}
        disabled={!widget.threadId}
        onClick={() => onPrompt(action.text)}
      >
        {element.label}
      </Button>
    );
  }
  return (
    <Button
      variant="secondary"
      className="m-widget-button"
      disabled
      title="Scheduled tasks run from Agent on the computer."
    >
      {element.label}
    </Button>
  );
}
