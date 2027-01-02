// The stash on the composer: its badge, and the drawer the badge opens, after T3 Code's `ComposerStashBadge.tsx` and
// `ComposerStashMenu.tsx` at 3f4e5a2. The drawer leaves the focus in the message field and takes the keys that steer
// it: the arrows, Enter to take a draft out, mod+Backspace to delete one, Escape to close.
import { RowLight } from "@rokartur/ui/row-light";
import { Popover, PopoverContent } from "@rokartur/ui/popover";
import { Button, KbdGroup } from "@rokartur/ui/prompt-input";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { isWatched, useComing } from "./coming";
import { stashAge, stashBadgeLabel, stashPreview, type StashEntry } from "./composer-stash";
import { Icon } from "./icon";
import { useTranslation, type Translate } from "./internationalization";
import { play } from "./motion";
import { Rolled } from "./rolled";
import { Sentence } from "./sentence";

const BADGE = "[data-prompt-stash-badge]";
const DRAWER = "[data-composer-stash-drawer]";

// A row of T3 Code's `ComposerBanner`: a column for the icon (24 px, 28 px in a narrow view), the text, the actions.
const ROW =
  "grid min-h-6 w-full min-w-0 grid-cols-[24px_minmax(0,1fr)_auto] items-center gap-x-1 text-start text-xs/4 max-sm:min-h-7 max-sm:grid-cols-[28px_minmax(0,1fr)_auto]";
const ROW_ICON = "flex min-w-0 items-center justify-center text-muted";
const ROW_ACTIONS = "flex items-center justify-end gap-1";

/** The tab on the composer's top edge that says how many drafts are set aside, and opens them. */
export function StashBadge({ count, open, onToggle }: { count: number; open: boolean; onToggle: () => void }) {
  const t = useTranslation();
  const tab = useRef<HTMLDivElement>(null);
  const row = useRef<HTMLButtonElement>(null);
  const number = useRef<HTMLSpanElement>(null);
  const was = useRef(0);
  useComing(tab, { from: { y: 8 }, to: { y: 8 } });
  // T3's `stash-pulse`: the tab is lit for a while after each draft that is set aside.
  useLayoutEffect(() => {
    const added = count > was.current;
    was.current = count;
    if (!added || !isWatched(tab.current!)) return;
    const light = (part: HTMLElement, color: string) =>
      play(part, [{ color }, { color, offset: 0.857 }, {}], { duration: 1400, ease: "linear" });
    light(row.current!, "var(--foreground)");
    light(number.current!, "var(--accent-ink)");
  }, [count]);
  return (
    <div ref={tab} className="composer-stash-badge">
      <button
        ref={row}
        type="button"
        data-prompt-stash-badge=""
        aria-label={stashBadgeLabel(count, t)}
        aria-expanded={open}
        className={`${ROW} press cursor-pointer rounded-control text-muted hover:bg-hover hover:text-foreground aria-expanded:text-foreground`}
        // The message field keeps the focus: the drawer is steered from it.
        onPointerDown={(event) => event.preventDefault()}
        onClick={onToggle}
      >
        <span aria-hidden="true" className={ROW_ICON}>
          <Icon name="bookmark" className="size-3" />
        </span>
        <span className="min-w-0">{t("Stash")}</span>
        <span className={ROW_ACTIONS}>
          <span ref={number} className="inline-flex min-w-6 justify-center font-medium text-muted tabular-nums">
            <Rolled value={count} />
          </span>
        </span>
      </button>
    </div>
  );
}

type ListProps = {
  entries: readonly StashEntry[];
  /** The entry the keys act on. */
  highlighted: string | null;
  /** The session the drawer is open in: a draft from another one says so. */
  session: string;
  /** Whether the window no longer holds the files of an entry: they were stashed before a restart. */
  lost: (entry: StashEntry) => boolean;
  /** The key that stashes, for the hint of an empty stash. */
  shortcut?: string;
  now: number;
  onHighlight: (id: string) => void;
  onRestore: (entry: StashEntry) => void;
  onDelete: (entry: StashEntry) => void;
  onClose: () => void;
};

const files = (count: number, t: Translate) => (count === 1 ? t("1 attachment") : t("{count} attachments", { count }));

