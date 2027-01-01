import { useQuery, useQueryClient } from "@tanstack/react-query";
import { cn } from "cn";
import { lazy, Suspense, useEffect, useMemo, useRef, useState, type ComponentProps, type ReactNode } from "react";
import { OpenInPicker } from "./external-editor";
import { breadcrumbs } from "./file-explorer";
import { ExplorerColumn, FileExplorer } from "./file-explorer-pane";
import { SaveFile } from "./file-download";
import {
  ArchiveViewer,
  DatabaseViewer,
  FontViewer,
  HexViewer,
  HtmlViewer,
  ImageViewer,
  MarkdownViewer,
  MediaViewer,
  MermaidViewer,
  NotebookViewer,
  PdfViewer,
  type OpenPath,
} from "./file-preview";
import { previewReadAll, previewStat, readFailed, type PreviewStat } from "./file-preview-ipc";
import { fileVersion, refresher, useSessionListing } from "./file-listing";
import { RemoteFiles } from "./file-remote";
import {
  delimiterOf,
  isRenderable,
  LARGE_TEXT_MAX_BYTES,
  previewKind,
  renderedModeOf,
  type RenderedMode,
} from "./file-preview-kind";
import { LargeTextViewer, TableViewer } from "./file-preview-text";
import { Icon, IconButton } from "./icon";
import { useTranslation } from "./internationalization";
import { watchFiles, type SessionInfo } from "./ipc";

export { fileTree } from "./file-explorer";

/** The editor and CodeMirror load with the first file opened for editing, not with the window. The tab starts the
 * download as it shows, so a file picked from it opens without waiting for it. */
const loadEditor = () => import("./file-editor");
const FileEditor = lazy(async () => ({ default: (await loadEditor()).FileEditor }));

/** The files tab (T3's FileBrowserPanel and FilePreviewPanel): the session folder's tree with its git status; a picked
 * file opens in its viewer or in the editor, with breadcrumbs, the rendered/source toggle, copy and "Open in". */
/** A file quick open asks this tab to show; a new request object opens it again. */
export type OpenFile = { path: string; line?: number; column?: number; preview?: boolean };

/** Past this a text file opens in the large text viewer instead of the editor (files.rs `EDITOR_LIMIT`). */
const EDITOR_LIMIT = 4 << 20;
const EXPLORER_OPEN_KEY = "ade.files.explorerOpen";
const WRAP_KEY = "ade.files.wordWrap";

function enabled(key: string) {
  try {
    return localStorage.getItem(key) !== "false";
  } catch {
    return true;
  }
}

/** The file each session's tab shows, for `mod+o` (`editor.openFavorite`) to open in the favorite editor. */
const shown = new Map<string, string>();
export const activeFilesPath = (session: string) => shown.get(session);

/** T3's defaults: Markdown opens as source, HTML and tables rendered (`useLocalStorage` per device). */
const RENDER_DEFAULTS: Record<RenderedMode, boolean> = { markdown: false, html: true, table: true, mermaid: true };
/** In the dialog of a link Markdown is there to be read; the tabs remember their own way. */
const renderKey = (mode: RenderedMode, inDialog: boolean) =>
  `ade.files.render${mode[0]!.toUpperCase()}${mode.slice(1)}${inDialog && mode === "markdown" ? "InDialog" : ""}`;

export function rendersFirst(mode: RenderedMode, inDialog: boolean): boolean {
  const byDefault = inDialog || RENDER_DEFAULTS[mode];
  try {
    const saved = localStorage.getItem(renderKey(mode, inDialog));
    return saved === null ? byDefault : saved === "true";
  } catch {
    return byDefault;
  }
}

function useRenderPreference(mode: RenderedMode | null, inDialog: boolean): [boolean, (value: boolean) => void] {
  const read = () => mode !== null && rendersFirst(mode, inDialog);
  const [value, setValue] = useState(read);
  const [forMode, setForMode] = useState(mode);
  if (forMode !== mode) {
    setForMode(mode);
    setValue(read());
  }
  return [
    value,
    (next) => {
      setValue(next);
      try {
        if (mode) localStorage.setItem(renderKey(mode, inDialog), String(next));
      } catch {
        // Kept for this view only.
      }
    },
  ];
}

