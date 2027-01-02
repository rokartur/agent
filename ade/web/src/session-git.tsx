import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { useHotkey } from "@tanstack/react-hotkeys";
import { useQuery } from "@tanstack/react-query";
import { defaultRangeExtractor, useVirtualizer } from "@tanstack/react-virtual";
import { useCallback, useEffect, useEffectEvent, useId, useMemo, useRef, useState, type KeyboardEvent } from "react";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { sessionAction, type SessionReply } from "./ipc";
import { composing } from "./keys";

type Listing = NonNullable<SessionReply["git"]>;
type Checkout = Listing["checkouts"][number];
type FileChange = Checkout["files"][number];
type Row = { key: string; checkout: Checkout; file?: FileChange; position: number };
type Props = { session: string; initial: SessionReply & { git: Listing }; close: () => void };

function visibleRows(list: Listing, folded: Set<string>) {
  const rows: Row[] = [];
  list.checkouts.forEach((checkout, i) => {
    const key =
      checkout.path === "[private path]" ? JSON.stringify([checkout.path, i]) : JSON.stringify([checkout.path]);
    rows.push({ key, checkout, position: i + 1 });
    if (folded.has(key)) return;
    checkout.files.forEach((file, n) => {
      const identity = file.command ?? JSON.stringify([key, n]);
      rows.push({ key: identity, checkout, file, position: n + 1 });
    });
  });
  return rows;
}

/** All paths in this view belong to the attached CLI, including a remote host.
 * Only the CLI's read-only, path-checked /git diff command can open a preview. */
