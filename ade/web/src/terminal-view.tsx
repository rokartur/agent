import { Button } from "@rokartur/ui/button";
import type { FitAddon } from "@xterm/addon-fit";
import type { SearchAddon } from "@xterm/addon-search";
import type { SerializeAddon } from "@xterm/addon-serialize";
import type { Terminal } from "@xterm/xterm";
import { useEffect, useRef, useState, useSyncExternalStore } from "react";
import { notify as notifyUser } from "./add-project-toasts";
import { HISTORY_LINES, TerminalHistory } from "./terminal-history";
import { TerminalMenu } from "./terminal-context";
import { FindBar, type FindMatches } from "./find-bar";
import { localeStore, translate, useTranslation, type Translate } from "./internationalization";
import { terminalNumber } from "./layout";
import {
  closeTerminal,
  copiedFiles,
  forgetTerminals,
  settleTerminals,
  openTerminal,
  openTerminalLink,
  resizeTerminal,
  writeTerminal,
  type SessionInfo,
} from "./ipc";
import { hidesFiles } from "./question-files";
import { loadGhostty, terminalAppearance, terminalFont, watchTerminalAppearance } from "./terminal-appearance";
import { keyForApp, kittyFlags } from "./terminal-keys";
import { linesOf } from "./mobile-terminal-text";
import { hyperlinkTarget, linksInBuffer, opensHyperlink } from "./terminal-links";
import { followTerminal, publishTerminal } from "./terminal-popout";
import { opensInThread } from "./thread-pages";

/** A terminal tab's xterm and its PTY. A tab moved to another pane keeps both: its element moves along. `exited` says
 * how its program ended, null while it runs; `title` is the last one the program set (OSC 0 or 2). */
type Open = {
  agentSession?: string;
  command?: string[];
  openWeb?: (url: string) => void;
  /** Closes the tab of a shell that ended by itself, as T3 Code does. */
  onExit?: () => void;
  element: HTMLDivElement;
  term: Terminal;
  fit: FitAddon;
  search: SearchAddon;
  cwd: string | null;
  pty: number;
  exited: string | null;
  title: string;
  working: boolean;
  reportedDirectory?: string;
  ready: boolean;
  viewer?: ReturnType<typeof followTerminal>;
  host?: ReturnType<typeof publishTerminal>;
  serialize?: SerializeAddon;
  history?: TerminalHistory;
  /** The tab whose output is kept on disk, for the next start of the app. */
  tab?: string;
};

const open = new Map<string, Open>();
if (typeof window !== "undefined")
  window.addEventListener("pagehide", (event) => {
    if (!event.persisted) for (const shown of open.values()) shown.history?.dispose();
  });
/** xterm, its addons and styles (terminal-xterm.ts): they load with the first terminal shown, not with the window. */
let xterm: typeof import("./terminal-xterm") | undefined;
const loadXterm = async () => {
  const [loaded] = await Promise.all([import("./terminal-xterm"), loadGhostty()]);
  return (xterm ??= loaded);
};
// Consume once on the very first PTY. Moving a tab or restarting a completed
// script must never run the repository command again without a new approval.
const prepared = new Map<string, { cwd: string; command: string[]; started?: () => void }>();
// Settle jobs run in the native worker, never in the interactive shell. Their output
// stays in memory and untrusted terminal control sequences are displayed as text.
const settleLogs = new Map<string, { cwd: string; failure?: string[] }>();
function showSettleFailure(shown: Open, lines: string[]) {
  for (const line of lines) shown.term.writeln(line.replace(/[\p{Cc}\p{Bidi_Control}]/gu, " "));
  setExited(shown, localeStore.get().translate("Project action failed"));
}
export function prepareSettleTerminal(terminal: string, cwd: string) {
  settleLogs.set(terminal, { cwd });
  return (lines: string[]) => {
    const job = settleLogs.get(terminal);
    if (!job) return;
    job.failure = lines;
    const shown = open.get(terminal);
    if (shown) showSettleFailure(shown, lines);
  };
}
const stoppedOnSettle = new Map<string, string>();
export function settleAction(terminal: string) {
  return stoppedOnSettle.get(terminal);
}
export function prepareCommandTerminal(
  terminal: string,
  cwd: string,
  command: string[],
  stop?: string,
  started?: () => void,
) {
  if (stop) stoppedOnSettle.set(terminal, stop);
  prepared.set(terminal, { cwd, command, started });
}
/** Has `terminal` open a shell in `cwd` and type `line` in it. */
export function prepareTypedTerminal(terminal: string, cwd: string, line: string) {
  prepareCommandTerminal(terminal, cwd, [], undefined, () => void writeTerminal(open.get(terminal)!.pty, line + "\r"));
}
let nextPty = 1;
const listeners = new Set<() => void>();
const mac = navigator.userAgent.includes("Mac");
const MATCH = {
  matchBackground: "#f5c54266",
  activeMatchBackground: "#f5a524",
  matchOverviewRuler: "#f5c542",
  activeMatchColorOverviewRuler: "#f5a524",
};

