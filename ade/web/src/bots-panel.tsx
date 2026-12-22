// The bots of the sidebar: their heading with the Inbox and the calendar, then the bots without a project in their
// groups, as rows like a list of chats. The bots of a project stand in its folder, over its sessions, in the same
// scrolling list (`sidebar-list.tsx`). Turning bots off in Settings → Labs shows the sessions alone again; the
// sessions, their pins and folders are the sidebar's own and are not touched here.
import { Button } from "@rokartur/ui/button";
import { PopoverContent, Popover, PopoverTrigger } from "@rokartur/ui/popover";
import { useQueryClient } from "@tanstack/react-query";
import { defaultRangeExtractor, useVirtualizer } from "@tanstack/react-virtual";
import {
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ComponentProps,
  type DragEvent,
  type KeyboardEvent,
  type MouseEvent,
  type ReactNode,
} from "react";
import { useNow } from "./automations-tasks";
import { Figure } from "./bots-figure";
import { changeBots, useBots, type Bot, type BotsView } from "./bots-ipc";
import {
  age,
  byBot,
  dropPatch,
  filtering,
  groupNames,
  HEIGHT,
  inbox,
  lastActive,
  lineOf,
  NO_FILTER,
  named,
  panelItems,
  roomAt,
  roomsOf,
  shownBots,
  STATUS_LABEL,
  statusOf,
  type Belongings,
  type BotPlace,
  type BotStatus,
  type PanelItem,
} from "./bots-model";
import { setBotPrefs, useBotPrefs } from "./bots-prefs";
import "./bots.css";
import { errorText, folderName } from "./automations-model";
import { Icon, ToolbarGlyph } from "./icon";
import { Choice } from "./bots-parts";
import { SESSION_MIME } from "./sidebar-list";
import { SidebarMenu, useSidebarMenu } from "./sidebar-menu";
import type { MenuNode } from "./sidebar-model";
import type { MenuAnchor } from "./sidebar-row";

const MIME = "application/x-ade-bot";

/** What the sidebar shares between the panel over its list and the bots in the list's project folders. */
export type BotsInList = ReturnType<typeof useBotsInList>;

