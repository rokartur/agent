// A provider's own sign-in or sign-out command in an app terminal: `codex login`, `claude auth login`, `agent acp
// --login`… The command holds no secret: the CLI asks for what it needs itself, in this terminal or in the browser it
// opens, and keeps it in the account's own folder. The window never reads what is typed here.
import "@xterm/xterm/css/xterm.css";
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { FitAddon } from "@xterm/addon-fit";
import { WebglAddon } from "@xterm/addon-webgl";
import { Terminal } from "@xterm/xterm";
import { useEffect, useRef, useState } from "react";
import { closeTerminal, openTerminal, resizeTerminal, writeTerminal } from "./ipc";
import type { TerminalCommand } from "./providers";
import { terminalAppearance, watchTerminalAppearance } from "./terminal-appearance";

/** The ids of sign-in terminals. `terminal-view.tsx` counts the window's other terminals from 1, so these start far
 * above them and the two never share an id. */
let nextPty = 0x7000_0000;

/** Closes the dialog ignores: the browser of an OAuth sign-in takes the focus, and a press beside the dialog is no
 * request to end a sign-in half done. Its close button and Escape outside the terminal still close it. */
const KEEPS_OPEN = new Set(["outside-press", "window-blur", "focus-out"]);

/** The terminal of `command` in a dialog while `command` is set. Closing it ends the command when it still runs. */
export function ProviderAuthTerminal({
  command,
  onClose,
}: {
  command: TerminalCommand | null;
  onClose: (success?: boolean) => void;
}) {
  const popup = useRef<HTMLDivElement>(null);
  return (
    <Dialog
      open={command !== null}
      onOpenChange={(shown, details) => {
        if (!shown && !KEEPS_OPEN.has(details.reason)) onClose();
      }}
    >
      <DialogPopup
        ref={popup}
        initialFocus={() => popup.current?.querySelector<HTMLTextAreaElement>(".xterm-helper-textarea") ?? null}
        className="w-[46rem] max-w-[94vw]"
      >
        {command && (
          <>
            <DialogHeader title={command.title} description={command.hint} />
            <DialogBody className="flex flex-col gap-3">
              <AuthTerminal key={command.command.join("\0")} command={command.command} onClose={onClose} />
            </DialogBody>
          </>
        )}
      </DialogPopup>
    </Dialog>
  );
}

function AuthTerminal({ command, onClose }: { command: string[]; onClose: (success?: boolean) => void }) {
  const host = useRef<HTMLDivElement>(null);
  /** How the command ended, null while it runs. */
  const [ended, setEnded] = useState<string | null>(null);
  useEffect(() => {
    const element = host.current!;
    const term = new Terminal({
      ...terminalAppearance(),
      scrollback: 5_000,
      allowProposedApi: true,
    });
    const fit = new FitAddon();
    term.loadAddon(fit);
    term.open(element);
    try {
      term.loadAddon(new WebglAddon());
    } catch {
      // No WebGL: xterm keeps its DOM renderer.
    }
    fit.fit();
    const pty = nextPty++;
    let closed = false;
    let opened = false;
    /** What was typed before the terminal opened, sent once it has. */
    let early = "";
    /** A write, resize or close the app refused: the command has ended. While the dialog shows, its line says so. */
    const refused = (error: unknown) => {
      if (!closed) setEnded((now) => now ?? `The terminal stopped: ${String(error)}`);
    };
    const refit = () => {
      fit.fit();
      // Until it opens, the terminal has no size to change: it opens at the size of that moment.
      if (opened) void resizeTerminal(pty, term.cols, term.rows).catch(refused);
    };
    term.onData((data) => {
      if (opened) void writeTerminal(pty, data).catch(refused);
      else early += data;
    });
    void openTerminal(
      pty,
      command,
      null,
      term.cols,
      term.rows,
      (bytes) => {
        if (!closed) term.write(new Uint8Array(bytes));
      },
      (how) => {
        if (!closed) setEnded(how);
      },
    ).then(
      () => {
        opened = true;
        // Closed before the terminal opened: end it now. Otherwise the size may have changed while it opened.
        if (closed) {
          void closeTerminal(pty).catch(refused);
        } else {
          refit();
          if (early) void writeTerminal(pty, early).catch(refused);
        }
      },
      (error: unknown) => {
        if (!closed) setEnded(String(error));
      },
    );
    const observer = new ResizeObserver(refit);
    observer.observe(element);
    const stopAppearance = watchTerminalAppearance(term, refit);
    // Escape belongs to the program, a TUI's way back, rather than to the dialog.
    const keepEscape = (event: KeyboardEvent) => {
      if (event.key === "Escape") event.stopPropagation();
    };
    element.addEventListener("keydown", keepEscape);
    term.focus();
    return () => {
      closed = true;
      observer.disconnect();
      stopAppearance();
      element.removeEventListener("keydown", keepEscape);
      // One that has ended already has nothing to close; one that has not opened yet closes once it does, above.
      if (opened) void closeTerminal(pty).catch(refused);
      term.dispose();
    };
  }, [command]);
  return (
    <>
      <div
        ref={host}
        data-testid="provider-auth-terminal"
        className="h-80 min-h-0 w-full overflow-hidden rounded-lg border border-border/60 bg-background p-1 sm:h-96"
      />
      <div className="flex items-center gap-3">
        <p role="status" className="min-w-0 flex-1 truncate text-xs text-secondary">
          {ended ?? "Running. Closing ends the command."}
        </p>
        <Button
          size="sm"
          variant={ended ? "primary" : "secondary"}
          onClick={() => onClose(ended === "Exited with code 0.")}
        >
          {ended ? "Done" : "Close"}
        </Button>
      </div>
    </>
  );
}
