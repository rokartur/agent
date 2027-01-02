// The paired device's app: the same React, TanStack Query and @rokartur/ui as the desktop, and the desktop's own
// session views (TabContent, ThreadView, Composer) for every conversation. This file holds the shell around them:
// the connection, the navigation for a phone or a wide screen, the palette, key commands and shared files.
import "./index.css";
import "./mobile.css";
import { Button } from "@rokartur/ui/button";
import {
  CommandPaletteHeader,
  CommandPaletteList,
  CommandPaletteRoot,
  useCommandPalette,
  type CommandItem,
} from "@rokartur/ui/command-palette";
import { Dialog, DialogPopup, DialogTitle } from "@rokartur/ui/dialog";
import { UiHostProvider } from "@rokartur/ui/host";
import { motionTokens } from "@rokartur/ui/motion";
import {
  ToastStackAction,
  ToastStackClose,
  ToastStackIcon,
  ToastStackProvider,
  ToastStackText,
  ToastStackViewport,
  useToastStack,
} from "@rokartur/ui/toast-stack";
import { QueryClient, QueryClientProvider, useQuery, useQueryClient } from "@tanstack/react-query";
import { motion, useReducedMotion } from "motion/react";
import {
  Component,
  StrictMode,
  Suspense,
  lazy,
  useEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type ReactNode,
} from "react";
import { createRoot } from "react-dom/client";
import { appearanceSnapshot, installAppearance, subscribeAppearance } from "./appearance";
import { Icon } from "./icon";
import type { IconName } from "../icons";
import { searchSessions, sidebar, type Row } from "./ipc";
import { MemoryEditor } from "./memory-editor";
import { readAloud } from "./read-aloud";
import { undoLatestFiling } from "./mobile-filing";
import { HomeScreen, NewSession, STATUS_LABELS, homeView, rowsOf, useHomeView } from "./mobile-home";
import { installKeyCommands, installReturnKey, createKeyboardWatch, isApple, shortcutLabel } from "./mobile-keys";
import { PairScreen } from "./mobile-pair";
import { prefs } from "./mobile-prefs";
import { setReducedMotion } from "./native";
import { back, go, hashOf, useScreen, type Screen } from "./mobile-routes";
import { SECURITY_NOTES, computerOrigin, securityOf } from "./mobile-pairing";
import {
  ago,
  connectionLabel,
  onPairingRequest,
  useConnection,
  useFilings,
  useKnown,
  useOutbox,
  useRuntime,
} from "./mobile-runtime";
import { copyText } from "./mobile-ui";
import { SessionScreen } from "./mobile-session";
import type { DiffRequest } from "./diff-request";
import { ShareInbox } from "./mobile-share";
import { sendAllTaps, ThreadWidgetCard } from "./mobile-widget-view";
import { canOperate, canReadChanges, TransportError } from "./mobile-transport";
import { WidgetCardOnDevice } from "./widgets-card";

const PrsScreen = lazy(async () => ({ default: (await import("./mobile-prs")).PrsScreen }));
const PrScreen = lazy(async () => ({ default: (await import("./mobile-prs")).PrScreen }));
const UsageScreen = lazy(async () => ({ default: (await import("./mobile-usage")).UsageScreen }));
const SettingsScreen = lazy(async () => ({ default: (await import("./mobile-settings")).SettingsScreen }));
const TerminalScreen = lazy(async () => ({ default: (await import("./mobile-terminal")).TerminalScreen }));

const ChangesScreen = lazy(async () => ({ default: (await import("./mobile-changes")).ChangesScreen }));

/** Wide enough for the session list beside a session, as Material 3's expanded window class. */
const WIDE = "(min-width: 840px)";

export function mount(root: HTMLElement) {
  installAppearance({ openPage: () => go({ name: "settings", page: "appearance" }) });
  const client = new QueryClient({
    defaultOptions: {
      // The device's IPC answers offline from what it kept: a query must run without the browser's network.
      queries: {
        networkMode: "always",
        retry: (count, error) => count < 1 && !(error instanceof TransportError && !error.network),
      },
      mutations: { networkMode: "always" },
    },
  });
  createRoot(root).render(
    <StrictMode>
      <UiHostProvider host={{ desktop: false }}>
        <QueryClientProvider client={client}>
          <ToastStackProvider>
            <WidgetCardOnDevice value={ThreadWidgetCard}>
              <App />
            </WidgetCardOnDevice>
            <ToastStackViewport label="Notifications" className="m-toasts">
              <ToastStackIcon />
              <ToastStackText />
              <ToastStackAction />
              <ToastStackClose />
            </ToastStackViewport>
          </ToastStackProvider>
          <MemoryEditor />
        </QueryClientProvider>
      </UiHostProvider>
    </StrictMode>,
  );
}