/** What the drawer shows; apart from the popover so it can be drawn without a page. */
export function StashList({
  entries,
  highlighted,
  session,
  lost,
  shortcut,
  now,
  onHighlight,
  onRestore,
  onDelete,
  onClose,
}: ListProps) {
  const t = useTranslation();
  const keepFocus = (event: React.PointerEvent) => event.preventDefault();
  return (
    <>
      <button
        type="button"
        aria-label={t("Close stash")}
        aria-expanded="true"
        className={`${ROW} press shrink-0 cursor-pointer rounded-control hover:bg-hover`}
        onPointerDown={keepFocus}
        onClick={onClose}
      >
        <span aria-hidden="true" className={ROW_ICON}>
          <Icon name="bookmark" className="size-3" />
        </span>
        <span className="min-w-0 text-muted">{t("Stash")}</span>
        <span className={ROW_ACTIONS}>
          <span className="inline-flex min-w-6 justify-center font-medium text-muted tabular-nums">
            {entries.length}
          </span>
          <span aria-hidden="true" className="flex size-6 items-center justify-center text-muted">
            <Icon name="chevron-down" className="size-3.5" />
          </span>
        </span>
      </button>
      <ul
        aria-label={t("Stashed prompts")}
        className="relative grid min-h-0 flex-auto gap-px overflow-y-auto overscroll-contain"
        style={{ maxHeight: "min(24rem, 40dvh)" }}
      >
        <RowLight className="rounded-control" />
        {entries.length === 0 ? (
          <li className={ROW}>
            <span aria-hidden="true" className={ROW_ICON} />
            <span className="min-w-0 pe-1.5 text-muted">
              {t("Nothing stashed yet.")}
              {shortcut ? (
                <>
                  {" "}
                  <Sentence text={t("Press {value} with a prompt in the composer to stash it.")}>
                    <KbdGroup keys={shortcut} />
                  </Sentence>
                </>
              ) : null}
            </span>
          </li>
        ) : (
          entries.map((entry) => {
            const snippet = stashPreview(entry);
            const active = entry.id === highlighted;
            return (
              <li
                key={entry.id}
                data-stash-entry={entry.id}
                data-highlighted={active ? "" : undefined}
                className={`composer-stash-row relative rounded-control ${ROW}`}
                onMouseMove={() => {
                  if (!active) onHighlight(entry.id);
                }}
                onFocus={() => onHighlight(entry.id)}
              >
                <span aria-hidden="true" className={ROW_ICON}>
                  <Icon name="file-text" className="size-3" />
                </span>
                <span className="flex min-w-0 items-center gap-1">
                  <button
                    type="button"
                    data-stash-restore={entry.id}
                    dir="auto"
                    aria-label={t("Restore stashed prompt: {prompt}", { prompt: snippet })}
                    className="min-w-0 flex-1 cursor-pointer truncate text-start text-foreground/80 outline-none before:absolute before:inset-0 before:rounded-control focus-visible:before:ring-2 focus-visible:before:ring-ring focus-visible:before:ring-inset"
                    onPointerDown={keepFocus}
                    onClick={() => onRestore(entry)}
                  >
                    {snippet}
                  </button>
                </span>
                <span className={ROW_ACTIONS}>
                  {entry.files.length > 0 &&
                    (lost(entry) ? (
                      <span className="relative shrink-0 text-warning">
                        {t("{files} unavailable", { files: files(entry.files.length, t) })}
                      </span>
                    ) : (
                      <span
                        className="relative flex shrink-0 items-center gap-1 text-muted"
                        title={files(entry.files.length, t)}
                      >
                        <Icon name="paperclip" className="size-3" />
                        {entry.files.length}
                      </span>
                    ))}
                  {entry.session !== session && (
                    <span className="relative shrink-0 text-muted">{t("Another thread")}</span>
                  )}
                  <time
                    dateTime={new Date(entry.at).toISOString()}
                    className="relative shrink-0 text-muted tabular-nums max-sm:hidden"
                  >
                    {stashAge(entry.at, now, t)}
                  </time>
                  <Button
                    size="icon-xs"
                    variant="ghost"
                    aria-label={t("Delete stashed prompt")}
                    title={t("Delete stashed prompt")}
                    className="relative z-10"
                    onPointerDown={keepFocus}
                    onClick={() => onDelete(entry)}
                  >
                    <Icon name="close" className="size-3.5" />
                  </Button>
                </span>
              </li>
            );
          })
        )}
      </ul>
    </>
  );
}

type DrawerProps = Omit<ListProps, "highlighted" | "onHighlight" | "now"> & {
  /** The composer's form: the drawer sits on its top edge, 22 px in from each side. */
  anchor: HTMLElement;
  /** The composer: keys pressed in it, in the drawer or nowhere steer the drawer. */
  scope: HTMLElement;
};

