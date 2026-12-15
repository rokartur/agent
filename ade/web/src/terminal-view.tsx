import "@xterm/xterm/css/xterm.css";
import { FitAddon } from "@xterm/addon-fit";
import { WebglAddon } from "@xterm/addon-webgl";
import { Terminal } from "@xterm/xterm";
import { useEffect, useRef } from "react";
import { closeTerminal, openTerminal, resizeTerminal, writeTerminal } from "./ipc";

/** A terminal tab's xterm and its PTY. A tab moved to another pane keeps both: its element moves along. */
type Open = { element: HTMLDivElement; term: Terminal; fit: FitAddon; pty: number };

const open = new Map<string, Open>();
let nextPty = 1;

/** Terminal tab `terminal`: the login shell in `cwd`, started the first time the tab shows. */
export function TerminalView({ terminal, cwd }: { terminal: string; cwd: string | null }) {
  const host = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const shown = open.get(terminal) ?? start(terminal, cwd);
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
  }, [terminal, cwd]);
  return <div ref={host} data-terminal={terminal} className="h-full w-full overflow-hidden bg-background p-1" />;
}

function start(terminal: string, cwd: string | null) {
  const element = document.createElement("div");
  element.className = "h-full w-full";
  const term = new Terminal({ fontSize: 13, fontFamily: "JetBrains Mono, monospace", scrollback: 5_000 });
  const fit = new FitAddon();
  term.loadAddon(fit);
  term.open(element);
  term.loadAddon(new WebglAddon());
  const shown = { element, term, fit, pty: nextPty++ };
  open.set(terminal, shown);
  term.onData((data) => void writeTerminal(shown.pty, data));
  void openTerminal(shown.pty, [], cwd, term.cols, term.rows, (output) => term.write(new Uint8Array(output))).catch(
    (error: unknown) => term.write(`\r\n${String(error)}\r\n`),
  );
  return shown;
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
