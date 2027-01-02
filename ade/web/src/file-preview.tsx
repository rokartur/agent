// The viewers of the Files tab (T3's FilePreviewPanel and its document previews): images, video and audio, PDF,
// fonts, rendered Markdown with find, sandboxed HTML, Jupyter notebooks, ZIP containers and a hex view of other
// binaries. Text and source views stay with the editor (file-editor.tsx) or, past its limit, the large text viewer.
import { Markdown, MarkdownLink, type Components } from "@rokartur/ui/markdown";
import { useQuery } from "@tanstack/react-query";
import { watchFiles } from "./ipc";
import { fileLink, type OutsideFile } from "./file-link";
import OutsideFilePreview from "./outside-file";
import { ArchiveRows } from "./file-archive";
import { PreviewImage, useMediaUrl } from "./file-preview-image";
import { useVirtualizer } from "@tanstack/react-virtual";
import {
  lazy,
  Suspense,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type ComponentProps,
  type RefObject,
} from "react";
import { formatBytes, hexRow, readZipEntries, type ZipListing } from "./file-preview-binary";
import { clearMatches, paintMatches, rangesIn, stepMatch } from "./file-preview-find";
import { previewRead, previewReadAll, previewStat, type PreviewStat } from "./file-preview-ipc";
import { useRetry } from "./file-listing";
import {
  maskFrontmatter,
  mimeOf,
  previewKind,
  MEDIA_MAX_BYTES,
  FULL_TEXT_MAX_BYTES,
  resolveLink,
} from "./file-preview-kind";
import { HTML_OUTPUT, parseNotebook, type Notebook } from "./file-preview-notebook";
import { MarkdownReview } from "./file-review";
import { findKeyHandler, usePreviewFocus } from "./file-preview-text";
import { FindBar } from "./find-bar";
import { msg, translate, useTranslation } from "./internationalization";
import { PanelFailure as Failure, PanelLoading } from "./panel-loading";

/** Opens another project file from a preview (a Markdown link). */
export type OpenPath = (path: string, line?: number, column?: number) => void;

const HIGHLIGHT_CSS = `::highlight(ade-file-find){background:var(--find-match);color:var(--find-match-text)}
::highlight(ade-file-find-current){background:var(--find-current);color:var(--find-current-text)}`;

/** The highlight colors find paints with; once per preview, so the shared stylesheet stays untouched. */
export function FindHighlightStyle() {
  return <style>{HIGHLIGHT_CSS}</style>;
}

function Loading() {
  return <PanelLoading label={useTranslation()("Loading…")} />;
}

/** The whole file as bytes (≤ `max`), read again on `revision`. */
function useBytes(session: string, path: string, size: number, revision: number, max: number) {
  const [state, setState] = useState<{ bytes?: Uint8Array; error?: string }>({});
  const retry = useRetry(!!state.error);
  useEffect(() => {
    const abort = new AbortController();
    setState({});
    if (size > max) {
      setState({
        error: translate(
          "{path} is {size}, over the {limit} this preview loads. Reveal it or open it in another app.",
          {
            path,
            size: formatBytes(size),
            limit: formatBytes(max),
          },
        ),
      });
      return;
    }
    previewReadAll(session, path, size, abort.signal).then(
      (bytes) => !abort.signal.aborted && setState({ bytes }),
      (error) => !abort.signal.aborted && setState({ error: String(error) }),
    );
    return () => abort.abort();
  }, [session, path, size, revision, max, retry]);
  return state;
}

export function ImageViewer({ session, stat, revision }: { session: string; stat: PreviewStat; revision: number }) {
  const { bytes, error } = useBytes(session, stat.path, stat.size, revision, MEDIA_MAX_BYTES);
  if (error) return <Failure>{error}</Failure>;
  return bytes ? <PreviewImage name={stat.path} bytes={bytes} /> : <Loading />;
}

