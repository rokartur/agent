// The large text and table previews (T3's LargeTextViewer and VirtualTablePreview): the file streams into a worker
// in 16 MiB slices. Rows use a scaled native track and columns use TanStack Virtual. Find runs in the worker.
import { useVirtualizer } from "@tanstack/react-virtual";
import { useCallback, useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent, type RefObject } from "react";
import { FindBar } from "./find-bar";
import { useRetry } from "./file-listing";
import { previewSize } from "./file-preview-binary";
import { rangesIn, paintMatches, clearMatches, stepMatch } from "./file-preview-find";
import { previewRead, READ_LIMIT } from "./file-preview-ipc";
import { centeredTop, previewRows } from "./file-preview-scroll";
import { useRowCopy } from "./file-row-copy";
import type { RowSpan } from "./file-row-text";
import { PAGE_ROWS, type TextRequest, type TextResult } from "./file-preview-text-protocol";
import { useTranslation } from "./internationalization";
import { PanelFailure } from "./panel-loading";

const ROW_PX = 29;
const gutterWidth = (count: number) => Math.max(56, 16 + 8 * String(count).length);
const countOf = (count: number, kind: string) => count.toLocaleString("en-US") + " " + kind + (count === 1 ? "" : "s");

function PreviewStatus({ count, columns, size }: { count: number; columns?: number; size: number }) {
  return (
    <div
      role="status"
      className="flex min-h-10 shrink-0 flex-wrap items-center border-b border-border-subtle px-3 py-2 text-xs text-secondary tabular-nums"
    >
      {columns === undefined ? countOf(count, "line") : countOf(count, "row") + " · " + countOf(columns, "column")} ·{" "}
      {previewSize(size)}
    </div>
  );
}

type Meta = { count: number; columns: number; truncated: boolean };

type Source = {
  meta: Meta | null;
  /** Bytes loaded so far, while loading. */
  loaded: number;
  error: string;
  row: (index: number) => string[] | undefined;
  find: (query: string) => Promise<[number, number][]>;
  copy: (span: RowSpan) => Promise<string>;
};

/** Streams `path` into a worker and answers rows by index; a row not yet fetched is undefined and fetched. */
export function useTextSource(
  session: string,
  path: string,
  size: number,
  mode: "lines" | "table",
  delimiter: "," | "\t" | null,
  revision: number,
  suppliedText?: string,
): Source {
  const worker = useRef<Worker | null>(null);
  const pages = useRef(new Map<number, string[][]>());
  const asked = useRef(new Set<number>());
  const waiting = useRef(new Map<number, (matches: [number, number][]) => void>());
  const copying = useRef<((text: string) => void) | null>(null);
  const [meta, setMeta] = useState<Meta | null>(null);
  const [loaded, setLoaded] = useState(0);
  const [error, setError] = useState("");
  const retry = useRetry(!!error);
  const [, setTick] = useState(0);
  useEffect(() => {
    const next = new Worker(new URL("./file-preview-text.worker.ts", import.meta.url), { type: "module" });
    worker.current = next;
    pages.current = new Map();
    asked.current = new Set();
    setMeta(null);
    setLoaded(0);
    setError("");
    let cancelled = false;
    next.onmessage = (event: MessageEvent<TextResult>) => {
      const result = event.data;
      if (result.type === "meta") setMeta(result);
      else if (result.type === "page") {
        pages.current.set(result.index, result.rows);
        // Keep the header and a short scroll history. The worker can serve
        // evicted pages from the indexed source without another disk read.
        if (pages.current.size > 12) {
          for (const index of pages.current.keys()) {
            if (index === 0) continue;
            pages.current.delete(index);
            asked.current.delete(index);
            break;
          }
        }
        setTick((n) => n + 1);
      } else if (result.type === "found") {
        waiting.current.get(result.id)?.(result.matches);
        waiting.current.delete(result.id);
      } else if (result.type === "copy") copying.current?.(result.text);
      else setError(result.message);
    };
    const send = (request: TextRequest, transfer: Transferable[] = []) => next.postMessage(request, transfer);
    send({ type: "open", mode, delimiter });
    void (async () => {
      try {
        if (suppliedText !== undefined) {
          // A remote source is already bounded by the authenticated session.
          // It must never fall back to reading the same path on this computer.
          const bytes = new TextEncoder().encode(suppliedText);
          send({ type: "chunk", bytes }, [bytes.buffer]);
          send({ type: "end" });
          return;
        }
        for (let at = 0; at < size && !cancelled;) {
          const bytes = await previewRead(session, path, at, Math.min(READ_LIMIT, size - at));
          if (cancelled || bytes.length === 0) break;
          // Transferring the buffer empties `bytes`: take its length first.
          at += bytes.length;
          send({ type: "chunk", bytes }, [bytes.buffer]);
          setLoaded(at);
        }
        if (!cancelled) send({ type: "end" });
      } catch (failure) {
        if (!cancelled) setError(String(failure));
      }
    })();
    return () => {
      cancelled = true;
      next.terminate();
      worker.current = null;
    };
  }, [session, path, size, mode, delimiter, revision, suppliedText, retry]);
  const row = useCallback((index: number) => {
    const page = Math.floor(index / PAGE_ROWS);
    const rows = pages.current.get(page);
    if (rows) return rows[index - page * PAGE_ROWS];
    if (!asked.current.has(page)) {
      asked.current.add(page);
      worker.current?.postMessage({ type: "page", index: page } satisfies TextRequest);
    }
    return undefined;
  }, []);
  const nextId = useRef(0);
  const find = useCallback(
    (query: string) =>
      new Promise<[number, number][]>((resolve) => {
        const id = ++nextId.current;
        waiting.current.set(id, resolve);
        worker.current?.postMessage({ type: "find", id, query } satisfies TextRequest);
      }),
    [],
  );
  const copy = useCallback(
    (span: RowSpan) =>
      new Promise<string>((resolve) => {
        copying.current = resolve;
        worker.current?.postMessage({ type: "copy", span } satisfies TextRequest);
      }),
    [],
  );
  return { meta, loaded, error, row, find, copy };
}

