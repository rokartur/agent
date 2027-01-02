// The browser tab: T3 Code's preview as a tab of the session's dock. The page is a native view that ade/src/
// pages.rs lays over this tab's empty viewport, in a profile of its own and with no way into the app; this component
// is its address bar, its buttons and what shows while there is no page. Anything that would overlap the page (a menu,
// a dialog, a covered tab) hides it, since a native view always draws above the window's DOM.
//
// A panel may show several of these at once, one in front. Each has a native view, a state and a sound of its own, and
// none belongs to a session: the panel holds what outlives an instance (where it was, whether it is muted) and gives
// it to the next one.

import type { IconName } from "../icons";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { cn } from "cn";
import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type KeyboardEvent as ReactKeyboardEvent,
  type MouseEvent,
} from "react";
import { notify } from "./add-project-toasts";
import { AnnotateDialog } from "./annotate-dialog";
import {
  agentBrowserAction,
  agentBrowserState,
  agentQueue,
  type AgentBrowser,
  type AgentBrowserAction,
} from "./agent-browsers";
import { AddressError, resolveAddress, shownAddress, type Address } from "./browser-address";
import { BrowserCommentDialog } from "./browser-comment";
import { AgentStrip } from "./browser-agent-strip";
import { attachedNotice, captureFile, pickFile, type BrowserComment } from "./browser-capture";
import { DeviceToolbar, useViewportResize, ViewportResizeHandles } from "./browser-device-toolbar";
import {
  browserAction,
  browserCapture,
  browserFind,
  browserForget,
  browserOpen,
  browserPick,
  browserPlace,
  browserRecent,
  KEY_EVENT,
  onTabEvent,
  PICK_EVENT,
  STATE_EVENT,
  stopListening,
  type BrowserAction,
  type BrowserBounds,
  type BrowserKey,
  type BrowserKeyEvent,
  type BrowserPick,
  type BrowserProblem,
  type BrowserState,
  type BrowserViewport,
  type FindResult,
} from "./browser-ipc";
import {
  isMac,
  isWindowKey,
  keyOfEvent,
  replayKey,
  stepZoom,
  thumbDirection,
  ZOOM_INDICATOR_MS,
  zoomLabel,
} from "./browser-keys";
import { useTabRecording } from "./browser-recording-bar";
import { BrowserMenu, browserMenuEntries, type BrowserMenuAction } from "./browser-menu";
import { browserPreferences, currentSearchTemplate, findProfile, useBrowserPreferences } from "./browser-prefs";
import { INITIAL_CRASH_RECOVERY, planCrashRecovery } from "./browser-recovery";
import { useServers } from "./browser-servers";
import {
  deviceViewportArea,
  deviceViewportLayout,
  FILL_VIEWPORT,
  lockedAspectRatio,
  viewportEmulation,
  viewportForToggle,
  viewportLayout,
  type DeviceViewport,
  viewportKey,
  type ViewportSetting,
  type ViewportSize,
} from "./browser-viewport";
import { usePageStill } from "./browser-still";
import { isObscured, OVERLAY, tellPage } from "./browser-overlap";
import { NoticeBar, PickBar, ProblemView, replacesPage, StartPage } from "./browser-views";
import { attachToComposer } from "./composer-attachments";
import { FindBar } from "./find-bar";
import { FloatingFrame } from "./floating-frame";
import { GlyphButton } from "./forge-panel-parts";
import { Icon, IconButton } from "./icon";
import { useTranslation } from "./internationalization";
import { openLink } from "./ipc";
import { titledKey } from "./key-title";

/**
 * A page to open in the tab, from a link or the footer's servers; `consumed` once the tab took it. `remember` puts it
 * among the recent pages, as for a server the user chose; an agent's page or link is not kept.
 */
export type BrowserRequest = { url: string; remember?: boolean; consumed: () => void };

export type BrowserTabProps = {
  /**
   * The session whose message gets the picked elements and screenshots, and whose folder the servers come from. The
   * page is not the session's: another session, or none, leaves it as it is.
   */
  session?: string;
  /** Something covers the tab's place, as a pane over the dock does: the native page hides. */
  covered: boolean;
  /** Taken by the tab in front only. */
  request?: BrowserRequest;
  /**
   * Whether this is the tab its panel shows in front; true when left out. One behind keeps its page and its sound, hides
   * its native view and takes no request.
   */
  active?: boolean;
  /**
   * Where a tab without a page starts the first time it is in front: what `onLocation` last said of the tab this one
   * stands for, a closed one or the one it copies. Read once; a `request` comes first.
   */
  initialLocation?: string | null;
  /** Whether the page's sound is off, which the panel holds; false when left out. A tab without a page keeps it for the one it opens. */
  muted?: boolean;
  /** The page's sound is not as `muted` asked: the native view refused, and holds `muted`. */
  onMutedChange?: (muted: boolean) => void;
  /**
   * The address a new tab opens to show this tab's page again, whenever it changes: null on the start page and for an
   * agent's Page, whose address is never handed on. Silent until the tab has something of its own to say, so what
   * `initialLocation` gave stays the panel's.
   */
  onLocation?: (location: string | null) => void;
  /** Whether the page plays something with sound, muted or not. */
  onAudibleChange?: (audible: boolean) => void;
  /** The page's title, empty without one and on the start page. */
  onTitle?: (title: string) => void;
  /**
   * The profile the tab's pages keep their cookies, storage and cache in, by its id (browser-prefs.ts): this device's
   * default one when left out, and when the profile is gone. Read when the tab opens its native view: a page that is
   * open stays in the profile it opened in.
   */
  profile?: string;
  /**
   * The tab an agent opened, whose native view this one shows: the view was there before, and stays when the component
   * goes. The same tab for the component's whole life.
   */
  agent?: AgentBrowser;
  /** The tabs agents work with. One of them may be this one, which the user opened: it then says who has it. */
  agents?: readonly AgentBrowser[];
  /** Only the page, for a frame that has buttons of its own. */
  bare?: boolean;
  /** Brings the tab to its panel's front. Without it, as while its thread is away, the page cannot float. */
  onDock?: () => void;
};