export function MediaViewer({
  session,
  stat,
  revision,
  kind,
}: {
  session: string;
  stat: PreviewStat;
  revision: number;
  kind: "video" | "audio";
}) {
  const { bytes, error } = useBytes(session, stat.path, stat.size, revision, MEDIA_MAX_BYTES);
  const url = useMediaUrl(bytes, mimeOf(stat.path));
  const [failed, setFailed] = useState<string>();
  const t = useTranslation();
  if (error) return <Failure>{error}</Failure>;
  if (!url) return <Loading />;
  if (url === failed)
    return (
      <Failure>
        {kind === "video"
          ? t("This video format cannot be played here. Reveal it or open it in another app.")
          : t("This audio format cannot be played here. Reveal it or open it in another app.")}
      </Failure>
    );
  return (
    <div data-file-preview={kind} className="grid min-h-0 flex-1 place-items-center p-4">
      {kind === "video" ? (
        // oxlint-disable-next-line jsx-a11y/media-has-caption -- a workspace file carries no caption track.
        <video
          className="max-h-full max-w-full"
          src={url}
          controls
          aria-label={stat.path}
          onError={() => setFailed(url)}
        />
      ) : (
        <div className="flex w-full max-w-xl flex-col items-center gap-3">
          <p className="truncate text-sm text-secondary">{stat.path.split("/").pop()}</p>
          {/* oxlint-disable-next-line jsx-a11y/media-has-caption -- a workspace file carries no caption track. */}
          <audio className="w-full" src={url} controls aria-label={stat.path} onError={() => setFailed(url)} />
        </div>
      )}
    </div>
  );
}

const PdfView = lazy(() => import("./pdf-view"));

export function PdfViewer({ session, stat, revision }: { session: string; stat: PreviewStat; revision: number }) {
  const { bytes, error } = useBytes(session, stat.path, stat.size, revision, MEDIA_MAX_BYTES);
  if (error) return <Failure>{error}</Failure>;
  if (!bytes) return <Loading />;
  return (
    <Suspense fallback={<Loading />}>
      <PdfView session={session} path={stat.path} bytes={bytes} />
    </Suspense>
  );
}

const FONT_SAMPLE = "The quick brown fox jumps over the lazy dog.";
const FONT_SIZES = [12, 16, 24, 40, 64];
const FONT_MAX_BYTES = 10 * 1024 * 1024;

/** Match T3's FontViewer specimen using a window-local name which never comes from the file. */
export function FontViewer({ session, stat, revision }: { session: string; stat: PreviewStat; revision: number }) {
  const { bytes, error } = useBytes(session, stat.path, stat.size, revision, FONT_MAX_BYTES);
  const [family, setFamily] = useState<string>();
  const [failed, setFailed] = useState("");
  const t = useTranslation();
  useEffect(() => {
    setFamily(undefined);
    setFailed("");
    if (!bytes) return;
    const name = `ade-preview-${Math.random().toString(36).slice(2)}`;
    const face = new FontFace(name, bytes.slice().buffer);
    let live = true;
    const timer = setTimeout(() => {
      live = false;
      setFailed(msg("The font took too long to load."));
    }, 30_000);
    face.load().then(
      (loaded) => {
        if (!live) return;
        clearTimeout(timer);
        document.fonts.add(loaded);
        setFamily(name);
      },
      () => {
        clearTimeout(timer);
        if (live)
          setFailed(msg("This font cannot be read. It may be damaged or in a format the preview does not know."));
      },
    );
    return () => {
      live = false;
      clearTimeout(timer);
      document.fonts.delete(face);
    };
  }, [bytes]);
  if (error || failed) return <Failure>{error || t(failed)}</Failure>;
  if (!family) return <Loading />;
  const style = { fontFamily: `"${family}"` };
  return (
    <div
      data-file-preview="font"
      tabIndex={0}
      role="group"
      aria-label={t("Font preview")}
      className="min-h-0 flex-1 overflow-auto p-8 leading-[1.4] [overflow-wrap:anywhere] [--focus-outline-offset:-2px]"
      style={style}
    >
      <h2 className="my-[0.67em] text-[40px] leading-[normal] font-normal">{t("Font preview")}</h2>
      <p className="my-6 text-[24px] leading-[1.4]">
        ABCDEFGHIJKLMNOPQRSTUVWXYZ
        <br />
        abcdefghijklmnopqrstuvwxyz
        <br />
        0123456789 !?&amp;@#%(){"{}"}[]
      </p>
      {FONT_SIZES.map((size) => (
        <div key={size} className="my-[1em]" style={{ fontSize: size }}>
          <small className="mb-2 block font-mono text-xs leading-[normal] opacity-60">{size} px</small>
          <p>{FONT_SAMPLE}</p>
        </div>
      ))}
    </div>
  );
}

