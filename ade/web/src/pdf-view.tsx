import { Button } from "@rokartur/ui/button";
import { useVirtualizer, type Range as VisibleRange } from "@tanstack/react-virtual";
import { PasswordResponses, type PDFDocumentProxy } from "pdfjs-dist/legacy/build/pdf.mjs";
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { SaveFile } from "./file-download";
import { Unlock, type Password } from "./file-password";
import { stepMatch } from "./file-preview-find";
import { findKeyHandler, usePreviewFocus } from "./file-preview-text";
import { useRowCopy, withPinned } from "./file-row-copy";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { titledKey } from "./key-title";
import {
  changeZoom,
  MAX_ZOOM,
  MIN_ZOOM,
  pageWidth,
  pdfSelection,
  PDF_GAP,
  PDF_MAX_PAGES,
  PDF_SEARCH_LIMIT,
  pdfText,
  searchablePages,
} from "./pdf-model";
import { openPdf } from "./pdf-open";
import { PdfPage } from "./pdf-page";

type Ready = { pdf: PDFDocumentProxy; width: number; ratio: number };
type Status = { error: string } | { locked: Password } | { ready: Ready } | null;

export default function PdfView({ session, path, bytes }: { session: string; path: string; bytes: Uint8Array }) {
  const t = useTranslation();
  const [status, setStatus] = useState<Status>(null);
  useEffect(() => {
    let source: ReturnType<typeof openPdf> | undefined;
    let active = true;
    setStatus(null);
    const load = async () => {
      source = openPdf(bytes);
      source.task.onPassword = (reply: (value: string) => void, reason: number) => {
        if (!active) return;
        setStatus({
          locked: {
            incorrect: reason === PasswordResponses.INCORRECT_PASSWORD,
            send(value) {
              if (!active) return;
              setStatus(null);
              reply(value);
            },
          },
        });
      };
      const pdf = await source.ready;
      if (!active) return;
      if (pdf.numPages > PDF_MAX_PAGES) {
        setStatus({ error: "This PDF exceeds the preview limit of 2,000 pages. Open it in another app." });
        source.close();
        source = undefined;
        return;
      }
      const page = await pdf.getPage(1);
      const { width, height } = page.getViewport({ scale: 1 });
      if (!(width > 0 && height > 0) || !Number.isFinite(width * height)) throw new Error("Invalid page");
      if (active) setStatus({ ready: { pdf, width, ratio: height / width } });
    };
    void load().catch(() => {
      if (!active) return;
      source?.close();
      source = undefined;
      setStatus({ error: "Could not read this PDF. Check the file or open it in another app." });
    });
    return () => {
      active = false;
      source?.close();
    };
  }, [bytes]);
  if (!status)
    return (
      <p role="status" className="p-4 text-sm text-secondary">
        {t("Opening PDF…")}
      </p>
    );
  if ("error" in status)
    return (
      <p role="alert" className="p-4 text-sm text-danger">
        {status.error}
      </p>
    );
  if ("locked" in status)
    return (
      <div className="flex min-h-0 flex-1 flex-col bg-foreground/[0.012] pr-1.5">
        <Unlock lock={status.locked} />
      </div>
    );
  return <Reader session={session} path={path} document={status.ready} />;
}

async function collectText(pdf: PDFDocumentProxy) {
  const pages: string[] = [];
  let remaining = PDF_SEARCH_LIMIT;
  for (let n = 1; n <= pdf.numPages; n++) {
    const page = await pdf.getPage(n);
    const reader = page.streamTextContent().getReader();
    let text = "";
    try {
      for (;;) {
        const { done, value } = await reader.read();
        if (done) break;
        const chunk = pdfText(value.items);
        remaining -= chunk.length;
        if (remaining < 0) throw new Error("Too much text");
        text += chunk;
      }
    } finally {
      await reader.cancel();
    }
    pages.push(text);
  }
  return pages;
}

type Position = { at: number; zoom: number | null };
const positions = new Map<string, Position>();