/** How long a page that was started again has to show itself before the tab says it stopped working. */
const RECOVERY_SETTLE_MS = 5_000;

const message = (cause: unknown) => (cause instanceof Error ? cause.message : String(cause));
/** The viewport as a size of its own, or null for the tab's size. */
const sized = (viewport: ViewportSetting): DeviceViewport | null => (viewport.kind === "fill" ? null : viewport);
const isWeb = (url: string) => /^https?:\/\//i.test(url);
const sameProblem = (a: BrowserProblem | null, b: BrowserProblem | null) => a?.kind === b?.kind && a?.url === b?.url;

/**
 * What a tab has to say of where it is: the address a new tab opens to show its page again; null when there is none to
 * open, on the start page and at an agent's Page; and nothing while what the panel holds still stands, because the tab
 * has yet to start where it was told to or its first page has no native view yet.
 */
export function tabLocation(tab: {
  opened: boolean;
  arriving: boolean;
  begun: boolean;
  initial: string | null;
  state: Pick<BrowserState, "location"> | null;
}): string | null | undefined {
  if (tab.opened) return tab.state ? tab.state.location : undefined;
  return tab.arriving || (!tab.begun && !!tab.initial) ? undefined : null;
}

/** A frame has no device toolbar and no rails, so the page has all of it. */
const layoutOf = (framed: boolean) => (framed ? viewportLayout : deviceViewportLayout);

/**
 * Where the native page goes in the window, and what it is told to lay out at: the tab's place for it, or the part of
 * that the device toolbar leaves when the page has a size of its own.
 */
export function pagePlacement(
  place: BrowserBounds,
  device: DeviceViewport | null,
  zoom: number,
  framed = false,
): { bounds: BrowserBounds; emulation: BrowserViewport | null } {
  if (!device) return { bounds: place, emulation: null };
  const layout = layoutOf(framed)(place, device, zoom);
  return {
    bounds: {
      x: place.x + layout.viewportX,
      y: place.y + layout.viewportY,
      width: layout.viewportWidth,
      height: layout.viewportHeight,
    },
    emulation: viewportEmulation(device, layout, zoom),
  };
}