/** The text of a file up to the rendered limit. */
function useText(session: string, stat: PreviewStat, revision: number) {
  const { bytes, error } = useBytes(session, stat.path, stat.size, revision, FULL_TEXT_MAX_BYTES);
  const [text, setText] = useState<string>();
  useEffect(() => setText(bytes ? new TextDecoder().decode(bytes) : undefined), [bytes]);
  return { text, error };
}

/** Find over rendered DOM (T3's RenderedMarkdownFind): mod+f, Enter and shift+Enter step, Escape closes. */
function useDomFind(container: RefObject<HTMLElement | null>, deps: unknown) {
  const t = useTranslation();
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [count, setCount] = useState(0);
  const [active, setActive] = useState<number | null>(null);
  const field = useRef<HTMLInputElement>(null);
  const ranges = useRef<Range[]>([]);
  usePreviewFocus(container, deps != null, open);
  useLayoutEffect(() => {
    if (!open || !container.current) return;
    ranges.current = rangesIn(container.current, query);
    setCount(ranges.current.length);
    const first = ranges.current.length ? 0 : null;
    setActive(first);
    paintMatches(ranges.current, first);
  }, [open, query, container, deps]);
  useEffect(() => () => clearMatches(), []);
  const step = (by: number) => {
    const next = stepMatch(active, by > 0 ? 1 : -1, ranges.current.length);
    setActive(next);
    paintMatches(ranges.current, next);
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
  const bar = open && (
    <div className="relative h-0 flex-none">
      <FindBar
        label={t("Find in preview")}
        inputRef={field}
        query={query}
        matches={{ active: (active ?? -1) + 1, total: count }}
        onQuery={setQuery}
        onStep={step}
        onClose={close}
      />
    </div>
  );
  return { bar, show };
}

/** An image in a Markdown file: a project image loads from disk, a web image is never fetched. */
function WorkspaceImage({ session, from, src, alt }: { session: string; from: string; src?: string; alt?: string }) {
  const target = src ? resolveLink(from, src) : null;
  const [url, setUrl] = useState<string>();
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    if (!target) return;
    let created: string | undefined;
    let live = true;
    previewStat(session, target.path)
      .then((stat) =>
        stat.directory || stat.size > MEDIA_MAX_BYTES
          ? Promise.reject(new Error("too large"))
          : previewReadAll(session, stat.path, stat.size),
      )
      .then(
        (bytes) => {
          if (!live) return;
          created = URL.createObjectURL(new Blob([bytes as BlobPart], { type: mimeOf(target.path) }));
          setUrl(created);
        },
        () => live && setFailed(true),
      );
    return () => {
      live = false;
      if (created) URL.revokeObjectURL(created);
    };
    // The resolved path is the identity of the image.
    // oxlint-disable-next-line react-hooks/exhaustive-deps
  }, [session, target?.path]);
  if (!target || failed)
    return src && /^https?:/i.test(src) ? (
      <MarkdownLink href={src}>{alt || src}</MarkdownLink>
    ) : (
      <span className="text-secondary">[{alt || src}]</span>
    );
  return url ? <img src={url} alt={alt ?? ""} className="max-w-full" /> : <span className="text-secondary">{alt}</span>;
}

function useDocumentLinks(stat: PreviewStat, onOpenPath: OpenPath) {
  const [outside, setOutside] = useState<OutsideFile>();
  const cwd = stat.absolute.replaceAll("\\", "/").slice(0, -stat.path.length);
  const link: Components["a"] = ({ href, children, ...props }) => {
    const target = href ? fileLink(cwd, href, stat.path) : null;
    if (!target)
      return href && /^(?:https?:|mailto:|#)/i.test(href) ? (
        <MarkdownLink href={href} {...props}>
          {children}
        </MarkdownLink>
      ) : (
        <span>{children}</span>
      );
    return (
      <a
        {...props}
        href={href}
        onClick={(event) => {
          event.preventDefault();
          if ("outside" in target) setOutside(target);
          else onOpenPath(target.path, target.line, target.column);
        }}
      >
        {children}
      </a>
    );
  };
  const preview = outside && <OutsideFilePreview target={outside} close={() => setOutside(undefined)} />;
  return { link, preview };
}