export function FilesTab({
  session,
  request,
  onMention,
  openInTab,
  openDocumentInBrowser,
  onActiveFileChange,
  visible,
  inDialog = false,
}: {
  session: SessionInfo;
  request?: OpenFile;
  onMention?: (path: string) => void;
  openInTab?: (file: OpenFile) => void;
  /** Receives only a session-relative path for the sandboxed HTML viewer, never a browser navigation URL. */
  openDocumentInBrowser?: (path: string) => void;
  /** A request may update the tab title. Only navigation originates a new workspace location. */
  onActiveFileChange?: (file: OpenFile | null, origin: "request" | "navigation") => void;
  visible: boolean;
  /** The dialog of a link (file-link-dialog.tsx): it shows files alone, and folders open in the side panel. */
  inDialog?: boolean;
}) {
  const { listing, remote, cwd } = useSessionListing(session, visible);
  const client = useQueryClient();
  const [open, setOpen] = useState<OpenFile | null>(request ?? null);
  const announced = useRef<string | null>(null);
  useEffect(() => {
    const path = open?.path ?? null;
    if (path === announced.current) return;
    announced.current = path;
    onActiveFileChange?.(open, open && open === request ? "request" : "navigation");
  }, [open, onActiveFileChange, request]);
  const [taken, setTaken] = useState(request);
  const [expanded, setExpanded] = useState<string[]>([]);
  const [explorerOpen, setExplorerOpen] = useState(() => !inDialog && enabled(EXPLORER_OPEN_KEY));
  if (request !== taken) {
    setTaken(request);
    if (request) setOpen(request);
  }
  useEffect(() => {
    // A failed download shows where the editor would open.
    if (visible && !remote) loadEditor().catch(() => undefined);
  }, [visible, remote]);
  const [revision, setRevision] = useState(0);
  useEffect(() => {
    if (!visible || remote || listing.isError) return;
    // A hidden editor can miss changes while its root has no listeners.
    setRevision((n) => n + 1);
    const list = refresher(client, ["listing", session.id]);
    return watchFiles(session.id, (listed) => {
      setRevision((n) => n + 1);
      if (listed) list();
    });
  }, [session.id, client, visible, listing.isError, remote, cwd]);
  useEffect(() => {
    if (!visible) return;
    if (open) shown.set(session.id, open.path);
    else shown.delete(session.id);
    return () => {
      if (shown.get(session.id) === open?.path) shown.delete(session.id);
    };
  }, [open, session.id, visible]);
  const paths = useMemo(() => {
    const data = listing.data;
    if (!data) return [];
    if ("folders" in data && Array.isArray(data.folders)) return data.paths.concat(data.folders);
    return data.paths;
  }, [listing.data]);
  const changes = listing.data?.changes ?? {};
  const listingError = listing.isError ? String(listing.error) : undefined;
  const openFolder = (folder: string) => {
    if (inDialog) return openInTab?.({ path: folder || "." });
    // A crumb or a folder link: back to the tree with that folder and its parents open.
    const parts = folder.split("/").filter(Boolean);
    const ids = parts.map((_, i) => `${parts.slice(0, i + 1).join("/")}/`);
    setExpanded((current) => [...new Set([...current, ...ids])]);
    setOpen(null);
  };
  const explorer = (
    <FileExplorer
      session={session.id}
      cwd={cwd}
      remote={remote}
      onMention={onMention}
      openInTab={openInTab}
      onPreview={(path) => setOpen({ path, preview: true })}
      project={cwd.split(/[\\/]/).filter(Boolean).pop() ?? "Project"}
      refreshing={listing.isFetching}
      onRefresh={() => {
        setRevision((n) => n + 1);
        void listing.refetch();
      }}
      paths={paths}
      changes={changes}
      selected={open?.path ?? null}
      expanded={expanded}
      onExpandedChange={setExpanded}
      onOpen={(path) => setOpen({ path })}
      error={listingError}
    />
  );
  if (remote)
    return (
      <RemoteFiles
        key={JSON.stringify([session.id, session.remote_host, cwd, open?.path])}
        session={session}
        file={open}
        visible={visible}
        explorer={explorer}
        granted={
          !!listing.data &&
          "permissions" in listing.data &&
          Array.isArray(listing.data.permissions) &&
          listing.data.permissions.includes("filesystem:write")
        }
        truncated={!!listing.data && "truncated" in listing.data && listing.data.truncated === true}
        inDialog={inDialog}
        onBack={() => setOpen(null)}
      />
    );
  if (!open) return explorer;
  return (
    <OpenedFile
      key={open.path}
      session={session}
      file={open}
      uncommitted={changes[open.path] === "U" || changes[open.path] === "A"}
      revision={revision}
      explorer={explorerOpen ? explorer : null}
      openDocumentInBrowser={openDocumentInBrowser}
      explorerOpen={explorerOpen}
      inDialog={inDialog}
      onToggleExplorer={() => {
        setExplorerOpen(!explorerOpen);
        if (inDialog) return;
        try {
          localStorage.setItem(EXPLORER_OPEN_KEY, String(!explorerOpen));
        } catch {
          /* Kept for this window. */
        }
      }}
      onBack={() => setOpen(null)}
      onFolder={openFolder}
      onOpenPath={(path, line, column) => setOpen({ path, line, column })}
    />
  );
}

