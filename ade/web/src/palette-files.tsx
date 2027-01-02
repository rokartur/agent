// The palette's search in the contents of the chat's folder: its query, its matches by file and what it says of them.
import { useHighlightedLines } from "@rokartur/ui/code-viewer";
import { useCommandPalette } from "@rokartur/ui/command-palette";
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { useEffect, useState, type CSSProperties, type ReactNode } from "react";
import type { Matching } from "./bindings";
import { FileGlyph } from "./file-glyph";
import { Icon } from "./icon";
import { useTranslation, type Translate } from "./internationalization";
import { searchFiles } from "./ipc";
import { PaletteList } from "./palette-list";
import { clipLine, lineOpening, markRanges, markTokens, type Entry } from "./palette-model";
import { Tip } from "./tooltip";

/** How long typing pauses before a search runs. */
const SEARCH_DELAY_MS = 150;
/** The host stops at this many matches (FOUND_LIMIT in core/src/files.rs). */
const FOUND_LIMIT = 200;

/** The matches of `query` in the folder of `chat`, each an entry that opens its line. */
export function useContentSearch(chat: string | undefined, query: string, matching: Matching) {
  const [settled, settle] = useState("");
  useEffect(() => {
    const timer = setTimeout(() => settle(query), SEARCH_DELAY_MS);
    return () => clearTimeout(timer);
  }, [query]);
  const asked = !!chat && !!query.trim();
  const found = useQuery({
    queryKey: ["palette-content", chat, settled, matching],
    queryFn: () => searchFiles(chat!, settled, matching),
    enabled: asked && settled === query,
    placeholderData: keepPreviousData,
    gcTime: 0,
    retry: false,
  });
  const entries: Entry[] = asked
    ? (found.data ?? []).map((match) => {
        const { text, marks } = clipLine(match.text, match.marks);
        return { id: `${match.path}\0${match.line}`, label: text, marks, group: match.path };
      })
    : [];
  return {
    entries,
    searching: asked && (settled !== query || found.isFetching),
    error: found.error && String(found.error),
  };
}

const INVALID = "Invalid regular expression";

/** The three switches at the field's end. */
export function ContentMatching({
  matching,
  setMatching,
  off,
}: {
  matching: Matching;
  setMatching: (next: Matching) => void;
  off: boolean;
}) {
  const t = useTranslation();
  const { inputRef } = useCommandPalette().state;
  const toggle = (field: keyof Matching, label: string, glyph: ReactNode) => (
    <Tip label={t(label)}>
      <button
        type="button"
        aria-label={t(label)}
        aria-pressed={matching[field]}
        disabled={off}
        className="palette-switch press"
        onMouseDown={(event) => event.preventDefault()}
        onClick={() => {
          setMatching({ ...matching, [field]: !matching[field] });
          inputRef.current?.focus();
        }}
      >
        {glyph}
      </button>
    </Tip>
  );
  return (
    <div className="-mr-1.5 ml-2 flex shrink-0 items-center gap-0.5 rounded-control border border-border bg-surface-muted/30 p-0.5">
      {toggle("case", "Match case", "Aa")}
      {toggle("word", "Match whole word", <span className="underline decoration-2 underline-offset-2">ab</span>)}
      {toggle("regex", "Use regular expression", ".*")}
    </div>
  );
}

function summary(t: Translate, results: number, files: number) {
  if (results >= FOUND_LIMIT) return t("{results}+ results in {files} files", { results, files });
  if (results === 1) return t("1 result in 1 file");
  if (files === 1) return t("{results} results in 1 file", { results });
  return t("{results} results in {files} files", { results, files });
}

/** In rem, as palette.css draws them. */
const SIZES = { heading: 2, gap: 0.5, row: () => 1.75 };

export function ContentResults({
  entries,
  query,
  searching,
  error,
  project,
}: {
  entries: Entry[];
  query: string;
  searching: boolean;
  error: string | null;
  /** Whether a project is open. */
  project: boolean;
}) {
  const t = useTranslation();
  const asked = project && !!query.trim();
  const blank = !project
    ? t("Open a project to search its files.")
    : !asked
      ? t("Type to search across your project.")
      : searching || error
        ? ""
        : t("No results found.");
  const digits = Math.max(0, ...entries.map(({ id }) => lineOf(id).length));
  return (
    <>
      {asked && (
        <div
          role="status"
          className="flex h-9 shrink-0 items-center gap-2 border-b border-border px-3 text-xs text-muted"
        >
          {searching ? (
            <>
              <Icon name="loader-circle" className="size-3.5 motion-safe:animate-spin" />
              {t("Searching…")}
            </>
          ) : error ? (
            <span className="truncate text-danger" title={error}>
              {error.startsWith(INVALID) ? t(INVALID) : error}
            </span>
          ) : (
            summary(t, entries.length, new Set(entries.map(({ group }) => group)).size)
          )}
        </div>
      )}
      <PaletteList
        entries={entries}
        label={t("Search project contents")}
        className="palette-matches"
        empty={<p className="flex h-full items-center justify-center px-6 text-center text-sm text-muted">{blank}</p>}
        sizes={SIZES}
        heading={(path, count) => <FileHeading path={path} count={count} />}
        row={({ id, label, group, marks }) => (
          <>
            <span
              className="shrink-0 text-right text-muted/70 tabular-nums"
              style={{ width: `max(2.5rem, ${digits}ch)` }}
            >
              {lineOf(id)}
            </span>
            <CodeLine text={label} path={group!} marks={marks!} />
          </>
        )}
      />
    </>
  );
}

function FileHeading({ path, count }: { path: string; count: number }) {
  const cut = path.lastIndexOf("/");
  const name = path.slice(cut + 1);
  return (
    <div className="palette-file">
      <FileGlyph name={name} />
      <span className="shrink-0 font-medium text-foreground">{name}</span>
      {cut > 0 && <span className="min-w-0 truncate text-muted">{path.slice(0, cut)}</span>}
      <span className="ml-auto rounded-full bg-surface-muted px-1.5 py-0.5 text-[0.625rem] leading-none text-muted tabular-nums">
        {count}
      </span>
    </div>
  );
}

function CodeLine({ text, path, marks }: { text: string; path: string; marks: [number, number][] }) {
  const kind = path.slice(path.lastIndexOf(".") + 1);
  const line = useHighlightedLines(lineOpening(text, kind) + text, kind).at(-1)!;
  const parts = markRanges(text, marks);
  // The kit types them as always there, but until its grammar loads there are none.
  const runs = line.tokens?.length ? markTokens(parts, line.tokens) : parts.map((part) => ({ ...part, token: null }));
  return (
    <span dir="ltr" className="palette-code min-w-0 flex-1 truncate whitespace-pre">
      {runs.map(({ text, hit, token }, index) => {
        const Tag = hit ? "mark" : "span";
        return (
          <Tag key={index} style={token?.htmlStyle as CSSProperties | undefined}>
            {text}
          </Tag>
        );
      })}
    </span>
  );
}

const lineOf = (id: string) => id.slice(id.indexOf("\0") + 1);