/** T3's FileMarkdownPreview: links to project files open in the tab, web links in the browser, images from disk. */
export function MarkdownViewer({
  session,
  stat,
  revision,
  onOpenPath,
}: {
  session: string;
  stat: PreviewStat;
  revision: number;
  onOpenPath: OpenPath;
}) {
  const { text, error } = useText(session, stat, revision);
  const body = useRef<HTMLDivElement>(null);
  const find = useDomFind(body, text);
  const { link, preview } = useDocumentLinks(stat, onOpenPath);
  if (error) return <Failure>{error}</Failure>;
  if (text === undefined) return <Loading />;
  const components: Components = {
    a: link,
    img: ({ src, alt }: ComponentProps<"img">) => (
      <WorkspaceImage session={session} from={stat.path} src={typeof src === "string" ? src : undefined} alt={alt} />
    ),
  };
  return (
    <div
      data-file-preview="markdown"
      className="relative flex min-h-0 flex-1 flex-col"
      onKeyDown={findKeyHandler(find.show)}
    >
      <FindHighlightStyle />
      {find.bar}
      {preview}
      <div ref={body} tabIndex={0} className="min-h-0 flex-1 overflow-auto [--focus-outline-offset:-2px]">
        <div className="mx-auto max-w-4xl px-6 py-5">
          <Markdown text={maskFrontmatter(text)} size="base" anchors components={components} />
        </div>
      </div>
      <MarkdownReview path={stat.path} session={session} source={text} body={body} />
    </div>
  );
}

const FileHtml = lazy(() => import("./file-html"));
const FileMermaid = lazy(() => import("./file-mermaid"));

export function MermaidViewer({ session, stat, revision }: { session: string; stat: PreviewStat; revision: number }) {
  const t = useTranslation();
  const { bytes, error } = useBytes(session, stat.path, stat.size, revision, 65536);
  if (error)
    return (
      <Failure>
        {error} {t("Show Mermaid source to inspect it.")}
      </Failure>
    );
  if (!bytes) return <Loading />;
  return (
    <Suspense fallback={<Loading />}>
      <FileMermaid text={new TextDecoder().decode(bytes)} />
    </Suspense>
  );
}

export function HtmlViewer({ session, stat, revision }: { session: string; stat: PreviewStat; revision: number }) {
  const { text, error } = useText(session, stat, revision);
  if (error) return <Failure>{error}</Failure>;
  if (text === undefined) return <Loading />;
  return (
    <Suspense fallback={<Loading />}>
      <FileHtml title={stat.path} text={text} />
    </Suspense>
  );
}

/** A local Browser tab shares the opaque HTML preview. Its argument must stay a session path. */
export function WorkspaceHtmlDocument({ session, path }: { session: string; path: string }) {
  const t = useTranslation();
  const html = previewKind(path) === "html";
  const stat = useQuery({
    queryKey: ["workspace-html", session, path],
    queryFn: () => previewStat(session, path),
    enabled: html,
    retry: false,
    gcTime: 0,
  });
  const refresh = stat.refetch;
  useEffect(() => {
    if (!html) return;
    return watchFiles(session, () => {
      void refresh();
    });
  }, [html, session, refresh]);
  if (!html || stat.data?.directory || stat.data?.binary)
    return <Failure>{t("Choose an HTML file in this project.")}</Failure>;
  if (stat.isError) return <Failure>{String(stat.error)}</Failure>;
  if (!stat.data) return <Loading />;
  return (
    <HtmlViewer
      key={session + "\0" + path}
      session={session}
      stat={stat.data}
      revision={stat.data.changed_ms ?? stat.dataUpdatedAt}
    />
  );
}