export function BrowserTab({
  session,
  covered,
  request,
  active,
  initialLocation,
  muted,
  onMutedChange,
  onLocation,
  onAudibleChange,
  onTitle,
  profile,
  agent,
  agents,
  bare = false,
  onDock,
}: BrowserTabProps) {
  const t = useTranslation();
  /** The page is in a frame over the chat instead of in the tab. */
  const [floated, setFloated] = useState(false);
  const floats = floated && !!onDock;
  const framed = bare || floats;
  const front = floats || (active ?? true);
  const silent = muted ?? !!agent;
  // A new id for each native view: one closing frees its label only after a while.
  const [id, setId] = useState(() => agent?.tab ?? crypto.randomUUID());
  /** Whether the tab has a native page, from the first address opened until the tab goes back to its start page. */
  const [opened, setOpened] = useState(!!agent);
  /** A first page is on its way to a native view that does not exist yet. */
  const [arriving, setArriving] = useState(false);
  const [initial] = useState(initialLocation ?? null);
  /** The tab opened a page, or tried to: where it started no longer matters. */
  const [begun, setBegun] = useState(!!agent);
  /** The page is closing on the way back to the start page. A busy one takes its time, and the user may type meanwhile. */
  const [leaving, setLeaving] = useState(false);
  /** The address asked for while the last page was closing. */
  const [next, setNext] = useState<{ target: Address; remember: boolean } | null>(null);
  /** What an agent that works with the tab made of it, whoever opened it. */
  const shared = agent ?? agents?.find((other) => other.byUser && other.tab === id);
  const [state, setState] = useState<BrowserState | null>(null);
  const [address, setAddress] = useState("");
  const [error, setError] = useState("");
  const [finding, setFinding] = useState(false);
  const [query, setQuery] = useState("");
  const [found, setFound] = useState<FindResult | null>(null);
  /** The notice over the page the user closed; a new one shows again. */
  const [dismissed, setDismissed] = useState<BrowserProblem | null>(null);
  const [drawing, setDrawing] = useState<File | null>(null);
  const [comment, setComment] = useState<BrowserComment | null>(null);
  const [commenting, setCommenting] = useState(false);
  const pickOwner = useRef<string | undefined>(undefined);
  const [capturing, setCapturing] = useState(false);
  const [zoomShown, setZoomShown] = useState(false);
  const preferences = useBrowserPreferences();
  /** The size the page lays out at: the tab's own, or one of its own under the device toolbar. */
  const [viewport, setViewport] = useState<ViewportSetting>(
    () => agent?.viewport ?? browserPreferences.get().defaultViewport,
  );
  /** The shape the device toolbar holds the page to, as width over height. */
  const [aspectRatio, setAspectRatio] = useState<number | null>(null);
  /** The size of the tab's place for the page, which the device toolbar and the rails are drawn in. */
  const [area, setArea] = useState<ViewportSize | null>(null);
  /** The profile the native view opened in. */
  const [viewProfile, setViewProfile] = useState<string | null>(agent?.profile ?? null);
  /** A page whose process ended is being started again; the tab says nothing of it meanwhile. */
  const [manualReload, setManualReload] = useState(false);
  const stage = useRef<HTMLDivElement>(null);
  const addressField = useRef<HTMLInputElement>(null);
  /** Whether the user typed in the address field since they last left a page. */
  const addressTyped = useRef(false);
  const findField = useRef<HTMLInputElement>(null);
  const ownQueue = useRef(Promise.resolve());
  const pending = agent ? agentQueue(agent.tab) : ownQueue;
  const placed = useRef("");
  /** What the native view was last told to lay out at, as JSON; "null" is its own size, as a new view has it, and nothing is not known. */
  const emulated = useRef(agent ? "" : "null");
  /** Where the native view goes next, and what it lays out at then. A drag passes through many; only the last counts. */
  const wanted = useRef<{ rect: BrowserBounds | null; size: string; pictured: boolean } | null>(null);
  const still = usePageStill(id);
  const recovery = useRef(INITIAL_CRASH_RECOVERY);
  const zoom = useRef(1);
  const timers = useRef<{ zoom?: ReturnType<typeof setTimeout> }>({});
  const sessionRef = useRef(session);
  sessionRef.current = session;
  const silentRef = useRef(silent);
  silentRef.current = silent;
  /** What the native view was last made to hold of its sound; null without a view. */
  const sound = useRef<boolean | null>(null);
  const told = useRef({ location: initial, audible: false, title: "" });
  const callbacks = useRef({ onMutedChange, onLocation, onAudibleChange, onTitle });
  callbacks.current = { onMutedChange, onLocation, onAudibleChange, onTitle };
  const queryClient = useQueryClient();
  const looking = !opened && !covered && front;
  const servers = useServers(session, looking);
  const recent = useQuery({ queryKey: ["browser-recent"], queryFn: browserRecent, enabled: looking });

  // Opening, placing, navigating and closing the native view stay in order even while one is still under way.
  const enqueue = (run: () => Promise<void>) => {
    pending.current = pending.current.then(run).catch((cause: unknown) => setError(message(cause)));
  };
  const act = (action: BrowserAction) => enqueue(() => browserAction(id, action));
  const agentRef = useRef(agent);
  agentRef.current = agent;
  const sharedRef = useRef(shared);
  sharedRef.current = shared;
  // Beside the queue: a dialog holds whatever the queue waits for until it is answered.
  const agentAct = (action: AgentBrowserAction) =>
    void agentBrowserAction(id, action).catch((cause: unknown) => setError(message(cause)));
  const device = sized(viewport);
  const resize = useViewportResize({
    viewport,
    available: deviceViewportArea(area ?? { width: 1, height: 1 }),
    zoom: state?.zoom ?? 1,
    scale: device && area ? deviceViewportLayout(area, device, state?.zoom ?? 1).viewportScale : 1,
    aspectRatio,
    onChange: (next) => {
      setViewport(next);
      setAspectRatio((locked) => lockedAspectRatio(locked, next));
    },
  });
  /** The size the page has now: the one a rail is being dragged to, until it is let go. */
  const shownDevice: DeviceViewport | null =
    device && resize.drag ? { kind: "freeform", width: resize.drag.width, height: resize.drag.height } : device;
  /** The tab's place for the page, in the window. */
  const stageBounds = (): BrowserBounds | null => {
    const rect = stage.current?.getBoundingClientRect();
    return rect && rect.width >= 1 && rect.height >= 1
      ? { x: rect.x, y: rect.y, width: rect.width, height: rect.height }
      : null;
  };
  /** Where the native page goes, and what it lays out at there. */
  const placement = (at: DeviceViewport | null = shownDevice) => {
    const place = stageBounds();
    return place && pagePlacement(place, at, zoom.current, framed);
  };

  const go = (target: Address, remember = true) => {
    // It needs a view of its own: the one that is closing takes no page any more.
    if (leaving) {
      setNext({ target, remember });
      setAddress(shownAddress(target));
      addressField.current?.blur();
      return;
    }
    const fresh = !opened;
    // A new view starts as Settings says by now: at its zoom, and at the size its page is then laid out for.
    const start = browserPreferences.get();
    if (fresh) zoom.current = start.defaultZoom;
    const rect = (fresh ? placement(sized(start.defaultViewport)) : placement())?.bounds;
    if (!rect) return;
    if (fresh) {
      setViewport(start.defaultViewport);
      setAspectRatio(null);
    }
    setError("");
    setDismissed(null);
    setBegun(true);
    setAddress(shownAddress(target));
    addressField.current?.blur();
    // A new view opens where the page goes; an open one keeps its place.
    if (fresh) {
      placed.current = JSON.stringify(rect);
      setArriving(true);
    }
    // The profile asked for, or this device's default when none is or the one asked for is gone.
    const inProfile = (profile !== undefined && findProfile(start, profile)?.id) || start.defaultProfileId;
    const beside = sessionRef.current ?? null;
    if (fresh) setViewProfile(inProfile);
    enqueue(async () => {
      try {
        // A new view is silent before its page can play; an open one is made to agree with the panel again.
        const quiet = silentRef.current;
        await browserOpen(
          id,
          target,
          rect,
          fresh
            ? {
                remember,
                muted: quiet,
                zoom: start.defaultZoom,
                appearance: start.defaultAppearance,
                profile: inProfile,
                session: beside,
              }
            : { remember, muted: quiet, session: beside },
        );
        sound.current = quiet;
        setOpened(true);
        // The user asked for this page, so the keyboard goes into it. A tab put back leaves it where it is.
        if (remember) await browserAction(id, { kind: "focus" });
      } finally {
        setArriving(false);
      }
    });
  };
  const open = (text: string, remember = true) => {
    try {
      // Text that is not an address goes to the engine this device chose in Settings.
      go(resolveAddress(text, currentSearchTemplate()), remember);
    } catch (cause) {
      setError(cause instanceof AddressError ? cause.message : message(cause));
    }
  };
  useEffect(() => {
    if (!next || leaving) return;
    setNext(null);
    go(next.target, next.remember);
    // `go` is the one of the render that dropped the closed view.
    // oxlint-disable-next-line react-hooks/exhaustive-deps
  }, [next, leaving]);
  const home = () => {
    setFloated(false);
    addressTyped.current = false;
    setLeaving(true);
    enqueue(async () => {
      try {
        await browserAction(id, { kind: "close" });
      } finally {
        setLeaving(false);
      }
      setId(crypto.randomUUID());
      setOpened(false);
      setState(null);
      // What the user has typed since they left the page is the next address, not the last one's.
      const keep = document.activeElement === addressField.current && addressTyped.current;
      setAddress((typed) => (keep ? typed : ""));
      setFinding(false);
      setQuery("");
      setFound(null);
      setViewProfile(null);
      setViewport(browserPreferences.get().defaultViewport);
      setAspectRatio(null);
      zoom.current = 1;
      placed.current = "";
      emulated.current = "null";
      wanted.current = null;
      recovery.current = INITIAL_CRASH_RECOVERY;
      sound.current = null;
      void queryClient.invalidateQueries({ queryKey: ["browser-recent"] });
    });
  };

  const outside = (target: string) => void openLink("", target).catch((cause: unknown) => setError(message(cause)));
  const forget = (page: string | null) =>
    void browserForget(page).then(
      () => queryClient.invalidateQueries({ queryKey: ["browser-recent"] }),
      (cause: unknown) => setError(message(cause)),
    );
  const attach = (files: File[], done: string) => {
    const target = sessionRef.current;
    if (!target) return setError(t("Open the browser from a thread to attach to its message."));
    attachToComposer(target, files);
    notify({ type: "success", title: done });
  };
  const togglePick = (on: boolean) => {
    pickOwner.current = on ? session : undefined;
    setCommenting(false);
    enqueue(() => browserPick(id, on));
  };
  const annotate = (pick?: BrowserComment["pick"]) => {
    const owner = pickOwner.current;
    pickOwner.current = undefined;
    if (!owner || owner !== sessionRef.current) return;
    enqueue(async () => {
      setCapturing(true);
      try {
        if (!pick) await browserPick(id, false);
        const shot = await browserCapture(id);
        if (owner !== sessionRef.current) return;
        if (pick && pick.element.url !== shot.url) throw new Error(t("The page changed. Pick the element again."));
        setComment({ owner, shot, pick });
      } finally {
        setCapturing(false);
      }
    });
  };
  const picked = (pick: BrowserPick) => {
    if ("error" in pick) setError(pick.error);
    else if ("element" in pick && pickOwner.current && pickOwner.current === sessionRef.current) {
      if (commenting) annotate(pick);
      else attach([pickFile(pick)], attachedNotice(pick.element));
    }
    pickOwner.current = undefined;
    setCommenting(false);
  };
  useEffect(() => {
    if (pickOwner.current && pickOwner.current !== session) togglePick(false);
    setComment(null);
  }, [session, id]);
  // A panel that sessions share goes on to the next one; the page floats over the chat it was floated in.
  useEffect(() => setFloated(false), [session]);
  const capture = (draw: boolean) =>
    enqueue(async () => {
      setCapturing(true);
      try {
        const shot = await browserCapture(id);
        const file = captureFile(shot);
        if (draw) setDrawing(file);
        else attach([file], attachedNotice({ url: state?.shown || shot.url }));
      } finally {
        setCapturing(false);
      }
    });

  const zoomTo = (scale: number) => {
    zoom.current = scale;
    act({ kind: "zoom", scale });
    clearTimeout(timers.current.zoom);
    setZoomShown(true);
    timers.current.zoom = setTimeout(() => setZoomShown(false), ZOOM_INDICATOR_MS);
  };
  const find = (text: string, forward: boolean, next: boolean) =>
    enqueue(async () => {
      const result = await browserFind(id, text, forward, next);
      setFound(text ? result : null);
    });
  const [findRequest, setFindRequest] = useState(0);
  const showFind = () => {
    setFinding(true);
    setFindRequest((value) => value + 1);
  };
  // A native child can send Find before the window has regained the keyboard.
  // Wait for React to mount the input. Cover both possible orderings of the focus event.
  useEffect(() => {
    if (!finding || !opened) return;
    const select = () => {
      findField.current?.focus();
      findField.current?.select();
    };
    const frame = requestAnimationFrame(select);
    window.addEventListener("focus", select, { once: true });
    return () => {
      cancelAnimationFrame(frame);
      window.removeEventListener("focus", select);
    };
  }, [findRequest, finding, opened]);
  const closeFind = () => {
    setFinding(false);
    setQuery("");
    setFound(null);
    find("", true, false);
    act({ kind: "focus" });
  };
  const recording = useTabRecording(id, front && opened, setError);
  const run = (key: BrowserKey) => {
    recording.shortcut(key);
    if (key === "address") {
      addressField.current?.focus();
      addressField.current?.select();
    } else if (!opened) {
      return;
    } else if (key === "find") showFind();
    else if (key === "reload" || key === "hardReload") act({ kind: key });
    else if (key === "zoomIn") zoomTo(stepZoom(zoom.current, 1));
    else if (key === "zoomOut") zoomTo(stepZoom(zoom.current, -1));
    else if (key === "zoomReset") zoomTo(1);
  };
  const press = (key: BrowserKey) => {
    if (isWindowKey(key)) replayKey(document, key, isMac());
    else run(key);
  };

  // The native view's events reach the latest render.
  const handlers = useRef({ picked, press });
  handlers.current = { picked, press };
  useEffect(() => {
    const listeners = [
      onTabEvent<BrowserState>(STATE_EVENT, id, (next) => {
        setState(next);
        zoom.current = next.zoom;
        if (document.activeElement !== addressField.current) setAddress(next.shown);
      }),
      onTabEvent<BrowserPick>(PICK_EVENT, id, (pick) => handlers.current.picked(pick)),
      onTabEvent<BrowserKeyEvent>(KEY_EVENT, id, ({ key }) => handlers.current.press(key)),
    ];
    const pendingTimers = timers.current;
    const queue = pending;
    return () => {
      tellPage(id, null);
      listeners.forEach(stopListening);
      clearTimeout(pendingTimers.zoom);
      // After whatever is still under way; a tab that never opened a page has nothing to close.
      if (!agentRef.current)
        queue.current = queue.current.then(() => browserAction(id, { kind: "close" })).catch(() => undefined);
    };
    // `pending` is the tab's for as long as it has this view.
    // oxlint-disable-next-line react-hooks/exhaustive-deps
  }, [id]);

  // An agent's page was there before the tab: what it reported so far is asked for, and what it reports next is newer.
  useEffect(() => {
    if (!agentRef.current) return undefined;
    let gone = false;
    void agentBrowserState(id).then(
      (known) => {
        if (gone) return;
        setState((heard) => heard ?? known);
        zoom.current = known.zoom;
        if (document.activeElement !== addressField.current) setAddress(known.shown);
      },
      // The tab closed meanwhile, and leaves the window.
      () => undefined,
    );
    return () => {
      gone = true;
    };
  }, [id]);
  // It outlives this component. Before the next one that shows it takes it, it goes out of sight.
  useLayoutEffect(() => {
    if (!agentRef.current) return undefined;
    const queue = agentQueue(id);
    return () => {
      wanted.current = null;
      queue.current = queue.current.then(() => browserPlace(id, null)).catch(() => undefined);
    };
  }, [id]);
  // The agent resized its tab, or the user did in the device toolbar.
  const agentViewport = shared && viewportKey(shared.viewport);
  const saidViewport = useRef(agentViewport);
  useEffect(() => {
    if (!sharedRef.current) saidViewport.current = undefined;
    // An agent that comes to the user's tab hears its size, below, before it says one.
    if (saidViewport.current === undefined || saidViewport.current === agentViewport) return;
    saidViewport.current = agentViewport;
    // Out of sight the agent's own resize went straight to the view.
    emulated.current = "";
    setViewport(sharedRef.current!.viewport);
    setAspectRatio(null);
  }, [agentViewport]);
  const isShared = !!shared;
  useEffect(() => {
    const key = viewportKey(viewport);
    if (!isShared || saidViewport.current === key) return;
    saidViewport.current = key;
    agentAct({ kind: "viewport", setting: viewport });
    // `agentAct` reads only the id and setters.
    // oxlint-disable-next-line react-hooks/exhaustive-deps
  }, [viewport, isShared]);

  // A new page starts a new search.
  const url = state?.url;
  useEffect(() => {
    setFound(null);
  }, [url]);
  const replaced = replacesPage(state?.problem ?? null);
  // The picture is of the page that went out of sight, not of the next one.
  useEffect(still.drop, [url, front, replaced, still.drop]);

  /** Runs `start` once the page has a place of some size: a tab that just came in front may not be laid out yet. */
  const whenPlaced = (start: () => void) => {
    const element = stage.current;
    if (!element) return undefined;
    let used = false;
    const once = () => {
      if (used || !stageBounds()) return;
      used = true;
      start();
    };
    const observer = new ResizeObserver(once);
    observer.observe(element);
    once();
    return () => observer.disconnect();
  };

  useEffect(() => {
    if (!request || covered || !front) return undefined;
    return whenPlaced(() => {
      request.consumed();
      open(request.url, request.remember ?? false);
    });
    // `open` reads only refs and setters.
    // oxlint-disable-next-line react-hooks/exhaustive-deps
  }, [request, covered, front]);

  // The tab stands for one that closed, or copies one: it starts where that one was, once it is in front.
  useEffect(() => {
    if (begun || !initial || request || covered || !front) return undefined;
    return whenPlaced(() => {
      setBegun(true);
      open(initial, false);
    });
    // `open` reads only refs and setters.
    // oxlint-disable-next-line react-hooks/exhaustive-deps
  }, [begun, initial, request, covered, front]);

  // The panel changed its mind about the sound of a page that is open.
  useEffect(() => {
    if (!opened || sound.current === silent) return;
    enqueue(async () => {
      // An address opened meanwhile already asked for it.
      if (sound.current === silent) return;
      try {
        await browserAction(id, { kind: "mute", muted: silent });
        sound.current = silent;
      } catch (cause) {
        // The view holds what it held: whoever keeps the state hears so, and the tab says why.
        sound.current = !silent;
        callbacks.current.onMutedChange?.(!silent);
        throw cause;
      }
    });
    // `enqueue` reads only a ref and a setter.
    // oxlint-disable-next-line react-hooks/exhaustive-deps
  }, [silent, opened, id]);

  // What the panel keeps of the tab.
  const location = tabLocation({ opened, arriving, begun, initial, state });
  const audible = opened && !!state?.audible;
  const title = opened ? (state?.title ?? "") : "";
  useEffect(() => {
    if (location === undefined || location === told.current.location) return;
    told.current.location = location;
    callbacks.current.onLocation?.(location);
  }, [location]);
  useEffect(() => {
    if (audible === told.current.audible) return;
    told.current.audible = audible;
    callbacks.current.onAudibleChange?.(audible);
  }, [audible]);
  useEffect(() => {
    if (title === told.current.title) return;
    told.current.title = title;
    callbacks.current.onTitle?.(title);
  }, [title]);

  const problem = state?.problem ?? null;
  const hidden = covered || !front || !!drawing || !!comment || replaced;
  const place = () => {
    if (!opened) return;
    const next = placement();
    const obscured = !!next && isObscured(next.bounds);
    // On narrow windows the dock itself is a dialog. Only tabs behind its sheet are inert.
    const behindSheet = stage.current?.closest("[data-tab-content][inert]");
    const rect = hidden || behindSheet || obscured ? null : (next?.bounds ?? null);
    tellPage(id, rect);
    // A page without a place keeps the size it was last laid out at. So does one an agent has out of sight, which the agent
    // may resize itself, and one a dialog holds, which answers nothing.
    const measured = next && (!shared || (rect && !shared.dialog));
    const size = measured ? JSON.stringify(next.emulation) : (wanted.current?.size ?? emulated.current);
    const where = JSON.stringify(rect);
    // What the view is on its way to: the last asked of it, whether it got there yet or not.
    const ahead = wanted.current;
    const [aheadWhere, aheadSize] = ahead
      ? [JSON.stringify(ahead.rect), ahead.size]
      : [placed.current, emulated.current];
    if (aheadWhere === where && aheadSize === size) return;
    wanted.current = { rect, size, pictured: !!next && front && !behindSheet && !replaced };
    // The one already queued takes it.
    if (ahead) return;
    enqueue(async () => {
      let failure: unknown;
      // Whatever is wanted by now: a rail being dragged asked for many sizes since this was queued. A size the view
      // refused is not asked for again, and does not keep the place or a later size from it.
      for (let next = wanted.current; next; next = wanted.current) {
        wanted.current = null;
        const { rect, size, pictured } = next;
        const where = JSON.stringify(rect);
        try {
          if (emulated.current !== size) {
            emulated.current = size;
            await browserAction(id, { kind: "viewport", viewport: JSON.parse(size) as BrowserViewport | null });
          }
        } catch (cause) {
          failure ??= cause;
        }
        try {
          if (placed.current !== where) {
            placed.current = where;
            if (!rect && pictured) {
              await still.take(id);
              // What covered the page may have gone away meanwhile.
              if (wanted.current) {
                placed.current = "";
                continue;
              }
            }
            await browserPlace(id, rect);
          }
          if (rect) still.drop();
        } catch (cause) {
          failure ??= cause;
        }
      }
      if (failure !== undefined) throw failure;
    });
  };
  const placeRef = useRef(place);
  placeRef.current = place;
  useLayoutEffect(place);
  useEffect(() => {
    const element = stage.current;
    if (!element) return;
    const measure = () => {
      const rect = element.getBoundingClientRect();
      setArea((known) =>
        known?.width === rect.width && known.height === rect.height
          ? known
          : { width: rect.width, height: rect.height },
      );
    };
    const size = new ResizeObserver(measure);
    size.observe(element);
    measure();
    return () => size.disconnect();
  }, [floats]);
  useEffect(() => {
    const element = stage.current;
    if (!element || !opened) return;
    const again = () => placeRef.current();
    const size = new ResizeObserver(again);
    size.observe(element);
    // The dock moves a tab without resizing it when a neighbouring pane changes.
    const position = new MutationObserver(again);
    for (const layer of [element.closest("[data-tab-content]"), element.closest("[data-floating-frame]")])
      if (layer) position.observe(layer, { attributes: true });
    // A select can keep its listbox mounted after the exit animation. Its
    // rectangle disappears without a childList mutation, just as on reopen
    // it can acquire a rectangle without adding any nodes.
    const overlaySize = new ResizeObserver(again);
    // It is put in its place after it was added.
    const overlayPlace = new MutationObserver(again);
    const observeOverlays = () => {
      overlaySize.disconnect();
      overlayPlace.disconnect();
      for (const overlay of document.querySelectorAll(OVERLAY)) {
        overlaySize.observe(overlay);
        for (const placed of [overlay, overlay.parentElement!])
          overlayPlace.observe(placed, { attributes: true, attributeFilter: ["style"] });
      }
    };
    observeOverlays();
    const popups = new MutationObserver((changes) => {
      const touched = changes.some((change) =>
        [...change.addedNodes, ...change.removedNodes].some(
          (node) => node instanceof Element && (node.matches(OVERLAY) || node.querySelector(OVERLAY) !== null),
        ),
      );
      if (touched) {
        observeOverlays();
        again();
      }
    });
    popups.observe(document.body, { childList: true, subtree: true });
    window.addEventListener("resize", again);
    return () => {
      size.disconnect();
      overlaySize.disconnect();
      overlayPlace.disconnect();
      position.disconnect();
      popups.disconnect();
      window.removeEventListener("resize", again);
    };
  }, [opened, floats]);

  // A page whose process ended starts again by itself, a few times (browser-recovery.ts); then the tab says so and waits.
  const crashed = opened && problem?.kind === "crashed";
  // Decide before paint. The manual reload panel is only for a crash we cannot recover from.
  useLayoutEffect(() => {
    if (!crashed) return setManualReload(false);
    // The page that comes back is another process: it is told the size it lays out at again, as a new view is.
    const restate = () => {
      emulated.current = "null";
      placeRef.current();
    };
    const plan = planCrashRecovery(recovery.current, Date.now());
    if (!plan) {
      setManualReload(true);
      return restate;
    }
    recovery.current = plan.state;
    setManualReload(false);
    const again = setTimeout(() => act({ kind: "reload" }), plan.delayMs);
    // A page that does not come back is the user's to start.
    const given = setTimeout(() => setManualReload(true), plan.delayMs + RECOVERY_SETTLE_MS);
    return () => {
      clearTimeout(again);
      clearTimeout(given);
      restate();
    };
    // `act` reads only a ref, a setter and the id.
    // oxlint-disable-next-line react-hooks/exhaustive-deps
  }, [crashed, id]);

  const toggleDeviceToolbar = () => {
    setAspectRatio(null);
    if (viewport.kind !== "fill") return setViewport(FILL_VIEWPORT);
    const panel = stageBounds();
    setViewport(
      viewportForToggle({ defaultViewport: browserPreferences.get().defaultViewport, panel, zoom: zoom.current }),
    );
  };
  const menuAction = (action: BrowserMenuAction) => {
    if (action === "record") recording.show();
    else if (action === "find") showFind();
    else if (action === "hardReload") act({ kind: "hardReload" });
    else if (action === "devTools") act({ kind: "devTools" });
    else if (action === "deviceToolbar") toggleDeviceToolbar();
    else if (action === "clearCookies") act({ kind: "clearCookies" });
    else if (action === "clearCache") act({ kind: "clearCache" });
    else if (action === "clearHistory") forget(null);
    else home();
  };

  const onKeyDown = (event: ReactKeyboardEvent) => {
    if (event.key === "Escape" && state?.picking) {
      event.preventDefault();
      togglePick(false);
      return;
    }
    const key = keyOfEvent(event, isMac());
    if (!key || (key !== "address" && !opened)) return;
    event.preventDefault();
    event.stopPropagation();
    run(key);
  };

  const loading = state?.loading ?? false;
  const picking = state?.picking ?? false;
  const appearance = state?.appearance ?? "system";
  const currentZoom = state?.zoom ?? 1;
  const overPage = problem && !replacesPage(problem) && !sameProblem(problem, dismissed) ? problem : null;
  /** What shows in place of the page; nothing while a page that stopped is being started again. */
  const inPlace = opened && problem && replacesPage(problem) && (!crashed || manualReload) ? problem : null;
  const outsideAddress = opened && isWeb(state?.shown ?? "") ? (state?.shown ?? "") : "";
  // The toolbar and the rails belong to a page that shows.
  const deviceLayout =
    opened && shownDevice && area && !replacesPage(problem) ? layoutOf(framed)(area, shownDevice, currentZoom) : null;
  // The entries are the same while a page opens and once it is there: one that came in between would move the others
  // under the pointer, and a click on Start page would clear the history.
  const more = browserMenuEntries({
    opened,
    devTools: state?.devTools ?? true,
    deviceToolbar: device !== null,
    profile: opened || arriving ? findProfile(preferences, viewProfile)?.name : undefined,
    agent: !!agent,
    mac: isMac(),
  });

  const page = (
    <div
      ref={stage}
      className={cn("relative h-full min-h-0 flex-1", deviceLayout && "bg-surface-muted")}
      data-browser-viewport={opened ? id : undefined}
    >
      {deviceLayout && shownDevice && (
        <>
          {!framed && (
            <DeviceToolbar
              setting={shownDevice}
              width={deviceLayout.canvasWidth}
              aspectRatio={aspectRatio}
              onAspectRatioChange={setAspectRatio}
              onChange={setViewport}
            />
          )}
          {/* What shows of the page's place while something hides the native view over it. */}
          <div
            aria-hidden
            className="absolute bg-background"
            style={{
              left: deviceLayout.viewportX,
              top: deviceLayout.viewportY,
              width: deviceLayout.viewportWidth,
              height: deviceLayout.viewportHeight,
            }}
          />
          {!framed && (
            <ViewportResizeHandles
              layout={deviceLayout}
              active={resize.drag?.direction ?? null}
              onPointerDown={resize.onPointerDown}
              onKeyDown={resize.onKeyDown}
            />
          )}
        </>
      )}
      {opened && still.url && !inPlace && (
        <img
          alt=""
          src={still.url}
          className="pointer-events-none absolute object-cover object-left-top"
          style={
            deviceLayout
              ? {
                  left: deviceLayout.viewportX,
                  top: deviceLayout.viewportY,
                  width: deviceLayout.viewportWidth,
                  height: deviceLayout.viewportHeight,
                }
              : { inset: 0, width: "100%", height: "100%" }
          }
        />
      )}
      {!opened && (
        <StartPage
          recent={recent.data ?? []}
          servers={servers.data ?? (servers.isError || !session ? [] : undefined)}
          onOpen={open}
          onForget={forget}
        />
      )}
      {inPlace && (
        <ProblemView
          problem={inPlace}
          onRetry={() => (inPlace.kind === "crashed" ? act({ kind: "reload" }) : open(inPlace.url))}
        />
      )}
    </div>
  );

  // No landmark of its own: the dock's pane is already the region named after the tab. The attributes say which native
  // view is the tab's and what it reported; the window's keys leave reload and zoom to the tab that has the focus.
  return (
    <>
      <div
        className="flex h-full min-h-0 flex-col"
        onKeyDown={onKeyDown}
        // A thumb press would otherwise put the focus in the address field, which then stops following the page.
        onMouseDown={(event) => {
          if (thumbDirection(event.button)) event.preventDefault();
        }}
        // WebView2 steps the window's own history on a thumb button unless the press is taken. Over the tab it is the
        // page's.
        onMouseUp={(event) => {
          const direction = thumbDirection(event.button);
          if (!direction || event.defaultPrevented) return;
          event.preventDefault();
          if (direction === "back" ? state?.canGoBack : state?.canGoForward) act({ kind: direction });
        }}
        data-browser-tab={id}
        data-browser-agent={agent?.session}
        data-browser-location={(opened && state?.location) || undefined}
        data-browser-muted={opened && state ? String(state.muted) : undefined}
        data-browser-audible={opened && state ? String(state.audible) : undefined}
        data-browser-profile={(opened && viewProfile) || undefined}
        data-browser-device={opened && shownDevice ? `${shownDevice.width}x${shownDevice.height}` : undefined}
      >
        {!bare && (
          <div className="relative mb-3 flex h-7 flex-none items-center gap-1 px-2">
            <div role="group" aria-label={t("Navigation")} className="flex flex-none gap-0.5">
              <ToolButton
                label={t("Back")}
                keys={isMac() ? "mod+[" : "alt+left"}
                icon="arrow-left"
                disabled={!state?.canGoBack}
                onClick={() => act({ kind: "back" })}
              />
              <ToolButton
                label={t("Forward")}
                keys={isMac() ? "mod+]" : "alt+right"}
                icon="arrow-right"
                disabled={!state?.canGoForward}
                onClick={() => act({ kind: "forward" })}
              />
              <ToolButton
                label={loading ? t("Stop") : t("Refresh")}
                keys={loading ? undefined : "mod+r"}
                icon="rotate-cw"
                disabled={!opened}
                onClick={() => act({ kind: loading ? "stop" : "reload" })}
                className={loading ? "[&_svg]:animate-spin motion-reduce:[&_svg]:animate-none" : undefined}
              />
            </div>
            <form
              className="group/address relative min-w-0 flex-1"
              onSubmit={(event) => {
                event.preventDefault();
                open(address);
              }}
            >
              <input
                ref={addressField}
                aria-label={t("Address")}
                placeholder={t("Search or enter URL")}
                spellCheck={false}
                autoCapitalize="off"
                autoCorrect="off"
                value={address}
                onChange={(event) => setAddress(event.target.value)}
                // The same address pasted over itself is an input, but no change to React.
                onInput={() => (addressTyped.current = true)}
                onFocus={(event) => event.currentTarget.select()}
                onKeyDown={(event) => {
                  if (event.key !== "Escape" || event.nativeEvent.isComposing) return;
                  event.preventDefault();
                  setAddress(state?.shown ?? "");
                  addressTyped.current = false;
                  if (opened) act({ kind: "focus" });
                  else event.currentTarget.blur();
                }}
                className={cn(
                  "field h-7 w-full rounded-control border px-2 text-sm text-foreground placeholder:text-muted",
                  outsideAddress && "pr-8",
                )}
              />
              {outsideAddress && (
                <button
                  type="button"
                  aria-label={t("Open in system browser")}
                  title={t("Open in system browser")}
                  onClick={() => outside(outsideAddress)}
                  className="absolute top-1/2 right-1 -translate-y-1/2 rounded-md p-1 text-secondary opacity-0 group-focus-within/address:opacity-100 group-hover/address:opacity-100 hover:bg-surface-muted hover:text-foreground focus-visible:opacity-100"
                >
                  <Icon name="external-link" className="size-3.5" />
                </button>
              )}
            </form>
            {/* The page is a view over the window, so the pill stands beside it. */}
            {opened && zoomShown && (
              <span
                role="status"
                className="flex-none rounded-full border border-border/70 bg-surface-raised px-2.5 py-0.5 text-xs font-medium tabular-nums"
              >
                {zoomLabel(currentZoom)}
              </span>
            )}
            {session && opened && (
              <>
                <ToolButton
                  label={picking ? t("Cancel annotation (Esc)") : t("Annotate elements, regions, and drawings")}
                  icon="mouse-pointer-click"
                  pressed={picking}
                  onClick={() => togglePick(!picking)}
                />
                <span className="relative flex">
                  <ToolButton
                    label={recording.recording ? t("Stop recording") : t("Screenshot · Shift-click to record")}
                    icon="camera"
                    pressed={recording.recording}
                    disabled={capturing}
                    onClick={(event) => {
                      if (recording.recording) recording.stop();
                      else if (event.shiftKey) recording.start();
                      else capture(false);
                    }}
                  />
                  {recording.recording && (
                    <span
                      aria-hidden
                      className="pointer-events-none absolute top-0.5 right-0.5 size-1.5 rounded-full bg-danger motion-safe:animate-pulse"
                    />
                  )}
                </span>
                {onDock && (
                  <ToolButton
                    label={floats ? t("Close floating preview") : t("Float preview over chat")}
                    icon="picture-in-picture-2"
                    pressed={floats}
                    onClick={() => setFloated(!floats)}
                  />
                )}
              </>
            )}
            <span role="status" className="sr-only">
              {capturing ? t("Taking a screenshot…") : ""}
            </span>
            <BrowserMenu
              entries={more}
              zoom={currentZoom}
              appearance={appearance}
              onAction={menuAction}
              onAppearance={(next) => act({ kind: "appearance", appearance: next })}
              onZoom={(step) => zoomTo(step === 0 ? 1 : stepZoom(zoom.current, step))}
            />
            <span aria-hidden data-loading={loading} className="browser-progress bg-accent" />
          </div>
        )}
        {shared && (!bare || shared.dialog) && <AgentStrip agent={shared} act={agentAct} />}
        {recording.bar}
        {error && (
          <div
            role="alert"
            className="flex flex-none items-center gap-2 border-b border-border-subtle px-3 py-1 text-xs transition-opacity duration-(--duration-standard) starting:opacity-0"
          >
            <Icon name="circle-alert" className="size-3.5 text-danger" />
            <span className="line-clamp-2 min-w-0 flex-1" title={error}>
              {error}
            </span>
            <IconButton label={t("Dismiss")} icon="close" onClick={() => setError("")} />
          </div>
        )}
        {picking && (
          <PickBar
            onCancel={() => togglePick(false)}
            commenting={commenting}
            onComment={() => setCommenting(!commenting)}
            onArea={() => annotate()}
            onDraw={() => {
              togglePick(false);
              capture(true);
            }}
          />
        )}
        {overPage && <NoticeBar problem={overPage} onOpenOutside={outside} onDismiss={() => setDismissed(overPage)} />}
        {finding && opened && (
          // The page is a view of its own over this one: the bar needs a row beside it.
          <div className="relative h-13 flex-none border-b border-border-subtle">
            <FindBar
              label={t("Find in page")}
              inputRef={findField}
              query={query}
              matches={found && { active: found.active, total: found.matches }}
              onQuery={(text) => {
                setQuery(text);
                find(text, true, false);
              }}
              onStep={(by) => find(query, by > 0, true)}
              onClose={closeFind}
            />
          </div>
        )}
        {floats ? (
          <>
            <p className="flex min-h-0 flex-1 items-center justify-center p-6 text-center text-sm text-muted">
              {t("This page floats over the chat.")}
            </p>
            <FloatingFrame
              recording={recording.recording}
              openInPanel={() => {
                setFloated(false);
                onDock();
              }}
              close={() => setFloated(false)}
            >
              {page}
            </FloatingFrame>
          </>
        ) : (
          page
        )}
      </div>
      {comment && comment.owner === session && (
        <BrowserCommentDialog
          context={comment}
          onCancel={() => setComment(null)}
          onAttach={(files) => {
            setComment(null);
            if (sessionRef.current === comment.owner)
              attach(files, t("Attached the comment and screenshot to the message."));
          }}
        />
      )}
      {drawing && (
        <AnnotateDialog
          file={drawing}
          onDone={(file) => {
            setDrawing(null);
            attach([file], attachedNotice({ url: state?.shown ?? "" }));
          }}
          onCancel={() => setDrawing(null)}
        />
      )}
    </>
  );
}

/** A 24 px button whose tooltip names the key that does the same. */
function ToolButton({
  label,
  keys,
  icon,
  pressed,
  disabled,
  onClick,
  className,
}: {
  label: string;
  keys?: string;
  icon: IconName;
  pressed?: boolean;
  disabled?: boolean;
  onClick: (event: MouseEvent) => void;
  className?: string;
}) {
  return (
    <GlyphButton
      label={label}
      title={keys ? titledKey(label, keys) : label}
      icon={icon}
      aria-pressed={pressed}
      disabled={disabled}
      onClick={onClick}
      className={cn("aria-pressed:bg-surface-muted aria-pressed:text-accent", className)}
    />
  );
}
