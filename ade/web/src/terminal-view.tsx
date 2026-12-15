import "@xterm/xterm/css/xterm.css";
import { Button } from "@rokartur/ui/button";
import { FitAddon } from "@xterm/addon-fit";
import { WebglAddon } from "@xterm/addon-webgl";
import { Terminal } from "@xterm/xterm";
import { useEffect, useRef, useSyncExternalStore } from "react";
import { closeTerminal, openTerminal, resizeTerminal, writeTerminal } from "./ipc";

/** A terminal tab's xterm and its PTY. A tab moved to another pane keeps both: its element moves along. `exited` says
 * how its program ended, null while it runs. */
type Open = {
  element: HTMLDivElement;
  term: Terminal;
  fit: FitAddon;
  cwd: string | null;
  pty: number;
  exited: string | null;
  changed: Set<() => void>;
};

const open = new Map<string, Open>();
let nextPty = 1;

/** Terminal tab `terminal`: the login shell in `cwd`, started the first time the tab shows. */
export function TerminalView({ terminal, cwd }: { terminal: string; cwd: string | null }) {
  const host = useRef<HTMLDivElement>(null);
  const shown = open.get(terminal) ?? start(terminal, cwd);
  const exited = useSyncExternalStore(
    (changed) => {
      shown.changed.add(changed);
      return () => shown.changed.delete(changed);
    },
    () => shown.exited,
  );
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
    <div className="flex h-full w-full flex-col bg-background">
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
    </div>
  );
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
  const term = new Terminal({ fontSize: 13, fontFamily: "JetBrains Mono, monospace", scrollback: 5_000 });
  const fit = new FitAddon();
  term.loadAddon(fit);
  term.open(element);
  term.loadAddon(new WebglAddon());
  const shown: Open = { element, term, fit, cwd, pty: 0, exited: null, changed: new Set() };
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
  setExited(shown, null);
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
  for (const changed of shown.changed) changed();
}