/** T3's NotebookPreview. */
export function NotebookViewer({
  session,
  stat,
  revision,
  onOpenPath,
}: {
  session: string;
  stat: PreviewStat;
  revision: number;
  onOpenPath: OpenPath;
}) {
  const { text, error } = useText(session, stat, revision);
  const body = useRef<HTMLDivElement>(null);
  const [notebook, setNotebook] = useState<Notebook>();
  const [parseError, setParseError] = useState("");
  const t = useTranslation();
  useEffect(() => {
    if (text === undefined) return;
    try {
      setNotebook(parseNotebook(text));
      setParseError("");
    } catch (failure) {
      setParseError(String(failure instanceof Error ? failure.message : failure));
    }
  }, [text]);
  const find = useDomFind(body, notebook);
  const { link, preview } = useDocumentLinks(stat, onOpenPath);
  if (error || parseError) return <Failure>{error || t(parseError)}</Failure>;
  if (!notebook) return <Loading />;
  return (
    <div
      data-file-preview="notebook"
      className="relative flex min-h-0 flex-1 flex-col"
      onKeyDown={findKeyHandler(find.show)}
    >
      <FindHighlightStyle />
      {find.bar}
      {preview}
      <div ref={body} tabIndex={0} className="min-h-0 flex-1 overflow-auto [--focus-outline-offset:-2px]">
        <div className="mx-auto flex max-w-4xl flex-col gap-3 px-6 py-5">
          {notebook.cells.map((cell, index) =>
            cell.kind === "markdown" ? (
              <Markdown
                key={index}
                text={cell.source}
                size="base"
                components={{ a: link, img: ({ alt }) => <span className="text-secondary">[{alt}]</span> }}
              />
            ) : (
              <section
                key={index}
                aria-label={t("Cell {number}", { number: index + 1 })}
                className="flex flex-col gap-1"
              >
                <div className="flex gap-2">
                  <span data-find-skip className="w-12 shrink-0 pt-2 text-right font-mono text-xs text-muted">
                    {cell.kind === "code" ? `[${cell.count ?? " "}]` : ""}
                  </span>
                  <pre className="min-w-0 flex-1 overflow-x-auto rounded-control border border-border bg-surface p-2 font-mono text-xs">
                    <code>{cell.source}</code>
                  </pre>
                </div>
                {cell.outputs.map((output, at) => (
                  <div key={at} className="ml-14 min-w-0">
                    {output.kind === "image" ? (
                      <img
                        src={output.src}
                        alt={t("Output {number} of cell {cell}", { number: at + 1, cell: index + 1 })}
                        className="max-w-full"
                      />
                    ) : (
                      <pre
                        className={`overflow-x-auto font-mono text-xs whitespace-pre-wrap ${output.kind === "error" ? "text-danger" : ""}`}
                      >
                        {output.text === HTML_OUTPUT ? t(output.text) : output.text}
                      </pre>
                    )}
                  </div>
                ))}
              </section>
            ),
          )}
        </div>
      </div>
    </div>
  );
}

/** The tail a ZIP's directory is read from: the end record and, for most archives, the whole directory. */
const ZIP_TAIL = 8 << 20;

const DiskImageView = lazy(() => import("./file-disk-view"));
const PackagePreview = lazy(() => import("./file-package-view"));
type ArchiveProps = { session: string; stat: PreviewStat; revision: number };

function PackageFile({ session, stat, revision, entry }: ArchiveProps & { entry?: string }) {
  const { bytes, error } = useBytes(session, stat.path, stat.size, revision, MEDIA_MAX_BYTES);
  if (error) return <Failure>{error}</Failure>;
  if (!bytes) return <Loading />;
  return (
    <Suspense fallback={<Loading />}>
      <PackagePreview path={stat.path} bytes={bytes} entry={entry} />
    </Suspense>
  );
}

const DatabaseView = lazy(() => import("./file-database-view"));

export function DatabaseViewer(props: ArchiveProps) {
  return (
    <Suspense fallback={<Loading />}>
      <DatabaseView
        key={JSON.stringify([props.session, props.stat.path, props.stat.size, props.stat.changed_ms, props.revision])}
        session={props.session}
        stat={props.stat}
        hex={<HexViewer {...props} />}
      />
    </Suspense>
  );
}

export function ArchiveViewer(props: ArchiveProps) {
  if (/\.dmg$/i.test(props.stat.path))
    return (
      <Suspense fallback={<Loading />}>
        <DiskImageView
          key={JSON.stringify([props.session, props.stat.path, props.stat.size, props.stat.changed_ms, props.revision])}
          session={props.session}
          stat={props.stat}
          hex={<HexViewer {...props} />}
        />
      </Suspense>
    );
  if (/\.(docx|xlsx|pptx|odt|ods|odp|epub)$/i.test(props.stat.path)) return <PackageFile {...props} />;
  return <ArchiveListing key={props.stat.path} {...props} />;
}