function App() {
  setReducedMotion(useSyncExternalStore(subscribeAppearance, () => appearanceSnapshot().reducedMotion));
  const connection = useConnection();
  const known = useKnown();
  const { code, crash } = useRuntime();
  const [pairing, setPairing] = useState(code !== null);
  useEffect(() => crash.ready(), [crash]);
  useEffect(() => onPairingRequest(() => setPairing(true)), []);
  useLiveQueries();
  useReadAloudInBackground();
  const unpaired = connection.state === "unpaired" || (!known && connection.state === "starting");
  if (pairing || unpaired) {
    return (
      <PairScreen
        code={pairing ? code : null}
        reason={connection.state === "unpaired" ? connection.reason : "none"}
        done={() => setPairing(false)}
        cancel={known ? () => setPairing(false) : undefined}
      />
    );
  }
  return <Shell />;
}

/** What the computer said while this device was away reaches the open views when the stream returns. */
function useLiveQueries() {
  const client = useQueryClient();
  const { transport } = useRuntime();
  // A filing that went, or another tab's: the list shows the computer's answer.
  const filings = useFilings(useKnown()?.host.id)
    .map((filing) => `${filing.session} ${filing.section} ${filing.archived}`)
    .join("\n");
  useEffect(() => void client.invalidateQueries({ queryKey: ["sidebar"] }), [client, filings]);
  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    let readAt = -Infinity;
    const readLists = () => {
      // A list still on its way may miss the change, and on a slow link a second one would only queue behind it.
      if (client.isFetching({ queryKey: ["sidebar"] })) {
        timer = setTimeout(readLists, 100);
        return;
      }
      timer = undefined;
      readAt = performance.now();
      void client.invalidateQueries({ queryKey: ["sidebar"] });
      void client.invalidateQueries({ queryKey: ["sessions"] });
    };
    const stops = [
      transport.on("hello", () => {
        for (const key of ["records", "sidebar", "warm", "widgets", "sessions", "activity"]) {
          void client.invalidateQueries({ queryKey: [key] });
        }
        // Ticks and counts made offline go before the list is read again.
        void sendAllTaps().then(() => client.invalidateQueries({ queryKey: ["widgets"] }));
      }),
      transport.on("widgets", () => void client.invalidateQueries({ queryKey: ["widgets"] })),
      // The computer's own word that what the lists show changed: read them at once, but at most every two seconds.
      transport.on("sessions", () => {
        timer ??= setTimeout(readLists, Math.max(0, readAt + 2000 - performance.now()));
      }),
    ];
    return () => {
      clearTimeout(timer);
      for (const stop of stops) stop();
    };
  }, [client, transport]);
}

/** Reading aloud goes on in the background when the setting allows, with lock screen controls where offered. */
function useReadAloudInBackground() {
  useEffect(() => {
    const reader = readAloud();
    const session = "mediaSession" in navigator ? navigator.mediaSession : null;
    const update = () => {
      if (!session) return;
      const state = reader.state();
      const active = state.status === "playing" || state.status === "paused" || state.status === "loading";
      session.metadata = active ? new MediaMetadata({ title: "Reading aloud", artist: "Agent" }) : null;
      session.playbackState = !active ? "none" : state.status === "paused" ? "paused" : "playing";
    };
    if (session) {
      session.setActionHandler("play", () => reader.resume());
      session.setActionHandler("pause", () => reader.pause());
      session.setActionHandler("stop", () => reader.stop());
    }
    const hidden = () => {
      if (document.visibilityState === "hidden" && !prefs.getState().readAloudBackground) reader.pause();
    };
    const stop = reader.subscribe(update);
    document.addEventListener("visibilitychange", hidden);
    return () => {
      stop();
      document.removeEventListener("visibilitychange", hidden);
      if (session) for (const action of ["play", "pause", "stop"] as const) session.setActionHandler(action, null);
    };
  }, []);
}

function useMedia(query: string) {
  const [matches, setMatches] = useState(() => matchMedia(query).matches);
  useEffect(() => {
    const list = matchMedia(query);
    const change = () => setMatches(list.matches);
    list.addEventListener("change", change);
    change();
    return () => list.removeEventListener("change", change);
  }, [query]);
  return matches;
}

