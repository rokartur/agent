// The file tree of the Files tab (T3's FileBrowserPanel and FileExplorerPane): git status per row and rolled up per
// folder, a filter, the file menu (Open, Reveal, Open with) and dragging a row into the composer as an `@` mention.
import type { ContextMenuItem } from "@rokartur/ui/context-menu";
import { Menu, MenuContent, MenuItem, MenuSub, MenuSubContent, MenuSubTrigger } from "@rokartur/ui/menu";
import { createMenuController } from "@ui-sdk/react/menu";
import { TreeView } from "@rokartur/ui/tree-view";
import { cn } from "cn";
import { useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { fileMenuItems, failureText, runFileMenuAction, useEditors, type FileMenuAction } from "./external-editor";
import {
  FILE_MENTION_DRAG_TYPE,
  fileTree,
  filterPaths,
  folderStatus,
  mentionFromTreePath,
  mentionsForDrag,
  selectedRange,
  statusLabel,
  treeOrder,
} from "./file-explorer";
import { droppedPaths, hasFiles } from "./file-drop";
import { Icon, IconButton } from "./icon";
import { FileGlyph } from "./file-glyph";
import { previewStat } from "./file-preview-ipc";
import { previewKind } from "./file-preview-kind";
import { useFileDownload } from "./file-download";
import { importFiles } from "./ipc";
import "./file-explorer.css";
import { useTranslation } from "./internationalization";

const STATUS_COLOR: Record<string, string> = {
  A: "text-success",
  U: "text-success",
  M: "text-warning",
  D: "text-danger",
  "!": "text-danger",
};

/** Every folder id above `paths`, for a filtered tree that shows its matches open. */
function foldersOf(paths: readonly string[]) {
  const folders = new Set<string>();
  for (const path of paths) {
    const parts = path.split("/");
    for (let i = 1; i < parts.length; i++) folders.add(`${parts.slice(0, i).join("/")}/`);
  }
  return [...folders];
}

const OPEN_FOLDER_MS = 600;

/** Where a drop on `element` lands: the row's folder, the folder a file's row is in, or "" for the root. */
function folderAt(element: Element) {
  const row = element.closest('[role="treeitem"]')?.querySelector<HTMLElement>("[data-item-path]");
  const path = row?.dataset.itemPath ?? "";
  return path.slice(0, path.lastIndexOf("/") + 1);
}

/** Opens the menu for the row under the pointer, or the focused row on the menu key or shift+F10. */
function MenuHost({
  onTarget,
  items,
  children,
}: {
  onTarget: (path: string) => void;
  items: ContextMenuItem[];
  children: ReactNode;
}) {
  const t = useTranslation();
  const [controller] = useState(() => createMenuController<string>());
  const restore = useRef<HTMLElement | null>(null);
  const show = (event: React.MouseEvent | React.KeyboardEvent, point?: { x: number; y: number }) => {
    const row = event.target instanceof Element ? event.target.closest<HTMLElement>('[role="treeitem"]') : null;
    const path = row?.querySelector("[data-item-path]")?.getAttribute("data-item-path");
    if (!row || !path) return;
    event.preventDefault();
    event.stopPropagation();
    restore.current = point ? null : row;
    onTarget(path);
    void controller.open({ payload: path, anchor: point ?? row });
  };
  const editorItems = items.filter((item) => item.id.startsWith("editor:"));
  const renderItem = (item: ContextMenuItem) => (
    <MenuItem key={item.id} value={item.id} label={item.label} disabled={item.disabled}>
      {item.id === "open" && <Icon name="pencil" className="size-4 text-secondary" />}
      {item.id === "reveal-in-folder" && <Icon name="folder-open" className="size-4 text-secondary" />}
      {item.label}
    </MenuItem>
  );
  return (
    <>
      <div
        className="min-h-0 flex-1 overflow-y-auto px-2"
        onContextMenu={(event) => show(event, { x: event.clientX, y: event.clientY })}
        onKeyDownCapture={(event) => {
          if (event.key === "ContextMenu" || (event.key === "F10" && event.shiftKey)) show(event);
        }}
      >
        {children}
      </div>
      <Menu
        controller={controller}
        onAction={(value) => {
          const item = items.find((item) => item.id === value);
          if (item && !item.disabled) item.onSelect?.();
        }}
      >
        <MenuContent
          className="file-actions"
          aria-label="File actions"
          sideOffset={0}
          collisionPadding={4}
          finalFocus={() => (restore.current?.isConnected ? restore.current : null)}
        >
          {items.map((item) =>
            !item.id.startsWith("editor:")
              ? renderItem(item)
              : item === editorItems[0] && (
                  <MenuSub key="open-with">
                    <MenuSubTrigger>{t("Open with")}</MenuSubTrigger>
                    <MenuSubContent className="file-actions" aria-label={t("Open with")}>
                      {editorItems.map(renderItem)}
                    </MenuSubContent>
                  </MenuSub>
                ),
          )}
        </MenuContent>
      </Menu>
    </>
  );
}

export function FileExplorer({
  session,
  cwd,
  remote = false,
  onMention,
  openInTab,
  onPreview,
  project,
  onRefresh,
  refreshing,
  paths,
  changes,
  selected,
  expanded,
  onExpandedChange,
  onOpen,
  error,
}: {
  session: string;
  cwd: string;
  remote?: boolean;
  onMention?: (path: string) => void;
  openInTab?: (file: { path: string }) => void;
  onPreview: (path: string) => void;
  project: string;
  onRefresh: () => void;
  refreshing: boolean;
  paths: string[];
  changes: Record<string, string>;
  selected: string | null;
  expanded: string[];
  onExpandedChange: (ids: string[]) => void;
  onOpen: (path: string) => void;
  error?: string;
}) {
  const t = useTranslation();
  const [query, setQuery] = useState("");
  const shown = useMemo(() => filterPaths(paths, query), [paths, query]);
  const nodes = useMemo(() => fileTree(shown), [shown]);
  const editors = useEditors(remote);
  const download = useFileDownload(session);
  const [target, setTarget] = useState<{
    path: string;
    session: string;
    executable: boolean;
    directory?: boolean;
    error?: string;
  } | null>(null);
  const [failure, setFailure] = useState("");
  // Never reuse a previous item's permission while the selected path is being checked.
  // Rust checks the current path again before launching the system's default app.
  const inspect = (path: string | null) => {
    setFailure("");
    if (!path) return setTarget(null);
    const request = { session, path: path.replace(/\/$/, ""), executable: true };
    if (remote) return setTarget({ ...request, directory: path.endsWith("/") });
    setTarget(request);
    void previewStat(session, request.path).then(
      ({ executable, directory }) =>
        setTarget((old) => (old === request ? { ...request, executable, directory } : old)),
      (error) => setTarget((old) => (old === request ? { ...request, error: String(error) } : old)),
    );
  };
  const [dropFolder, setDropFolder] = useState<string | null>(null);
  const [copies, setCopies] = useState(0);
  useEffect(() => {
    if (!dropFolder || expanded.includes(dropFolder)) return;
    const timer = setTimeout(() => onExpandedChange([...expanded, dropFolder]), OPEN_FOLDER_MS);
    return () => clearTimeout(timer);
  }, [dropFolder, expanded, onExpandedChange]);
  const copyDropped = async (folder: string, sources: string[]) => {
    setFailure("");
    if (folder) onExpandedChange([...new Set([...expanded, folder])]);
    setCopies((n) => n + 1);
    try {
      const left = await importFiles(session, folder, sources);
      const more = left.length > 3 ? ` and ${left.length - 3} more` : "";
      if (left.length) setFailure(`Not copied, already there or a link: ${left.slice(0, 3).join(", ")}${more}`);
    } catch (error) {
      setFailure(String(error));
    }
    setCopies((n) => n - 1);
    onRefresh();
  };
  const issue = failure || target?.error;
  const filtering = query.trim().length > 0;
  const allFolders = useMemo(() => foldersOf(shown), [shown]);
  const expandedIds = filtering ? allFolders : expanded;
  const order = useMemo(() => treeOrder(nodes, expandedIds), [nodes, expandedIds]);
  const surface = useRef<HTMLDivElement>(null);
  const anchor = useRef<string | null>(null);
  const [picked, setPicked] = useState<ReadonlySet<string>>(() => new Set(selected ? [selected] : []));
  const visibleSelection = useMemo(() => order.filter((path) => picked.has(path)), [order, picked]);
  // The kit handles roving focus and expansion, and exposes only single
  // selection. Keep the rendered tree's ARIA state in sync with range gestures.
  useLayoutEffect(() => {
    const tree = surface.current?.querySelector('[role="tree"]');
    if (!tree) return;
    tree.setAttribute("aria-multiselectable", "true");
    for (const child of tree.querySelectorAll<HTMLElement>("[data-item-path]")) {
      const path = child.dataset.itemPath!;
      child.closest('[role="treeitem"]')?.setAttribute("aria-selected", String(picked.has(path)));
    }
  }, [order, picked, error]);
  const selectRows = (event: React.MouseEvent | React.KeyboardEvent) => {
    const row = event.target instanceof Element ? event.target.closest<HTMLElement>('[role="treeitem"]') : null;
    const id = row?.querySelector<HTMLElement>("[data-item-path]")?.dataset.itemPath;
    if (!id || !row) return;
    const modifier = event.metaKey || event.ctrlKey;
    const key = "key" in event ? event.key : "";
    if (key === "Escape" && visibleSelection.length) {
      anchor.current = null;
      setPicked(new Set());
    } else if (modifier && key.toLowerCase() === "a") {
      anchor.current = id;
      setPicked(new Set(order));
    } else if (event.shiftKey && (!key || key === " " || key === "ArrowDown" || key === "ArrowUp")) {
      const at = order.indexOf(id);
      const next = order[at + (key === "ArrowUp" ? -1 : key === "ArrowDown" ? 1 : 0)] ?? id;
      anchor.current ??= id;
      const range = selectedRange(order, anchor.current, next);
      setPicked(new Set(modifier ? [...visibleSelection, ...range] : range));
      if (next !== id)
        surface.current
          ?.querySelector<HTMLElement>(`[data-item-path="${CSS.escape(next)}"]`)
          ?.closest<HTMLElement>('[role="treeitem"]')
          ?.focus();
    } else if (modifier && (!key || key === " ")) {
      anchor.current = id;
      const paths = new Set(visibleSelection);
      if (!paths.delete(id)) paths.add(id);
      setPicked(paths);
    } else return;
    event.preventDefault();
    event.stopPropagation();
  };
  const canCollapse = expandedIds.length > 0;
  const toggleLabel = canCollapse ? t("Collapse all folders") : t("Expand all folders");
  const items: ContextMenuItem[] =
    target?.session === session && editors.data
      ? fileMenuItems(editors.data, target).map((item) => ({
          id: item.id,
          label: item.label,
          disabled: item.disabled,
          onSelect: () => {
            setFailure("");
            runFileMenuAction(session, item.id as FileMenuAction, target.path).catch((error) =>
              setFailure(
                failureText(
                  error,
                  item.id.startsWith("editor:") ? item.id.slice(7) : "file-manager",
                  editors.data!.platform,
                ),
              ),
            );
          },
        }))
      : [];
  if (target?.session === session && target.directory === false) {
    if (!remote && previewKind(target.path) === "markdown")
      items.unshift({ id: "preview", label: t("Open preview"), onSelect: () => onPreview(target.path) });
    if (openInTab)
      items.unshift({ id: "tab", label: t("Open in new tab"), onSelect: () => openInTab({ path: target.path }) });
    if (!remote)
      items.push({
        id: "download",
        label: download.saving ? t("Preparing file…") : t("Download"),
        disabled: download.saving,
        onSelect: () => void download.save(target.path),
      });
  }
  if (target?.session === session) {
    const path = target.path;
    const copy = async (value: string) => {
      try {
        await navigator.clipboard.writeText(value);
        setFailure("");
      } catch {
        setFailure(t("Could not copy to the clipboard. Try again."));
      }
    };
    const separator = cwd.includes("\\") ? "\\" : "/";
    const absolute = cwd.replace(/[\\/]+$/, "") + separator + path.replaceAll("/", separator);
    items.push(
      { id: "copy-path", label: t("Copy path"), onSelect: () => void copy(absolute) },
      { id: "copy-mention", label: "Copy mention", onSelect: () => void copy(mentionFromTreePath(path) ?? "") },
      {
        id: "mention",
        label: t("Add to chat"),
        onSelect: () => {
          if (onMention) onMention(path);
          else setFailure("Open a chat for this project and try again.");
        },
      },
    );
  }
  return (
    <div
      data-drop-target={dropFolder === "" || undefined}
      onDragOver={(event) => {
        if (!hasFiles(event)) return;
        event.preventDefault();
        event.dataTransfer.dropEffect = remote ? "none" : "copy";
        if (!remote) setDropFolder(folderAt(event.target as Element));
      }}
      onDragLeave={(event) => {
        if (!event.currentTarget.contains(event.relatedTarget as Node | null)) setDropFolder(null);
      }}
      onDrop={(event) => {
        setDropFolder(null);
        if (!hasFiles(event)) return;
        event.preventDefault();
        if (remote) return;
        const folder = folderAt(event.target as Element);
        void droppedPaths(event.nativeEvent).then((paths) => copyDropped(folder, paths));
      }}
      className="relative flex h-full min-h-0 flex-col bg-[var(--background)]"
      role={selected ? undefined : "complementary"}
      aria-label={selected ? undefined : t("File explorer")}
      data-file-explorer=""
    >
      {download.message}
      <div className="mb-1 flex h-9 shrink-0 items-center gap-1 px-2 text-sm font-medium">
        <button
          type="button"
          className="grid size-6 shrink-0 place-items-center rounded-lg text-secondary hover:bg-surface-muted"
          title={t("Refresh workspace files")}
          aria-label={t("Refresh workspace files")}
          onClick={onRefresh}
        >
          <Icon name="refresh-cw" className={cn("size-3.5", refreshing && "motion-safe:animate-spin")} />
        </button>
        <input
          type="text"
          role="searchbox"
          aria-label={t("Search {project} files", { project })}
          placeholder={t("Search files")}
          value={query}
          spellCheck={false}
          onChange={(event) => setQuery(event.target.value)}
          onKeyDown={(event) => {
            if (event.key !== "Escape" || event.nativeEvent.isComposing || event.keyCode === 229) return;
            if (query || event.repeat) {
              event.stopPropagation();
              event.preventDefault();
              setQuery("");
            } else event.currentTarget.blur();
          }}
          className="h-[26px] min-w-0 flex-1 bg-transparent px-[9px] text-sm font-normal outline-none placeholder:text-secondary focus-visible:rounded-md focus-visible:bg-surface-muted"
        />
        <button
          type="button"
          title={toggleLabel}
          aria-label={toggleLabel}
          className="grid size-6 shrink-0 place-items-center rounded-lg text-secondary hover:bg-surface-muted disabled:opacity-50"
          disabled={!allFolders.length}
          onClick={() => {
            if (filtering) setQuery("");
            onExpandedChange(canCollapse ? [] : allFolders);
          }}
        >
          <Icon name="chevrons-up-down" className="size-3.5" />
        </button>
      </div>
      {error ? (
        <p role="alert" className="p-4 text-sm text-danger">
          {error}
        </p>
      ) : (
        <MenuHost onTarget={inspect} items={items}>
          <div ref={surface} onClickCapture={selectRows} onKeyDownCapture={selectRows}>
            <TreeView
              nodes={nodes}
              aria-label={t("{project} files", { project })}
              expandedIds={expandedIds}
              onExpandedChange={(ids) => !filtering && onExpandedChange(ids)}
              onSelect={(node) => {
                anchor.current = node.id;
                setPicked(new Set(node.children ? [] : [node.id]));
                if (!node.children) onOpen(node.id);
              }}
              renderItem={(row) => {
                const id = row.node.id;
                const status = row.node.children ? folderStatus(id, changes) : changes[id];
                return (
                  <>
                    <span
                      data-item-path={id}
                      data-drop-target={id === dropFolder || undefined}
                      aria-current={id === selected ? "page" : undefined}
                      draggable
                      onDragStart={(event) => {
                        event.dataTransfer.setData(FILE_MENTION_DRAG_TYPE, mentionsForDrag(id, visibleSelection));
                        event.dataTransfer.effectAllowed = "move";
                      }}
                      className="relative flex min-w-0 items-center gap-1.5"
                    >
                      {row.node.children ? (
                        <Icon
                          name={row.expanded ? "chevron-down" : "chevron-right"}
                          className="size-3.5 shrink-0 text-secondary"
                        />
                      ) : (
                        <FileGlyph name={row.node.label} />
                      )}
                      <span className="truncate">{row.node.label}</span>
                    </span>
                    {/* The label truncates as one inline run, so a space (also read as `name U`) parts the letter. */}
                    {status && " "}
                    {status && (
                      <span
                        title={statusLabel(status)}
                        className={cn("ml-auto pl-2 font-mono text-[10px]", STATUS_COLOR[status] ?? "text-secondary")}
                      >
                        {status}
                      </span>
                    )}
                  </>
                );
              }}
            />
          </div>
          {nodes.length === 0 && (
            <p className="p-3 text-sm text-secondary">{filtering ? t("No files match.") : t("No files.")}</p>
          )}
        </MenuHost>
      )}
      {copies > 0 && (
        <p role="status" className="flex-none border-t border-border-subtle px-3 py-1 text-xs text-secondary">
          {t("Copying…")}
        </p>
      )}
      {issue && (
        <div
          role="alert"
          className="flex flex-none items-center gap-2 border-t border-border-subtle px-3 py-1 text-xs text-danger"
        >
          <span className="min-w-0 flex-1 truncate" title={issue}>
            {issue}
          </span>
          <IconButton label={t("Dismiss")} icon="close" onClick={() => inspect(null)} />
        </div>
      )}
    </div>
  );
}

const MIN_WIDTH = 160;
const MAX_WIDTH = 560;
const CONTENT_MIN_WIDTH = 256;
const USUAL_WIDTH = 256;

function savedWidth(key: string) {
  try {
    const value = Number(localStorage.getItem(key));
    return Number.isFinite(value) && value >= MIN_WIDTH ? value : undefined;
  } catch {
    return undefined;
  }
}

/** The column of files beside an open file or a diff, whose width is kept per device under `widthKey`. Until it is
 * dragged it takes `part` of the row, up to 256 px. Arrow keys on the handle move it by 16 px, Home and End jump to the
 * limits. */
export function ExplorerColumn({
  label,
  resize,
  widthKey = "ade.files.explorerWidth",
  part = 1,
  children,
}: {
  label?: string;
  resize?: string;
  widthKey?: string;
  part?: number;
  children: ReactNode;
}) {
  const t = useTranslation();
  const [dragged, setWidth] = useState(() => savedWidth(widthKey));
  const [usual, setUsual] = useState(USUAL_WIDTH);
  const preferred = dragged ?? usual;
  const [maxWidth, setMaxWidth] = useState(MAX_WIDTH);
  const host = useRef<HTMLElement>(null);
  const drag = useRef<{ start: number; from: number } | null>(null);
  useLayoutEffect(() => {
    const row = host.current?.parentElement;
    if (!row) return;
    const measure = () => {
      if (!row.clientWidth) return;
      setMaxWidth(Math.max(MIN_WIDTH, Math.min(MAX_WIDTH, row.clientWidth - CONTENT_MIN_WIDTH)));
      setUsual(Math.min(USUAL_WIDTH, row.clientWidth * part));
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(row);
    return () => observer.disconnect();
  }, [part]);
  const width = Math.max(MIN_WIDTH, Math.min(preferred, maxWidth));
  const apply = (next: number) => {
    const clamped = Math.round(Math.max(MIN_WIDTH, Math.min(maxWidth, next)));
    setWidth(clamped);
    try {
      localStorage.setItem(widthKey, String(clamped));
    } catch {
      // The width is only remembered while storage works.
    }
  };
  return (
    <aside
      ref={host}
      aria-label={label ?? t("File explorer")}
      className="relative flex min-h-0 min-w-0 shrink-0 border-l border-border/60 bg-background"
      style={{ width }}
    >
      <div
        role="separator"
        aria-orientation="vertical"
        aria-label={resize ?? t("Resize file explorer")}
        aria-valuenow={width}
        aria-valuemin={MIN_WIDTH}
        aria-valuemax={maxWidth}
        tabIndex={0}
        className="absolute inset-y-0 left-0 z-10 w-1 touch-none cursor-col-resize focus-visible:bg-accent/40 hover:bg-border/60"
        onPointerDown={(event) => {
          if (!event.isPrimary || event.button !== 0) return;
          event.preventDefault();
          event.currentTarget.setPointerCapture(event.pointerId);
          drag.current = { start: event.clientX, from: width };
        }}
        onPointerMove={(event) => {
          if (drag.current && event.currentTarget.hasPointerCapture(event.pointerId))
            apply(drag.current.from + drag.current.start - event.clientX);
        }}
        onLostPointerCapture={() => {
          drag.current = null;
        }}
        onKeyDown={(event) => {
          if (event.altKey || event.ctrlKey || event.metaKey) return;
          const next = { ArrowLeft: width + 16, ArrowRight: width - 16, Home: MIN_WIDTH, End: maxWidth }[event.key];
          if (next === undefined) return;
          event.preventDefault();
          event.stopPropagation();
          apply(next);
        }}
      />
      <div className="min-w-0 flex-1">{children}</div>
    </aside>
  );
}