export function useBotsInList({
  enabled,
  place,
  go,
  openSession,
  unread,
  query,
  hidden,
}: {
  enabled: boolean;
  place: BotPlace | null;
  go: (place: BotPlace) => void;
  openSession: (id: string) => void;
  /** Lists only the bots with something new. */
  unread: boolean;
  /** The sidebar's search. */
  query: string;
  /** The projects left out of the list. */
  hidden: ReadonlySet<string>;
}) {
  const bots = useBots(enabled);
  const view = enabled ? bots.data : undefined;
  const { filter } = useBotPrefs();
  const client = useQueryClient();
  const menu = useSidebarMenu();
  const [error, setError] = useState("");
  const of = useMemo(() => (view ? byBot(view) : new Map<string, Belongings>()), [view]);
  const shown = useMemo(
    () => (view ? shownBots(view, filter, of, unread, hidden) : []),
    [view, filter, of, unread, hidden],
  );
  const bySession = useMemo(() => {
    const byId = new Map(view?.bots.map((bot) => [bot.id, bot]));
    return new Map(view?.sessions.map((session) => [session.id, byId.get(session.bot)]));
  }, [view]);

  const run = async (work: Promise<unknown>) => {
    setError("");
    await work.catch((failure: unknown) => setError(errorText(failure)));
  };
  const save = (bot: Bot, patch: Partial<Bot>) => run(changeBots(client, { type: "save", bot: { ...bot, ...patch } }));
  const give = (session: string, bot: Bot) => run(changeBots(client, { type: "attach", session, bot: bot.id }));

  const menuFor = (bot: Bot, anchor: MenuAnchor) => {
    const locked = !view || view.read_only;
    const groups = bot.project ? [] : groupNames(view?.bots ?? []).filter((name) => name !== bot.group);
    const nodes: MenuNode[] = [
      { id: "chat", label: "New conversation", disabled: locked || bot.state !== "active" },
      { id: "open", label: "Open" },
      { id: "edit", label: "Edit profile…", separatorBefore: true },
      { id: "clone", label: "Clone without credentials" },
      { id: "captain", label: bot.captain ? "Make a performer" : "Make a captain" },
      ...groups.map((name) => ({ id: `group:${name}`, label: `Move to ${name}` })),
      ...(bot.project
        ? [{ id: "project:", label: "Take out of the project" }]
        : bot.group
          ? [{ id: "group:", label: "Move out of its group" }]
          : []),
      { id: "pause", label: bot.state === "paused" ? "Resume" : "Pause", separatorBefore: true },
      bot.state === "archived" ? { id: "restore", label: "Restore" } : { id: "archive", label: "Archive" },
    ];
    const state = (next: Bot["state"]) => run(changeBots(client, { type: "state", bot: bot.id, state: next }));
    menu.open(
      {
        label: `Actions for ${bot.name}`,
        items: nodes,
        run: (id) => {
          if (id === "chat")
            void run(
              changeBots(client, { type: "open", bot: bot.id, project: "" }).then((made) => {
                void client.invalidateQueries({ queryKey: ["sessions"] });
                openSession(made);
              }),
            );
          else if (id === "open") go({ page: "bot", id: bot.id });
          else if (id === "edit") go({ page: "edit", id: bot.id });
          else if (id === "clone")
            void run(changeBots(client, { type: "clone", bot: bot.id }).then((made) => go({ page: "edit", id: made })));
          else if (id === "captain") void save(bot, { captain: !bot.captain });
          else if (id === "project:") void save(bot, { project: "" });
          else if (id.startsWith("group:")) void save(bot, { group: id.slice(6) });
          else if (id === "pause") void state(bot.state === "paused" ? "active" : "paused");
          else if (id === "archive") void state("archived");
          else if (id === "restore") void state("active");
        },
      },
      anchor,
    );
  };
  const addMenu = (anchor: MenuAnchor) =>
    menu.open(
      {
        label: "Add",
        items: [
          { id: "bot", label: "New bot" },
          { id: "room", label: "New group conversation" },
          { id: "import", label: "Import from Grok Bot", separatorBefore: true },
        ],
        run: (id) =>
          go(
            id === "bot"
              ? { page: "edit", id: "" }
              : id === "room"
                ? { page: "room", id: "" }
                : { page: "import", id: "" },
          ),
      },
      anchor,
    );

  // Drags in the whole sidebar. A bot lands on a group, a project or outside of both; a session on a bot, which takes it.
  const [target, setTarget] = useState<string | null>(null);
  const dragged = useRef<string | null>(null);
  const landing = (event: DragEvent) => {
    const at = event.target as HTMLElement;
    if (dragged.current) {
      const bot = view?.bots.find((one) => one.id === dragged.current);
      const place = at.closest?.("[data-bot-place]")?.getAttribute("data-bot-place");
      const patch = bot && place ? dropPatch(bot, place) : null;
      return patch ? { key: place!, drop: () => save(bot!, patch) } : null;
    }
    const over = at.closest?.("[data-bot]")?.getAttribute("data-bot");
    const bot = view?.read_only ? undefined : view?.bots.find((one) => one.id === over && one.state === "active");
    if (!bot || !event.dataTransfer.types.includes(SESSION_MIME)) return null;
    return { key: bot.id, drop: () => give(event.dataTransfer.getData(SESSION_MIME), bot) };
  };
  const end = () => {
    dragged.current = null;
    setTarget(null);
  };
  const drag = {
    onDragStart: (event: DragEvent) => {
      const id = (event.target as HTMLElement).closest?.("[data-bot]")?.getAttribute("data-bot");
      if (!id) return;
      event.dataTransfer.setData(MIME, id);
      event.dataTransfer.effectAllowed = "move";
      dragged.current = id;
    },
    onDragOver: (event: DragEvent) => {
      const found = landing(event);
      if (found) event.preventDefault();
      setTarget(found?.key ?? null);
    },
    onDrop: (event: DragEvent) => {
      const found = landing(event);
      end();
      if (!found) return;
      event.preventDefault();
      void found.drop();
    },
    onDragEnd: end,
  };

  /** `open` is the bot whose session is open without a row of its own; the bot's row stands for it. */
  const botProps = (bot: Bot, open?: string) => ({
    "data-bot": bot.id,
    "data-drop": target === bot.id || undefined,
    draggable: true,
    "aria-current":
      (place ? (place.page === "bot" || place.page === "edit") && place.id === bot.id : open === bot.id) ||
      (undefined as true | undefined),
    onClick: () => go({ page: "bot", id: bot.id }),
    onContextMenu: (event: MouseEvent) => {
      event.preventDefault();
      menuFor(bot, { x: event.clientX, y: event.clientY });
    },
    onKeyDown: (event: KeyboardEvent) => {
      if (event.key !== "ContextMenu" && !(event.key === "F10" && event.shiftKey)) return;
      event.preventDefault();
      menuFor(bot, event.currentTarget);
    },
  });

  return {
    enabled,
    view,
    failed: bots.isError ? bots.error : null,
    retry: () => void bots.refetch(),
    of,
    shown,
    unread,
    hidden,
    /** How many of the bots the search leaves have something new. */
    news: useMemo(
      () => (view ? named(shownBots(view, filter, of, true, hidden), query).length : 0),
      [view, filter, of, hidden, query],
    ),
    place,
    go,
    run,
    addMenu,
    botProps,
    drag,
    target,
    error,
    dismiss: () => setError(""),
    menu: <SidebarMenu controller={menu.controller} anchor={menu.anchor} />,
    /** The bot a session belongs to. */
    ofSession: (id: string) => bySession.get(id),
  };
}