type TerminalProps = {
  /** A program of the app itself in place of a shell. It ends with the view, and what shows it says how it ended. */
  command?: string[];
  agentSession?: string;
  onAgentRestart?: () => void;
  onAgentResume?: () => void;
  agentBusy?: boolean;
  openWeb?: (url: string) => void;
  allowDiskHistory?: boolean;
  visible?: boolean;
  onReady?: () => void;
  /** Heard when a plain shell ends. A script, an agent or a shell that never started says in a bar how it ended. */
  onExit?: () => void;
  terminal: string;
  cwd: string | null;
  addToChat?: (markdown: string) => void;
};

/** xterm measures its cells when opened. Wait for the configured font to settle or fail so changing windows never
 * changes the PTY's row count solely because the original window first measured a fallback font. xterm itself loads
 * meanwhile (`loadXterm`). */
export function TerminalView(props: TerminalProps) {
  const t = useTranslation();
  // Before xterm has loaded, the font of the user's Ghostty config is not known either.
  const [measured, setMeasured] = useState(() => xterm !== undefined && document.fonts.check(terminalFont()));
  const [loaded, setLoaded] = useState(() => xterm !== undefined);
  const [failed, setFailed] = useState<string | null>(null);
  useEffect(() => {
    if (measured) return;
    let active = true;
    const ready = () => {
      if (active) setMeasured(true);
    };
    void loadGhostty()
      .then(() => document.fonts.load(terminalFont()))
      .then(ready, ready);
    return () => {
      active = false;
    };
  }, [measured]);
  useEffect(() => {
    if (loaded) return;
    let active = true;
    void loadXterm().then(
      () => {
        if (active) setLoaded(true);
      },
      (error: unknown) => {
        if (active) setFailed(String(error));
      },
    );
    return () => {
      active = false;
    };
  }, [loaded]);
  if (failed)
    return (
      <p role="alert" className="p-2 text-sm text-danger">
        {t("The terminal could not load: {error}", { error: failed })}
      </p>
    );
  if (!measured || !loaded)
    return (
      <p role="status" className="sr-only">
        {t("Opening terminal…")}
      </p>
    );
  // A saved layout can hold many tabs behind others. Each starts its shell when it first shows, at the size it has then.
  if (props.visible === false && !props.agentSession && !open.has(props.terminal)) return null;
  return <OpenedTerminal {...props} />;
}

/** Whether the terminals of `session` may leave their output on this computer's disk. */
export const keepsTerminalOutput = (session: SessionInfo | undefined) =>
  !!session && !session.private && !session.side_parent && !session.remote_host;

