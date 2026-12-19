import { Button } from "@rokartur/ui/button";
import { useDiffReviewSurface, type ReviewFile } from "@rokartur/ui/diff-review";
import { IconChevronRight } from "@tabler/icons-react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { Fragment, useEffect, useId, useMemo, useRef, useState, type CSSProperties } from "react";
import { createHighlighterCore, type HighlighterCore, type ThemedToken } from "shiki/core";
import { createOnigurumaEngine } from "shiki/engine/oniguruma";
import { bundledLanguages } from "shiki/langs";
import { bundledThemes } from "shiki/themes";

const THEMES = { light: "github-light-default", dark: "github-dark-default" } as const;
const PLAIN = new Set(["text", "txt", "plain", "plaintext", ""]);
const SLICE_LINES = 16;

let highlighterPromise: Promise<HighlighterCore> | undefined;
const langLoads = new Map<string, Promise<string | null>>();

function getHighlighter() {
  highlighterPromise ??= createHighlighterCore({
    themes: [bundledThemes[THEMES.light](), bundledThemes[THEMES.dark]()],
    langs: [],
    engine: createOnigurumaEngine(import("shiki/wasm")),
  });
  return highlighterPromise;
}

function loadLang(language: string | undefined) {
  const id = (language ?? "").toLowerCase().trim();
  if (PLAIN.has(id) || !Object.hasOwn(bundledLanguages, id)) return Promise.resolve(null);
  let load = langLoads.get(id);
  if (!load) {
    load = getHighlighter()
      .then(async (instance) => {
        await instance.loadLanguage(bundledLanguages[id as keyof typeof bundledLanguages]());
        return id;
      })
      .catch(() => null);
    langLoads.set(id, load);
  }
  return load;
}

type DiffRow = ReviewFile["hunks"][number]["rows"][number];
type Entry = { kind: "hunk"; header: string } | { kind: "row"; row: DiffRow };

export type LargeDiffHit = { side: "old" | "new"; line: number };

