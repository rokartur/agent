// A provider's own sign-in or sign-out command in an app terminal: `codex login`, `claude auth login`, `agent acp
// --login`… The command holds no secret: the CLI asks for what it needs itself, in this terminal or in the browser it
// opens, and keeps it in the account's own folder. The window never reads what is typed here.
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "./internationalization";
import type { TerminalCommand } from "./providers";
import { TerminalView, useTerminalExited } from "./terminal-view";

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
  const t = useTranslation();
  const box = useRef<HTMLDivElement>(null);
  const [terminal] = useState(() => `sign-in-${crypto.randomUUID()}`);
  const ended = useTerminalExited(terminal);
  useEffect(() => {
    const element = box.current!;
    // In the terminal Escape belongs to the program, a TUI's way back; in the find bar it closes the bar.
    const keepEscape = (event: KeyboardEvent) => {
      if (event.key === "Escape" && (event.target as Element).closest("[data-terminal]")) event.stopPropagation();
    };
    element.addEventListener("keydown", keepEscape);
    return () => element.removeEventListener("keydown", keepEscape);
  }, []);
  return (
    <>
      <div
        ref={box}
        data-testid="provider-auth-terminal"
        className="h-[clamp(96px,100dvh-200px,320px)] w-full overflow-hidden rounded-lg border border-border/60 bg-background sm:h-[clamp(96px,100dvh-200px,384px)]"
        onKeyDown={(event) => {
          if (event.key === "Escape" && event.defaultPrevented) event.stopPropagation();
        }}
      >
        <TerminalView terminal={terminal} cwd={null} command={command} />
      </div>
      <div className="flex items-center gap-3">
        <p role="status" className="min-w-0 flex-1 truncate text-xs text-secondary">
          {ended ?? t("Running. Closing ends the command.")}
        </p>
        <Button
          size="sm"
          variant={ended ? "primary" : "secondary"}
          onClick={() => onClose(ended === "Exited with code 0.")}
        >
          {t(ended ? "Done" : "Close")}
        </Button>
      </div>
    </>
  );
}