/** The explorer row or Find field has unmounted. Keep keyboard navigation in the preview
 * unless the user has focused something else while the file was loading. */
export function usePreviewFocus(surface: RefObject<HTMLElement | null>, ready: boolean, finding: boolean) {
  useLayoutEffect(() => {
    if (ready && !finding && document.activeElement === document.body) surface.current?.focus({ preventScroll: true });
  }, [surface, ready, finding]);
}

/** mod+f inside a preview opens its find field (T3's `preview.find`). */
export function findKeyHandler(onOpen: () => void) {
  return (event: KeyboardEvent) => {
    if ((event.metaKey || event.ctrlKey) && !event.altKey && !event.shiftKey && event.key.toLowerCase() === "f") {
      event.preventDefault();
      event.stopPropagation();
      onOpen();
    }
  };
}

/** Find over a worker-backed source: matches as `[row, column]`, the active one scrolled to and painted. */
function useWorkerFind(source: Source, reveal: (row: number, column: number) => void) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [matches, setMatches] = useState<[number, number][]>([]);
  const [active, setActive] = useState<number | null>(null);
  const field = useRef<HTMLInputElement>(null);
  useEffect(() => {
    let current = true;
    if (!query.trim() || !source.meta) {
      setMatches([]);
      setActive(null);
      return;
    }
    void source.find(query).then((found) => {
      if (!current) return;
      setMatches(found);
      setActive(found.length ? 0 : null);
      if (found[0]) reveal(found[0][0], found[0][1]);
    });
    return () => {
      current = false;
    };
    // `reveal` is stable for the viewer's lifetime.
    // oxlint-disable-next-line react-hooks/exhaustive-deps
  }, [query, source.meta, source.find]);
  const step = (by: number) => {
    const next = stepMatch(active, by > 0 ? 1 : -1, matches.length);
    setActive(next);
    const match = next === null ? undefined : matches[next];
    if (match) reveal(match[0], match[1]);
  };
  const show = () => {
    setOpen(true);
    requestAnimationFrame(() => field.current?.select());
  };
  const close = () => {
    setOpen(false);
    setQuery("");
    clearMatches();
  };
  return { open, query, setQuery, matches, active, step, show, close, field };
}

function Progress({ loaded, size }: { loaded: number; size: number }) {
  const t = useTranslation();
  return (
    <p role="status" className="flex h-full items-center justify-center p-4 text-xs text-muted">
      {t("Loading {percent}%…", { percent: Math.round((loaded / Math.max(size, 1)) * 100) })}
    </p>
  );
}

const rowNumber = (row: HTMLElement) => Number(row.dataset.row);