export function StashDrawer({ anchor, scope, entries, onRestore, onDelete, onClose, ...list }: DrawerProps) {
  const t = useTranslation();
  const [highlighted, highlight] = useState<string | null>(entries[0]?.id ?? null);
  const active = entries.find((entry) => entry.id === highlighted) ?? entries[0] ?? null;
  const [now] = useState(() => Date.now());
  // The listeners below subscribe once and read what the drawer holds when a key arrives.
  const latest = useRef({ entries, active, onRestore, onDelete, onClose });
  latest.current = { entries, active, onRestore, onDelete, onClose };

  useEffect(() => {
    const view = anchor.ownerDocument.defaultView;
    if (!view) return;
    const drawerOf = (target: Element) => target.closest(DRAWER);
    const onKey = (event: KeyboardEvent) => {
      if (event.isComposing || event.keyCode === 229) return;
      const target = event.target instanceof Element ? event.target : null;
      if (!target) return;
      const drawer = drawerOf(target);
      const nowhere = target === view.document.body;
      if (!nowhere && !drawer && !scope.contains(target)) return;
      const { entries, active, onRestore, onDelete, onClose } = latest.current;
      const take = () => {
        event.preventDefault();
        event.stopPropagation();
      };
      if (event.key === "Escape") {
        take();
        onClose();
        return;
      }
      // The other keys are the drawer's only from the message field, the badge, the drawer itself, or no field at all:
      // a key in another control of the composer is that control's.
      if (!nowhere && !drawer && !target.closest(BADGE) && !target.matches("textarea[name=message]")) return;
      const modified = event.shiftKey || event.altKey || event.metaKey || event.ctrlKey;
      if (event.key === "ArrowDown" || event.key === "ArrowUp") {
        if (modified || entries.length === 0) return;
        take();
        const at = entries.findIndex((entry) => entry.id === active?.id);
        const step = event.key === "ArrowDown" ? 1 : -1;
        const next = entries[((at < 0 ? (step === 1 ? -1 : 0) : at) + step + entries.length) % entries.length];
        if (!next) return;
        highlight(next.id);
        const row = view.document.querySelector(`${DRAWER} [data-stash-restore="${CSS.escape(next.id)}"]`);
        if (row instanceof HTMLElement) {
          row.scrollIntoView({ block: "nearest" });
          if (drawer) row.focus({ preventScroll: true });
        }
        return;
      }
      if (event.key === "Enter") {
        // Enter on Delete or Close presses that button.
        if (modified || (drawer && target.closest("button:not([data-stash-restore])"))) return;
        if (!active) return;
        take();
        if (!event.repeat) onRestore(active);
        return;
      }
      if (event.key === "Backspace" && (event.metaKey || event.ctrlKey) && !event.shiftKey && !event.altKey) {
        if (!active) return;
        take();
        if (!event.repeat) onDelete(active);
      }
    };
    const onPointer = (event: PointerEvent) => {
      const target = event.target instanceof Element ? event.target : null;
      if (target && (drawerOf(target) || target.closest(BADGE))) return;
      latest.current.onClose();
    };
    // Capture on the window: the open drawer has these keys before the composer's own handlers and the window's.
    view.addEventListener("keydown", onKey, true);
    view.document.addEventListener("pointerdown", onPointer, true);
    return () => {
      view.removeEventListener("keydown", onKey, true);
      view.document.removeEventListener("pointerdown", onPointer, true);
    };
  }, [anchor, scope]);

  return (
    <Popover
      open
      modal={false}
      onOpenChange={(next) => {
        if (!next) onClose();
      }}
    >
      <PopoverContent
        anchor={anchor}
        side="top"
        align="center"
        sideOffset={0}
        container={anchor.ownerDocument.body}
        initialFocus="none"
        finalFocus="none"
        aria-label={t("Stash")}
        data-composer-stash-drawer=""
        className="flex min-w-0 flex-col"
        // The SDK exposes --available-height only on the positioned element.
        style={{ maxHeight: "var(--available-height, 60vh)" }}
      >
        <StashList
          {...list}
          entries={entries}
          highlighted={active?.id ?? null}
          now={now}
          onHighlight={highlight}
          onRestore={onRestore}
          onDelete={onDelete}
          onClose={onClose}
        />
      </PopoverContent>
    </Popover>
  );
}