/** Terminal tab `terminal`: the login shell in `cwd`, started the first time the tab shows. */
function OpenedTerminal({
  command,
  agentSession,
  onAgentRestart,
  onAgentResume,
  agentBusy,
  terminal,
  cwd,
  addToChat,
  openWeb,
  onReady,
  onExit,
  visible = true,
  allowDiskHistory = false,
}: TerminalProps) {
  const t = useTranslation();
  const host = useRef<HTMLDivElement>(null);
  const shown = open.get(terminal) ?? start(terminal, cwd, agentSession, allowDiskHistory, command);
  useEffect(() => {
    if (!agentSession && !command) return;
    return () =>
      queueMicrotask(() => {
        if (shown.element.isConnected || open.get(terminal) !== shown) return;
        open.delete(terminal);
        if (shown.pty) void closeTerminal(shown.pty);
        shown.history?.dispose();
        shown.term.dispose();
      });
  }, [terminal, shown, agentSession, command]);
  useEffect(() => {
    // Kept when the user goes to another thread: a server may open its page only then.
    shown.openWeb = openWeb;
  }, [shown, openWeb]);
  useEffect(() => {
    shown.onExit = onExit;
    return () => {
      if (shown.onExit === onExit) shown.onExit = undefined;
    };
  }, [shown, onExit]);
  const [find, setFind] = useState<{ query: string; matches: FindMatches | null } | null>(null);
  const findInput = useRef<HTMLInputElement>(null);
  useEffect(() => {
    const results = shown.search.onDidChangeResults(({ resultIndex, resultCount }) =>
      setFind((find) => find && { ...find, matches: { active: resultIndex + 1, total: resultCount } }),
    );
    return () => results.dispose();
  }, [shown]);
  const search = (query: string, by: number) => {
    if (by < 0) shown.search.findPrevious(query, { decorations: MATCH });
    else shown.search.findNext(query, { decorations: MATCH, incremental: by === 0 });
  };
  const closeFind = () => {
    setFind(null);
    shown.search.clearDecorations();
    shown.term.focus();
  };
  const exited = useSyncExternalStore(subscribe, () => shown.exited);
  const ready = useSyncExternalStore(subscribe, () => shown.ready);
  const screenText = useScreenText(shown.term, visible);
  useEffect(() => {
    host.current!.appendChild(shown.element);
    if (!ready) return;
    const refit = () => {
      if (!host.current?.clientWidth || !host.current.clientHeight || shown.host?.active()) return;
      shown.fit.fit();
      if (shown.viewer) shown.viewer.resize(shown.term.cols, shown.term.rows);
      else if (shown.pty) void resizeTerminal(shown.pty, shown.term.cols, shown.term.rows);
    };
    refit();
    // Once a panel stops sliding: a shell draws its prompt again for each size it is told of.
    let settled = 0;
    const observer = new ResizeObserver(() => {
      clearTimeout(settled);
      settled = window.setTimeout(refit, 50);
    });
    observer.observe(host.current!);
    const stop = watchTerminalAppearance(shown.term, refit);
    return () => {
      clearTimeout(settled);
      stop();
      observer.disconnect();
    };
  }, [shown, ready]);
  useEffect(() => {
    // Private and ownerless tabs keep their history in RAM.
    shown.history?.setHidden(allowDiskHistory && !visible);
  }, [shown, visible, allowDiskHistory]);
  // A new dock has no measured slot on its first render. Focusing a hidden textarea does nothing.
  // Wait for the slot and repeat on drawer reopen, never for a resize or output from another PTY.
  useEffect(() => {
    if (!visible || !ready || shown.host?.active()) return;
    // The shell can be ready after the user opened a dialog, such as the command palette: what is typed there stays there.
    const dialog = document.activeElement?.closest('[role="dialog"]');
    if (!dialog || dialog.contains(host.current)) shown.term.focus();
  }, [shown, visible, ready]);
  useEffect(() => {
    if (ready) onReady?.();
  }, [ready, onReady]);
  return (
    <div
      className="relative flex h-full w-full flex-col bg-background"
      // Capture before xterm turns these chords into control sequences for the shell.
      onKeyDownCapture={(event) => {
        if (event.nativeEvent.isComposing || event.altKey || !host.current?.contains(event.target as Node)) return;
        if (mac ? !event.metaKey || event.ctrlKey : !event.ctrlKey || event.metaKey || !event.shiftKey) return;
        const key = event.key.toLowerCase();
        if (key === "home") shown.term.scrollToTop();
        else if (key === "end") shown.term.scrollToBottom();
        else if (mac && event.shiftKey) return;
        else if (key === "f") {
          setFind((find) => find ?? { query: "", matches: null });
          requestAnimationFrame(() => findInput.current?.select());
        } else if (key === "a") shown.term.selectAll();
        else if (!mac && key === "c") {
          if (shown.term.hasSelection())
            void navigator.clipboard
              .writeText(shown.term.getSelection())
              .catch(() => notifyUser({ type: "warning", title: t("Could not copy the terminal selection.") }));
        } else return;
        event.preventDefault();
        event.stopPropagation();
      }}
      // A web view names copied files without their paths: xterm would paste nothing.
      onPasteCapture={(event) => {
        const data = event.clipboardData;
        const copied = hidesFiles(data) || (data.files.length > 0 && !data.getData("text/plain"));
        if (!copied || !host.current?.contains(event.target as Node)) return;
        event.preventDefault();
        event.stopPropagation();
        void copiedFiles().then((paths) => paths.length && shown.term.paste(paths.join(" ")));
      }}
    >
      {exited && !command && (
        <div
          role="status"
          className="flex flex-none items-center gap-2 border-b border-border-subtle px-3 py-1 text-xs text-secondary"
        >
          <span className="flex-1">{exited}</span>
          {agentSession ? (
            <>
              {onAgentResume && (
                <Button size="xs" variant="secondary" disabled={agentBusy} onClick={onAgentResume}>
                  {t("Resume in chat")}
                </Button>
              )}
              <Button size="xs" variant="secondary" disabled={agentBusy} onClick={onAgentRestart}>
                {t("Restart")}
              </Button>
            </>
          ) : (
            (shown.viewer || shown.pty !== 0) && (
              <Button
                size="xs"
                variant="secondary"
                onClick={() => {
                  if (shown.viewer) shown.viewer.restart();
                  else spawn(shown);
                  shown.term.focus();
                }}
              >
                {t("Restart")}
              </Button>
            )
          )}
        </div>
      )}
      {!ready && (
        <p role="status" className="sr-only">
          {t("Restoring terminal…")}
        </p>
      )}
      <TerminalMenu term={shown.term} add={addToChat}>
        <div
          ref={host}
          data-terminal={terminal}
          hidden={!ready}
          className="min-h-0 w-full flex-1 overflow-hidden p-1"
        />
      </TerminalMenu>
      <div ref={screenText} role="group" aria-label={t("Terminal")} className="sr-only whitespace-pre" />
      {find && (
        <FindBar
          label={t("Find in terminal")}
          inputRef={findInput}
          query={find.query}
          matches={find.matches}
          onQuery={(query) => {
            setFind({ query, matches: null });
            if (query) search(query, 0);
            else shown.search.clearDecorations();
          }}
          onStep={(by) => find.query && search(find.query, by)}
          onClose={closeFind}
        />
      )}
    </div>
  );
}