function OpenedFile({
  session,
  file,
  uncommitted,
  revision,
  explorer,
  openDocumentInBrowser,
  explorerOpen,
  inDialog,
  onToggleExplorer,
  onBack,
  onFolder,
  onOpenPath,
}: {
  session: SessionInfo;
  file: OpenFile;
  uncommitted: boolean;
  revision: number;
  explorer: ReactNode;
  openDocumentInBrowser?: (path: string) => void;
  explorerOpen: boolean;
  inDialog: boolean;
  onToggleExplorer: () => void;
  onBack: () => void;
  onFolder: (folder: string) => void;
  onOpenPath: OpenPath;
}) {
  const t = useTranslation();
  const stat = useQuery({
    queryKey: ["preview-stat", session.id, file.path],
    queryFn: () => previewStat(session.id, file.path),
    retry: false,
    gcTime: 0,
    // The viewers read again only after this answers, and TanStack would hold it back while the computer is offline.
    networkMode: "always",
  });
  // Keep the editor mounted when a previously readable file disappears. Losing the
  // last successful stat here would also drop its undo history and conflict actions.
  const previous = useRef(revision);
  const client = useQueryClient();
  const refresh = useMemo(
    () => refresher(client, ["preview-stat", session.id, file.path]),
    [client, session.id, file.path],
  );
  useEffect(() => {
    if (previous.current === revision) return;
    previous.current = revision;
    refresh();
  }, [revision, refresh]);
  const mode = renderedModeOf(file.path);
  const [renderPreferred, setRenderPreferred] = useRenderPreference(mode, inDialog);
  // A link to a line shows the source until the reader picks the rendered view (T3's reveal handling).
  const [view, setView] = useState<{ target: OpenFile; render: boolean } | null>(null);
  const [wrap, setWrap] = useState(() => enabled(WRAP_KEY));
  const [copied, setCopied] = useState(false);
  const [copyError, setCopyError] = useState(false);
  const data = stat.data;
  // A read begins by forgetting the last failure. Until it ends the file is still missing, so its editor stays.
  const absent = stat.isError && /does not exist/.test(String(stat.error));
  const [missing, setMissing] = useState(absent);
  if (!stat.isPending && missing !== absent) setMissing(absent);
  useEffect(() => {
    // A folder link lands in the tree.
    if (data?.directory) onFolder(data.path);
  }, [data, onFolder]);
  const kind = previewKind(file.path);
  // The editor reads by the path it was asked for, the other viewers by the one the host answered with.
  const unread = stat.isError || readFailed(session.id, file.path) || (!!data && readFailed(session.id, data.path));
  const wantsRender =
    view?.target === file ? view.render : file.preview || (renderPreferred && file.line === undefined);
  const rendered = mode !== null && !!wantsRender && data !== undefined && isRenderable(file.path, data.size);
  const textual =
    data !== undefined &&
    !data.binary &&
    !["image", "video", "audio", "pdf", "font", "archive", "sqlite"].includes(kind);
  const canCopy = textual && !stat.isError && data !== undefined && data.size <= EDITOR_LIMIT;
  const crumbs = breadcrumbs(session.cwd.split(/[\\/]/).filter(Boolean).pop() ?? "Files", file.path);
  const toggleLabel = mode
    ? {
        html: rendered ? "Show HTML source" : "Show rendered page",
        markdown: rendered ? "Show markdown source" : "Show rendered Markdown",
        table: rendered ? "Show source" : "Show table",
        mermaid: rendered ? "Show Mermaid source" : "Show rendered diagram",
      }[mode]
    : "";
  return (
    <div className="relative flex h-full flex-col" data-file-view={file.path}>
      <div
        data-file-toolbar=""
        className="flex min-w-0 h-10 flex-none items-center gap-1 border-b border-border-subtle px-2"
      >
        {!inDialog && <IconButton label="Back to the files" icon="chevron-left" onClick={onBack} />}
        <nav aria-label={t("Breadcrumbs")} className="min-w-0 flex-1 overflow-hidden">
          <ol className="flex min-w-0 items-center gap-0.5 text-xs">
            {crumbs.map((crumb, index) => {
              const last = index === crumbs.length - 1;
              return (
                <li
                  key={crumb.path}
                  className={cn("flex min-w-0 items-center gap-0.5", last ? "shrink" : "shrink-[2]")}
                >
                  {index > 0 && <Icon name="chevron-right" className="size-3 text-muted" />}
                  {last ? (
                    <span aria-current="page" className="truncate" title={file.path}>
                      {crumb.label}
                    </span>
                  ) : (
                    <button
                      type="button"
                      className="truncate rounded px-0.5 text-secondary hover:bg-surface-muted hover:text-foreground"
                      onClick={() => onFolder(crumb.path)}
                    >
                      {crumb.label}
                    </button>
                  )}
                </li>
              );
            })}
          </ol>
        </nav>
        <div className="shrink-0">
          <OpenInPicker
            session={session.id}
            path={file.path}
            line={file.line}
            column={file.column}
            blockDefaultApp={data?.executable !== false}
            displayMode="toolbar"
          />
        </div>
        {canCopy && !rendered && kind !== "notebook" && (
          <IconButton
            label={wrap ? "Disable word wrap" : "Enable word wrap"}
            pressed={wrap}
            icon="redo-2"
            onClick={() => {
              setWrap(!wrap);
              try {
                localStorage.setItem(WRAP_KEY, String(!wrap));
              } catch {
                /* Kept in this view. */
              }
            }}
          />
        )}
        {mode !== null && data && isRenderable(file.path, data.size) && (
          <IconButton
            label={toggleLabel}
            icon={rendered ? "file-text" : "eye"}
            pressed={rendered}
            onClick={() => {
              setRenderPreferred(!rendered);
              setView({ target: file, render: !rendered });
            }}
          />
        )}
        {canCopy && (
          <IconButton
            label={copied ? t("Copied") : "Copy contents"}
            icon={copied ? "check" : "copy"}
            onClick={() => {
              setCopyError(false);
              void previewReadAll(session.id, data.path, data.size)
                .then((bytes) => navigator.clipboard.writeText(new TextDecoder().decode(bytes)))
                .then(() => {
                  setCopied(true);
                  setTimeout(() => setCopied(false), 1500);
                })
                .catch(() => setCopyError(true));
            }}
          />
        )}
        {openDocumentInBrowser && kind === "html" && canCopy && (
          <IconButton
            label="Open file in preview browser"
            icon="globe"
            onClick={() => openDocumentInBrowser(file.path)}
          />
        )}
        {data && !data.directory && !stat.isError && kind !== "pdf" && (
          <SaveFile session={session.id} path={data.path} />
        )}
        <IconButton
          label={explorerOpen ? "Hide file explorer" : "Show file explorer"}
          icon={explorerOpen ? "panel-right-close" : "panel-right-open"}
          pressed={explorerOpen}
          onClick={onToggleExplorer}
        />
      </div>
      {copyError && (
        <p role="alert" className="px-2 text-xs text-danger">
          {t("Could not copy the file contents. Try again.")}
        </p>
      )}
      <div className="flex min-h-0 flex-1 overflow-hidden">
        <div className="flex min-w-0 flex-1 flex-col overflow-hidden" data-file-content="">
          {!data && stat.isError && !missing ? (
            <p role="alert" className="p-4 text-sm text-danger">
              {String(stat.error)}
            </p>
          ) : !data && !missing ? (
            <p role="status" className="p-4 text-sm text-secondary">
              {t("Loading…")}
            </p>
          ) : (
            <Viewer
              session={session.id}
              stat={data}
              file={file}
              uncommitted={uncommitted}
              kind={kind}
              rendered={rendered}
              wrap={wrap}
              revision={fileVersion(unread, data?.changed_ms, revision)}
              event={revision}
              onOpenPath={onOpenPath}
              onClose={onBack}
            />
          )}
        </div>
        {explorer && <ExplorerColumn>{explorer}</ExplorerColumn>}
      </div>
    </div>
  );
}