/** A bot among its project's sessions. */
export function ProjectBot({ id, bots, now, open }: { id: string; bots: BotsInList; now: number; open?: string }) {
  const bot = bots.view?.bots.find((one) => one.id === id);
  return bot ? <BotRow bot={bot} of={bots.of.get(id)} now={now} {...bots.botProps(bot, open)} /> : null;
}

/** The bots of a folded project. */
export function Miniatures({ list, of }: { list: readonly Bot[]; of: BotsInList["of"] }) {
  if (!list.length) return null;
  return (
    <span className="bots-stack">
      {list.slice(0, 4).map((bot) => (
        <Figure key={bot.id} avatar={bot.avatar} size={16} />
      ))}
      <Worst statuses={list.map((bot) => statusOf(bot, of.get(bot.id)))} />
    </span>
  );
}

/** The group conversations, over the sessions. */
export function BotRooms({ bots, query, now }: { bots: BotsInList; query: string; now: number }) {
  const [all, setAll] = useState(false);
  const rooms = bots.view ? roomsOf(bots.view, query) : [];
  const { place, go } = bots;
  return (
    <>
      {(all ? rooms : rooms.slice(0, 5)).map((room) => (
        <button
          key={room.id}
          type="button"
          className="bots-chat"
          aria-current={(place?.page === "room" && place.id === room.id) || undefined}
          onClick={() => go({ page: "room", id: room.id })}
        >
          <Icon name="users" />
          <span className="bots-chat-name">{room.name}</span>
          <span className="bots-time">{age(roomAt(room), now)}</span>
        </button>
      ))}
      {rooms.length > 5 && (
        <button type="button" className="sb-text-button bots-more" onClick={() => setAll(!all)}>
          {all ? "Show fewer" : `Show all ${rooms.length} group conversations`}
        </button>
      )}
    </>
  );
}

type Props = {
  bots: BotsInList;
  width: number;
  /** The element that scrolls the panel together with the sessions under it. */
  scroll: HTMLElement | null;
  /** Whether the sidebar lists the projects with their bots. */
  projects: boolean;
  /** The sidebar's search, which names bots too. */
  query: string;
  /** The bot whose session is open without a row of its own. */
  open?: string;
  /** The switch between everything and what is new, for the bots and the sessions under them. */
  seen: ReactNode;
};

