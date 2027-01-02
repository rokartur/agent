// The bots of the sidebar: their heading with the Inbox, the active work and the calendar, then the bots without a
// project in their groups, as faces side by side (`bots-faces.tsx`) or as rows like a list of chats. The bots of a project stand in its folder, over its sessions, in the same
// scrolling list (`sidebar-list.tsx`). Turning bots off in Settings → Bots shows the sessions alone again; the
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
  type RefObject,
} from "react";
import { useNow } from "./use-now";
import { useFaceMotion } from "./bots-face-motion";
import { Carried, clearPicture, Face, faceOf, Mark, Marked, Order, swallowed, Talk, WithCard } from "./bots-faces";
import { Figure } from "./bots-figure";
import { changeBots, moveSession, NEW_JOB, useBots, type Bot, type BotsView } from "./bots-ipc";
import {
  activeWork,
  age,
  amount,
  byBot,
  columnsIn,
  dropPatch,
  filtering,
  groupNames,
  HEIGHT,
  inbox,
  lastActive,
  lineOf,
  NO_FILTER,
  panelItems,
  roomAt,
  roomsOf,
  shownBots,
  STATUS_LABEL,
  statusOf,
  stepFrom,
  stopsIn,
  type Belongings,
  type BotPlace,
  type BotStatus,
  type PanelItem,
} from "./bots-model";
import { setBotPrefs, useBotPrefs } from "./bots-prefs";
import { greet, react } from "./bots-motion";
import "./bots.css";
import { errorText, folderName } from "./automations-model";
import { Icon, ToolbarGlyph } from "./icon";
import { Choice } from "./bots-parts";
import { useTranslation } from "./internationalization";
import { useListMotion } from "./list-motion";
import { ease, ms, play } from "./motion";
import { Rolled } from "./rolled";
import { SidebarMenu, useSidebarMenu } from "./sidebar-menu";
import type { MenuNode } from "./sidebar-model";
import type { MenuAnchor } from "./sidebar-row";

const MIME = "application/x-ade-bot";

/** What the sidebar shares between the panel over its list and the bots in the list's project folders. */
export type BotsInList = ReturnType<typeof useBotsInList>;