export function SessionGitPanel({ session, initial, close }: Props) {
  const t = useTranslation();
  const tree = useRef<HTMLDivElement>(null);
  const popup = useRef<HTMLDivElement>(null);
  const patch = useRef<HTMLPreElement>(null);
  const instance = useId();
  const [folded, setFolded] = useState<Set<string>>(() => new Set());
  const [selection, select] = useState({ key: "", index: 0 });
  const [opened, open] = useState<FileChange | null>(null);
  const [copy, setCopy] = useState<"working" | "done" | "failed">();
  // The CLI answers one panel command of a window at a time and refuses the next. The list is read again every few
  // seconds, so a file clicked meanwhile waits for it, and the other way round.
  const last = useRef<Promise<unknown>>(Promise.resolve());
  const ask = (command: string) => {
    const reply = last.current.then(async () => {
      const start = performance.now();
      return { ...(await sessionAction(session, "command", command)), took: performance.now() - start };
    });
    last.current = reply.catch(() => {});
    return reply;
  };
  const listing = useQuery({
    queryKey: ["session-git", session, instance],
    initialData: { git: initial.git, text: initial.text, interval: 3000 },
    queryFn: async () => {
      const { git, text, took } = await ask("/git");
      if (!git) throw new Error(t("Close this panel and run /git again."));
      // Match the CLI sidebar: wait at least three seconds, and longer for slow repositories.
      return { git, text, interval: Math.max(3000, Math.ceil(took * 20)) };
    },
    refetchInterval: (query) => (query.state.error ? false : (query.state.data?.interval ?? false)),
    staleTime: 3000,
    retry: false,
    gcTime: 0,
  });
  const { git, text } = listing.data;
  const rows = useMemo(() => visibleRows(git, folded), [git, folded]);
  const found = rows.findIndex((row) => row.key === selection.key);
  const active = found >= 0 ? found : Math.min(rows.length - 1, selection.index);
  const selected = rows[active];
  const command = opened?.command;
  const present =
    !!command && git.checkouts.some((checkout) => checkout.files.some((file) => file.command === command));
  const preview = useQuery({
    queryKey: ["session-git-preview", session, instance, command],
    enabled: present,
    queryFn: async () => {
      if (!command?.startsWith("/git diff ")) throw new Error(t("Select an available file."));
      return (await ask(command)).text;
    },
    retry: false,
    gcTime: 0,
    refetchOnWindowFocus: false,
  });
  const refreshPreview = preview.refetch;
  useEffect(() => {
    if (!present) {
      open(null);
      return;
    }
    if (preview.dataUpdatedAt && preview.dataUpdatedAt < listing.dataUpdatedAt && !preview.isError)
      void refreshPreview({ cancelRefetch: false });
  }, [listing.dataUpdatedAt, present, preview.dataUpdatedAt, preview.isError, refreshPreview]);
  useEffect(() => {
    setCopy(undefined);
  }, [command, text, preview.data]);
  const height = 32;
  const virtual = useVirtualizer({
    count: rows.length,
    getScrollElement: () => tree.current,
    estimateSize: () => height,
    getItemKey: (index) => rows[index]!.key,
    overscan: 5,
    rangeExtractor(range) {
      const visible = defaultRangeExtractor(range);
      if (active >= 0 && !visible.includes(active)) {
        if (active < range.startIndex) visible.unshift(active);
        else visible.push(active);
      }
      return visible;
    },
  });
  const highlight = (index: number) => {
    const next = Math.max(0, Math.min(rows.length - 1, index));
    const row = rows[next];
    if (!row) return;
    select({ index: next, key: row.key });
    virtual.scrollToIndex(next, { align: "auto" });
    return row;
  };
  const choose = (index: number, activate = false) => {
    const row = highlight(index);
    if (!row) return;
    tree.current?.focus({ preventScroll: true });
    if (row.file) {
      if ((activate || opened) && row.file.command) open(row.file);
    } else if (activate && row.checkout.files.length) {
      const updated = new Set(folded);
      if (folded.has(row.key)) updated.delete(row.key);
      else updated.add(row.key);
      setFolded(updated);
    }
  };
  // One vertical wheel event moves one selection like the CLI's git_sidebar_mouse.
  // Leave the diff pane's independent scroll and zoom gestures alone.
  const wheel = useEffectEvent((event: WheelEvent) => {
    if (
      !rows.length ||
      !event.deltaY ||
      event.ctrlKey ||
      event.shiftKey ||
      event.metaKey ||
      event.defaultPrevented ||
      Math.abs(event.deltaX) > Math.abs(event.deltaY)
    )
      return;
    event.preventDefault();
    highlight(active + Math.sign(event.deltaY));
  });
  const bindTree = useCallback((element: HTMLDivElement | null) => {
    tree.current = element;
    if (!element) return;
    element.addEventListener("wheel", wheel, { passive: false });
    return () => {
      element.removeEventListener("wheel", wheel);
      tree.current = null;
    };
  }, []);
  const keys = (event: KeyboardEvent<HTMLDivElement>) => {
    if (composing(event.nativeEvent) || event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
    switch (event.key) {
      case "Home":
        choose(0);
        break;
      case "End":
        choose(rows.length - 1);
        break;
      case "ArrowUp":
        choose(active - 1);
        break;
      case "ArrowDown":
        choose(active + 1);
        break;
      case "ArrowLeft":
      case "ArrowRight":
        if (selected && !selected.file && folded.has(selected.key) === (event.key === "ArrowRight"))
          choose(active, true);
        break;
      case "Enter":
        if (!event.repeat) choose(active, true);
        break;
      case "PageUp":
      case "PageDown": {
        const direction = event.key === "PageUp" ? -1 : 1;
        if (patch.current) patch.current.scrollBy(0, direction * patch.current.clientHeight);
        else choose(active + direction * Math.max(1, Math.floor(event.currentTarget.clientHeight / height)));
        break;
      }
      default:
        return;
    }
    event.preventDefault();
  };
  useHotkey(
    "Q",
    (event) => {
      if (event.target instanceof Element && event.target.closest("input, textarea, select, [contenteditable=true]"))
        return;
      if (!event.repeat && !composing(event)) close();
    },
    // A tree normally owns printable keys for typeahead. Like the CLI, this
    // read-only tree reserves Q for closing the panel.
    { target: popup, requireReset: true, ignoreInputs: false },
  );
  const content = present ? preview.data : text;
  const copyText = async () => {
    if (!content || copy === "working") return;
    setCopy("working");
    try {
      await navigator.clipboard.writeText(content);
      setCopy("done");
    } catch {
      setCopy("failed");
    }
  };
  const error = listing.error ?? (present ? preview.error : null);
  return (
    <Dialog
      open
      onOpenChange={(shown, details) => {
        if (shown) return;
        if (details.reason === "escape-key") {
          if (details.event?.repeat) return;
          if (present) {
            open(null);
            tree.current?.focus();
            return;
          }
        }
        close();
      }}
    >
      <DialogPopup ref={popup} size="2xl" initialFocus={() => tree.current} data-testid="session-git">
        <DialogHeader title="/git" />
        <DialogBody className="p-0">
          <div className="grid h-[min(60vh,32rem)] min-h-0 grid-rows-2 sm:grid-cols-[minmax(16rem,35%)_1fr] sm:grid-rows-1">
            <div
              className="relative min-h-0 overflow-auto border-b border-border-subtle [--focus-outline-offset:-2px] sm:border-e sm:border-b-0"
              ref={bindTree}
              role="tree"
              tabIndex={0}
              aria-label={t("Repositories and worktrees")}
              aria-keyshortcuts="Q"
              aria-activedescendant={selected ? instance + "-" + active : undefined}
              onKeyDown={keys}
            >
              <div role="none" style={{ height: virtual.getTotalSize() }}>
                {virtual.getVirtualItems().map((item) => {
                  const { checkout, file, key, position } = rows[item.index]!;
                  const expanded = file || !checkout.files.length ? undefined : !folded.has(key);
                  const name =
                    checkout.repo +
                    " · " +
                    (checkout.branch || "HEAD") +
                    " · " +
                    (checkout.linked ? "worktree" : t("repository"));
                  return (
                    <div
                      key={item.key}
                      id={instance + "-" + item.index}
                      role="treeitem"
                      aria-level={file ? 2 : 1}
                      aria-expanded={expanded}
                      aria-posinset={position}
                      aria-setsize={file ? checkout.files.length : git.checkouts.length}
                      aria-selected={item.index === active}
                      aria-disabled={file && !file.command ? true : undefined}
                      title={file?.path ?? checkout.path}
                      className="absolute inset-x-0 top-0 flex cursor-pointer items-center gap-1.5 px-2 text-xs hover:bg-hover aria-selected:bg-selected"
                      style={{ height, transform: "translateY(" + item.start + "px)" }}
                      onClick={() => choose(item.index, true)}
                    >
                      {file ? (
                        <>
                          <span className="ms-4 min-w-4 font-mono text-secondary">{file.status.trim()}</span>
                          <span className="min-w-0 flex-1 truncate">{file.path}</span>
                          {file.added != null && file.removed != null && (
                            <span className="shrink-0 font-mono tabular-nums text-secondary">
                              +{file.added} −{file.removed}
                            </span>
                          )}
                        </>
                      ) : (
                        <>
                          <Icon
                            name={expanded === undefined ? "git-branch" : expanded ? "chevron-down" : "chevron-right"}
                            className="size-3.5 shrink-0"
                          />
                          <span className="min-w-0 flex-1 truncate font-medium">{name}</span>
                          <span className="shrink-0 tabular-nums text-secondary">
                            {checkout.files.length || t("Clean")}
                          </span>
                        </>
                      )}
                    </div>
                  );
                })}
              </div>
            </div>
            {present && opened ? (
              <section
                role="region"
                aria-label={t("Diff for {path}", { path: opened.path })}
                className="flex min-h-0 min-w-0 flex-col"
              >
                <h3
                  className="truncate border-b border-border-subtle px-4 py-2 text-xs font-medium"
                  title={opened.path}
                >
                  {opened.path}
                </h3>
                {preview.isPending ? (
                  <p role="status" className="m-auto text-sm text-secondary">
                    {t("Reading diff…")}
                  </p>
                ) : (
                  <pre
                    ref={patch}
                    tabIndex={0}
                    className="min-h-0 flex-1 overflow-auto p-4 font-mono text-xs leading-5 select-text"
                  >
                    {preview.data}
                  </pre>
                )}
              </section>
            ) : (
              <p className="m-auto px-6 text-center text-sm text-secondary">
                {!rows.length
                  ? text
                  : selected?.file && !selected.file.command
                    ? t("This file name was withheld.")
                    : t("Select a changed file to see its diff.")}
              </p>
            )}
          </div>
          {error && (
            <p role="alert" className="px-4 py-2 text-sm text-danger">
              {String(error)}
            </p>
          )}
          {copy === "failed" && (
            <p role="alert" className="px-4 py-2 text-sm text-danger">
              {t("Could not write to the clipboard. Allow clipboard access and try again.")}
            </p>
          )}
          <div className="flex flex-wrap items-center justify-end gap-2 border-t border-border-subtle p-3">
            <span className="me-auto text-xs text-secondary">{t("← → Fold · Enter Open · Q Close")}</span>
            <Button
              size="sm"
              variant="ghost"
              disabled={listing.isFetching || preview.isFetching}
              onClick={() => {
                void listing.refetch();
                if (present && preview.isError) void preview.refetch();
              }}
            >
              {t("Refresh")}
            </Button>
            <Button
              size="sm"
              variant="secondary"
              disabled={!content || copy === "working"}
              onClick={() => void copyText()}
            >
              {copy === "done" ? t("Copied") : copy === "failed" ? t("Retry copy") : t("Copy")}
            </Button>
            <Button size="sm" onClick={close}>
              {t("Done")}
            </Button>
          </div>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}
