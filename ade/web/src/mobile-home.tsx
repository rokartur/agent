// Home: the computer's sessions as its sidebar lists them, searchable and filtered by status, with the widgets placed
// here, and a new session started in the last project (MOB-06). A row swipes left to archive, with Undo; its menu
// offers the same, so a keyboard and a screen reader reach every action.
import { Badge } from "@rokartur/ui/badge";
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { EmptyStateBody, EmptyStateDescription, EmptyStateRoot, EmptyStateTitle } from "@rokartur/ui/empty-state";
import { Input } from "@rokartur/ui/input";
import { motionTokens } from "@rokartur/ui/motion";
import { SearchField } from "@rokartur/ui/search-field";
import { Textarea } from "@rokartur/ui/textarea";
import { useToastStack } from "@rokartur/ui/toast-stack";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { defaultRangeExtractor, useVirtualizer, type Range } from "@tanstack/react-virtual";
import { AnimatePresence, motion, useReducedMotion } from "motion/react";
import {
  memo,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type ReactNode,
} from "react";
import { ChoiceSelect } from "./choice-select";
import { Icon } from "./icon";
import {
  projects,
  renameSession,
  sendPrompt,
  setUnread,
  sidebar,
  startSession,
  type Listing,
  type Row,
  type Status,
  type View,
} from "./ipc";
import { neighbours, PENDING, PENDING_HINT, useFiling, useMove } from "./mobile-filing";
import { prefs, usePrefs } from "./mobile-prefs";
import { go } from "./mobile-routes";
import { aged, useConnection, useFilings, useKnown, useOutbox, useStaleAt } from "./mobile-runtime";
import { canOperate, offers, TERMINAL } from "./mobile-transport";
import { copyText, ScreenTitle, StaleNote, useMinute } from "./mobile-ui";
import { HomeWidgets } from "./mobile-widget-view";

/** As the desktop's sidebar names them (sidebar.tsx). */
export const STATUS_LABELS: Record<Status, string> = {
  needs_you: "Needs you",
  failed: "Failed",
  done: "Done",
  working: "Working",
  waiting: "Waiting",
  starting: "Starting",
  idle: "Idle",
  asleep: "Asleep",
};
const STATUS_TONES: Partial<Record<Status, "success" | "info" | "warning" | "danger">> = {
  needs_you: "warning",
  failed: "danger",
  done: "success",
  working: "info",
};
const CHIPS = ["Needs you", "Working", "Waiting", "Done", "Failed", "Idle"];

export type HomeView = { query: string; status: string | null; archived: boolean };

let view: HomeView = { query: "", status: null, archived: false };
const watchers = new Set<() => void>();

export function setHomeView(change: Partial<HomeView>) {
  view = { ...view, ...change };
  for (const watcher of watchers) watcher();
}

export function useHomeView(): HomeView {
  return useSyncExternalStore(
    (watcher) => {
      watchers.add(watcher);
      return () => void watchers.delete(watcher);
    },
    () => view,
    () => view,
  );
}

export function homeView(state: HomeView): View {
  return {
    by_project: false,
    show_archived: state.archived,
    show_hidden: false,
    status: state.status,
    agent: null,
    project: null,
    query: state.query,
    folded: [],
    crew_shown: [],
  };
}

/** The rows in the order the list shows them, which Cmd+1–9 follows. */
export function rowsOf(listing: Listing | undefined): Row[] {
  return (listing?.groups ?? []).flatMap((group) => group.rows);
}