export function useBotsInList({
  enabled,
  place,
  modal,
  go,
  openSession,
  unread,
  hidden,
  titleOf,
  onGiven,
}: {
  enabled: boolean;
  place: BotPlace | null;
  /** The list or form open in a modal. */
  modal: BotPlace | null;
  go: (place: BotPlace) => void;
  openSession: (id: string, intent?: "new") => void;
  /** Lists only the bots with something new. */
  unread: boolean;
  /** The projects left out of the list. */
  hidden: ReadonlySet<string>;
  titleOf: (session: string) => string | undefined;
  /** A session was dropped on a bot; `back` gives it to whom it belonged. Each names the account it moved to. */
  onGiven: (bot: Bot, account: string | null, back: () => Promise<string | null>) => void;
}) {
  const t = useTranslation();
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
    return work.then(
      () => true,
      (failure: unknown) => {
        setError(errorText(failure));
        return false;
      },
    );
  };
  const save = (bot: Bot, patch: Partial<Bot>) => run(changeBots(client, { type: "save", bot: { ...bot, ...patch } }));
  const give = async (session: string, bot: Bot, face: Element | null) => {
    const inFace = face && swallowed(face);
    let given = { made: "", account: null as string | null };
    const work = moveSession(client, { type: "attach", session, bot: bot.id }).then((moved) => (given = moved));
    if (!(await run(work))) return react(face, "shake");
    void Promise.resolve(inFace).then(() => react(face, "catch"));
    onGiven(
      bot,
      given.account,
      async () => (await moveSession(client, { type: "hand_back", session, handoff: given.made })).account,
    );
  };

  const takesWork = (bot: Bot) => !!view && !view.read_only && bot.state === "active";
  const openChat = (bot: Bot) =>
    run(
      changeBots(client, { type: "open", bot: bot.id }).then((chat) => {
        openSession(chat, "new");
        void client.invalidateQueries({ queryKey: ["sessions"] });
      }),
    );
  const menuFor = (bot: Bot, anchor: MenuAnchor) => {
    const groups = bot.project ? [] : groupNames(view?.bots ?? []).filter((name) => name !== bot.group);
    const nodes: MenuNode[] = [
      { id: "chat", label: t("Chat"), disabled: !takesWork(bot) },
      { id: "open", label: t("Profile") },
      { id: "edit", label: t("Edit profile…"), separatorBefore: true },
      { id: "clone", label: t("Clone without credentials") },
      { id: "captain", label: bot.captain ? t("Make a performer") : t("Make a captain") },
      ...groups.map((name) => ({ id: `group:${name}`, label: t("Move to {name}", { name }) })),
      ...(bot.project
        ? [{ id: "project:", label: t("Take out of the project") }]
        : bot.group
          ? [{ id: "group:", label: t("Move out of its group") }]
          : []),
      { id: "pause", label: bot.state === "paused" ? t("Resume") : t("Pause"), separatorBefore: true },
      bot.state === "archived" ? { id: "restore", label: t("Restore") } : { id: "archive", label: t("Archive|button") },
    ];
    const state = (next: Bot["state"]) => run(changeBots(client, { type: "state", bot: bot.id, state: next }));
    menu.open(
      {
        label: t("Actions for {command}", { command: bot.name }),
        items: nodes,
        run: (id) => {
          if (id === "chat") void openChat(bot);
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
        label: t("Add"),
        items: [
          { id: "bot", label: t("New bot") },
          { id: "room", label: t("New group conversation") },
          { id: "import", label: t("Import from Grok Bot"), separatorBefore: true },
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
  /** The session on its way. */
  const [carried, setCarried] = useState<{ id: string; title: string } | null>(null);
  const landing = (event: DragEvent) => {
    const at = event.target as HTMLElement;
    if (dragged.current) {
      const bot = view?.bots.find((one) => one.id === dragged.current);
      const place = at.closest?.("[data-bot-place]")?.getAttribute("data-bot-place");
      const patch = bot && place ? dropPatch(bot, place) : null;
      return patch ? { key: place!, drop: () => save(bot!, patch) } : null;
    }
    const face = at.closest?.("[data-bot], [data-over-bot]");
    const over = face?.getAttribute("data-bot") ?? face?.getAttribute("data-over-bot");
    const bot = view?.read_only ? undefined : view?.bots.find((one) => one.id === over && one.state === "active");
    if (!bot || !carried || bySession.get(carried.id)?.id === bot.id) return null;
    return { key: bot.id, drop: () => give(carried.id, bot, face!.closest(".bots-face") ?? face!) };
  };
  const end = () => {
    dragged.current = null;
    setTarget(null);
    setCarried(null);
  };
  useEffect(() => {
    if (!carried) return;
    // A drop elsewhere in the window can take the row away before its own `dragend`.
    const over = () => setTimeout(() => setCarried(null), 0);
    document.addEventListener("dragend", over);
    document.addEventListener("drop", over);
    return () => {
      document.removeEventListener("dragend", over);
      document.removeEventListener("drop", over);
    };
  }, [carried]);
  const drag = {
    onDragStart: (event: DragEvent) => {
      const from = event.target as HTMLElement;
      const id = from.closest?.("[data-bot]")?.getAttribute("data-bot");
      if (!id) {
        const row = from.closest?.("[data-session]");
        const session = row?.getAttribute("data-session");
        if (!session || ["archived", "drafts"].includes(row!.getAttribute("data-section") ?? "")) return;
        clearPicture(event.dataTransfer);
        // Read now: the sidebar knows its rows only after it called this hook.
        setCarried({ id: session, title: titleOf(session) ?? t("This thread") });
        return;
      }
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
      (place ? place.page === "bot" && place.id === bot.id : open === bot.id) || (undefined as true | undefined),
    onClick: () => (takesWork(bot) ? void openChat(bot) : go({ page: "bot", id: bot.id })),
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
    openSession,
    shown,
    unread,
    hidden,
    /** How many of the bots have something new. */
    news: useMemo(() => (view ? shownBots(view, filter, of, true, hidden).length : 0), [view, filter, of, hidden]),
    modal,
    place,
    go,
    run,
    addMenu,
    botProps,
    drag,
    target,
    error,
    dismiss: () => setError(""),
    layer: (
      <>
        <SidebarMenu controller={menu.controller} anchor={menu.anchor} />
        {carried && <Carried title={carried.title} to={view?.bots.find((bot) => bot.id === target)} />}
      </>
    ),
    /** The bot a session belongs to. */
    ofSession: (id: string) => bySession.get(id),
  };
}

/** A bot among its project's sessions. */
export function ProjectBot({ id, bots, now, open }: { id: string; bots: BotsInList; now: number; open?: string }) {
  const bot = bots.view?.bots.find((one) => one.id === id);
  return bot ? (
    <BotRow bot={bot} of={bots.of.get(id)} now={now} openSession={bots.openSession} {...bots.botProps(bot, open)} />
  ) : null;
}

/** The bots of a folded project. */
export function Miniatures({ list, of }: { list: readonly Bot[]; of: BotsInList["of"] }) {
  const stack = useRef<HTMLSpanElement>(null);
  useLayoutEffect(() => {
    // Folded by hand just now: not when the window opens or the row scrolls into sight.
    if (!stack.current?.closest("button:hover, button:focus, .sb-folder:hover")) return;
    for (const [index, figure] of [...stack.current.querySelectorAll("svg")].entries())
      play(
        figure,
        [
          { scale: 0.6, opacity: 0 },
          { scale: 1, opacity: 1 },
        ],
        { duration: ms.standard, ease: ease.spring, delay: index * 15 },
      );
  }, []);
  if (!list.length) return null;
  return (
    <span ref={stack} className="bots-stack">
      {list.slice(0, 4).map((bot) => (
        <Figure key={bot.id} avatar={bot.avatar} size={16} />
      ))}
      <Worst statuses={list.map((bot) => statusOf(bot, of.get(bot.id)))} />
    </span>
  );
}

/** The group conversations, over the sessions. */
export function BotRooms({ bots, now }: { bots: BotsInList; now: number }) {
  const t = useTranslation();
  const [all, setAll] = useState(false);
  const rooms = bots.view ? roomsOf(bots.view) : [];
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
          <span className="bots-time">{age(roomAt(room), now, t)}</span>
        </button>
      ))}
      {rooms.length > 5 && (
        <button type="button" className="sb-text-button bots-more" onClick={() => setAll(!all)}>
          {all ? t("Show fewer") : t("Show all {count} group conversations", { count: rooms.length })}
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
  /** The bot whose session is open without a row of its own. */
  open?: string;
  /** The switch between everything and what is new, for the bots and the sessions under them. */
  seen: ReactNode;
};

export function BotsPanel(props: Props) {
  const t = useTranslation();
  const { view, failed, retry } = props.bots;
  if (view) return <Panel {...props} view={view} />;
  return failed ? (
    <p role="alert" className="sb-message">
      <span className="sb-grow">
        {t("The bots could not be read.")} {errorText(failed)}
      </span>
      <button type="button" className="sb-text-button" onClick={retry}>
        {t("Retry")}
      </button>
    </p>
  ) : (
    <p role="status" className="sb-message">
      {t("Reading the bots…")}
    </p>
  );
}

export function Panel({ bots, view, width, scroll, projects, open, seen }: Props & { view: BotsView }) {
  const t = useTranslation();
  const prefs = useBotPrefs();
  const client = useQueryClient();
  const now = useNow();
  const inner = useRef<HTMLDivElement>(null);
  const { of, modal, go, run, botProps, target, unread, hidden, openSession } = bots;
  const waiting = useMemo(() => inbox(view).length, [view]);
  const running = useMemo(() => activeWork(view).length, [view]);
  const tray = useRef<HTMLButtonElement>(null);
  const waited = useRef(waiting);
  useEffect(() => {
    if (waiting > waited.current) drop(tray.current!.querySelector("[data-glyph]")!);
    waited.current = waiting;
  }, [waiting]);
  const columns = prefs.layout === "faces" ? columnsIn(width) : 0;
  const [unfolded, setUnfolded] = useState("");
  /** What is typed for a bot and not sent yet. */
  const [orders, setOrders] = useState<Record<string, string>>({});
  /** The bots whose order is on its way: its text stands still, and it is not sent twice. */
  const [sending, setSending] = useState<readonly string[]>([]);
  /** The row the arrow keys are on; the only one Tab stops at. */
  const [at, setAt] = useState("");
  const focus = useRef<string | null>(null);
  const items = useMemo(
    () =>
      panelItems({
        view,
        filter: prefs.filter,
        collapsed: prefs.collapsed,
        projects,
        unread,
        hidden,
        columns,
        unfolded,
        of,
      }),
    [view, prefs.filter, prefs.collapsed, projects, unread, hidden, columns, unfolded, of],
  );
  const stops = useMemo(() => items.flatMap(stopsIn), [items]);
  const stop = stops.includes(at) ? at : (stops[0] ?? "");
  const rowOf = (key: string) => items.findIndex((item) => stopsIn(item).includes(key));
  const stopRow = rowOf(stop);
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
  const height = virtual.getTotalSize();
  const slots = virtual.getVirtualItems();
  const scope = JSON.stringify([prefs.filter, projects, unread, columns]);
  useListMotion(scroll, items, {
    key: (item) => `bots:${item.key}`,
    start: (_, index) => virtual.measurementsCache[index]!.start - top,
    size: (_, index) => virtual.measurementsCache[index]!.size,
    scope,
  });
  useFaceMotion(inner, items, scope);
  useGlideUnder(inner, height);
  useEffect(() => {
    // Once the window is there to be seen.
    const timer = setTimeout(greet, 400);
    return () => clearTimeout(timer);
  }, []);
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
    virtual.scrollToIndex(rowOf(key), { align: "auto" });
  };
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.defaultPrevented || event.metaKey || event.ctrlKey || event.altKey) return;
    const key = (event.target as HTMLElement).getAttribute("data-stop");
    const item = key ? items[rowOf(key)] : undefined;
    if (!key || !item) return;
    // In the field of an order the other keys are the text's.
    const typing = item.kind === "order";
    if (event.key === "ArrowDown") move(stepFrom(items, key, "down"));
    else if (event.key === "ArrowUp") move(stepFrom(items, key, "up"));
    else if (typing) return;
    else if (event.key === "Home") move(stops[0]);
    else if (event.key === "End") move(stops.at(-1));
    else if (item.kind === "faces" && event.key === "ArrowLeft") move(stepFrom(items, key, "left"));
    else if (item.kind === "faces" && event.key === "ArrowRight") move(stepFrom(items, key, "right"));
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
  const placeOf = (item: PanelItem) => {
    if (item.kind === "group") return item.key;
    const bot = item.kind === "faces" ? item.bots[0] : item.kind === "note" ? undefined : item.bot;
    return bot?.project ? `project:${bot.project}` : `group:${bot?.group ?? ""}`;
  };
  const order = async (bot: Bot) => {
    if (sending.includes(bot.id)) return;
    const face = faceOf(bot, inner.current!);
    const prompt = orders[bot.id] ?? "";
    // As on the bot's page, nothing is merged for it unless that is said there.
    const job = { ...NEW_JOB, bot: bot.id, prompt, no_merge: true };
    setSending((ids) => [...ids, bot.id]);
    const started = await run(changeBots(client, { type: "start", job, attachments: [] }));
    setSending((ids) => ids.filter((id) => id !== bot.id));
    react(face, started ? "catch" : "shake");
    if (started) setOrders((typed) => ({ ...typed, [bot.id]: "" }));
  };
  const draw = (item: PanelItem) => {
    switch (item.kind) {
      case "bot":
        return (
          <BotRow
            bot={item.bot}
            of={of.get(item.bot.id)}
            now={now}
            openSession={openSession}
            {...rowProps(item.bot.id)}
            {...botProps(item.bot, open)}
          />
        );
      case "faces":
        return (
          <div
            className="bots-faces"
            data-line={item.key}
            style={{ gridTemplateColumns: `repeat(${columns}, minmax(0, 1fr))` }}
          >
            {item.bots.map((bot) => (
              <Face
                key={bot.id}
                bot={bot}
                of={of.get(bot.id)}
                now={now}
                unfolded={unfolded === bot.id}
                reachable={stop === bot.id}
                onUnfold={() => setUnfolded(unfolded === bot.id ? "" : bot.id)}
                openSession={openSession}
                {...rowProps(bot.id)}
                {...botProps(bot, open)}
              />
            ))}
          </div>
        );
      case "order":
        return (
          <Order
            bot={item.bot}
            text={orders[item.bot.id] ?? ""}
            locked={view.read_only || item.bot.state !== "active"}
            sending={sending.includes(item.bot.id)}
            onText={(text) => setOrders((typed) => ({ ...typed, [item.bot.id]: text }))}
            onSend={() => void order(item.bot)}
            {...rowProps(item.key)}
          />
        );
      case "talk":
        return (
          <Talk
            bot={item.bot}
            session={item.session}
            now={now}
            onClick={() => openSession(item.session.id)}
            {...rowProps(item.key)}
          />
        );
      case "talks":
        return (
          <button
            type="button"
            className="bots-talk bots-quiet"
            onClick={() => go({ page: "bot", id: item.bot.id })}
            {...rowProps(item.key)}
          >
            {t("All {count} conversations", { count: item.count })}
          </button>
        );
      case "group":
        return (
          <button
            type="button"
            className="bots-group"
            title={item.project || undefined}
            aria-expanded={!item.collapsed}
            aria-label={`${item.name}, ${item.bots.length === 1 ? t("1 bot") : t("{count} bots", { count: item.bots.length })}`}
            {...rowProps(item.key)}
            onClick={() => fold(item.key, !item.collapsed)}
          >
            <span className="bots-group-name">{item.name}</span> <span className="bots-time">{item.bots.length}</span>
            {!item.collapsed && <Worst statuses={item.bots.map((bot) => statusOf(bot, of.get(bot.id)))} />}
            {item.collapsed && <Miniatures list={item.bots} of={of} />}
            <Icon name="chevron-right" className="bots-chevron size-3.5" />
          </button>
        );
      case "note":
        return (
          <p className="bots-note">
            {t(item.text)}
            {!unread && !filtering(prefs.filter) && (
              <button type="button" className="sb-text-button" onClick={() => go({ page: "edit", id: "" })}>
                {t("Make the first one")}
              </button>
            )}
          </p>
        );
    }
  };

  return (
    <div role="group" aria-label={t("Bots")} className="bots-panel" onKeyDown={onKeyDown}>
      <div className="bots-heading" data-bot-place="group:" data-drop={target === "group:" || undefined}>
        <h2>{t("Bots")}</h2>
        <button
          ref={tray}
          type="button"
          className={waiting ? "bots-tool press" : "bots-tool"}
          aria-label={waiting ? `${t("Inbox")}, ${waiting}` : t("Inbox")}
          title={t("Inbox and active work")}
          data-count={waiting ? "asks" : undefined}
          aria-current={modal?.page === "inbox" || (modal?.page === "work" && !running) || undefined}
          onClick={() => go({ page: "inbox" })}
        >
          <Icon name="inbox" className="size-4" />
          {waiting > 0 && <Rolled value={amount(waiting)} />}
        </button>
        {running > 0 && (
          <button
            type="button"
            className="bots-tool press"
            aria-label={`${t("Active work")}, ${running}`}
            title={t("Active work")}
            data-count="working"
            aria-current={modal?.page === "work" || undefined}
            onClick={() => go({ page: "work" })}
          >
            <Mark status="working" silent />
            <Rolled value={amount(running)} />
          </button>
        )}
        <button
          type="button"
          className="bots-tool"
          aria-label={t("Calendar")}
          title={t("Calendar")}
          aria-current={modal?.page === "calendar" || undefined}
          onClick={() => go({ page: "calendar" })}
        >
          <Icon name="calendar" className="size-4" />
        </button>
        <button
          type="button"
          className="bots-tool"
          aria-label={t("Add a bot or a conversation")}
          title={t("Add a bot or a conversation")}
          aria-haspopup="menu"
          onClick={(event) => bots.addMenu(event.currentTarget)}
        >
          <Icon name="plus" className="size-4" />
        </button>
      </div>
      {seen && (
        <div className="bots-seen">
          {seen}
          <Filter view={view} />
        </div>
      )}
      {view.read_only && (
        <p role="status" className="bots-lock">
          <Icon name="mode-supervised" className="size-3.5" />
          <span className="sb-grow">{t("Bots are read-only")}</span>
          <button
            type="button"
            className="sb-text-button"
            onClick={() => void run(changeBots(client, { type: "read_only", on: false }))}
          >
            {t("Let them work")}
          </button>
        </p>
      )}
      {bots.error && (
        <p role="alert" className="sb-message">
          <span className="sb-grow">{bots.error}</span>
          <button type="button" className="sb-text-button" onClick={bots.dismiss}>
            {t("Dismiss")}
          </button>
        </p>
      )}
      <div ref={inner} className="bots-panel-inner" style={{ height }}>
        {slots.map((slot) => {
          const item = items[slot.index]!;
          return (
            <div
              key={slot.key}
              data-item-key={`bots:${item.key}`}
              data-bot-place={placeOf(item)}
              data-drop={
                (target !== null && target === placeOf(item) && (item.kind === "group" || item.kind === "note")) ||
                undefined
              }
              className="bots-slot"
              style={{ height: slot.size, transform: `translateY(${slot.start - top}px)` }}
            >
              {draw(item)}
            </div>
          );
        })}
      </div>
      {bots.layer}
    </div>
  );
}

/** The group conversations and the line under them go with the panel's height. The list after them glides by itself. */
function useGlideUnder(inner: RefObject<HTMLElement | null>, height: number) {
  const last = useRef(height);
  useLayoutEffect(() => {
    const by = last.current - height;
    last.current = height;
    if (!by || !navigator.userActivation.hasBeenActive) return;
    let next = inner.current!.parentElement!.nextElementSibling;
    for (; next && !next.classList.contains("sb-list-inner"); next = next.nextElementSibling) {
      const left = Number.parseFloat(getComputedStyle(next).translate.split(" ")[1] ?? "0");
      play(next, [{ translate: `0 ${by + left}px` }, { translate: "0 0" }], { duration: ms.spring, ease: ease.spring });
    }
  }, [inner, height]);
}

function BotRow({
  bot,
  of,
  now,
  openSession,
  ...row
}: {
  bot: Bot;
  of: Belongings | undefined;
  now: number;
  openSession: (id: string) => void;
} & ComponentProps<"button"> & { "data-drop"?: boolean }) {
  const t = useTranslation();
  const status = statusOf(bot, of);
  const line = lineOf(bot, of, status, t);
  return (
    <WithCard bot={bot} of={of} now={now} openSession={openSession}>
      <button type="button" className="bots-row" {...row}>
        <Marked bot={bot} size={22} status={status} line={line.text} offered={!!row["data-drop"]} />
        <span className="bots-row-text">
          <span className="bots-row-top">
            <span className="bots-row-name" data-new={status === "unread" || undefined}>
              {bot.name}
            </span>
            {bot.captain && <span className="bots-tag">{t("captain")}</span>}
            <span className="bots-time">{age(lastActive(of), now, t)}</span>
          </span>
          <span className="bots-row-line" data-tone={line.tone || undefined}>
            {line.text}
          </span>
        </span>
      </button>
    </WithCard>
  );
}

/** Something fell into the tray. */
const drop = (glyph: Element) =>
  play(glyph, [{ translate: "0 -5px" }, { translate: "0 0" }], { duration: ms.considered, ease: ease.pop });

const URGENCY: BotStatus[] = ["asks", "failed", "working", "unread"];
function Worst({ statuses }: { statuses: BotStatus[] }) {
  const worst = URGENCY.find((status) => statuses.includes(status));
  return worst ? <Mark status={worst} /> : null;
}

function Filter({ view }: { view: BotsView }) {
  const t = useTranslation();
  const { filter, layout } = useBotPrefs();
  const set = (patch: Partial<typeof filter>) => setBotPrefs({ filter: { ...filter, ...patch } });
  const groups = groupNames(view.bots);
  const projects = [...new Set(view.bots.map((bot) => bot.project).filter(Boolean))];
  return (
    <Popover>
      <PopoverTrigger
        className="bots-tool"
        aria-label={filtering(filter) ? t("Filter bots, on") : t("Filter bots")}
        title={t("Filter bots")}
        data-on={filtering(filter) || undefined}
      >
        <ToolbarGlyph name="list-filter" className="size-3.5" />
      </PopoverTrigger>
      <PopoverContent className="bots-filter">
        <Choice
          label={t("Show bots as")}
          value={layout}
          options={[
            ["faces", t("Faces")],
            ["rows", t("Rows with what they say")],
          ]}
          onChange={(next) => setBotPrefs({ layout: next === "rows" ? "rows" : "faces" })}
        />
        <Choice
          label={t("Role")}
          value={filter.role}
          options={[
            ["", t("Any role")],
            ["captains", t("Captains")],
            ["performers", t("Performers")],
          ]}
          onChange={(role) => set({ role: role as typeof filter.role })}
        />
        <Choice
          label={t("Group")}
          value={filter.group}
          options={[["", t("Any group")], ...groups.map((name) => [name, name] as [string, string])]}
          onChange={(group) => set({ group })}
        />
        <Choice
          label={t("Project")}
          value={filter.project}
          options={[["", t("Any project")], ...projects.map((path) => [path, folderName(path)] as [string, string])]}
          onChange={(project) => set({ project })}
        />
        <Choice
          label={t("State")}
          value={filter.status}
          options={[
            ["", t("Any state")],
            ...Object.entries(STATUS_LABEL).map(([status, label]) => [status, t(label)] as [string, string]),
            ["archived", t("Archived")],
          ]}
          onChange={(status) => set({ status: status as typeof filter.status })}
        />
        <Button
          variant="ghost"
          size="sm"
          disabled={!filtering(filter)}
          onClick={() => setBotPrefs({ filter: NO_FILTER })}
        >
          {t("Clear the filter")}
        </Button>
      </PopoverContent>
    </Popover>
  );
}
