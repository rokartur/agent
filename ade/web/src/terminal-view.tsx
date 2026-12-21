import { Button } from "@rokartur/ui/button";
import type { FitAddon } from "@xterm/addon-fit";
import type { SearchAddon } from "@xterm/addon-search";
import type { SerializeAddon } from "@xterm/addon-serialize";
import type { Terminal } from "@xterm/xterm";
import { useEffect, useRef, useState, useSyncExternalStore } from "react";
import { FindBar } from "./find-bar";
import { closeTerminal, openTerminal, openTerminalLink, resizeTerminal, writeTerminal } from "./ipc";
import { terminalAppearance, terminalFont, watchTerminalAppearance } from "./terminal-appearance";
import { linksInBuffer } from "./terminal-links";
import { followTerminal, publishTerminal } from "./terminal-popout";

/** A terminal tab's xterm and its PTY. A tab moved to another pane keeps both: its element moves along. `exited` says
 * how its program ended, null while it runs; `title` is the last one the program set (OSC 0 or 2). */
type Open = {
  element: HTMLDivElement;
  term: Terminal;
  fit: FitAddon;
  search: SearchAddon;
  cwd: string | null;
  pty: number;
  exited: string | null;
  title: string;
  ready: boolean;
  viewer?: ReturnType<typeof followTerminal>;
  host?: ReturnType<typeof publishTerminal>;
  serialize?: SerializeAddon;
};