export function BotsPanel(props: Props) {
  const { view, failed, retry } = props.bots;
  if (view) return <Panel {...props} view={view} />;
  return failed ? (
    <p role="alert" className="sb-message">
      <span className="sb-grow">The bots could not be read. {errorText(failed)}</span>
      <button type="button" className="sb-text-button" onClick={retry}>
        Retry
      </button>
    </p>
  ) : (
    <p role="status" className="sb-message">
      Reading the bots…
    </p>
  );
}

export function Panel({ bots, view, width, scroll, projects, query, open, seen }: Props & { view: BotsView }) {
  const prefs = useBotPrefs();
  const client = useQueryClient();
  const now = useNow();
  const inner = useRef<HTMLDivElement>(null);
  const { of, place, go, run, botProps, target, unread, hidden } = bots;
  const waiting = useMemo(() => inbox(view).length, [view]);
  /** The row the arrow keys are on; the only one Tab stops at. */
  const [at, setAt] = useState("");
  const focus = useRef<string | null>(null);
  const items = useMemo(
    () => panelItems({ view, filter: prefs.filter, collapsed: prefs.collapsed, projects, query, unread, hidden }),
    [view, prefs.filter, prefs.collapsed, projects, query, unread, hidden],
  );
  const stops = useMemo(() => items.flatMap((item) => (item.kind === "note" ? [] : [item.key])), [items]);
  const stop = stops.includes(at) ? at : (stops[0] ?? "");
  const stopRow = items.findIndex((item) => item.key === stop);
  /** Where the rows start in what scrolls. */
  const [top, setTop] = useState(0);
  useLayoutEffect(() => {
    const measure = () => setTop(inner.current?.offsetTop ?? 0);
    measure();
    const over = inner.current?.parentElement;
    if (!over || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(measure);
    observer.observe(over);
    return () => observer.disconnect();
  }, []);
  const virtual = useVirtualizer({
    count: items.length,
    getScrollElement: () => scroll,
    getItemKey: (index) => items[index]!.key,
    estimateSize: (index) => HEIGHT[items[index]!.kind],
    overscan: 6,
    scrollMargin: top,
    initialRect: { width, height: typeof window === "undefined" ? 900 : window.innerHeight },
    // The keys' row stays drawn when the wheel moves it out of sight, or Tab would lose the list.
    rangeExtractor: (range) => {
      const rows = defaultRangeExtractor(range);
      if (stopRow >= 0 && !rows.includes(stopRow)) rows.push(stopRow);
      return rows.sort((a, b) => a - b);
    },
  });
  useEffect(() => virtual.measure(), [virtual, items]);
  useEffect(() => {
    if (!focus.current) return;
    const node = inner.current?.querySelector<HTMLElement>(`[data-stop="${CSS.escape(focus.current)}"]`);
    if (!node) return;
    focus.current = null;
    node.focus({ preventScroll: true });
  });
  const fold = (key: string, folded: boolean) =>
    setBotPrefs({ collapsed: folded ? [...prefs.collapsed, key] : prefs.collapsed.filter((one) => one !== key) });

  const move = (key: string | undefined) => {
    if (!key) return;
    setAt(key);
    focus.current = key;
    virtual.scrollToIndex(
      items.findIndex((item) => item.key === key),
      { align: "auto" },
    );
  };
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.defaultPrevented || event.metaKey || event.ctrlKey || event.altKey) return;
    const key = (event.target as HTMLElement).getAttribute("data-stop");
    const index = key ? stops.indexOf(key) : -1;
    if (index < 0) return;
    const item = items.find((one) => one.key === key)!;
    if (event.key === "ArrowDown") move(stops[index + 1]);
    else if (event.key === "ArrowUp") move(stops[index - 1]);
    else if (event.key === "Home") move(stops[0]);
    else if (event.key === "End") move(stops.at(-1));
    else if (item.kind === "group" && event.key === (item.collapsed ? "ArrowRight" : "ArrowLeft"))
      fold(item.key, !item.collapsed);
    else return;
    event.preventDefault();
  };

  const rowProps = (key: string) => ({
    "data-stop": key,
    tabIndex: key === stop ? 0 : -1,
    onFocus: () => setAt(key),
  });
  const placeOf = (item: PanelItem) =>
    item.kind === "group"
      ? item.key
      : item.kind === "bot"
        ? item.bot.project
          ? `project:${item.bot.project}`
          : `group:${item.bot.group}`
        : "group:";

  return (
    <div role="group" aria-label="Bots" className="bots-panel" onKeyDown={onKeyDown}>
      <div className="bots-heading" data-bot-place="group:" data-drop={target === "group:" || undefined}>
        <h2>Bots</h2>
        <button
          type="button"
          className="bots-tool"
          aria-label={waiting ? `Inbox, ${waiting}` : "Inbox"}
          title="Inbox and active work"
          aria-current={place?.page === "inbox" || place?.page === "work" || undefined}
          onClick={() => go({ page: "inbox" })}
        >
          <Icon name="inbox" className="size-4" />
          {waiting > 0 && <span className="bots-dot" />}
        </button>
        <button
          type="button"
          className="bots-tool"
          aria-label="Calendar"
          title="Calendar"
          aria-current={place?.page === "calendar" || undefined}
          onClick={() => go({ page: "calendar" })}
        >
          <Icon name="calendar" className="size-4" />
        </button>
        <button
          type="button"
          className="bots-tool"
          aria-label="Add a bot or a conversation"
          title="Add a bot or a conversation"
          aria-haspopup="menu"
          onClick={(event) => bots.addMenu(event.currentTarget)}
        >
          <Icon name="plus" className="size-4" />
        </button>
      </div>
      <div className="bots-seen">
        {seen}
        <Filter view={view} />
      </div>
      {view.read_only && (
        <p role="status" className="bots-lock">
          <Icon name="mode-supervised" className="size-3.5" />
          <span className="sb-grow">Bots are read-only</span>
          <button
            type="button"
            className="sb-text-button"
            onClick={() => void run(changeBots(client, { type: "read_only", on: false }))}
          >
            Let them work
          </button>
        </p>
      )}
      {bots.error && (
        <p role="alert" className="sb-message">
          <span className="sb-grow">{bots.error}</span>
          <button type="button" className="sb-text-button" onClick={bots.dismiss}>
            Dismiss
          </button>
        </p>
      )}
      <div ref={inner} className="bots-panel-inner" style={{ height: virtual.getTotalSize() }}>
        {virtual.getVirtualItems().map((slot) => {
          const item = items[slot.index]!;
          return (
            <div
              key={slot.key}
              data-bot-place={placeOf(item)}
              data-drop={(target !== null && target === placeOf(item) && item.kind !== "bot") || undefined}
              className="bots-slot"
              style={{ height: slot.size, transform: `translateY(${slot.start - top}px)` }}
            >
              {item.kind === "bot" ? (
                <BotRow
                  bot={item.bot}
                  of={of.get(item.bot.id)}
                  now={now}
                  {...rowProps(item.bot.id)}
                  {...botProps(item.bot, open)}
                />
              ) : item.kind === "group" ? (
                <button
                  type="button"
                  className="bots-group"
                  title={item.project || undefined}
                  aria-expanded={!item.collapsed}
                  aria-label={`${item.name}, ${item.bots.length === 1 ? "1 bot" : `${item.bots.length} bots`}`}
                  {...rowProps(item.key)}
                  onClick={() => fold(item.key, !item.collapsed)}
                >
                  <span className="bots-group-name">{item.name}</span>{" "}
                  <span className="bots-time">{item.bots.length}</span>
                  {!item.collapsed && <Worst statuses={item.bots.map((bot) => statusOf(bot, of.get(bot.id)))} />}
                  {item.collapsed && <Miniatures list={item.bots} of={of} />}
                  <Icon name="chevron-right" className="bots-chevron size-3.5" />
                </button>
              ) : (
                <p className="bots-note">
                  {item.text}
                  {!unread && !filtering(prefs.filter) && (
                    <button type="button" className="sb-text-button" onClick={() => go({ page: "import", id: "" })}>
                      Import from Grok Bot
                    </button>
                  )}
                </p>
              )}
            </div>
          );
        })}
      </div>
      {bots.menu}
    </div>
  );
}

