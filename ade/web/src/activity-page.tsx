// One entry per session, as in 0.1.138. T3's inbox keeps the filter and cursor when returning from a reply.
import { Button } from "@rokartur/ui/button";
import {
  EmptyStateBody,
  EmptyStateDescription,
  EmptyStateIcon,
  EmptyStateRoot,
  EmptyStateTitle,
} from "@rokartur/ui/empty-state";
import { Kbd } from "@rokartur/ui/kbd";
import { Markdown } from "@rokartur/ui/markdown";
import { SearchField } from "@rokartur/ui/search-field";
import { SelectControl, SelectPopup, SelectRoot, SelectTrigger, type SelectOption } from "@rokartur/ui/select";
import { useHotkeys } from "@tanstack/react-hotkeys";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { defaultRangeExtractor, useVirtualizer } from "@tanstack/react-virtual";
import { cn } from "cn";
import { useId, useLayoutEffect, useMemo, useRef, useState } from "react";
import { entryLabel, KIND_LABELS } from "./activity-labels";
import { Fold } from "./fold";
import { Icon } from "./icon";
import { msg, useTranslation } from "./internationalization";
import { activity, fileSessions, restoreSessions, setUnread, type ActivityEntry, type Filed } from "./ipc";
import { composing } from "./keys";
import { selectRows } from "./selection";
import { plainText } from "./tool-summary";

const KIND_COLORS = {
  needs_you: "text-warning",
  finished: "text-secondary",
  failed: "text-danger",
  new_worktree: "text-secondary",
};
const KINDS = [
  { value: "all", label: msg("All kinds") },
  ...Object.entries(KIND_LABELS).map(([value, label]) => ({ value, label })),
];
const ORDERS = [
  { value: "newest", label: msg("Newest first") },
  { value: "oldest", label: msg("Oldest first") },
];

type Change = { action: "read" | "unread" | "archive"; ids: string[] } | { action: "restore"; filed: Filed[] };