export function HomeScreen({ compact = false, create }: { compact?: boolean; create: () => void }) {
  const state = useHomeView();
  const [typed, setTyped] = useState(state.query);
  useEffect(() => {
    const timer = setTimeout(() => setHomeView({ query: typed }), 200);
    return () => clearTimeout(timer);
  }, [typed]);
  const args = homeView(state);
  const listing = useQuery({ queryKey: ["sidebar", state], queryFn: () => sidebar(args) });
  const minutes = Math.max(0, Math.floor((useMinute() - listing.dataUpdatedAt) / 60_000));
  const stale = useStaleAt("sidebar", { view: args });
  const known = useKnown();
  const outbox = useOutbox(known?.host.id);
  const pending = new Set(useFilings(known?.host.id).map((filing) => filing.session));
  const groups = listing.data?.groups ?? [];
  const [sheet, setSheet] = useState({ id: "", open: false });
  const openSheet = useCallback((id: string) => setSheet({ id, open: true }), []);
  const sheetRow = useMemo(
    () => (sheet.id ? rowsOf(listing.data).find((row) => row.id === sheet.id) : undefined),
    [listing.data, sheet.id],
  );
  if (sheet.open && !sheetRow) setSheet({ id: "", open: false });
  const empty = listing.isSuccess && groups.every((group) => !group.rows.length);
  return (
    <section className="m-screen m-home" aria-labelledby="m-home-title">
      {!compact && (
        <ScreenTitle
          actions={
            <Button size="sm" variant="secondary" disabled={!canOperate(known, "start_session")} onClick={create}>
              <Icon name="plus" />
              New
            </Button>
          }
        >
          <span id="m-home-title">Sessions</span>
        </ScreenTitle>
      )}
      {compact && (
        <h2 id="m-home-title" className="sr-only">
          Sessions
        </h2>
      )}
      <div className="m-home-tools" data-home-search>
        <SearchField
          label="Search sessions"
          hideLabel
          placeholder="Search sessions"
          value={typed}
          onValueChange={setTyped}
        />
        <div className="m-chips" role="group" aria-label="Filter by status">
          {CHIPS.map((chip) => (
            <Button
              key={chip}
              variant="ghost"
              size="sm"
              className="m-chip"
              aria-pressed={state.status === chip}
              onClick={() => setHomeView({ status: state.status === chip ? null : chip })}
            >
              {chip}
            </Button>
          ))}
          <Button
            variant="ghost"
            size="sm"
            className="m-chip"
            aria-pressed={state.archived}
            onClick={() => setHomeView({ archived: !state.archived })}
          >
            Archived
          </Button>
        </div>
      </div>
      <StaleNote at={stale} what="the session list" />
      {outbox.length > 0 && (
        <Button
          variant="ghost"
          size="sm"
          className="m-outbox-line"
          onClick={() => go({ name: "session", id: outbox[0]!.session })}
        >
          <Icon name="send" />
          {outbox.length} message{outbox.length === 1 ? "" : "s"} waiting to send
        </Button>
      )}
      {!compact && !state.query && !state.status && !state.archived && <HomeWidgets />}
      {listing.isError && (
        <p role="alert" className="m-error">
          {String(listing.error)}
        </p>
      )}
      {listing.isPending && (
        <p role="status" className="m-loading">
          Loading sessions…
        </p>
      )}
      {(listing.data?.notices.length ?? 0) > 0 && (
        <ul className="m-notices" aria-label="Needs a look">
          {listing.data!.notices.map((notice) => (
            <li key={notice.id + notice.text}>
              <button type="button" className="m-notice" onClick={() => go({ name: "session", id: notice.id })}>
                <Icon name="circle-alert" />
                <span>{notice.text}</span>
              </button>
            </li>
          ))}
        </ul>
      )}
      {empty && (
        <EmptyStateRoot>
          <EmptyStateBody>
            <EmptyStateTitle>{state.query || state.status ? "No sessions match" : "No sessions yet"}</EmptyStateTitle>
            <EmptyStateDescription>
              {state.query || state.status
                ? "Clear the search or the filter."
                : "Start one in a project of the computer."}
            </EmptyStateDescription>
          </EmptyStateBody>
        </EmptyStateRoot>
      )}
      {groups.map(
        (group) =>
          group.rows.length > 0 && (
            <section key={group.title} className="m-group" aria-label={group.title || "Sessions"}>
              {group.title && <h2 className="m-group-title">{group.title}</h2>}
              <SessionRows rows={group.rows} minutes={minutes} pending={pending} openSheet={openSheet} />
            </section>
          ),
      )}
      {/* Not in the row: browsers hide an open popover when a new list moves the row it is in. */}
      {sheetRow && (
        <RowSheet
          key={sheetRow.id}
          row={sheetRow}
          beside={neighbours(listing.data, sheetRow)}
          menu={sheet.open}
          setMenu={(open) => setSheet({ id: sheetRow.id, open })}
        />
      )}
      {!compact && (
        <Button
          variant="primary"
          className="m-fab"
          aria-label="New session"
          disabled={!canOperate(known, "start_session")}
          onClick={create}
        >
          <Icon name="plus" className="size-6" />
        </Button>
      )}
    </section>
  );
}