/** The lines on screen as text, for screen readers: xterm draws its cells on a canvas. */
function useScreenText(term: Terminal, visible: boolean) {
  const element = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!visible) return;
    let timer = 0;
    const write = () => {
      timer = 0;
      const { active } = term.buffer;
      const text = linesOf(active, active.viewportY, active.viewportY + term.rows).join("\n");
      if (element.current!.textContent !== text) element.current!.textContent = text;
    };
    // A program that floods the screen costs two reads a second.
    const later = () => {
      timer ||= window.setTimeout(write, 500);
    };
    write();
    const changes = [term.onWriteParsed(later), term.onScroll(later)];
    return () => {
      clearTimeout(timer);
      for (const change of changes) change.dispose();
    };
  }, [term, visible]);
  return element;
}

/** How terminal `terminal`'s program ended, null while it runs. */
export function useTerminalExited(terminal: string) {
  return useSyncExternalStore(subscribe, () => open.get(terminal)?.exited ?? null);
}

/** What a terminal is called: the title its program set, before that its number in the thread. */
export function terminalLabel(terminal: string, t: Translate) {
  const title = open.get(terminal)?.title.trim();
  const number = terminalNumber(terminal);
  return title || (number === undefined ? t("Terminal") : t("Terminal {number}", { number }));
}

export function useTerminalLabel(terminal: string) {
  const t = useTranslation();
  return useSyncExternalStore(subscribe, () => terminalLabel(terminal, t));
}

export function useTerminalDirectory(terminal: string) {
  return useSyncExternalStore(subscribe, () => open.get(terminal)?.reportedDirectory ?? open.get(terminal)?.cwd);
}

