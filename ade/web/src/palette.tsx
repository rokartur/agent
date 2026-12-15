// The command palette, the jump palette and quick open (#510) in a dialog over the window.
import { CommandPalette } from "@rokartur/ui/command-palette";
import { Dialog, DialogPopup, DialogTitle } from "@rokartur/ui/dialog";
import type { SessionInfo } from "./ipc";
import { COMMANDS, label, type CommandId, type Stroke } from "./keys";

export type PaletteKind = "commands" | "sessions" | "files";

const PLACEHOLDERS = { commands: "Run a command...", sessions: "Jump to a session...", files: "Open a file..." };
const TITLES = { commands: "Command palette", sessions: "Jump to session", files: "Open a file" };

export function Palette({
  kind,
  close,
  keys,
  run,
  sessions,
  openSession,
  files,
  openFile,
}: {
  kind: PaletteKind | null;
  close: () => void;
  keys: Map<CommandId, Stroke | null>;
  run: (id: CommandId) => void;
  sessions: SessionInfo[];
  openSession: (id: string) => void;
  /** The chat session's files, `/`-separated. */
  files: string[];
  openFile: (path: string) => void;
}) {
  const commands = COMMANDS.map((command) => {
    const key = keys.get(command.id);
    return { id: command.id, label: command.title, shortcut: key ? label(key) : undefined };
  });
  const jumps = sessions.map((session) => ({ id: session.id, label: session.title, description: session.folder }));
  const paths = files.map((path) => {
    const cut = path.lastIndexOf("/");
    return { id: path, label: path.slice(cut + 1), description: cut < 0 ? undefined : path.slice(0, cut) };
  });
  const items = { commands, sessions: jumps, files: paths };
  return (
    <Dialog open={kind !== null} onOpenChange={(open) => !open && close()}>
      <DialogPopup className="w-[36rem] max-w-[90vw] p-0">
        <DialogTitle className="sr-only">{TITLES[kind ?? "commands"]}</DialogTitle>
        {kind && (
          <CommandPalette
            key={kind}
            autoFocus
            placeholder={PLACEHOLDERS[kind]}
            items={items[kind]}
            onClose={close}
            onSelect={(item) => {
              close();
              if (kind === "sessions") return openSession(item.id);
              if (kind === "files") return openFile(item.id);
              const command = COMMANDS.find((command) => command.id === item.id);
              if (command) run(command.id);
            }}
          />
        )}
      </DialogPopup>
    </Dialog>
  );
}