function BotRow({
  bot,
  of,
  now,
  ...row
}: { bot: Bot; of: Belongings | undefined; now: number } & ComponentProps<"button">) {
  const status = statusOf(bot, of);
  const line = lineOf(bot, of, status);
  return (
    <button type="button" className="bots-row" title={bot.role ? `${bot.name}: ${bot.role}` : bot.name} {...row}>
      <Marked bot={bot} size={22} status={status} />
      <span className="bots-row-text">
        <span className="bots-row-top">
          <span className="bots-row-name" data-new={status === "unread" || undefined}>
            {bot.name}
          </span>
          {bot.captain && <span className="bots-tag">captain</span>}
          <span className="bots-time">{age(lastActive(of), now)}</span>
        </span>
        <span className="bots-row-line" data-tone={line.tone || undefined}>
          {line.text}
        </span>
      </span>
    </button>
  );
}

/** A bot's figure, which moves by its status, with a dot for it. */
function Marked({ bot, size, status }: { bot: Bot; size: number; status: BotStatus }) {
  return (
    <span className="bots-marked" style={{ width: size, height: size }}>
      <Figure avatar={bot.avatar} size={size} status={status} asleep={bot.state === "paused"} />
      <Mark status={status} />
    </span>
  );
}

function Mark({ status }: { status: BotStatus }) {
  return status === "idle" || status === "paused" ? null : (
    <span role="img" aria-label={STATUS_LABEL[status]} className="bots-mark" data-status={status} />
  );
}