export function ActivityPage({ open, close }: { open: (id: string) => void; close: () => void }) {
  const t = useTranslation();
  const feed = useQuery({ queryKey: ["activity"], queryFn: activity });
  const [picked, setPicked] = useState<string>();
  const [selected, setSelected] = useState<string[]>([]);
  const [query, setQuery] = useState("");
  const [kind, setKind] = useState("all");
  const [sort, setSort] = useState("newest");
  const [reading, setReading] = useState(false);
  const [undo, setUndo] = useState<Filed[]>([]);
  const client = useQueryClient();
  const filtered = !!query.trim() || kind !== "all";
  const entries = useMemo(() => {
    const terms = query.trim().toLowerCase().split(/\s+/);
    const rows = (feed.data ?? []).filter((entry) => {
      if (kind !== "all" && entry.kind !== kind) return false;
      if (!terms[0]) return true;
      const text = [entry.title, entry.project, t(entryLabel(entry)), entry.reply].join(" ").toLowerCase();
      return terms.every((term) => text.includes(term));
    });
    return sort === "oldest" ? rows.reverse() : rows;
  }, [feed.data, query, kind, sort, t]);
  const order = entries.map((entry) => entry.id);
  const active = Math.max(0, order.indexOf(picked ?? ""));
  const shown = entries[active];
  const visible = new Set(order);
  const selectedIds = selected.filter((id) => visible.has(id));
  const checked = new Set(selectedIds);
  // A request stays unread until the agent gets an answer. Filtering must not change hidden entries.
  const eligible = entries.filter((entry) => entry.kind !== "needs_you" && (!checked.size || checked.has(entry.id)));
  const readIds = eligible.filter((entry) => entry.unread).map((entry) => entry.id);
  const unreadIds = eligible.filter((entry) => !entry.unread).map((entry) => entry.id);
  const update = useMutation({
    mutationFn: async (change: Change) => {
      switch (change.action) {
        case "archive":
          return fileSessions(change.ids, null, true);
        case "restore":
          await restoreSessions(change.filed);
          return [];
        default:
          await setUnread(change.ids, change.action === "unread");
      }
    },
    onSuccess: (filed) => {
      if (filed) setUndo(filed);
      setSelected([]);
    },
    // A multi-row write can fail after earlier rows succeeded. Refresh the actual state on either outcome.
    onSettled: async () => {
      await Promise.all(
        ["activity", "sidebar", "sessions"].map((key) => client.invalidateQueries({ queryKey: [key] })),
      );
    },
  });
  const busy = update.isPending;
  const listId = useId();
  const search = useRef<HTMLInputElement>(null);
  const viewport = useRef<HTMLDivElement>(null);
  const reply = useRef<HTMLDivElement>(null);
  const back = useRef<HTMLButtonElement>(null);
  const focusPending = useRef<string | null>(null);
  const virtual = useVirtualizer({
    count: entries.length,
    getScrollElement: () => viewport.current,
    getItemKey: (index) => order[index],
    estimateSize: (index) => (entries[index].reply ? 68 : 50),
    overscan: 5,
    // Preserve the single keyboard tab stop when a wheel scrolls the current row out of view.
    rangeExtractor: (range) => {
      const indices = defaultRangeExtractor(range);
      if (shown && !indices.includes(active)) indices.push(active);
      return indices.sort((a, b) => a - b);
    },
  });
  const focusRow = (index: number, extend = false) => {
    if (!shown) return;
    const next = Math.max(0, Math.min(index, entries.length - 1));
    if (extend && next === active) return;
    const id = order[next];
    setSelected(extend ? selectRows(selectedIds, shown.id, order, id, true) : []);
    setPicked(id);
    setReading(false);
    virtual.scrollToIndex(next, { align: "auto" });
    const node = document.getElementById(listId + "-" + next);
    if (node?.getClientRects().length) node.focus({ preventScroll: true });
    else focusPending.current = id;
  };
  useLayoutEffect(() => {
    // A distant row can mount after scrolling, or after the narrow detail view releases the viewport.
    if (!reading && shown && focusPending.current === shown.id) {
      const row = document.getElementById(listId + "-" + active);
      if (!row?.getClientRects().length) return;
      row.focus({ preventScroll: true });
      focusPending.current = null;
    }
  });
  const clear = () => {
    if (checked.size) setSelected([]);
    else if (query) filter("");
    else close();
  };
  const resetList = () => {
    setSelected([]);
    setPicked(undefined);
    setReading(false);
    focusPending.current = null;
    viewport.current?.scrollTo(0, 0);
  };
  const filter = (value: string) => {
    setQuery(value);
    resetList();
  };
  const pageReply = (direction: number) => {
    const pane = reply.current;
    if (pane) pane.scrollBy(0, direction * pane.clientHeight);
  };
  useHotkeys(
    [
      { hotkey: "ArrowDown", callback: () => focusRow(active + 1) },
      { hotkey: "ArrowUp", callback: () => focusRow(active - 1) },
      { hotkey: "J", callback: () => focusRow(active + 1) },
      { hotkey: "K", callback: () => focusRow(active - 1) },
      { hotkey: "Home", callback: () => focusRow(0) },
      { hotkey: "End", callback: () => focusRow(order.length - 1) },
      { hotkey: "Shift+ArrowDown", callback: () => focusRow(active + 1, true) },
      { hotkey: "Shift+ArrowUp", callback: () => focusRow(active - 1, true) },
      { hotkey: "Shift+Home", callback: () => focusRow(0, true) },
      { hotkey: "Shift+End", callback: () => focusRow(order.length - 1, true) },
      { hotkey: "Mod+A", callback: () => setSelected(order) },
      { hotkey: "/", callback: () => search.current?.focus() },
      { hotkey: "PageDown", callback: () => pageReply(1) },
      { hotkey: "PageUp", callback: () => pageReply(-1) },
      {
        hotkey: "O",
        callback: () => {
          if (shown) open(shown.id);
        },
      },
      {
        hotkey: "Enter",
        // The row is a button. Space previews it, Enter opens its session.
        options: { ignoreInputs: false, requireReset: true },
        callback: () => {
          if (shown) open(shown.id);
        },
      },
      { hotkey: "Escape", callback: clear },
    ],
    { target: viewport, preventDefault: true, enabled: !busy },
  );
  return (
    <section aria-label={t("Activity")} className="flex min-h-0 min-w-0 flex-1 flex-col">
      <header className="flex min-h-12 flex-wrap items-center gap-1.5 border-b border-border px-4 py-1.5">
        <h1 className="mr-auto text-sm font-medium">{t("Activity")}</h1>
        {checked.size > 0 && (
          <span role="status" className="text-xs text-secondary">
            {t("{n} selected", { n: checked.size })}
          </span>
        )}
        <Button
          size="sm"
          variant="secondary"
          disabled={busy || !readIds.length}
          onClick={() => update.mutate({ action: "read", ids: readIds })}
        >
          {checked.size ? t("Mark read") : filtered ? t("Mark matches read") : t("Mark all read")}
        </Button>
        {checked.size > 0 && (
          <>
            <Button
              size="sm"
              variant="secondary"
              disabled={busy || !unreadIds.length}
              onClick={() => update.mutate({ action: "unread", ids: unreadIds })}
            >
              {t("Mark unread")}
            </Button>
            <Button
              size="sm"
              variant="secondary"
              disabled={busy}
              onClick={() => update.mutate({ action: "archive", ids: selectedIds })}
            >
              {t("Archive|button")}
            </Button>
            <Button size="sm" variant="ghost" disabled={busy} onClick={() => setSelected([])}>
              {t("Clear selection")}
            </Button>
          </>
        )}
        <Button size="sm" variant="ghost" onClick={close}>
          {t("Done")}
        </Button>
      </header>
      <Fold open={undo.length > 0}>
        <div role="status" className="flex items-center gap-2 border-b border-border px-3 py-1 text-xs">
          {undo.length === 1 ? t("1 thread archived") : t("{count} threads archived", { count: undo.length })}
          <Button
            size="sm"
            variant="ghost"
            disabled={busy}
            onClick={() => update.mutate({ action: "restore", filed: undo })}
          >
            {t("Undo")}
          </Button>
          <Button size="sm" variant="ghost" disabled={busy} onClick={() => setUndo([])}>
            {t("Dismiss")}
          </Button>
        </div>
      </Fold>
      {update.isError && (
        <p role="alert" className="px-3 py-2 text-sm wrap-anywhere text-danger">
          {String(update.error)}
        </p>
      )}
      {feed.isError && (
        <div role="alert" className="flex items-center gap-2 px-3 py-2 text-sm text-danger">
          <span className="min-w-0 wrap-anywhere">{String(feed.error)}</span>
          <Button size="sm" variant="secondary" disabled={feed.isFetching} onClick={() => void feed.refetch()}>
            {t("Retry")}
          </Button>
        </div>
      )}
      {feed.isPending && (
        <p role="status" className="p-3 text-sm text-secondary">
          {t("Loading activity…")}
        </p>
      )}
      <div className="flex min-h-0 flex-1">
        <div
          className={cn(
            "flex min-w-0 flex-1 flex-col md:w-[42%] md:max-w-[620px] md:min-w-[340px] md:flex-none md:border-r md:border-border",
            reading && shown && "max-md:hidden",
            !shown && "md:max-w-none md:flex-1 md:border-r-0",
          )}
        >
          <div className="flex flex-wrap items-center gap-1.5 border-b border-border px-2 py-1.5">
            <div className="relative min-w-36 flex-1">
              <SearchField
                label={t("Filter activity")}
                hideLabel
                ref={search}
                value={query}
                aria-controls={listId}
                placeholder={t("Filter activity")}
                onValueChange={filter}
                onKeyDown={(event) => {
                  if (composing(event.nativeEvent)) return;
                  if (event.key === "Escape") {
                    event.preventDefault();
                    clear();
                  }
                  if (["ArrowDown", "Enter", "ArrowUp"].includes(event.key)) {
                    event.preventDefault();
                    focusRow(event.key === "ArrowUp" ? order.length - 1 : 0);
                  }
                }}
              />
              {!query && (
                <Kbd
                  keys="/"
                  size="sm"
                  aria-hidden
                  className="pointer-events-none absolute top-1/2 right-2 -translate-y-1/2"
                />
              )}
            </div>
            <FilterSelect
              label={t("Activity kind")}
              options={KINDS}
              value={kind}
              onChange={(value) => {
                setKind(value);
                resetList();
              }}
            />
            <FilterSelect
              label={t("Order")}
              options={ORDERS}
              value={sort}
              onChange={(value) => {
                setSort(value);
                resetList();
              }}
            />
          </div>
          <div
            ref={viewport}
            id={listId}
            role="list"
            aria-label={t("Activity list")}
            className={cn("min-h-0 flex-1 overflow-y-auto", !shown && "hidden")}
          >
            <div className="relative" style={{ height: virtual.getTotalSize() }}>
              {virtual.getVirtualItems().map(({ index, key, start, size }) => {
                const entry = entries[index];
                return (
                  <div
                    key={key}
                    role="listitem"
                    aria-posinset={index + 1}
                    aria-setsize={entries.length}
                    className="absolute inset-x-0 top-0"
                    style={{ height: size, transform: "translateY(" + start + "px)" }}
                  >
                    <button
                      type="button"
                      id={listId + "-" + index}
                      tabIndex={active === index ? 0 : -1}
                      aria-current={index === active ? "true" : undefined}
                      aria-pressed={checked.has(entry.id)}
                      onClick={(event) => {
                        if (busy) return;
                        if (event.shiftKey || (navigator.userAgent.includes("Mac") ? event.metaKey : event.ctrlKey)) {
                          setSelected(selectRows(selectedIds, shown?.id, order, entry.id, event.shiftKey));
                        } else {
                          setSelected([]);
                          setPicked(entry.id);
                          if (window.matchMedia("(width < 48rem)").matches) {
                            setReading(true);
                            requestAnimationFrame(() => back.current?.focus());
                          }
                        }
                      }}
                      className="flex h-full w-full items-start gap-2 border-l-2 border-transparent py-1.5 pr-3 pl-2.5 text-left transition-colors duration-(--duration-instant) hover:bg-hover aria-current:border-accent aria-current:bg-selected aria-pressed:bg-accent-subtle"
                    >
                      <ActivityRow entry={entry} />
                    </button>
                  </div>
                );
              })}
            </div>
          </div>
          {feed.isSuccess && !shown && (
            <EmptyStateRoot className="min-h-0 flex-1 overflow-auto">
              <EmptyStateIcon>
                <Icon name="inbox" />
              </EmptyStateIcon>
              <EmptyStateBody>
                <EmptyStateTitle>{filtered ? t("No matching activity") : t("No activity yet")}</EmptyStateTitle>
                <EmptyStateDescription>
                  {filtered
                    ? t("Try a different title, project, status or reply.")
                    : t("Finished turns, agents waiting on you and new worktrees show here.")}
                </EmptyStateDescription>
              </EmptyStateBody>
            </EmptyStateRoot>
          )}
          <footer className="flex items-center gap-2 border-t border-border px-3 py-1.5 text-xs text-secondary">
            <span className="mr-auto" role="status">
              {entries.length === 1
                ? t("{count} thread", { count: 1 })
                : t("{count} threads", { count: entries.length })}
            </span>
            <span className="hidden md:inline">{t("J / K to move · Enter to open")}</span>
          </footer>
        </div>
        {shown && (
          <article
            aria-label={shown.title}
            className={cn("min-w-0 flex-1 flex-col md:flex", reading ? "flex" : "hidden")}
          >
            <div className="flex items-center gap-2 border-b border-border px-3 py-2">
              <Button
                ref={back}
                size="icon-sm"
                variant="ghost"
                aria-label={t("Back to the list")}
                className="md:hidden"
                onClick={() => focusRow(active)}
              >
                <Icon name="arrow-left" />
              </Button>
              <div className="min-w-0 flex-1">
                <h2 className="truncate text-sm font-medium" title={shown.title}>
                  {shown.title}
                </h2>
                <p className="truncate text-xs text-secondary">
                  {t(entryLabel(shown))} · {shown.project} · {shown.ago}
                </p>
              </div>
              <Button size="sm" variant="secondary" className="shrink-0" onClick={() => open(shown.id)}>
                {t("Open thread")}
              </Button>
            </div>
            <div key={shown.id} ref={reply} className="min-h-0 flex-1 overflow-auto p-4">
              {shown.reply ? (
                <Markdown text={shown.reply} smooth={false} />
              ) : (
                <p className="text-sm text-secondary">{t("No reply yet.")}</p>
              )}
            </div>
          </article>
        )}
      </div>
    </section>
  );
}