/** Reading the directory needs only the tail, even for an archive too large to open. */
function ArchiveListing({ session, stat, revision }: ArchiveProps) {
  const [entry, setEntry] = useState<string>();
  const [listing, setListing] = useState<ZipListing | null | undefined>();
  const [error, setError] = useState("");
  const [hex, setHex] = useState(false);
  useEffect(() => {
    let live = true;
    setListing(undefined);
    setError("");
    const start = Math.max(0, stat.size - ZIP_TAIL);
    previewRead(session, stat.path, start, stat.size - start).then(
      (tail) => live && setListing(readZipEntries(tail)),
      (failure) => live && setError(String(failure)),
    );
    return () => {
      live = false;
    };
  }, [session, stat.path, stat.size, revision]);
  if (error) return <Failure>{error}</Failure>;
  if (listing === undefined) return <Loading />;
  if (listing === null || hex) return <HexViewer session={session} stat={stat} revision={revision} />;
  return (
    <ArchiveRows
      stat={stat}
      entries={listing.entries}
      encrypted={listing.encrypted}
      selected={entry}
      back={() => setEntry(undefined)}
      open={setEntry}
      showBytes={() => setHex(true)}
    >
      {entry !== undefined && <PackageFile session={session} stat={stat} revision={revision} entry={entry} />}
    </ArchiveRows>
  );
}

const HEX_PAGE = 64 << 10;

/** Any other binary as a hex dump, 16 bytes a row, read a page at a time as it scrolls into view. */
export function HexViewer({ session, stat, revision }: { session: string; stat: PreviewStat; revision: number }) {
  const t = useTranslation();
  const scroller = useRef<HTMLDivElement>(null);
  const [range, setRange] = useState<{ offset: number; bytes: Uint8Array }>();
  const [error, setError] = useState("");
  const retry = useRetry(!!error);
  const count = Math.min(Math.ceil(stat.size / 16), Math.floor(30_000_000 / 18));
  const rows = useVirtualizer({
    count,
    getScrollElement: () => scroller.current,
    estimateSize: () => 18,
    overscan: 40,
  });
  const visible = rows.getVirtualItems();
  const first = Math.floor(((visible[0]?.index ?? 0) * 16) / HEX_PAGE);
  const last = Math.floor(((visible.at(-1)?.index ?? 0) * 16) / HEX_PAGE);
  // Read only pages that intersect the viewport. A late reply for the previous
  // revision must not replace the bytes of a repaired or differently sized file.
  useEffect(() => {
    let live = true;
    const offset = first * HEX_PAGE;
    setError("");
    setRange(undefined);
    void previewRead(session, stat.path, offset, (last + 1 - first) * HEX_PAGE).then(
      (bytes) => live && setRange({ offset, bytes }),
      (failure: unknown) => live && setError(String(failure)),
    );
    return () => {
      live = false;
    };
  }, [session, stat.path, stat.size, first, last, revision, retry]);
  const line = (row: number) => {
    if (!range || row * 16 < range.offset || row * 16 >= range.offset + range.bytes.length) return "";
    return hexRow(range.bytes, row - range.offset / 16, range.offset);
  };
  return (
    <div data-file-preview="hex" className="flex min-h-0 flex-1 flex-col">
      <p className="flex-none border-b border-border-subtle px-3 py-1.5 text-xs text-secondary">
        {t("Binary file")} · {formatBytes(stat.size)}
        {count * 16 < stat.size && ` · ${t("showing the first {size}", { size: formatBytes(count * 16) })}`}
      </p>
      {error && <Failure>{error}</Failure>}
      <div
        ref={scroller}
        tabIndex={0}
        role="document"
        aria-label={t("Bytes of {path}", { path: stat.path })}
        className="min-h-0 flex-1 overflow-auto font-mono text-xs leading-[18px] [--focus-outline-offset:-2px]"
      >
        <div className="relative w-max min-w-full" style={{ height: rows.getTotalSize() }}>
          {visible.map((item) => (
            <div key={item.key} className="absolute left-0 px-3 whitespace-pre" style={{ top: item.start, height: 18 }}>
              {line(item.index)}
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}