const URGENCY: BotStatus[] = ["asks", "failed", "working", "unread"];
function Worst({ statuses }: { statuses: BotStatus[] }) {
  const worst = URGENCY.find((status) => statuses.includes(status));
  return worst ? <Mark status={worst} /> : null;
}

function Filter({ view }: { view: BotsView }) {
  const { filter } = useBotPrefs();
  const set = (patch: Partial<typeof filter>) => setBotPrefs({ filter: { ...filter, ...patch } });
  const groups = groupNames(view.bots);
  const projects = [...new Set(view.bots.map((bot) => bot.project).filter(Boolean))];
  return (
    <Popover>
      <PopoverTrigger
        className="bots-tool"
        aria-label={filtering(filter) ? "Filter bots, on" : "Filter bots"}
        title="Filter bots"
        data-on={filtering(filter) || undefined}
      >
        <ToolbarGlyph name="list-filter" className="size-3.5" />
      </PopoverTrigger>
      <PopoverContent className="bots-filter">
        <Choice
          label="Role"
          value={filter.role}
          options={[
            ["", "Any role"],
            ["captains", "Captains"],
            ["performers", "Performers"],
          ]}
          onChange={(role) => set({ role: role as typeof filter.role })}
        />
        <Choice
          label="Group"
          value={filter.group}
          options={[["", "Any group"], ...groups.map((name) => [name, name] as [string, string])]}
          onChange={(group) => set({ group })}
        />
        <Choice
          label="Project"
          value={filter.project}
          options={[["", "Any project"], ...projects.map((path) => [path, folderName(path)] as [string, string])]}
          onChange={(project) => set({ project })}
        />
        <Choice
          label="State"
          value={filter.status}
          options={[
            ["", "Any state"],
            ...(Object.entries(STATUS_LABEL) as [string, string][]),
            ["archived", "Archived"],
          ]}
          onChange={(status) => set({ status: status as typeof filter.status })}
        />
        <Button
          variant="ghost"
          size="sm"
          disabled={!filtering(filter)}
          onClick={() => setBotPrefs({ filter: NO_FILTER })}
        >
          Clear the filter
        </Button>
      </PopoverContent>
    </Popover>
  );
}