function usePreviewRows(
  scroller: RefObject<HTMLDivElement | null>,
  count: number,
  row: number,
  pinned: number[],
  header = 0,
) {
  const [viewport, setViewport] = useState({ top: 0, height: 0, width: 0 });
  useLayoutEffect(() => {
    const node = scroller.current;
    if (!node) return;
    const measure = () => {
      const top = node.scrollTop;
      const height = Math.max(0, node.clientHeight - header);
      const width = node.clientWidth;
      setViewport((old) =>
        old.top === top && old.height === height && old.width === width ? old : { top, height, width },
      );
    };
    const resize = new ResizeObserver(measure);
    resize.observe(node);
    node.addEventListener("scroll", measure, { passive: true });
    measure();
    return () => {
      resize.disconnect();
      node.removeEventListener("scroll", measure);
    };
  }, [count, header, scroller]);
  const reveal = useCallback(
    (index: number) => {
      const node = scroller.current;
      if (!node) return;
      const height = Math.max(0, node.clientHeight - header);
      node.scrollTop = centeredTop(count, row, index, height);
      setViewport({ top: node.scrollTop, height, width: node.clientWidth });
    },
    [count, row, header, scroller],
  );
  return { ...previewRows(count, row, viewport.top, viewport.height, pinned), reveal, width: viewport.width };
}