function Viewer({
  session,
  stat,
  file,
  uncommitted,
  kind,
  rendered,
  wrap,
  revision,
  event,
  onOpenPath,
  onClose,
}: {
  session: string;
  stat: PreviewStat | undefined;
  file: OpenFile;
  uncommitted: boolean;
  kind: ReturnType<typeof previewKind>;
  rendered: boolean;
  wrap: boolean;
  revision: number;
  event: number;
  onOpenPath: OpenPath;
  onClose: () => void;
}) {
  const t = useTranslation();
  // An absent file can still have a recovery draft at startup.
  if (!stat)
    return <Editor key={file.path} session={session} file={file} wrap={wrap} revision={revision} onClose={onClose} />;
  if (stat.directory) return null;
  switch (kind) {
    case "image":
      return <ImageViewer session={session} stat={stat} revision={revision} />;
    case "video":
    case "audio":
      return <MediaViewer session={session} stat={stat} revision={revision} kind={kind} />;
    case "pdf":
      return <PdfViewer session={session} stat={stat} revision={revision} />;
    case "font":
      return <FontViewer session={session} stat={stat} revision={revision} />;
    case "notebook":
      if (!stat.binary)
        return <NotebookViewer session={session} stat={stat} revision={revision} onOpenPath={onOpenPath} />;
      break;
    case "sqlite":
      return <DatabaseViewer session={session} stat={stat} revision={revision} />;
    case "archive":
      return <ArchiveViewer session={session} stat={stat} revision={revision} />;
  }
  if (rendered && kind === "markdown")
    return <MarkdownViewer session={session} stat={stat} revision={revision} onOpenPath={onOpenPath} />;
  if (rendered && kind === "html") return <HtmlViewer session={session} stat={stat} revision={revision} />;
  if (rendered && kind === "mermaid") return <MermaidViewer session={session} stat={stat} revision={revision} />;
  const delimiter = delimiterOf(stat.path);
  if (rendered && kind === "table" && delimiter)
    return (
      <TableViewer session={session} revision={revision} size={stat.size} path={stat.path} delimiter={delimiter} />
    );
  if (stat.binary) return <HexViewer session={session} stat={stat} revision={revision} />;
  if (stat.size > EDITOR_LIMIT) {
    if (stat.size > LARGE_TEXT_MAX_BYTES)
      return (
        <p role="alert" className="p-4 text-sm text-danger">
          {t("{path} is over 256 MiB, too large to preview here. Open it in an editor or reveal it.", {
            path: stat.path,
          })}
        </p>
      );
    return <LargeTextViewer session={session} path={stat.path} size={stat.size} revision={revision} line={file.line} />;
  }
  return (
    <Editor
      key={stat.path}
      session={session}
      file={file}
      uncommitted={uncommitted}
      wrap={wrap}
      // Windows can keep a file's old time while a program writes it. The other viewers compare the size too.
      revision={`${revision}:${stat.size}`}
      event={event}
      onClose={onClose}
    />
  );
}

/** The editor once its code has loaded (`loadEditor`). */
function Editor(props: ComponentProps<typeof FileEditor>) {
  const t = useTranslation();
  return (
    <Suspense
      fallback={
        <p role="status" className="p-4 text-sm text-secondary">
          {t("Loading…")}
        </p>
      }
    >
      <FileEditor {...props} />
    </Suspense>
  );
}