// Coordinates in fractions of the page width. They stay valid at every scale,
// including pages whose height differs from the first page of the document.
type Pinch = { index: number; x: number; y: number; screenX: number; screenY: number; zoom: number };

function Reader({
  session,
  path,
  document: { pdf, width: original, ratio },
}: {
  session: string;
  path: string;
  document: Ready;
}) {
  const t = useTranslation();
  const identity = JSON.stringify([session, path]);
  const initial = useRef(positions.get(identity));
  const [zoom, setZoom] = useState(initial.current?.zoom ?? null);
  const [viewport, setViewport] = useState(0);
  const scroller = useRef<HTMLDivElement>(null);
  const [search, setSearch] = useState(false);
  const [query, setQuery] = useState("");
  const input = useRef<HTMLInputElement>(null);
  const [results, setResults] = useState<number[]>([]);
  const [match, setMatch] = useState<number | null>(null);
  const [status, setStatus] = useState("");
  const index = useRef<Promise<string[]> | null>(null);
  const pageTexts = useCallback(() => {
    index.current ??= collectText(pdf).catch((error: unknown) => {
      index.current = null;
      throw error;
    });
    return index.current;
  }, [pdf]);
  const pinned = useRowCopy(scroller, {
    count: pdf.numPages,
    rows: "[data-index]",
    rowOf: (row) => Number(row.dataset.index),
    text: (span) => pageTexts().then((pages) => pdfSelection(pages, span)),
  });
  usePreviewFocus(scroller, true, search);
  useLayoutEffect(() => {
    const node = scroller.current!;
    const size = () => {
      if (node.clientWidth) setViewport(node.clientWidth);
    };
    size();
    const observer = new ResizeObserver(size);
    observer.observe(node);
    return () => observer.disconnect();
  }, []);
  const width = pageWidth(viewport, original, zoom);
  const scale = width / original;
  const rows = useVirtualizer({
    count: pdf.numPages,
    rangeExtractor: useCallback((range: VisibleRange) => withPinned(range, pinned), [pinned]),
    estimateSize: () => Math.min(15_000, Math.max(32, width * ratio)) + PDF_GAP,
    getScrollElement: () => scroller.current,
    overscan: 1,
    paddingStart: PDF_GAP,
    scrollPaddingStart: PDF_GAP,
    enabled: viewport > 0,
  });
  const current = rows.getVirtualItemForOffset((rows.scrollOffset ?? 0) + PDF_GAP + 0.5)?.index ?? 0;
  const jump = useCallback(
    (page: number) => rows.scrollToIndex(Math.max(0, Math.min(pdf.numPages - 1, page)), { align: "start" }),
    [rows, pdf],
  );

  const position = useRef(initial.current?.at ?? 0);
  const pinch = useRef<Pinch | null>(null);
  useLayoutEffect(() => {
    if (!viewport) return;
    rows.measure();
    const anchor = pinch.current;
    pinch.current = null;
    if (anchor && scroller.current) {
      const top = rows.getOffsetForIndex(anchor.index, "start")?.[0] ?? 0;
      scroller.current.scrollTo({
        left: Math.max(PDF_GAP, (viewport - width) / 2) + anchor.x * width - anchor.screenX,
        top: top + PDF_GAP + anchor.y * width - anchor.screenY,
      });
      return;
    }
    jump(position.current);
  }, [width, rows, jump, viewport]);
  // A trackpad pinch comes as a wheel turn with Ctrl (native.ts). Only a non-passive listener can take it.
  useLayoutEffect(() => {
    const node = scroller.current!;
    const wheel = (event: WheelEvent) => {
      if (!event.ctrlKey || !viewport) return;
      event.preventDefault();
      const start = pinch.current?.zoom ?? scale;
      if (!event.deltaY || (event.deltaY > 0 ? start <= MIN_ZOOM : start >= MAX_ZOOM)) return;
      const delta = Math.min(25, Math.max(-25, event.deltaY));
      const next = Math.max(MIN_ZOOM, Math.min(MAX_ZOOM, start * Math.exp(-delta / 100)));
      if (pageWidth(viewport, original, next) === width) return;
      if (pinch.current) pinch.current.zoom = next;
      else {
        const bounds = node.getBoundingClientRect();
        const screenX = event.clientX - bounds.left,
          screenY = event.clientY - bounds.top;
        const row = rows.getVirtualItemForOffset(node.scrollTop + screenY);
        if (!row) return;
        pinch.current = {
          index: row.index,
          x: (node.scrollLeft + screenX - Math.max(PDF_GAP, (viewport - width) / 2)) / width,
          y: (node.scrollTop + screenY - row.start) / width,
          screenX,
          screenY,
          zoom: next,
        };
      }
      setZoom(next);
    };
    node.addEventListener("wheel", wheel, { passive: false });
    return () => node.removeEventListener("wheel", wheel);
  }, [rows, viewport, width, scale, original]);
  useEffect(() => {
    if (!viewport) return;
    position.current = current;
    positions.delete(identity);
    positions.set(identity, { at: current, zoom });
    if (positions.size > 50) positions.delete(positions.keys().next().value!);
  }, [identity, current, zoom, viewport]);
  useEffect(() => {
    setResults([]);
    setMatch(null);
    if (!query.trim()) {
      setStatus("");
      return;
    }
    let live = true;
    setStatus("Searching…");
    const timer = setTimeout(() => {
      void pageTexts().then(
        (text) => {
          if (!live) return;
          const found = searchablePages(text, query);
          setStatus("");
          setResults(found);
          if (found[0] !== undefined) {
            setMatch(0);
            jump(found[0]);
          }
        },
        () => {
          if (!live) return;
          setStatus("Could not search this PDF. Search supports up to 4 MiB of text.");
        },
      );
    }, 250);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [pageTexts, query, jump]);
  const move = (offset: number) => {
    const next = stepMatch(match, offset > 0 ? 1 : -1, results.length);
    if (next === null) return;
    setMatch(next);
    jump(results[next]!);
  };
  const showFind = () => {
    setSearch(true);
    requestAnimationFrame(() => input.current?.select());
  };
  const closeFind = () => {
    setQuery("");
    setSearch(false);
    scroller.current?.focus({ preventScroll: true });
  };
  const controls = [
    { label: "Previous page", icon: "chevron-up", disabled: current === 0, click: () => jump(current - 1) },
    { label: "Next page", icon: "chevron-down", disabled: current + 1 >= pdf.numPages, click: () => jump(current + 1) },
    { label: "Zoom out", icon: "minus", disabled: scale <= MIN_ZOOM, click: () => setZoom(changeZoom(scale, -1)) },
    { label: "Zoom in", icon: "plus", disabled: scale >= MAX_ZOOM, click: () => setZoom(changeZoom(scale, 1)) },
  ] as const;
  const control = ({ label, icon, disabled, click }: (typeof controls)[number]) => (
    <Button
      key={label}
      size="sm"
      className="size-7 min-w-7 shrink-0 rounded-lg p-0"
      variant="ghost"
      type="button"
      aria-label={label}
      title={label}
      disabled={disabled}
      onClick={click}
    >
      <Icon name={icon} className="size-3.5" />
    </Button>
  );
  return (
    <div
      data-file-preview="pdf"
      className="relative flex min-h-0 min-w-0 flex-1 flex-col"
      onKeyDown={(event) => {
        if (event.nativeEvent.isComposing || event.keyCode === 229) return;
        if (search && event.key === "Escape") {
          event.preventDefault();
          event.stopPropagation();
          closeFind();
          return;
        }
        findKeyHandler(showFind)(event);
      }}
    >
      <div className="flex min-h-10 shrink-0 flex-wrap items-center gap-y-1 border-b border-border px-1 py-1 text-xs">
        <span aria-live="polite" className="mr-auto px-1 whitespace-nowrap tabular-nums">
          {current + 1} / {pdf.numPages} {pdf.numPages === 1 ? t("page") : t("pages")}
        </span>
        {controls.slice(0, 3).map(control)}
        <Button
          size="sm"
          variant="ghost"
          className="h-6! min-h-0! shrink-0 rounded-lg px-[7px] text-xs"
          aria-label={t("Fit width")}
          onClick={() => {
            setZoom(null);
            scroller.current?.scrollTo({ left: 0 });
          }}
        >
          {zoom === null ? t("Fit width") : Math.round(scale * 100) + "%"}
        </Button>
        {control(controls[3])}
        <SaveFile session={session} path={path} />
      </div>
      {search && (
        <div className="relative z-10">
          <div className="absolute right-3 top-2 w-[min(18rem,calc(100%-1.5rem))]">
            <div
              role="search"
              aria-label={t("Find in PDF")}
              className="flex h-9 min-w-0 items-center rounded-2xl border border-foreground/18 bg-surface-raised/84 pr-1 text-sm shadow-md backdrop-blur-md"
            >
              <input
                ref={input}
                role="searchbox"
                type="text"
                aria-label={t("Find in PDF")}
                placeholder={t("Find in PDF")}
                spellCheck={false}
                autoComplete="off"
                className="h-[26px] min-w-0 flex-1 bg-transparent pr-1.5 pl-[15px] text-sm outline-none"
                value={query}
                onChange={(event) => setQuery(event.target.value)}
                onKeyDown={(event) => {
                  if (event.key !== "Enter" || event.nativeEvent.isComposing || event.keyCode === 229) return;
                  event.preventDefault();
                  event.stopPropagation();
                  move(event.shiftKey ? -1 : 1);
                }}
              />
              {query && (
                <>
                  {(!status || status === "Searching…") && (
                    <span role="status" className="pr-1 text-xs tabular-nums text-secondary">
                      {status || (match ?? -1) + 1 + "/" + results.length}
                    </span>
                  )}
                  <button
                    type="button"
                    className="ml-0.5 grid size-6 shrink-0 place-items-center rounded-full hover:bg-surface-muted disabled:opacity-50"
                    aria-label={t("Next matching page")}
                    title={titledKey(t("Next matching page"), "enter")}
                    disabled={!results.length}
                    onClick={() => move(1)}
                  >
                    <Icon name="chevron-down" />
                  </button>
                </>
              )}
              <button
                type="button"
                className="ml-0.5 grid size-6 shrink-0 place-items-center rounded-full hover:bg-surface-muted"
                aria-label={t("Close find")}
                title={titledKey(t("Close find"), "escape")}
                onClick={closeFind}
              >
                <Icon name="close" />
              </button>
            </div>
            {status && status !== "Searching…" && (
              <p role="status" className="mt-1 rounded-md bg-surface p-2 text-xs text-danger">
                {status}
              </p>
            )}
          </div>
        </div>
      )}
      <div
        ref={scroller}
        tabIndex={0}
        role="region"
        data-select-scope=""
        aria-keyshortcuts="Space Shift+Space"
        aria-label={path}
        className="min-h-0 min-w-0 flex-1 overflow-auto bg-foreground/[0.012] outline-none [scrollbar-gutter:stable] [scrollbar-width:thin]"
      >
        {viewport > 0 && (
          <div
            className="relative mx-auto"
            style={{
              width: width + 2 * PDF_GAP,
              height: rows.getTotalSize(),
              minHeight:
                "calc(100% + " +
                Math.max(
                  0,
                  rows.getTotalSize() -
                    (rows.getVirtualItems().find((item) => item.index === pdf.numPages - 1)?.size ??
                      width * ratio + PDF_GAP) -
                    PDF_GAP,
                ) +
                "px)",
            }}
          >
            {rows.getVirtualItems().map((row) => (
              <div
                ref={rows.measureElement}
                data-index={row.index}
                key={row.key}
                className="absolute inset-x-4 top-0"
                style={{ transform: "translateY(" + row.start + "px)", paddingBottom: PDF_GAP }}
              >
                <PdfPage
                  session={session}
                  pdf={pdf}
                  index={row.index}
                  width={width}
                  ratio={ratio}
                  query={query}
                  jump={jump}
                />
              </div>
            ))}
          </div>
        )}
      </div>
    </div>
  );
}