const NAV: { label: string; icon: IconName; screen: Screen; match: Screen["name"][] }[] = [
  {
    label: "Threads",
    icon: "message-circle",
    screen: { name: "home" },
    match: ["home", "session", "changes", "terminal"],
  },
  { label: "Pull requests", icon: "git-pull-request", screen: { name: "prs", project: null }, match: ["prs", "pr"] },
  { label: "Usage", icon: "chart-pie", screen: { name: "usage" }, match: ["usage"] },
  { label: "Settings", icon: "settings", screen: { name: "settings", page: null }, match: ["settings"] },
];

function Shell() {
  const canCreate = canOperate(useKnown(), "start_session");
  const screen = useScreen();
  const wide = useMedia(WIDE);
  const [listShown, setListShown] = useState(true);
  const [palette, setPalette] = useState(false);
  const [creating, setCreating] = useState(false);
  // The home screen's "New thread" shortcut (mobile.webmanifest) opens the dialog once, then leaves the address.
  useEffect(() => {
    const take = () => {
      if (!/[?&]new=1\b/.test(location.hash)) return;
      if (canCreate) setCreating(true);
      go({ name: "home" }, true);
    };
    take();
    addEventListener("hashchange", take);
    return () => removeEventListener("hashchange", take);
  }, [canCreate]);
  const { toast } = useToastStack();
  const apple = useMemo(() => isApple(navigator.platform, navigator.userAgent), []);
  const view = useHomeView();
  const listing = useQuery({ queryKey: ["sidebar", view], queryFn: () => sidebar(homeView(view)) });
  const rows = useMemo(() => rowsOf(listing.data), [listing.data]);
  const order = useRef<Row[]>(rows);
  order.current = rows;
  const sessionId = "id" in screen ? screen.id : null;

  useEffect(() => {
    const keyboard = createKeyboardWatch(window);
    const measure = () => keyboard.measure();
    window.visualViewport?.addEventListener("resize", measure);
    const stopReturn = installReturnKey(window, () => prefs.getState().returnKey, keyboard.shown);
    return () => {
      window.visualViewport?.removeEventListener("resize", measure);
      stopReturn();
    };
  }, []);

  useEffect(
    () =>
      installKeyCommands(window, apple, (command) => {
        switch (command.type) {
          case "jump": {
            const row = order.current[command.index];
            if (!row) return false;
            go({ name: "session", id: row.id });
            return true;
          }
          case "palette":
            setPalette(true);
            return true;
          case "newTask":
            if (!canCreate) return false;
            setCreating(true);
            return true;
          case "find": {
            if (screen.name !== "home") return false;
            document.querySelector<HTMLInputElement>("[data-home-search] input")?.focus();
            return true;
          }
          case "back":
            back(screen);
            return true;
          case "toggleSidebar":
            if (!wide) return false;
            setListShown((shown) => !shown);
            return true;
          case "terminal":
            if (!sessionId) return false;
            go({ name: "terminal", id: sessionId });
            return true;
          case "review":
            go({ name: "prs", project: null });
            return true;
          case "copyReference":
            if (!sessionId) return false;
            void copyText(`ade://session/${sessionId}`).then((copied) =>
              toast({
                type: copied ? "success" : "warning",
                title: copied ? "Thread reference copied" : "Copying is not allowed here",
              }),
            );
            return true;
          case "undo": {
            // A text field keeps its own undo.
            const field = document.activeElement?.closest("input, textarea, select, [contenteditable]");
            return !field && undoLatestFiling();
          }
          case "cycleHost": {
            const next = computerOrigin(prefs.getState().nextComputer, location.origin);
            if (next) {
              location.assign(next + "/mobile.html" + (creating ? "#/?new=1" : ""));
              return true;
            }
            setCreating(false);
            toast({ type: "info", title: "Set the next computer address to switch computers" });
            go({ name: "settings", page: "connection" });
            return true;
          }
        }
      }),
    [apple, screen, wide, sessionId, toast, creating, canCreate],
  );

  const main = (
    <Suspense
      fallback={
        <p role="status" className="m-loading">
          Loading…
        </p>
      }
    >
      <ScreenBoundary screen={screen}>
        <Main screen={screen} wide={wide} create={() => setCreating(true)} />
      </ScreenBoundary>
    </Suspense>
  );
  const split = wide && listShown && sessionId !== null;
  return (
    <div className="m-app" data-wide={wide || undefined}>
      <a className="m-skip" href="#m-main">
        Skip to content
      </a>
      <ConnectionBar />
      <div className="m-body">
        {wide && <Rail screen={screen} openPalette={() => setPalette(true)} />}
        {split ? (
          <div className="m-split">
            <aside className="m-split-list" aria-label="Threads">
              <HomeScreen compact create={() => setCreating(true)} />
            </aside>
            <main id="m-main" className="m-main">
              {main}
            </main>
          </div>
        ) : (
          <main id="m-main" className="m-main">
            {main}
          </main>
        )}
      </div>
      {!wide && <BottomNav screen={screen} />}
      <MobilePalette
        open={palette}
        close={() => setPalette(false)}
        rows={rows}
        apple={apple}
        session={sessionId}
        create={() => setCreating(true)}
      />
      <NewSession open={creating && canCreate} close={() => setCreating(false)} />
      <ShareInbox />
    </div>
  );
}