export function useTerminalWorking(terminal: string) {
  return useSyncExternalStore(subscribe, () => open.get(terminal)?.working ?? false);
}

/** Whether terminal `terminal`'s program still runs, so closing its tab would end it. */
export function terminalRunning(terminal: string) {
  const shown = open.get(terminal);
  return !!shown && shown.exited === null;
}

/** Never retire an agent view, detached terminal or replacement PTY. */
export async function settleIdleTerminals(owns: (id: string) => boolean) {
  const candidates = [...open]
    .filter(
      ([id, shown]) =>
        owns(id) &&
        !shown.viewer &&
        !shown.host &&
        !shown.agentSession &&
        !shown.working &&
        shown.pty &&
        !stoppedOnSettle.has(id),
    )
    .map(([id, shown]) => ({ id, pty: shown.pty, ended: shown.exited !== null }));
  const running = candidates.filter((item) => !item.ended).map((item) => item.pty);
  const closed = new Set(running.length ? await settleTerminals(running) : []);
  return new Set(
    candidates
      .filter(({ id, pty, ended }) => (ended || closed.has(pty)) && open.get(id)?.pty === pty)
      .map((item) => item.id),
  );
}

let remembered: string | undefined;
/** Ends every open terminal but those in `kept`, and deletes their output on disk: their tabs were closed. */
export function closeTerminalsBut(kept: Set<string>) {
  // A tab can close while its font is still loading, before the first PTY consumes its command.
  for (const terminal of stoppedOnSettle.keys()) if (!kept.has(terminal)) stoppedOnSettle.delete(terminal);
  for (const terminal of settleLogs.keys()) if (!kept.has(terminal)) settleLogs.delete(terminal);
  for (const terminal of prepared.keys()) if (!kept.has(terminal)) prepared.delete(terminal);
  for (const [terminal, shown] of open) {
    if (kept.has(terminal) || shown.host || shown.agentSession || shown.command) continue;
    end(terminal, shown);
  }
  // A tab in a window of its own is in `open` only.
  const tabs = [...new Set([...kept, ...open.keys()])].sort();
  if (tabs.join() === remembered) return;
  remembered = tabs.join();
  void forgetTerminals(tabs);
}

function end(terminal: string, shown: Open) {
  open.delete(terminal);
  if (shown.viewer) shown.viewer.close();
  else if (shown.pty) void closeTerminal(shown.pty);
  shown.history?.dispose();
  shown.term.dispose();
}

function scrolledBack(term: Terminal) {
  const buffer = term.buffer.active;
  return buffer.baseY - buffer.viewportY;
}

function restoreScroll(term: Terminal, lines: number) {
  term.scrollToLine(Math.max(0, term.buffer.active.baseY - lines));
}

/** The parsed cells and modes, with the kitty keys a program asked for, which the serialize addon leaves out. */
function screenOf(shown: Open, scrollback?: number) {
  if (!shown.serialize) shown.term.loadAddon((shown.serialize = new xterm!.SerializeAddon()));
  const flags = kittyFlags(shown.term);
  return shown.serialize.serialize({ scrollback }) + (flags ? `\x1b[=${flags}u` : "");
}

/** The native channel stays in the main window. The popup takes over input only after its screen has been parsed. */
export function detachTerminal(terminal: string) {
  const shown = open.get(terminal);
  if (!shown || !shown.pty || shown.viewer || shown.host)
    throw new Error(translate("Open this terminal in the main window and try again."));
  const { term } = shown;
  shown.history?.setHidden(false);
  const host = publishTerminal(terminal, {
    capture: async (ready) => {
      await shown.history?.wake();
      if (shown.host !== host) return;
      // Capture after every write already queued in xterm. Later callbacks send just their own bytes.
      term.write("", () => {
        if (shown.host !== host) return;
        const screen = screenOf(shown);
        term.options.disableStdin = true;
        ready({
          screen,
          cols: term.cols,
          rows: term.rows,
          scrollback: scrolledBack(term),
          cwd: shown.cwd,
          exited: shown.exited,
        });
      });
    },
    write: (data) => void writeTerminal(shown.pty, data),
    resize: (cols, rows) => {
      term.resize(cols, rows);
      void resizeTerminal(shown.pty, cols, rows);
    },
    scroll: (offset) => restoreScroll(term, offset),
    restart: () => spawn(shown),
  });
  shown.host = host;
}