const open = new Map<string, Open>();
/** xterm, its addons and styles (terminal-xterm.ts): they load with the first terminal shown, not with the window. */
let xterm: typeof import("./terminal-xterm") | undefined;
const loadXterm = async () => (xterm ??= await import("./terminal-xterm"));
// Consume once on the very first PTY. Moving a tab or restarting a completed
// script must never run the repository command again without a new approval.
const prepared = new Map<string, { cwd: string; command: string[] }>();
export function prepareCommandTerminal(terminal: string, cwd: string, command: string[]) {
  prepared.set(terminal, { cwd, command });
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

type TerminalProps = { terminal: string; cwd: string | null };

/** xterm measures its cells when opened. Wait for the configured font to settle or fail so changing windows never
 * changes the PTY's row count solely because the original window first measured a fallback font. xterm itself loads
 * meanwhile (`loadXterm`). */
export function TerminalView(props: TerminalProps) {
  const [measured, setMeasured] = useState(() => document.fonts.check(terminalFont()));
  const [loaded, setLoaded] = useState(() => xterm !== undefined);
  const [failed, setFailed] = useState<string | null>(null);
  useEffect(() => {
    if (measured) return;
    let active = true;
    const ready = () => {
      if (active) setMeasured(true);
    };
    void document.fonts.load(terminalFont()).then(ready, ready);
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
        The terminal could not load: {failed}
      </p>
    );
  return measured && loaded ? <OpenedTerminal {...props} /> : <p role="status">Opening terminal…</p>;
}

/** Terminal tab `terminal`: the login shell in `cwd`, started the first time the tab shows. */
function OpenedTerminal({ terminal, cwd }: TerminalProps) {
  const host = useRef<HTMLDivElement>(null);
  const shown = open.get(terminal) ?? start(terminal, cwd);
  const [find, setFind] = useState<{ query: string; count: string } | null>(null);
  const findInput = useRef<HTMLInputElement>(null);
  useEffect(() => {
    const results = shown.search.onDidChangeResults(({ resultIndex, resultCount }) =>
      setFind(
        (find) => find && { ...find, count: resultCount === 0 ? "No matches" : `${resultIndex + 1} of ${resultCount}` },
      ),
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
  useEffect(() => {
    host.current!.appendChild(shown.element);
    if (!ready) return;
    const refit = () => {
      if (!host.current?.clientWidth || !host.current.clientHeight || shown.host?.active()) return;
      shown.fit.fit();
      if (shown.viewer) shown.viewer.resize(shown.term.cols, shown.term.rows);
      else void resizeTerminal(shown.pty, shown.term.cols, shown.term.rows);
    };
    refit();
    shown.term.focus();
    const observer = new ResizeObserver(refit);
    observer.observe(host.current!);
    const stop = watchTerminalAppearance(shown.term, refit);
    return () => {
      stop();
      observer.disconnect();
    };
  }, [shown, ready]);
  return (
    <div
      className="relative flex h-full w-full flex-col bg-background"
      // Capture, so xterm's own key handler on its textarea never sees mod+f.
      onKeyDownCapture={(event) => {
        if (event.key.toLowerCase() !== "f" || !(mac ? event.metaKey : event.ctrlKey) || event.shiftKey) return;
        event.preventDefault();
        event.stopPropagation();
        setFind((find) => find ?? { query: "", count: "" });
        requestAnimationFrame(() => findInput.current?.select());
      }}
    >
      {exited && (
        <div
          role="status"
          className="flex flex-none items-center gap-2 bg-surface-raised px-3 py-1 text-xs text-secondary"
        >
          <span className="flex-1">{exited}</span>
          <Button size="sm" variant="secondary" onClick={() => (shown.viewer ? shown.viewer.restart() : spawn(shown))}>
            Restart
          </Button>
        </div>
      )}
      {!ready && (
        <p role="status" className="p-2 text-sm">
          Restoring terminal…
        </p>
      )}
      <div ref={host} data-terminal={terminal} hidden={!ready} className="min-h-0 w-full flex-1 overflow-hidden p-1" />
      {find && (
        <FindBar
          label="Find in terminal"
          inputRef={findInput}
          query={find.query}
          count={find.query === "" ? "" : find.count}
          onQuery={(query) => {
            setFind({ query, count: "" });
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

/** The title terminal `terminal`'s program set, empty before it sets one. */
export function useTerminalTitle(terminal: string) {
  return useSyncExternalStore(subscribe, () => open.get(terminal)?.title ?? "");
}

/** Whether terminal `terminal`'s program still runs, so closing its tab would end it. */
export function terminalRunning(terminal: string) {
  const shown = open.get(terminal);
  return !!shown && shown.exited === null;
}

/** Ends every open terminal but those in `kept`: their tabs were closed. */
export function closeTerminalsBut(kept: Set<string>) {
  // A tab can close while its font is still loading, before the first PTY consumes its command.
  for (const terminal of prepared.keys()) if (!kept.has(terminal)) prepared.delete(terminal);
  for (const [terminal, shown] of open) {
    if (kept.has(terminal) || shown.host) continue;
    open.delete(terminal);
    if (shown.viewer) shown.viewer.close();
    else void closeTerminal(shown.pty);
    shown.term.dispose();
  }
}

function scrolledBack(term: Terminal) {
  const buffer = term.buffer.active;
  return buffer.baseY - buffer.viewportY;
}

function restoreScroll(term: Terminal, lines: number) {
  term.scrollToLine(Math.max(0, term.buffer.active.baseY - lines));
}

/** The native channel stays in the main window. The popup takes over input only after its screen has been parsed. */
export function detachTerminal(terminal: string) {
  const shown = open.get(terminal);
  if (!shown || shown.viewer || shown.host) throw new Error("Open this terminal in the main window and try again.");
  const { term } = shown;
  if (!shown.serialize) term.loadAddon((shown.serialize = new xterm!.SerializeAddon()));
  const host = publishTerminal(terminal, {
    capture: (ready) => {
      // Capture after every write already queued in xterm. Later callbacks send just their own bytes.
      term.write("", () => {
        if (shown.host !== host) return;
        const screen = shown.serialize!.serialize();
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

function start(terminal: string, cwd: string | null) {
  // TerminalView renders a terminal only once xterm has loaded.
  const { Terminal, FitAddon, SearchAddon, WebglAddon } = xterm!;
  const element = document.createElement("div");
  element.className = "h-full w-full";
  // The search addon's match count and highlights are proposed API in xterm 6.
  const term = new Terminal({
    ...terminalAppearance(),
    scrollback: 5_000,
    allowProposedApi: true,
  });
  const fit = new FitAddon();
  const search = new SearchAddon();
  term.loadAddon(fit);
  term.loadAddon(search);
  term.open(element);
  try {
    term.loadAddon(new WebglAddon());
  } catch {
    // No WebGL (Linux under Xvfb, a blocklisted GPU): xterm keeps its DOM renderer.
  }
  const detached = window.location.hash.startsWith("#/pop-out?");
  const shown: Open = { element, term, fit, search, cwd, pty: 0, exited: null, title: "", ready: !detached };
  term.onTitleChange((title) => {
    shown.title = title;
    notify();
  });
  // Only the original parser can copy. A snapshot or a mirrored live chunk must never repeat an OSC 52 side effect.
  term.parser.registerOscHandler(52, (data) => detached || copyFromProgram(data));
  // shortcut: links resolve against the folder the terminal started in, not a later cd (no OSC 7 yet).
  term.registerLinkProvider({
    provideLinks(y, show) {
      const line = term.buffer.active.getLine(y - 1);
      if (!line) return show([]);
      show(
        linksInBuffer(line).map(({ start, end, url }) => ({
          range: { start: { x: start + 1, y }, end: { x: end, y } },
          text: url,
          activate: (event) => {
            if (mac ? event.metaKey : event.ctrlKey) void openTerminalLink(shown.cwd ?? "", url);
          },
        })),
      );
    },
  });
  open.set(terminal, shown);
  term.onData((data) => {
    if (shown.viewer) shown.viewer.write(data);
    else if (!shown.host?.active()) void writeTerminal(shown.pty, data);
  });
  if (detached) {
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
    const launch = prepared.get(terminal);
    prepared.delete(terminal);
    if (launch) shown.cwd = launch.cwd;
    spawn(shown, launch?.command);
  }
  return shown;
}

/** Starts a new login shell in `shown`, ending the one before it; the screen clears, the scrollback stays. */
function spawn(shown: Open, command: string[] = []) {
  if (shown.pty) void closeTerminal(shown.pty);
  const pty = nextPty++;
  shown.pty = pty;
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
      if (shown.pty === pty) output(shown, new Uint8Array(bytes));
    },
    (how) => {
      if (shown.pty === pty) setExited(shown, how);
    },
  ).catch((error: unknown) => setExited(shown, String(error)));
}

function output(shown: Open, data: Uint8Array) {
  shown.term.write(data, shown.host ? () => shown.host?.output(data) : undefined);
}

function setExited(shown: Open, exited: string | null) {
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
  void navigator.clipboard.writeText(new TextDecoder().decode(bytes));
  return true;
}