/** A screen that throws while it draws, on data the computer sent without a field the shared views read, say,
 * shows this in its place: the bars around it, the other screens and the connection keep working. Nothing of the
 * error is shown, as its message may quote what the screen held. */
class ScreenBoundary extends Component<{ screen: Screen; children: ReactNode }, { failed: boolean; at: string }> {
  state = { failed: false, at: hashOf(this.props.screen) };
  // Another screen tries again; the screens keep their state, as nothing remounts on the way.
  static getDerivedStateFromProps(props: { screen: Screen }, state: { failed: boolean; at: string }) {
    const at = hashOf(props.screen);
    return at === state.at ? null : { failed: false, at };
  }
  static getDerivedStateFromError() {
    return { failed: true };
  }
  render() {
    if (!this.state.failed) return this.props.children;
    const { screen } = this.props;
    return (
      <section className="m-screen" role="alert" aria-labelledby="screen-failed-title">
        <h1 id="screen-failed-title" className="m-title">
          This screen stopped
        </h1>
        <p className="m-hint">
          Something on it could not be drawn. The rest of the app still works: go back, or reload the page.
        </p>
        <div className="m-form-actions m-form-actions-start">
          {screen.name !== "home" && (
            <Button variant="secondary" onClick={() => back(screen)}>
              Back
            </Button>
          )}
          <Button variant="ghost" onClick={() => location.reload()}>
            Reload
          </Button>
        </div>
      </section>
    );
  }
}

function Main({ screen, wide, create }: { screen: Screen; wide: boolean; create: () => void }) {
  switch (screen.name) {
    case "home":
      return <HomeScreen create={create} />;
    case "session":
    case "changes":
    case "terminal":
      return (
        <SessionPanes
          key={screen.id}
          id={screen.id}
          panel={screen.name === "session" ? null : screen.name}
          wide={wide}
        />
      );
    case "prs":
      return <PrsScreen project={screen.project} />;
    case "pr":
      return <PrScreen key={`${screen.session}-${screen.kind}-${screen.number}`} screen={screen} />;
    case "usage":
      return <UsageScreen />;
    case "settings":
      return <SettingsScreen page={screen.page} />;
  }
}

/** A session with its changes or its terminal beside it, or under it in the history where only one fits. */
function SessionPanes({ id, panel, wide }: { id: string; panel: "changes" | "terminal" | null; wide: boolean }) {
  const [request, setRequest] = useState<DiffRequest>();
  const openDiff = (next: DiffRequest) => {
    setRequest(next);
    go({ name: "changes", id });
  };
  return (
    <div className="m-beside">
      {(wide || !panel) && <SessionScreen id={id} wide={wide} openDiff={openDiff} />}
      {panel && (
        <div className="m-panel">
          {/* Its own, so that the session stays on screen while the code of the panel loads. */}
          <Suspense
            fallback={
              <p role="status" className="m-loading">
                Loading…
              </p>
            }
          >
            {panel === "terminal" ? (
              <TerminalScreen id={id} />
            ) : (
              <ChangesScreen id={id} request={request} onTaken={() => setRequest(undefined)} />
            )}
          </Suspense>
        </div>
      )}
    </div>
  );
}

function BottomNav({ screen }: { screen: Screen }) {
  return (
    <nav className="m-tabs" aria-label="Main">
      {NAV.map((item) => (
        <NavItem key={item.label} className="m-tab" item={item} current={item.match.includes(screen.name)} />
      ))}
    </nav>
  );
}

