import { Badge } from "@rokartur/ui/badge";
import { Button } from "@rokartur/ui/button";
import { RowLight } from "@rokartur/ui/row-light";
import { useVirtualizer, type Range as VisibleRange } from "@tanstack/react-virtual";
import { useCallback, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { flushSync } from "react-dom";
import { archiveFolder, hexRow, previewSize, type ListedEntry } from "./file-preview-binary";
import { PreviewImage } from "./file-preview-image";
import { useRowCopy, withPinned } from "./file-row-copy";
import { spanText } from "./file-row-text";
import { previewKind } from "./file-preview-kind";
import { Icon } from "./icon";
import type { PreviewStat } from "./file-preview-ipc";
import { useTranslation } from "./internationalization";

export function ArchiveEntryPreview({ name, bytes }: { name: string; bytes: Uint8Array }) {
  const fallback = <EntryTextOrBytes name={name} bytes={bytes} />;
  return previewKind(name) === "image" ? <PreviewImage name={name} bytes={bytes} fallback={fallback} /> : fallback;
}

function EntryTextOrBytes({ name, bytes }: { name: string; bytes: Uint8Array }) {
  const scroll = useRef<HTMLDivElement>(null);
  const count = Math.ceil(bytes.byteLength / 16);
  const pinned = useRowCopy(scroll, {
    count,
    rows: "[data-index]",
    rowOf: (row) => Number(row.dataset.index),
    text: (span) => spanText(span, (row) => hexRow(bytes, row)),
  });
  const rows = useVirtualizer({
    count,
    rangeExtractor: useCallback((range: VisibleRange) => withPinned(range, pinned), [pinned]),
    estimateSize: () => 18,
    getScrollElement: () => scroll.current,
    overscan: 12,
  });
  const [text] = useState(() => {
    if (bytes.length > 4 << 20 || bytes.includes(0)) return undefined;
    try {
      return new TextDecoder("utf-8", { fatal: true }).decode(bytes);
    } catch {
      return undefined;
    }
  });
  return (
    <div
      role="document"
      aria-label={name}
      ref={scroll}
      tabIndex={0}
      className="min-h-0 flex-1 overflow-auto p-3 font-mono text-xs leading-[18px] select-text [--focus-outline-offset:-2px]"
    >
      {text !== undefined ? (
        <pre className="whitespace-pre">{text}</pre>
      ) : (
        <div className="relative min-w-[80ch]" style={{ height: rows.getTotalSize() }}>
          {rows.getVirtualItems().map((row) => (
            <pre className="absolute left-0" style={{ top: row.start }} key={row.key} data-index={row.index}>
              {hexRow(bytes, row.index)}
            </pre>
          ))}
        </div>
      )}
    </div>
  );
}

const localDate = new Intl.DateTimeFormat();
const zipDate = new Intl.DateTimeFormat(undefined, { timeZone: "UTC" });
function modified(value: string | null | undefined) {
  if (!value) return "-";
  const local = value.endsWith("Z");
  const date = new Date(local ? value : value + "Z");
  return Number.isNaN(date.getTime()) ? "-" : (local ? localDate : zipDate).format(date);
}

export function ArchiveRows({
  stat,
  entries,
  open,
  showBytes,
  encrypted,
  volume,
  selected,
  back,
  children,
}: {
  stat: PreviewStat;
  entries: ListedEntry[];
  open: (path: string) => void;
  showBytes: () => void;
  encrypted?: boolean;
  volume?: string;
  selected?: string;
  back: () => void;
  children?: ReactNode;
}) {
  const t = useTranslation();
  const scroller = useRef<HTMLDivElement>(null);
  const parent = useRef<HTMLButtonElement>(null);
  const origin = useRef<HTMLButtonElement>(null);
  const [folder, setFolder] = useState("");
  const [highlighted, setHighlighted] = useState<string>();
  const displayed = useMemo(() => archiveFolder(entries, folder), [entries, folder]);
  const pending = useRef<{ folder: string; row: number; from: EventTarget } | null>(null);
  const rows = useVirtualizer({
    count: displayed.length,
    getScrollElement: () => scroller.current,
    estimateSize: () => 33,
    overscan: 20,
  });
  const enter = (next: string) => {
    flushSync(() => setFolder(next));
    scroller.current?.scrollTo(0, 0);
    if (next) parent.current?.focus({ preventScroll: true });
    else scroller.current?.focus({ preventScroll: true });
  };
  const ascend = () => {
    if (selected === undefined) {
      enter(folder.slice(0, Math.max(0, folder.lastIndexOf("/"))));
      return;
    }
    flushSync(back);
    const target = origin.current?.isConnected ? origin.current : scroller.current;
    target?.focus({ preventScroll: true });
  };
  const current = selected ?? (folder ? folder + "/" : volume || t("Archive contents"));
  const visible = rows.getVirtualItems();
  const focusRow = (row: number) => {
    const target = scroller.current?.querySelector<HTMLButtonElement>(`[aria-rowindex="${row + 2}"] button`);
    if (!target) return false;
    target.focus({ preventScroll: true });
    target.scrollIntoView({ block: "nearest" });
    return true;
  };
  // A virtual row can only receive focus after the scroll has mounted it.
  useLayoutEffect(() => {
    const next = pending.current;
    if (!next) return;
    if (
      folder !== next.folder ||
      selected !== undefined ||
      scroller.current?.closest("[hidden],[inert]") ||
      (document.activeElement !== document.body && document.activeElement !== next.from) ||
      focusRow(next.row)
    )
      pending.current = null;
  }, [visible, folder, selected]);
  const top = visible[0]?.start ?? 0;
  const bottom = rows.getTotalSize() - (visible.at(-1)?.end ?? 0);
  return (
    <div data-file-preview="archive" className="flex min-h-0 flex-1 flex-col">
      <div className="flex h-10 shrink-0 items-center gap-1 border-b border-border-subtle px-1.5 text-xs">
        <Button
          ref={parent}
          size="icon-xs"
          variant="ghost"
          type="button"
          className="shrink-0"
          disabled={!folder && selected === undefined}
          aria-label={selected === undefined ? t("Parent folder") : t("Back to archive")}
          onClick={ascend}
        >
          <Icon name="chevron-left" className="size-3.5" />
        </Button>
        <span className="min-w-0 flex-1 truncate" title={current} dir="auto">
          {current}
        </span>
        <span className="shrink-0 text-secondary">
          {entries.length === 1
            ? t("1 entry")
            : t("{count} entries", { count: entries.length.toLocaleString("en-US") })}{" "}
          · {previewSize(stat.size)}
        </span>
        {encrypted && <span className="sr-only">{t("Password-protected entries")}</span>}
        <Button
          size="icon-xs"
          variant="ghost"
          type="button"
          className="shrink-0"
          title={t("Show bytes")}
          aria-label={t("Show bytes")}
          onClick={showBytes}
        >
          <span aria-hidden className="font-mono">
            01
          </span>
        </Button>
      </div>
      <div className="relative min-h-0 flex-1">
        {/* Keep the scroll track mounted behind the selected entry. A failed
          password, a cancelled read or a long list must all return to the same row. */}
        <div
          ref={scroller}
          tabIndex={-1}
          inert={selected !== undefined}
          className={"absolute inset-0 overflow-auto outline-none" + (selected === undefined ? "" : " invisible")}
          onKeyDown={(event) => {
            if (event.altKey || event.metaKey || event.ctrlKey) return;
            if (event.key === "Backspace" && folder) {
              event.preventDefault();
              ascend();
              return;
            }
            if (!["ArrowUp", "ArrowDown", "Home", "End", "PageUp", "PageDown"].includes(event.key)) return;
            const at = (event.target as Element).closest("tr")?.getAttribute("aria-rowindex");
            if (!at) return;
            event.preventDefault();
            const direction = ["ArrowUp", "End", "PageUp"].includes(event.key) ? -1 : 1;
            const jump = event.key.startsWith("Page")
              ? Math.max(1, Math.floor((event.currentTarget.clientHeight - 32) / 33))
              : 1;
            let row =
              event.key === "Home"
                ? 0
                : event.key === "End"
                  ? displayed.length - 1
                  : Math.max(0, Math.min(displayed.length - 1, Number(at) - 2 + direction * jump));
            while (displayed[row]?.link !== undefined) row += direction;
            pending.current = null;
            if (!displayed[row] || focusRow(row)) return;
            pending.current = { row, folder, from: event.target };
            rows.scrollToIndex(row, { align: "center" });
          }}
          onPointerLeave={() => setHighlighted(undefined)}
          onBlur={(event) => {
            if (!event.currentTarget.contains(event.relatedTarget)) setHighlighted(undefined);
          }}
        >
          <RowLight className="rounded-none" />
          <table
            className="w-full border-separate border-spacing-0 text-xs"
            aria-label={t("Entries of {name}", { name: stat.path })}
            aria-rowcount={displayed.length + 1}
          >
            <thead
              className="sticky top-0 z-10 bg-surface-muted text-secondary"
              onPointerEnter={() => setHighlighted(undefined)}
            >
              <tr>
                <th scope="col" className="py-2 px-3 text-left font-normal">
                  {t("Name")}
                </th>
                <th scope="col" className="w-14 py-2 px-1.5 text-right font-normal">
                  {t("Size")}
                </th>
                <th scope="col" className="w-20 py-2 px-2 text-right font-normal">
                  {t("Modified")}
                </th>
              </tr>
            </thead>
            <tbody>
              {top > 0 && (
                <tr aria-hidden>
                  <td colSpan={3} style={{ height: top }} />
                </tr>
              )}
              {visible.map((row) => {
                const entry = displayed[row.index]!;
                const key = (entry.folder ? "dir:" : "file:") + entry.name;
                return (
                  <tr
                    key={key}
                    aria-rowindex={row.index + 2}
                    data-highlighted={key === highlighted || undefined}
                    onPointerEnter={() => setHighlighted(key)}
                    onFocus={() => setHighlighted(key)}
                  >
                    <td className="max-w-0 overflow-hidden border-b border-border-subtle">
                      {entry.link !== undefined ? (
                        <span className="flex items-center gap-2 px-3 py-2" title={entry.label + " → " + entry.link}>
                          <Icon name="file-text" className="size-4 text-secondary" />
                          <span className="truncate" dir="auto">
                            {entry.label} → {entry.link}
                          </span>
                        </span>
                      ) : (
                        <button
                          type="button"
                          aria-label={t("Open {name}", { name: entry.name })}
                          title={entry.encrypted ? entry.name + " · " + t("Encrypted") : entry.name}
                          className="@container flex w-full scroll-mt-8 items-center gap-2 px-3 py-2 text-left focus-visible:[--focus-outline-offset:-2px]"
                          onClick={(event) => {
                            if (entry.folder) return enter(entry.name);
                            origin.current = event.currentTarget;
                            flushSync(() => open(entry.name));
                            parent.current?.focus({ preventScroll: true });
                          }}
                        >
                          <Icon
                            name={entry.folder ? "folder" : entry.encrypted ? "lock" : "file-text"}
                            className="size-4 shrink-0 text-secondary"
                          />
                          <span className="truncate" dir="auto">
                            {entry.label}
                          </span>
                          {entry.encrypted && (
                            <Badge size="sm" className="hidden shrink-0 @[10rem]:inline-flex">
                              {t("Encrypted")}
                            </Badge>
                          )}
                        </button>
                      )}
                    </td>
                    <td className="border-b border-border-subtle px-1.5 py-2 text-right whitespace-nowrap text-secondary tabular-nums">
                      {previewSize(entry.size)}
                    </td>
                    <td className="border-b border-border-subtle px-2 py-2 text-right whitespace-nowrap text-secondary">
                      {modified(entry.modified)}
                    </td>
                  </tr>
                );
              })}
              {bottom > 0 && (
                <tr aria-hidden>
                  <td colSpan={3} style={{ height: bottom }} />
                </tr>
              )}
            </tbody>
          </table>
          {!displayed.length && <p className="p-6 text-xs text-secondary">{t("This folder is empty.")}</p>}
        </div>
        {selected !== undefined && <div className="absolute inset-0 flex min-h-0 flex-col">{children}</div>}
      </div>
    </div>
  );
}