export function returnTerminal(terminal: string) {
  const shown = open.get(terminal);
  if (!shown?.host) return;
  shown.host.close();
  shown.host = undefined;
  shown.term.options.disableStdin = false;
}

function start(terminal: string, cwd: string | null, agentSession?: string, keepOutput = false, command?: string[]) {
  // TerminalView renders a terminal only once xterm has loaded.
  const { Terminal, FitAddon, SearchAddon, WebglAddon } = xterm!;
  const element = document.createElement("div");
  element.className = "h-full w-full";
  // The search addon's match count and highlights are proposed API in xterm 6.
  const term = new Terminal({
    ...terminalAppearance(),
    scrollback: HISTORY_LINES,
    allowProposedApi: true,
    vtExtensions: { kittyKeyboard: true },
    linkHandler: {
      // Without this xterm leaves out file links; the check below keeps every other scheme from opening.
      allowNonHttpProtocols: true,
      activate: (event, url) => {
        if ((mac ? event.metaKey : event.ctrlKey) && opensHyperlink(url)) followLink(shown, hyperlinkTarget(url));
      },
    },
  });
  term.attachCustomKeyEventHandler((event) => !keyForApp(term, event));
  // With this on, Option selects text over a program that takes the mouse; with it off, Option selects a block.
  element.addEventListener(
    "mousedown",
    () => {
      term.options.macOptionClickForcesSelection = term.modes.mouseTrackingMode !== "none";
    },
    true,
  );
  const fit = new FitAddon();
  const search = new SearchAddon();
  term.loadAddon(fit);
  term.loadAddon(search);
  term.open(element);
  try {
    const webgl = new WebglAddon();
    // WebKit drops the oldest context past 16 of them; without the addon xterm goes back to its DOM renderer.
    webgl.onContextLoss(() => webgl.dispose());
    term.loadAddon(webgl);
  } catch {
    // No WebGL (Linux under Xvfb, a blocklisted GPU): xterm keeps its DOM renderer.
  }
  const detached = window.location.hash.startsWith("#/pop-out?");
  const shown: Open = {
    agentSession,
    command,
    element,
    term,
    fit,
    search,
    cwd,
    pty: 0,
    exited: null,
    title: "",
    working: false,
    ready: !detached,
    tab: keepOutput && !detached ? terminal : undefined,
  };
  term.onTitleChange((title) => {
    shown.title = title;
    notify();
  });
  // Only the original parser can copy. A snapshot or a mirrored live chunk must never repeat an OSC 52 side effect.
  term.parser.registerOscHandler(52, (data) => !!agentSession || detached || !shown.ready || copyFromProgram(data));
  // OSC 7 is a hint from a running program. Never use it to authorize local file access or launch the next shell.
  term.parser.registerOscHandler(7, (data) => {
    if (!shown.ready) return true;
    let path: string;
    try {
      if (!data.startsWith("file://")) return true;
      path = decodeURIComponent(new URL(data).pathname);
    } catch {
      return true;
    }
    if (path.length > 4096 || /[\p{Cc}\p{Bidi_Control}]/u.test(path) || path === shown.reportedDirectory) return true;
    shown.reportedDirectory = path;
    notify();
    return true;
  });
  term.registerLinkProvider({
    provideLinks(y, show) {
      const line = term.buffer.active.getLine(y - 1);
      if (!line) return show([]);
      show(
        linksInBuffer(line).map(({ start, end, url }) => ({
          range: { start: { x: start + 1, y }, end: { x: end, y } },
          text: url,
          activate: (event) => {
            if (mac ? event.metaKey : event.ctrlKey) followLink(shown, url);
          },
        })),
      );
    },
  });
  open.set(terminal, shown);
  term.onData((data) => {
    if (shown.viewer) shown.viewer.write(data);
    else if (shown.pty && shown.ready && !shown.host?.active()) void writeTerminal(shown.pty, data);
  });
  const job = settleLogs.get(terminal);
  if (!detached && (job || /-settle[a-f0-9]{32}$/.test(terminal))) {
    term.options.disableStdin = true;
    if (job) shown.cwd = job.cwd;
    shown.title = localeStore.get().translate("Project actions");
    term.writeln(localeStore.get().translate("Running project actions…"));
    if (!job) setExited(shown, localeStore.get().translate("Project action output expired"));
    else if (job.failure) showSettleFailure(shown, job.failure);
  } else if (detached) {
    term.options.disableStdin = true;
    shown.viewer = followTerminal(terminal, {
      restore: (state, ready) => {
        shown.cwd = state.cwd;
        shown.exited = state.exited;
        term.resize(state.cols, state.rows);
        term.write(state.screen, () => {
          restoreScroll(term, state.scrollback);
          term.options.disableStdin = false;
          shown.ready = true;
          ready();
          notify();
        });
      },
      output: (data) => term.write(data),
      status: (how) => setExited(shown, how),
    });
    term.onScroll(() => shown.viewer?.scroll(scrolledBack(term)));
    window.addEventListener("pagehide", () => shown.viewer?.close(), { once: true });
  } else {
    // TUI output is replayed by the agent session. Do not retain a second history on disk.
    if (!agentSession)
      shown.history = new TerminalHistory(
        term,
        (scrollback) => screenOf(shown, scrollback),
        (ready) => {
          shown.ready = ready;
          notify();
        },
        () =>
          notifyUser({
            type: "warning",
            title: translate("Could not restore the terminal history. The shell is still connected."),
          }),
      );
    const launch = prepared.get(terminal);
    prepared.delete(terminal);
    if (launch) shown.cwd = launch.cwd;
    spawn(shown, launch?.command ?? command, launch?.started);
  }
  return shown;
}