function NavItem({ className, item, current }: { className: string; item: (typeof NAV)[number]; current: boolean }) {
  const reduced = useReducedMotion();
  return (
    <button
      type="button"
      className={className}
      aria-current={current ? "page" : undefined}
      onClick={() => go(item.screen)}
    >
      <span className="m-tab-icon">
        {current && (
          <motion.span
            layoutId="m-tab-light"
            className="m-tab-light"
            transition={reduced ? { duration: 0 } : motionTokens.spring.snappy}
          />
        )}
        <span className="m-tab-glyph">
          <Icon name={item.icon} className="size-5" />
        </span>
      </span>
      <span>{item.label}</span>
    </button>
  );
}

function Rail({ screen, openPalette }: { screen: Screen; openPalette: () => void }) {
  return (
    <nav className="m-rail" aria-label="Main">
      {NAV.map((item) => (
        <NavItem key={item.label} className="m-rail-item" item={item} current={item.match.includes(screen.name)} />
      ))}
      <button type="button" className="m-rail-item" onClick={openPalette}>
        <span className="m-tab-icon">
          <span className="m-tab-glyph">
            <Icon name="search" className="size-5" />
          </span>
        </span>
        <span>Search</span>
      </button>
    </nav>
  );
}

/** The connection's state and what to do about it, above every screen. */
function ConnectionBar() {
  const connection = useConnection();
  const known = useKnown();
  const { certificate, transport } = useRuntime();
  const outbox = useOutbox(known?.host.id);
  const security = securityOf(new URL(location.href));
  const note = SECURITY_NOTES[security];
  const [noteHidden, setNoteHidden] = useState(() => sessionStorageGet("agent-mobile:security-note") === "hidden");
  const lines: ReactNode[] = [];
  if (connection.state === "offline") {
    lines.push(
      <div key="offline" className="m-banner" data-tone="warning" role="status">
        <Icon name="triangle-alert" />
        <span className="m-banner-text">
          <strong>Offline</strong> since {ago(connection.since)}. Saved threads stay readable; new messages wait on this
          device{outbox.length ? ` (${outbox.length} waiting)` : ""}.
        </span>
        <Button size="sm" variant="ghost" onClick={() => transport.wake()}>
          Retry
        </Button>
      </div>,
    );
  } else if (connection.state === "connecting" && known) {
    lines.push(
      <div key="connecting" className="m-banner" data-tone="info" role="status">
        <Icon name="loader" className="animate-spin" />
        <span className="m-banner-text">Connecting to {known.host.name}…</span>
      </div>,
    );
  } else if (connection.state === "online" && outbox.length) {
    lines.push(
      <div key="sending" className="m-banner" data-tone="info" role="status">
        <Icon name="send" />
        <span className="m-banner-text">
          Sending {outbox.length} waiting message{outbox.length === 1 ? "" : "s"}…
        </span>
      </div>,
    );
  }
  if (certificate === "untrusted") {
    lines.push(
      <div key="certificate" className="m-banner" data-tone="danger" role="alert">
        <Icon name="circle-alert" />
        <span className="m-banner-text">
          This device does not trust the computer's certificate, so the app cannot work offline.
        </span>
        <Button size="sm" variant="secondary" onClick={() => go({ name: "settings", page: "connection" })}>
          How to fix
        </Button>
      </div>,
    );
  }
  if (note && !noteHidden) {
    lines.push(
      <div key="security" className="m-banner" data-tone="danger" role="alert">
        <Icon name="circle-alert" />
        <span className="m-banner-text">{note}</span>
        <Button
          size="sm"
          variant="ghost"
          onClick={() => {
            sessionStorageSet("agent-mobile:security-note", "hidden");
            setNoteHidden(true);
          }}
        >
          Dismiss
        </Button>
      </div>,
    );
  }
  return (
    <header className="m-top">
      <div className="m-top-row">
        <span className="m-host">
          <span className="m-dot" data-state={connection.state} aria-hidden />
          <span className="m-host-name">{known?.host.name ?? "Agent"}</span>
          <span className="sr-only">: {connectionLabel(connection)}</span>
        </span>
      </div>
      {lines}
    </header>
  );
}

type PaletteProps = {
  open: boolean;
  close: () => void;
  rows: Row[];
  apple: boolean;
  session: string | null;
  create: () => void;
};

