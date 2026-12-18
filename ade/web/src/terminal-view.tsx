import "@xterm/xterm/css/xterm.css";
import { Button } from "@rokartur/ui/button";
import { FitAddon } from "@xterm/addon-fit";
import { SearchAddon } from "@xterm/addon-search";
import { WebglAddon } from "@xterm/addon-webgl";
import { Terminal } from "@xterm/xterm";
import { useEffect, useRef, useState, useSyncExternalStore } from "react";
import { FindBar } from "./find-bar";
import { closeTerminal, openTerminal, openTerminalLink, resizeTerminal, writeTerminal } from "./ipc";
import { linksInBuffer } from "./terminal-links";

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
};

const open = new Map<string, Open>();
let nextPty = 1;
const listeners = new Set<() => void>();
const mac = navigator.userAgent.includes("Mac");
const MATCH = {
  matchBackground: "#f5c54266",
  activeMatchBackground: "#f5a524",
  matchOverviewRuler: "#f5c542",
  activeMatchColorOverviewRuler: "#f5a524",
};

/** Terminal tab `terminal`: the login shell in `cwd`, started the first time the tab shows. */
export function TerminalView({ terminal, cwd }: { terminal: string; cwd: string | null }) {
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
  useEffect(() => {
    host.current!.appendChild(shown.element);
    const refit = () => {
      shown.fit.fit();
      void resizeTerminal(shown.pty, shown.term.cols, shown.term.rows);
    };
    refit();
    shown.term.focus();
    const observer = new ResizeObserver(refit);
    observer.observe(host.current!);
    return () => observer.disconnect();
  }, [shown]);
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
          <Button size="sm" variant="secondary" onClick={() => spawn(shown)}>
            Restart
          </Button>
        </div>
      )}
      <div ref={host} data-terminal={terminal} className="min-h-0 w-full flex-1 overflow-hidden p-1" />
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
  for (const [terminal, shown] of open) {
    if (kept.has(terminal)) continue;
    open.delete(terminal);
    void closeTerminal(shown.pty);
    shown.term.dispose();
  }
}

function start(terminal: string, cwd: string | null) {
  const element = document.createElement("div");
  element.className = "h-full w-full";
  // The search addon's match count and highlights are proposed API in xterm 6.
  const term = new Terminal({
    fontSize: 13,
    fontFamily: "JetBrains Mono, monospace",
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
  const shown: Open = { element, term, fit, search, cwd, pty: 0, exited: null, title: "" };
  term.onTitleChange((title) => {
    shown.title = title;
    notify();
  });
  term.parser.registerOscHandler(52, (data) => copyFromProgram(data));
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
  term.onData((data) => void writeTerminal(shown.pty, data));
  spawn(shown);
  return shown;
}

/** Starts a new login shell in `shown`, ending the one before it; the screen clears, the scrollback stays. */
function spawn(shown: Open) {
  if (shown.pty) void closeTerminal(shown.pty);
  const pty = nextPty++;
  shown.pty = pty;
  if (shown.exited !== null) setExited(shown, null);
  shown.term.write("\x1b[H\x1b[2J");
  const { term } = shown;
  void openTerminal(
    pty,
    [],
    shown.cwd,
    term.cols,
    term.rows,
    (output) => term.write(new Uint8Array(output)),
    (how) => {
      if (shown.pty === pty) setExited(shown, how);
    },
  ).catch((error: unknown) => setExited(shown, String(error)));
}

function setExited(shown: Open, exited: string | null) {
  shown.exited = exited;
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