/** Virtualized unified diff view for large files so opening a 3 MiB diff stays within frame budget. */
export function LargeDiffFile({
  file,
  lines,
  reveal,
  hit,
}: {
  file: ReviewFile;
  lines?: number[];
  reveal: boolean;
  hit?: LargeDiffHit;
}) {
  const {
    state: { listRef },
  } = useDiffReviewSurface();
  const [loaded, setLoaded] = useState(false);
  const [open, setOpen] = useState(true);
  const expanded = reveal || open;
  const shown = loaded || reveal;
  const titleId = useId();
  const bodyId = useId();
  const written = useMemo(() => (Array.isArray(lines) && lines.length ? new Set(lines) : null), [lines]);

  const entries = useMemo<Entry[]>(() => {
    if (!shown) return [];
    const list: Entry[] = [];
    for (const hunk of file.hunks) {
      list.push({
        kind: "hunk",
        header: `@@ -${hunk.oldStart},${hunk.oldLines} +${hunk.newStart},${hunk.newLines} @@`,
      });
      for (const row of hunk.rows) list.push({ kind: "row", row });
    }
    return list;
  }, [file.hunks, shown]);

  const [ready, setReady] = useState<{ instance: HighlighterCore; lang: string } | null>(null);
  useEffect(() => {
    let live = true;
    Promise.all([getHighlighter(), loadLang(file.language)]).then(([instance, lang]) => {
      if (live && lang) setReady({ instance, lang });
    });
    return () => {
      live = false;
    };
  }, [file.language]);

  const cacheRef = useRef(new Map<number, ThemedToken[]>());
  const cacheKeyRef = useRef("");
  const cacheKey = `${file.id}:${ready?.lang ?? ""}`;
  if (cacheKeyRef.current !== cacheKey) {
    cacheKeyRef.current = cacheKey;
    cacheRef.current = new Map();
  }
  const [, bump] = useState(0);

  const virtualizer = useVirtualizer({
    count: shown ? entries.length : 0,
    getScrollElement: () => listRef.current,
    estimateSize: () => 24,
    overscan: 16,
  });

  useEffect(() => {
    if (!hit || !shown) return;
    const index = entries.findIndex(
      (entry) => entry.kind === "row" && (hit.side === "old" ? entry.row.old === hit.line : entry.row.new === hit.line),
    );
    if (index >= 0) virtualizer.scrollToIndex(index, { align: "center" });
  }, [hit, shown, entries, virtualizer]);

  const virtualItems = virtualizer.getVirtualItems();
  const firstVisible = virtualItems[0]?.index ?? -1;
  const lastVisible = virtualItems.at(-1)?.index ?? -1;

  // Highlight only visible rows in small animation-frame slices so the main thread never stalls.
  useEffect(() => {
    if (!shown || !ready || firstVisible < 0 || lastVisible < firstVisible) return;
    const pending: number[] = [];
    for (let index = firstVisible; index <= lastVisible; index++) {
      const entry = entries[index];
      if (entry?.kind === "row" && !cacheRef.current.has(index)) pending.push(index);
    }
    if (!pending.length) return;
    let cancelled = false;
    let raf = 0;
    let offset = 0;
    const work = () => {
      if (cancelled) return;
      const slice = pending.slice(offset, offset + SLICE_LINES);
      if (!slice.length) return;
      const text = slice.map((index) => (entries[index] as { kind: "row"; row: DiffRow }).row.text).join("\n");
      const result = ready.instance.codeToTokens(text, {
        lang: ready.lang,
        themes: THEMES,
        defaultColor: false,
      });
      for (let i = 0; i < slice.length; i++) cacheRef.current.set(slice[i]!, result.tokens[i] ?? []);
      offset += slice.length;
      bump((count) => count + 1);
      if (offset < pending.length) raf = requestAnimationFrame(work);
    };
    raf = requestAnimationFrame(work);
    return () => {
      cancelled = true;
      cancelAnimationFrame(raf);
    };
  }, [shown, ready, firstVisible, lastVisible, entries]);

  const totalChanged = file.added + file.removed;

  return (
    <div data-slot="diff-review-file" data-file-id={file.id} aria-labelledby={titleId} className="min-w-0">
      <div
        data-slot="diff-review-file-header"
        className="sticky top-0 z-3 flex h-10 min-w-0 items-center gap-2 border-b border-border bg-background ps-1.5 pe-1.5"
      >
        <Button
          variant="ghost"
          size="sm"
          className="size-7 p-0"
          data-slot="diff-review-file-toggle"
          aria-expanded={expanded}
          aria-controls={bodyId}
          aria-label={expanded ? `Collapse ${file.path}` : `Expand ${file.path}`}
          onClick={() => setOpen(!expanded)}
        >
          <IconChevronRight
            size={16}
            stroke={1.75}
            aria-hidden="true"
            className={expanded ? "rotate-90 transition-transform" : "transition-transform"}
          />
        </Button>
        <span id={titleId} className="min-w-0 flex-1 truncate font-mono text-xs font-medium">
          {file.path}
        </span>
        <span className="shrink-0 font-mono text-xs text-muted">
          <span className="text-success">+{file.added}</span> <span className="text-danger">-{file.removed}</span>
        </span>
      </div>
      {expanded && (
        <div id={bodyId} data-slot="diff-review-file-body" className="flex flex-col">
          {!shown ? (
            <div className="flex min-h-12 items-center justify-between gap-3 px-3 py-2 text-sm text-muted">
              <span>{`Large diff · ${totalChanged} changed ${totalChanged === 1 ? "line" : "lines"}`}</span>
              <Button variant="secondary" size="sm" onClick={() => setLoaded(true)}>
                Load diff
              </Button>
            </div>
          ) : (
            <div data-slot="diff-review-hunk" className="overflow-x-auto font-mono text-sm/6">
              <div
                className="relative w-max min-w-full [&_span[style]]:text-(--shiki-light) dark:[&_span[style]]:text-(--shiki-dark)"
                style={{ height: `${virtualizer.getTotalSize()}px` }}
              >
                {virtualItems.map((item) => {
                  const entry = entries[item.index];
                  if (!entry) return null;
                  const top = { transform: `translateY(${item.start}px)` };
                  if (entry.kind === "hunk") {
                    return (
                      <div
                        key={item.key}
                        style={top}
                        className="absolute inset-x-0 top-0 h-6 bg-surface-muted px-3 text-xs/6 text-muted"
                      >
                        {entry.header}
                      </div>
                    );
                  }
                  const { row } = entry;
                  const tokens = cacheRef.current.get(item.index);
                  const rowBg = row.kind === "add" ? "bg-success/10" : row.kind === "remove" ? "bg-danger/10" : "";
                  const sign = row.kind === "add" ? "+" : row.kind === "remove" ? "-" : " ";
                  const agentWritten = row.new !== undefined && written?.has(row.new);
                  return (
                    <div
                      key={item.key}
                      style={top}
                      data-line={`unified:${row.old ?? ""}:${row.new ?? ""}`}
                      data-old-line={row.old}
                      data-new-line={row.new}
                      className={`absolute inset-x-0 top-0 flex h-6 whitespace-pre ${rowBg}`}
                    >
                      <span
                        data-slot="code-line-gutter"
                        className="relative flex w-20 shrink-0 select-none justify-end gap-2 pe-2 text-xs/6 text-muted"
                      >
                        {agentWritten && (
                          <span
                            role="img"
                            aria-label="Written by the agent"
                            title="Written by the agent"
                            className="absolute start-1 top-2.5 size-1.5 rounded-full bg-accent forced-colors:border"
                          />
                        )}
                        <span>{row.old ?? ""}</span>
                        <span>{row.new ?? ""}</span>
                        <span>{sign}</span>
                      </span>
                      <span data-slot="code-line-content" className="pe-4">
                        {tokens ? <TokenSpans tokens={tokens} /> : row.text}
                      </span>
                    </div>
                  );
                })}
              </div>
            </div>
          )}
        </div>
      )}
    </div>
  );
}

function TokenSpans({ tokens }: { tokens: ThemedToken[] }) {
  let offset = 0;
  return tokens.map((token) => {
    const start = offset;
    offset += token.content.length;
    const style = token.htmlStyle ? ({ ...token.htmlStyle } as CSSProperties) : undefined;
    return style ? (
      <span key={start} style={style}>
        {token.content}
      </span>
    ) : (
      <Fragment key={start}>{token.content}</Fragment>
    );
  });
}