/** Starts a new login shell in `shown`, ending the one before it; the screen clears, the scrollback stays. */
function spawn(shown: Open, command: string[] = [], started?: () => void) {
  if (!command.length) for (const [id, current] of open) if (current === shown) stoppedOnSettle.delete(id);
  // The first program of a tab gets what an earlier run of the app kept of it, before its own output.
  let restore = !!shown.tab && !shown.pty;
  if (shown.pty) void closeTerminal(shown.pty);
  const pty = nextPty++;
  shown.pty = pty;
  if (shown.reportedDirectory) {
    shown.reportedDirectory = undefined;
    notify();
  }
  if (shown.exited !== null) setExited(shown, null);
  output(shown, new TextEncoder().encode("\x1b[H\x1b[2J"));
  const { term } = shown;
  void openTerminal(
    pty,
    command,
    shown.cwd,
    term.cols,
    term.rows,
    (bytes) => {
      if (shown.pty !== pty) return;
      if (!restore) return output(shown, new Uint8Array(bytes));
      restore = false;
      replay(shown, new Uint8Array(bytes));
    },
    (how) => {
      if (shown.pty !== pty) return;
      setExited(shown, how);
      if (!command.length && !shown.agentSession) shown.onExit?.();
    },
    (working) => {
      if (shown.pty !== pty || shown.exited !== null || working === shown.working) return;
      shown.working = working;
      notify();
    },
    (url) => {
      if (shown.pty === pty && shown.exited === null) followLink(shown, url);
    },
    shown.agentSession,
    shown.tab === undefined ? undefined : { tab: shown.tab, restore },
  )
    .then(() => {
      if (shown.pty === pty) started?.();
    })
    .catch((error: unknown) => setExited(shown, String(error)));
}

/** Draws old output without acting on it: until it is parsed, no answer of xterm's, OSC 52 or key goes anywhere. */
function replay(shown: Open, bytes: Uint8Array) {
  if (!bytes.length) return;
  shown.ready = false;
  notify();
  shown.term.write(bytes, () => {
    shown.ready = true;
    notify();
  });
}

function followLink(shown: Open, url: string) {
  if (shown.openWeb && opensInThread(url)) return shown.openWeb(url);
  void openTerminalLink(shown.cwd ?? "", url).catch(() =>
    notifyUser({ type: "warning", title: translate("Could not open this terminal link.") }),
  );
}