function FilterSelect({
  label,
  options,
  value,
  onChange,
}: {
  label: string;
  options: SelectOption[];
  value: string;
  onChange: (value: string) => void;
}) {
  const t = useTranslation();
  const named = options.map((option) => ({ ...option, label: t(option.label) }));
  return (
    <SelectRoot label={label} options={named} value={value} onValueChange={onChange}>
      <SelectControl>
        <SelectTrigger aria-label={label} className="w-auto gap-1 px-2" />
        <SelectPopup />
      </SelectControl>
    </SelectRoot>
  );
}

function ActivityRow({ entry }: { entry: ActivityEntry }) {
  const t = useTranslation();
  return (
    <>
      <span className={cn("mt-1.5 size-2 flex-none rounded-full", entry.unread && "bg-accent")} />
      <span className="flex min-w-0 flex-1 flex-col">
        <span className="flex items-baseline gap-2">
          <span className={cn("min-w-0 flex-1 truncate text-sm", entry.unread && "font-semibold")}>{entry.title}</span>
          <span className="flex-none text-xs text-secondary">{entry.ago}</span>
        </span>
        <span className="flex gap-1 text-xs">
          <span className={cn("flex-none", KIND_COLORS[entry.kind])}>{t(entryLabel(entry))}</span>
          <span className="min-w-0 truncate text-secondary">· {entry.project}</span>
        </span>
        {entry.reply && (
          <span className="truncate text-xs text-secondary">{plainText(entry.reply.split("\n", 1)[0])}</span>
        )}
        {entry.unread && <span className="sr-only">{t("Unread")}</span>}
      </span>
    </>
  );
}