/** T3's palette: actions and sessions, `>` for actions only; sessions whose messages hold the words come last. */
function MobilePalette({ open, close, rows, apple, session, create }: PaletteProps) {
  const [found, setFound] = useState<CommandItem[]>([]);
  const known = useKnown();
  const canCreate = canOperate(known, "start_session");
  const actions: (CommandItem & { run: () => void })[] = [
    ...(canCreate ? [{ id: "new", label: "New thread", shortcut: shortcutLabel("newTask", apple), run: create }] : []),
    { id: "home", label: "Threads", run: () => go({ name: "home" }) },
    {
      id: "prs",
      label: "Pull requests",
      shortcut: shortcutLabel("review", apple),
      run: () => go({ name: "prs", project: null }),
    },
    { id: "usage", label: "Usage", run: () => go({ name: "usage" }) },
    { id: "settings", label: "Settings", run: () => go({ name: "settings", page: null }) },
    { id: "keyboard", label: "Keyboard settings", run: () => go({ name: "settings", page: "keyboard" }) },
    { id: "appearance", label: "Appearance", run: () => go({ name: "settings", page: "appearance" }) },
    { id: "widgets", label: "Home Screen widgets", run: () => go({ name: "settings", page: "widgets" }) },
    { id: "diagnostics", label: "Diagnostics", run: () => go({ name: "settings", page: "diagnostics" }) },
    { id: "connection", label: "Connection", run: () => go({ name: "settings", page: "connection" }) },
    ...(session
      ? [
          {
            id: "terminal",
            label: "Open terminal",
            shortcut: shortcutLabel("terminal", apple),
            run: () => go({ name: "terminal", id: session }),
          },
        ]
      : []),
    ...(session && canReadChanges(known)
      ? [{ id: "changes", label: "Open changes", run: () => go({ name: "changes", id: session }) }]
      : []),
  ];
  const items: CommandItem[] = [
    ...actions.map(({ run: _run, ...item }) => ({ ...item, group: "Actions", keywords: [`>${item.label}`, ">"] })),
    ...rows.map((row, index) => ({
      id: `session:${row.id}`,
      label: row.title || "New thread",
      description: `${STATUS_LABELS[row.status]} · ${row.project_label} · ${row.agent}`,
      group: "Threads",
      shortcut: index < 9 ? shortcutLabel("jump", apple, index) : undefined,
      keywords: [row.project_label, row.agent],
    })),
    ...found,
  ];
  const pick = (item: CommandItem) => {
    close();
    setFound([]);
    if (item.id.startsWith("session:") || item.id.startsWith("found:")) {
      go({ name: "session", id: item.id.slice(item.id.indexOf(":") + 1) });
      return;
    }
    actions.find((action) => action.id === item.id)?.run();
  };
  return (
    <Dialog open={open} onOpenChange={(shown) => !shown && close()}>
      <DialogPopup size="lg" className="p-0">
        <DialogTitle className="sr-only">Command palette</DialogTitle>
        {open && (
          <CommandPaletteRoot autoFocus items={items} onClose={close} onSelect={pick}>
            <CommandPaletteHeader placeholder="Search threads, or > for actions" />
            <MessageSearch rows={rows} onFound={setFound} />
            <CommandPaletteList />
          </CommandPaletteRoot>
        )}
      </DialogPopup>
    </Dialog>
  );
}

/** Sessions whose prompts or replies hold the query, once typing pauses. */
function MessageSearch({ rows, onFound }: { rows: Row[]; onFound: (items: CommandItem[]) => void }) {
  const { query } = useCommandPalette().state;
  const latest = useRef(query);
  const titles = useRef(rows);
  titles.current = rows;
  const report = useRef(onFound);
  report.current = onFound;
  useEffect(() => {
    latest.current = query;
    const words = query.trim();
    if (words.length < 3 || words.startsWith(">")) {
      report.current([]);
      return;
    }
    const timer = setTimeout(() => {
      void searchSessions(words).then(
        (hits) => {
          if (latest.current !== query) return;
          const byId = new Map(titles.current.map((row) => [row.id, row.title]));
          report.current(
            hits.map((hit) => ({
              id: `found:${hit.id}`,
              label: byId.get(hit.id) || "Thread",
              description: hit.line,
              group: "In messages",
              keywords: [words],
            })),
          );
        },
        () => report.current([]),
      );
    }, 200);
    return () => clearTimeout(timer);
  }, [query]);
  return null;
}

function sessionStorageGet(key: string) {
  try {
    return sessionStorage.getItem(key);
  } catch {
    return null;
  }
}

function sessionStorageSet(key: string, value: string) {
  try {
    sessionStorage.setItem(key, value);
  } catch {
    // Nothing kept: the note shows again on the next start.
  }
}