function output(shown: Open, data: Uint8Array) {
  const restoring = shown.history?.wake();
  if (restoring) {
    const pty = shown.pty;
    void restoring.then(() => {
      if (shown.ready && shown.pty === pty) output(shown, data);
    });
    return;
  }
  shown.term.write(data, shown.host ? () => shown.host?.output(data) : undefined);
}

function setExited(shown: Open, exited: string | null) {
  shown.working = false;
  shown.exited = exited;
  shown.host?.status(exited);
  notify();
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => void listeners.delete(listener);
}

function notify() {
  for (const listener of listeners) listener();
}

/** OSC 52 `c;<base64>`: the program copies text. A read (`?`) gets no answer, so no program reads the clipboard. */
function copyFromProgram(data: string) {
  const encoded = data.slice(data.indexOf(";") + 1);
  if (encoded === "?") return true;
  let bytes: Uint8Array;
  try {
    bytes = Uint8Array.from(atob(encoded), (char) => char.charCodeAt(0));
  } catch {
    return true; // Not base64: nothing to copy.
  }
  copyOnceAllowed(new TextDecoder().decode(bytes));
  return true;
}

let heldCopy = "";
/** WebKit lets a page write the clipboard only within a key or a press, so what a program copies between them waits. */
function copyOnceAllowed(text: string) {
  void navigator.clipboard.writeText(text).catch(() => {
    heldCopy = text;
    for (const event of ["keydown", "pointerdown"]) window.addEventListener(event, writeHeldCopy, true);
  });
}

function writeHeldCopy() {
  for (const event of ["keydown", "pointerdown"]) window.removeEventListener(event, writeHeldCopy, true);
  void navigator.clipboard
    .writeText(heldCopy)
    .catch(() =>
      notifyUser({ type: "warning", title: translate("Could not copy what the terminal's program copied.") }),
    );
}

const threadTerminals = (label: string) => new BroadcastChannel("ade-thread-terminal:" + label);

/** A thread popup owns the views, while its shells belong to the main window.
 * Only the main window chooses the session, working directory and, through `name`, the terminal IDs. */
export function hostThreadTerminals(label: string, session: SessionInfo, name: (opened: readonly string[]) => string) {
  const port = threadTerminals(label);
  const opened: string[] = [];
  let closed = false;
  port.onmessage = async ({ data }: MessageEvent<{ request: string } | { close: string }>) => {
    if (closed) return;
    if ("close" in data) {
      const at = opened.indexOf(data.close);
      const shown = open.get(data.close);
      if (at < 0) return;
      opened.splice(at, 1);
      returnTerminal(data.close);
      if (shown) end(data.close, shown);
      return;
    }
    try {
      await loadXterm();
      if (closed) return;
      const terminal = name(opened);
      start(terminal, session.cwd, undefined, keepsTerminalOutput(session));
      detachTerminal(terminal);
      opened.push(terminal);
      port.postMessage({ request: data.request, terminal });
    } catch (error) {
      port.postMessage({ request: data.request, error: String(error) });
    }
  };
  return () => {
    closed = true;
    port.close();
    for (const terminal of opened) returnTerminal(terminal);
    return opened;
  };
}

/** Asks the main window for a shell of the thread that the window `label` shows. */
export function openThreadTerminal(label: string) {
  return new Promise<string>((resolve, reject) => {
    const port = threadTerminals(label);
    const request = crypto.randomUUID();
    const timeout = window.setTimeout(() => {
      port.close();
      reject(new Error(translate("The main window did not respond. Try opening the terminal again.")));
    }, 10_000);
    port.onmessage = ({ data }: MessageEvent<{ request: string; terminal: string; error?: string }>) => {
      if (data.request !== request) return;
      window.clearTimeout(timeout);
      port.close();
      if (data.error) reject(new Error(data.error));
      else resolve(data.terminal);
    };
    port.postMessage({ request });
  });
}

/** Ends a shell of the thread that the window `label` shows, once its tab there is closed. */
export function closeThreadTerminal(label: string, terminal: string) {
  const shown = open.get(terminal);
  if (shown) end(terminal, shown);
  const port = threadTerminals(label);
  port.postMessage({ close: terminal });
  port.close();
}
