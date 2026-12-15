// The command palette and the jump palette (#510) in a dialog over the window.
import { CommandPalette } from "@rokartur/ui/command-palette";
import { Dialog, DialogPopup, DialogTitle } from "@rokartur/ui/dialog";
import type { SessionInfo } from "./ipc";
import { COMMANDS, label, type CommandId, type Stroke } from "./keys";

export type PaletteKind = "commands" | "sessions";

export function Palette({
  kind,
  close,
  keys,
  run,
  sessions,
  openSession,
}: {
  kind: PaletteKind | null;
  close: () => void;
  keys: Map<CommandId, Stroke | null>;
  run: (id: CommandId) => void;
  sessions: SessionInfo[];
  openSession: (id: string) => void;
}) {
  const commands = COMMANDS.map((command) => {
    const key = keys.get(command.id);
    return { id: command.id, label: command.title, shortcut: key ? label(key) : undefined };
  });
  const jumps = sessions.map((session) => ({ id: session.id, label: session.title, description: session.folder }));
  return (
    <Dialog open={kind !== null} onOpenChange={(open) => !open && close()}>
      <DialogPopup className="w-[36rem] max-w-[90vw] p-0">
        <DialogTitle className="sr-only">{kind === "sessions" ? "Jump to session" : "Command palette"}</DialogTitle>
        {kind && (
          <CommandPalette
            key={kind}
            autoFocus
            placeholder={kind === "sessions" ? "Jump to a session..." : "Run a command..."}
            items={kind === "sessions" ? jumps : commands}
            onClose={close}
            onSelect={(item) => {
              close();
              if (kind === "sessions") return openSession(item.id);
              const command = COMMANDS.find((command) => command.id === item.id);
              if (command) run(command.id);
            }}
          />
        )}
      </DialogPopup>
    </Dialog>
  );
}