/** Keep both entry points and the focused row's neighbours so Tab and Shift+Tab still work after scrolling away. */
export function sessionRange(range: Range, focused: number) {
  const keep = [0, range.count - 1, focused - 1, focused, focused + 1];
  return [...new Set([...defaultRangeExtractor(range), ...keep])]
    .filter((index) => index >= 0 && index < range.count)
    .sort((a, b) => a - b);
}

export function SessionRows({
  rows,
  minutes,
  pending,
  openSheet,
}: {
  rows: Row[];
  minutes: number;
  pending: Set<string>;
  openSheet: (id: string) => void;
}) {
  const reduced = useReducedMotion();
  const list = useRef<HTMLUListElement>(null);
  const [margin, setMargin] = useState(0);
  const rowHeight = useRef(62.5);
  const [focus, setFocus] = useState<string>();
  const focused = useMemo(() => (focus ? rows.findIndex((row) => row.id === focus) : -1), [focus, rows]);
  const windowed = rows.length > 40;
  const virtual = useVirtualizer({
    enabled: windowed,
    count: rows.length,
    getScrollElement: () => list.current?.closest<HTMLElement>(".m-main, .m-split-list") ?? null,
    getItemKey: useCallback((index: number) => rows[index]!.id, [rows]),
    estimateSize: () => rowHeight.current,
    // Keep fractional line heights. A half-pixel rounded up on every row leaves a gap at every divider.
    measureElement: (node, entry) => entry?.borderBoxSize?.[0]?.blockSize ?? node.getBoundingClientRect().height,
    useAnimationFrameWithResizeObserver: true,
    initialRect: { width: 0, height: 640 },
    scrollMargin: margin,
    overscan: 6,
    rangeExtractor: (range) => sessionRange(range, focused),
  });

  // The search, widgets, offline notices and earlier groups all scroll with the list. Their height can change
  // without a resize of the viewport, including while a session is open beside the list on a wide screen.
  useLayoutEffect(() => {
    const element = list.current;
    const scroll = virtual.scrollElement;
    const home = element?.closest(".m-home");
    if (!element || !scroll || !home) return;
    const measure = () => {
      setMargin(element.getBoundingClientRect().top - scroll.getBoundingClientRect().top + scroll.scrollTop);
      // Both ends stay mounted. When a font change resizes them together, update the unseen rows as well,
      // or a jump to the bottom stops short as the taller rows come into view.
      const height = element.firstElementChild?.getBoundingClientRect().height;
      if (
        height &&
        height !== rowHeight.current &&
        height === element.lastElementChild?.getBoundingClientRect().height
      ) {
        rowHeight.current = height;
        virtual.measure();
      }
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(home);
    if (element.firstElementChild) observer.observe(element.firstElementChild);
    for (const part of home.children) observer.observe(part);
    return () => observer.disconnect();
  }, [virtual, rows]);

  const render = (index: number, top?: number) => {
    const row = rows[index]!;
    const item = {
      className: "m-row-wrap",
      "data-nested": row.nested || undefined,
      "data-index": index,
      "aria-posinset": index + 1,
      "aria-setsize": rows.length,
      onFocus: () => setFocus(row.id),
      children: <SessionRow row={row} minutes={minutes} pending={pending.has(row.id)} openSheet={openSheet} />,
    };
    if (top !== undefined)
      return (
        <li key={row.id} {...item} ref={virtual.measureElement} style={{ position: "absolute", insetInline: 0, top }} />
      );
    return (
      <motion.li
        key={row.id}
        {...item}
        layout={reduced ? false : "position"}
        layoutDependency={index}
        initial={{ opacity: 0 }}
        animate={{ opacity: 1 }}
        exit={{ opacity: 0, transition: { duration: motionTokens.duration.exit } }}
        transition={reduced ? { duration: 0 } : motionTokens.spring.smooth}
      />
    );
  };
  return (
    <ul
      className="m-rows"
      role="list"
      ref={list}
      style={windowed ? { position: "relative", height: virtual.getTotalSize() } : undefined}
    >
      {windowed ? (
        virtual.getVirtualItems().map((item) => render(item.index, item.start - margin))
      ) : (
        <AnimatePresence initial={false}>{rows.map((_, index) => render(index))}</AnimatePresence>
      )}
    </ul>
  );
}

/** How far a row moves before letting go archives it. */
const SWIPE = 96;

/** Marks a session whose filing waits on this device, in T3 Code's words. */
export function PendingBadge() {
  return (
    <span title={PENDING_HINT} data-testid="pending-filing">
      <Badge tone="neutral" size="sm">
        <Icon name="clock" />
        {PENDING}
        <span className="sr-only">. {PENDING_HINT}</span>
      </Badge>
    </span>
  );
}

const archiveRow = (file: ReturnType<typeof useFiling>, row: Row) =>
  file(row, { archived: !row.archived }, row.archived ? "Restored" : "Archived");

const SessionRow = memo(function SessionRow({
  row,
  minutes,
  pending,
  openSheet,
}: {
  row: Row;
  minutes: number;
  pending: boolean;
  openSheet: (id: string) => void;
}) {
  const canFile = canOperate(useKnown(), "file_sessions");
  const [dx, setDx] = useState(0);
  const drag = useRef<{ x: number; y: number; id: number; horizontal: boolean | null } | null>(null);
  const file = useFiling();
  return (
    <>
      <div className="m-row-under" aria-hidden data-shown={dx < -8 || undefined}>
        <Icon name={row.archived ? "archive-restore" : "archive"} />
        {row.archived ? "Restore" : "Archive"}
      </div>
      <div
        className="m-row"
        style={dx ? { transform: `translateX(${dx}px)` } : undefined}
        data-dragging={dx ? true : undefined}
        onPointerDown={(event) => {
          if (!canFile || event.pointerType === "mouse") return;
          drag.current = { x: event.clientX, y: event.clientY, id: event.pointerId, horizontal: null };
        }}
        onPointerMove={(event) => {
          const start = drag.current;
          if (!start || start.id !== event.pointerId) return;
          const moveX = event.clientX - start.x;
          const moveY = event.clientY - start.y;
          if (start.horizontal === null && Math.hypot(moveX, moveY) > 10) {
            start.horizontal = Math.abs(moveX) > Math.abs(moveY);
            if (start.horizontal) event.currentTarget.setPointerCapture(event.pointerId);
          }
          if (start.horizontal) setDx(Math.max(-160, Math.min(0, moveX)));
        }}
        onPointerUp={() => {
          const swiped = dx <= -SWIPE;
          drag.current = null;
          setDx(0);
          if (swiped && canFile) void archiveRow(file, row);
        }}
        onPointerCancel={() => {
          drag.current = null;
          setDx(0);
        }}
      >
        <button
          type="button"
          className="m-row-main"
          onClick={() => {
            if (dx) return;
            go({ name: "session", id: row.id });
          }}
        >
          <span className="m-row-title">{row.title || "New session"}</span>
          <span className="m-row-meta">
            {row.project_label} · {row.agent} · {aged(row.ago, minutes)}
          </span>
        </button>
        {pending && <PendingBadge />}
        <Badge tone={STATUS_TONES[row.status] ?? "neutral"} size="sm">
          {STATUS_LABELS[row.status]}
        </Badge>
        <Button
          variant="ghost"
          size="icon-sm"
          aria-label={`Actions for ${row.title || "New session"}`}
          aria-haspopup="dialog"
          onClick={() => openSheet(row.id)}
        >
          <Icon name="ellipsis" />
        </Button>
      </div>
    </>
  );
});

function RowSheet({
  row,
  beside,
  menu,
  setMenu,
}: {
  row: Row;
  beside: ReturnType<typeof neighbours>;
  menu: boolean;
  setMenu: (open: boolean) => void;
}) {
  const known = useKnown();
  const client = useQueryClient();
  const { toast } = useToastStack();
  const [renaming, setRenaming] = useState(false);
  const file = useFiling();
  const { can: canMove, move } = useMove();
  const unread = async () => {
    try {
      await setUnread([row.id], row.status !== "done");
      await client.invalidateQueries({ queryKey: ["sidebar"] });
    } catch (error) {
      toast({ type: "error", title: String(error) });
    }
  };
  return (
    <>
      <Dialog open={menu} onOpenChange={setMenu}>
        <DialogPopup className="m-sheet">
          <DialogHeader
            title={row.title || "New session"}
            description={`${row.project_label} · ${STATUS_LABELS[row.status]}`}
          />
          <DialogBody>
            <div className="m-sheet-actions">
              <SheetAction icon="message-circle" onClick={() => go({ name: "session", id: row.id })} close={setMenu}>
                Open
              </SheetAction>
              <SheetAction
                icon="copy"
                close={setMenu}
                onClick={() =>
                  void copyText(`ade://session/${row.id}`).then((copied) =>
                    toast({
                      type: copied ? "success" : "warning",
                      title: copied ? "Session reference copied" : "Copying is not allowed here",
                    }),
                  )
                }
              >
                Copy session reference
              </SheetAction>
              <SheetAction
                disabled={!known?.client.scopes.includes(TERMINAL) || !offers(known, "terminal_open")}
                icon="square-terminal"
                onClick={() => go({ name: "terminal", id: row.id })}
                close={setMenu}
              >
                Terminal
              </SheetAction>
              <SheetAction
                disabled={!canOperate(known, "rename_session")}
                icon="pencil"
                onClick={() => setRenaming(true)}
                close={setMenu}
              >
                Rename
              </SheetAction>
              <SheetAction
                disabled={!canOperate(known, "set_unread")}
                icon="bell"
                onClick={() => void unread()}
                close={setMenu}
              >
                {row.status === "done" ? "Mark as read" : "Mark as unread"}
              </SheetAction>
              <FilingActions row={row} file={file} close={setMenu} />
              {beside && (
                <>
                  <SheetAction
                    disabled={!canMove || !beside.above}
                    icon="arrow-up"
                    onClick={() => void move(row, beside.above!, false)}
                    close={setMenu}
                  >
                    Move up
                  </SheetAction>
                  <SheetAction
                    disabled={!canMove || !beside.below}
                    icon="arrow-down"
                    onClick={() => void move(row, beside.below!, true)}
                    close={setMenu}
                  >
                    Move down
                  </SheetAction>
                </>
              )}
              <SheetAction
                disabled={!canOperate(known, "file_sessions")}
                icon={row.archived ? "archive-restore" : "archive"}
                onClick={() => void archiveRow(file, row)}
                close={setMenu}
              >
                {row.archived ? "Restore" : "Archive"}
              </SheetAction>
            </div>
          </DialogBody>
        </DialogPopup>
      </Dialog>
      {renaming && <RenameDialog id={row.id} title={row.title} close={() => setRenaming(false)} />}
    </>
  );
}

/** Pin and settle, and back; an archived session and a child session keep their place. */
export function FilingActions({
  row,
  file,
  close,
}: {
  row: Row;
  file: ReturnType<typeof useFiling>;
  close: (open: boolean) => void;
}) {
  const disabled = !canOperate(useKnown(), "file_sessions");
  if (row.archived || row.nested) return null;
  const pinned = row.section === "pinned";
  const settled = row.section === "settled";
  return (
    <>
      <SheetAction
        disabled={disabled}
        icon="pin"
        onClick={() => void file(row, { section: pinned ? "active" : "pinned" }, pinned ? "Unpinned" : "Pinned")}
        close={close}
      >
        {pinned ? "Unpin" : "Pin"}
      </SheetAction>
      <SheetAction
        disabled={disabled}
        icon="circle-check"
        onClick={() => void file(row, { section: settled ? "active" : "settled" }, settled ? "Un-settled" : "Settled")}
        close={close}
      >
        {settled ? "Un-settle" : "Settle"}
      </SheetAction>
    </>
  );
}

function SheetAction({
  disabled,
  icon,
  onClick,
  close,
  children,
}: {
  disabled?: boolean;
  icon: Parameters<typeof Icon>[0]["name"];
  onClick: () => void;
  close: (open: boolean) => void;
  children: ReactNode;
}) {
  return (
    <button
      type="button"
      className="m-sheet-action"
      disabled={disabled}
      onClick={() => {
        close(false);
        onClick();
      }}
    >
      <Icon name={icon} />
      <span>{children}</span>
    </button>
  );
}

export function RenameDialog({ id, title, close }: { id: string; title: string; close: () => void }) {
  const client = useQueryClient();
  const [text, setText] = useState(title);
  const rename = useMutation({
    mutationFn: () => renameSession(id, text.trim()),
    onSuccess: async () => {
      await Promise.all([
        client.invalidateQueries({ queryKey: ["sidebar"] }),
        client.invalidateQueries({ queryKey: ["sessions"] }),
      ]);
      close();
    },
  });
  return (
    <Dialog open onOpenChange={(open) => !open && close()}>
      <DialogPopup className="m-sheet">
        <DialogHeader title="Rename session" />
        <DialogBody>
          <form
            className="m-form"
            onSubmit={(event) => {
              event.preventDefault();
              if (text.trim()) rename.mutate();
            }}
          >
            <Input label="Title" value={text} onChange={(event) => setText(event.currentTarget.value)} autoFocus />
            {rename.isError && (
              <p role="alert" className="m-error">
                {String(rename.error)}
              </p>
            )}
            <div className="m-form-actions">
              <Button type="button" variant="ghost" onClick={close}>
                Cancel
              </Button>
              <Button type="submit" variant="primary" loading={rename.isPending} disabled={!text.trim()}>
                Rename
              </Button>
            </div>
          </form>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

/** A new session in a project of the computer, the last one used preselected (T3's "Use last project"). */
export function NewSession({ open, close }: { open: boolean; close: () => void }) {
  const client = useQueryClient();
  const known = useKnown();
  const connection = useConnection();
  const state = usePrefs();
  const host = known?.host.id ?? "";
  const list = useQuery({ queryKey: ["projects"], queryFn: projects, enabled: open });
  const last = state.lastProject[host];
  const lastProject = list.data?.find((project) => project.path === last);
  const [picked, setPicked] = useState<string>("");
  const [first, setFirst] = useState("");
  // Unlike an existing session's draft, this first message has no session to save it to yet.
  useEffect(() => {
    if (!first.trim()) return;
    const warn = (event: BeforeUnloadEvent) => event.preventDefault();
    window.addEventListener("beforeunload", warn);
    return () => window.removeEventListener("beforeunload", warn);
  }, [first]);
  const project = picked || lastProject?.path || list.data?.[0]?.path || "";
  const online = connection.state === "online";
  const start = useMutation({
    mutationFn: async () => {
      const id = await startSession([], project);
      prefs.update((current) => ({ lastProject: { ...current.lastProject, [host]: project } }));
      return id;
    },
    onSuccess: async (id) => {
      const text = first.trim();
      setFirst("");
      setPicked("");
      close();
      await client.invalidateQueries({ queryKey: ["sidebar"] });
      await client.invalidateQueries({ queryKey: ["sessions"] });
      go({ name: "session", id });
      if (text) void sendPrompt(id, text).catch(() => {});
    },
  });
  return (
    <Dialog open={open} onOpenChange={(shown) => !shown && close()}>
      <DialogPopup className="m-sheet">
        <DialogHeader title="New session" description="It runs on the computer, in the project you pick." />
        <DialogBody>
          <form
            className="m-form"
            onSubmit={(event) => {
              event.preventDefault();
              if (project && online) start.mutate();
            }}
          >
            {lastProject && project !== lastProject.path && (
              <Button type="button" variant="secondary" onClick={() => setPicked(lastProject.path)}>
                Use last project: {lastProject.name}
              </Button>
            )}
            <div className="flex flex-col gap-1.5">
              <span className="text-sm font-medium">Project</span>
              <ChoiceSelect
                label="Project"
                value={project}
                options={(list.data ?? []).map((each) => ({
                  value: each.path,
                  label: each.path === last ? `${each.name} (last used)` : each.name,
                }))}
                onChange={setPicked}
                className="w-full"
              />
            </div>
            <Textarea
              label="First message (optional)"
              value={first}
              onChange={(event) => setFirst(event.currentTarget.value)}
              rows={3}
            />
            {list.isError && (
              <p role="alert" className="m-error">
                {String(list.error)}
              </p>
            )}
            {list.isSuccess && !list.data.length && (
              <p className="m-hint">The computer has no projects yet. Add one in Agent on the computer.</p>
            )}
            {!online && <p className="m-hint">Starting a session needs the connection to the computer.</p>}
            {start.isError && (
              <p role="alert" className="m-error">
                {String(start.error)}
              </p>
            )}
            <div className="m-form-actions">
              <Button type="button" variant="ghost" onClick={close}>
                Cancel
              </Button>
              <Button type="submit" variant="primary" loading={start.isPending} disabled={!project || !online}>
                Start
              </Button>
            </div>
          </form>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}