/** A plain text file too large for the editor, one virtual row per line with its number. */
export function LargeTextViewer({
  session,
  path,
  size,
  revision,
  line,
  suppliedText,
}: {
  session: string;
  path: string;
  size: number;
  revision: number;
  line?: number;
  suppliedText?: string;
}) {
  const t = useTranslation();
  const source = useTextSource(session, path, size, "lines", null, revision, suppliedText);
  const scroller = useRef<HTMLDivElement>(null);
  const count = source.meta?.count ?? 0;
  const pinned = useRowCopy(scroller, { count, rows: "[data-row]", rowOf: rowNumber, text: source.copy });
  const { size: trackSize, items, reveal } = usePreviewRows(scroller, count, ROW_PX, pinned);
  const find = useWorkerFind(source, reveal);
  usePreviewFocus(scroller, !!source.meta, find.open);
  useEffect(() => {
    if (line && count) reveal(Math.min(line, count) - 1);
  }, [line, count, reveal]);
  // Paint the matches in the mounted rows after every render that may have moved them.
  useLayoutEffect(() => {
    if (!find.open || !scroller.current) return;
    const activeMatch = find.active === null ? undefined : find.matches[find.active];
    const ranges = rangesIn(scroller.current, find.query);
    let activeIndex: number | null = null;
    if (activeMatch) {
      // The active row's first painted range at the match's occurrence within the row.
      const before = find.matches.slice(0, find.active!).filter(([row]) => row === activeMatch[0]).length;
      const rowElement = scroller.current.querySelector(`[data-row="${activeMatch[0]}"]`);
      if (rowElement) {
        const inRow = ranges.filter((range) => rowElement.contains(range.startContainer));
        const target = inRow[before];
        if (target) activeIndex = ranges.indexOf(target);
      }
    }
    // The row index already centered the match. On a scaled track, centering
    // the DOM range on each repaint amplifies rounding errors until it leaves the viewport.
    paintMatches(ranges, activeIndex, { reveal: false });
  });
  if (source.error) return <PanelFailure>{source.error}</PanelFailure>;
  if (!source.meta) return <Progress loaded={source.loaded} size={size} />;
  return (
    <div
      data-file-preview="large-text"
      className="relative flex min-h-0 flex-1 flex-col"
      onKeyDown={findKeyHandler(find.show)}
    >
      <PreviewStatus count={count} size={size} />
      {source.meta.truncated && (
        <p
          role="note"
          className="flex-none border-b border-border-subtle bg-surface-muted px-3 py-1.5 text-xs text-secondary"
        >
          {t("Showing the first {count} lines. Open the file in an editor for the rest.", {
            count: count.toLocaleString("en-US"),
          })}
        </p>
      )}
      {find.open && (
        <div className="relative h-0 flex-none">
          <FindBar
            label={t("Find in file")}
            inputRef={find.field}
            query={find.query}
            matches={{ active: (find.active ?? -1) + 1, total: find.matches.length }}
            onQuery={find.setQuery}
            onStep={find.step}
            onClose={find.close}
          />
        </div>
      )}
      <div
        ref={scroller}
        tabIndex={0}
        role="document"
        aria-label={t("{path}, {count} lines", { path, count: source.meta.count.toLocaleString("en-US") })}
        className="min-h-0 flex-1 overflow-auto font-mono text-xs [--focus-outline-offset:-2px]"
      >
        <div className="relative w-max min-w-full" style={{ height: trackSize }}>
          {items.map((item) => {
            const text = source.row(item.index)?.[0];
            return (
              <div
                key={item.index}
                data-index={item.index}
                data-row={item.index}
                data-preview-reveal={line && Math.min(count, line) === item.index + 1 ? "true" : undefined}
                className="absolute left-0 flex w-max min-w-full whitespace-pre data-[preview-reveal=true]:bg-accent-subtle"
                style={{ top: item.start, height: ROW_PX }}
              >
                <span
                  data-find-skip
                  aria-hidden
                  className="sticky left-0 shrink-0 border-r border-border bg-background px-2 py-1.5 text-right text-secondary tabular-nums select-none"
                  style={{ width: gutterWidth(count) }}
                >
                  {item.index + 1}
                </span>
                <span data-row-text className="px-3 py-1">
                  {text ?? ""}
                </span>
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );
}

/** Spreadsheet-like letters for a column index: A…Z, AA… */
function columnName(index: number) {
  let name = "";
  for (let n = index + 1; n > 0; n = Math.floor((n - 1) / 26)) name = String.fromCharCode(65 + ((n - 1) % 26)) + name;
  return name;
}

/** A CSV or TSV file as a table whose first row is its header, virtualized on rows and columns. */
export function TableViewer({
  session,
  path,
  size,
  delimiter,
  revision,
}: {
  session: string;
  path: string;
  size: number;
  delimiter: "," | "\t";
  revision: number;
}) {
  const t = useTranslation();
  const source = useTextSource(session, path, size, "table", delimiter, revision);
  const scroller = useRef<HTMLDivElement>(null);
  const bodyCount = Math.max(0, (source.meta?.count ?? 0) - 1);
  const columns = source.meta?.count ? source.meta.columns : 0;
  const pinned = useRowCopy(scroller, {
    count: source.meta?.count ?? 0,
    rows: "[data-row]",
    rowOf: rowNumber,
    whole: true,
    text: source.copy,
  });
  const rows = usePreviewRows(scroller, bodyCount, ROW_PX, pinned, ROW_PX);
  const gutter = gutterWidth(source.meta?.count ?? 0);
  const available = rows.width - gutter;
  const fallback = Math.max(128, Math.min(320, available / Math.max(1, Math.min(columns, 6))));
  // Wait for the worker before requesting the header. An early request would
  // permanently cache an empty first page.
  const header = source.meta ? source.row(0) : undefined;
  const sample = useRef<HTMLTableElement>(null);
  const [widths, setWidths] = useState<number[]>([]);
  useLayoutEffect(() => {
    const table = sample.current;
    if (!table || !available) return;
    const values = [...table.querySelectorAll("th")].map((cell) => cell.getBoundingClientRect().width);
    if (values.length) setWidths(values);
  }, [available, header, columns]);
  const cols = useVirtualizer({
    horizontal: true,
    count: columns,
    getScrollElement: () => scroller.current,
    estimateSize: (index) => widths[index] ?? fallback,
    scrollPaddingStart: gutter,
    overscan: 4,
  });
  useLayoutEffect(() => {
    cols.measure();
  }, [cols, widths, fallback]);
  const find = useWorkerFind(source, (row, column) => {
    if (row > 0) rows.reveal(row - 1);
    cols.scrollToIndex(column, { align: "center" });
  });
  usePreviewFocus(scroller, !!source.meta, find.open);
  const activeMatch = find.active === null ? undefined : find.matches[find.active];
  const matchedCells = new Set(find.open ? find.matches.map(([row, column]) => `${row}:${column}`) : []);
  if (source.error) return <PanelFailure>{source.error}</PanelFailure>;
  if (!source.meta) return <Progress loaded={source.loaded} size={size} />;
  const cell = (row: number, column: number, start: number, text: string | undefined, head = false) => {
    const key = `${row}:${column}`;
    const active = activeMatch && activeMatch[0] === row && activeMatch[1] === column;
    return (
      <div
        role={head ? "columnheader" : "gridcell"}
        aria-colindex={column + 1}
        data-match={matchedCells.has(key) ? (active ? "active" : "match") : undefined}
        title={text}
        className="truncate border-r border-b border-border-subtle px-3 py-1.5 tabular-nums data-[match=active]:bg-warning/40 data-[match=match]:bg-warning/15"
        style={{
          position: "absolute",
          left: 0,
          transform: `translateX(${start}px)`,
          width: widths[column] ?? fallback,
          height: ROW_PX,
        }}
      >
        {text ?? ""}
      </div>
    );
  };
  return (
    <div
      data-file-preview="table"
      className="relative flex min-h-0 flex-1 flex-col"
      onKeyDown={findKeyHandler(find.show)}
    >
      <PreviewStatus count={bodyCount} columns={columns} size={size} />
      {header && columns <= 30 && available > 0 && (
        <div className="pointer-events-none invisible absolute inset-0 overflow-hidden" aria-hidden>
          <table
            ref={sample}
            className="border-separate border-spacing-0 text-xs"
            style={{ width: Math.max(available, 128 * columns) }}
          >
            <thead>
              <tr>
                {Array.from({ length: columns }, (_, index) => (
                  <th key={index} className="min-w-32 max-w-80 px-3 text-left font-medium whitespace-nowrap">
                    {header[index]?.slice(0, 128) ?? columnName(index)}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {Array.from({ length: Math.min(bodyCount, 19) }, (_, index) => (
                <tr key={index}>
                  {source.row(index + 1)?.map((value, column) => (
                    <td key={column} className="max-w-80 px-3 whitespace-pre-wrap break-words tabular-nums">
                      {value.slice(0, 128)}
                    </td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
      {source.meta.truncated && (
        <p
          role="note"
          className="flex-none border-b border-border-subtle bg-surface-muted px-3 py-1.5 text-xs text-secondary"
        >
          {t("The table is larger than the preview shows. Switch to the source to see all of it.")}
        </p>
      )}
      {find.open && (
        <div className="relative h-0 flex-none">
          <FindBar
            label={t("Find in table")}
            inputRef={find.field}
            query={find.query}
            matches={{ active: (find.active ?? -1) + 1, total: find.matches.length }}
            onQuery={find.setQuery}
            onStep={find.step}
            onClose={find.close}
          />
        </div>
      )}
      <div
        ref={scroller}
        tabIndex={0}
        role="grid"
        data-select-scope=""
        aria-label={path}
        aria-rowcount={source.meta.count}
        aria-colcount={columns}
        className="min-h-0 flex-1 overflow-auto text-xs [--focus-outline-offset:-2px]"
      >
        <div
          className="relative min-w-full"
          style={{ height: rows.size + ROW_PX, width: gutter + cols.getTotalSize() }}
        >
          <div
            role="row"
            aria-rowindex={1}
            data-row={0}
            className="sticky top-0 z-10 flex bg-[color-mix(in_srgb,var(--foreground)_4%,var(--background))] font-medium"
            style={{ height: ROW_PX }}
          >
            <div
              aria-hidden
              className="sticky left-0 z-10 shrink-0 border-r border-b border-border bg-background"
              style={{ width: gutter }}
            />
            <div className="relative" style={{ height: ROW_PX }}>
              {cols.getVirtualItems().map((item) => (
                <div key={item.key} className="contents">
                  {cell(0, item.index, item.start, header?.[item.index] ?? columnName(item.index), true)}
                </div>
              ))}
            </div>
          </div>
          {rows.items.map((item) => {
            const data = source.row(item.index + 1);
            return (
              <div
                key={item.index}
                role="row"
                aria-rowindex={item.index + 2}
                data-index={item.index}
                data-row={item.index + 1}
                data-striped={item.index % 2 === 1 ? "true" : undefined}
                className="absolute left-0 flex data-[striped=true]:bg-surface-muted/30"
                style={{ top: item.start + ROW_PX, height: ROW_PX }}
              >
                <div
                  role="rowheader"
                  data-find-skip
                  className="sticky left-0 z-[1] shrink-0 border-r border-b border-border-subtle bg-background px-2 py-1.5 text-right text-secondary tabular-nums select-none"
                  style={{ width: gutter }}
                >
                  {item.index + 1}
                </div>
                <div className="relative" style={{ width: cols.getTotalSize(), height: ROW_PX }}>
                  {cols.getVirtualItems().map((column) => (
                    <div key={column.key} className="contents">
                      {cell(item.index + 1, column.index, column.start, data?.[column.index])}
                    </div>
                  ))}
                </div>
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );
}
