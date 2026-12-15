// The command palette, the jump palette, quick open and the two searches (#510) in a dialog over the window.
import {
  CommandPaletteHeader,
  CommandPaletteList,
  CommandPaletteRoot,
  useCommandPalette,
  type CommandItem,
} from "@rokartur/ui/command-palette";
import { Dialog, DialogPopup, DialogTitle } from "@rokartur/ui/dialog";
import { useEffect, useRef, useState } from "react";
import { searchFiles, searchSessions, type SessionInfo, type Status } from "./ipc";
import { STATUS_LABELS } from "./sidebar";
import { COMMANDS, label, type CommandId, type Stroke } from "./keys";

export type PaletteKind = "commands" | "sessions" | "files" | "search" | "found";

const PLACEHOLDERS = {
  commands: "Run a command...",
  sessions: "Jump to a session...",
  files: "Open a file...",
  search: "Search the files...",
  found: "Search the sessions...",
};
const TITLES = {
  commands: "Command palette",
  sessions: "Jump to session",
  files: "Open a file",
  search: "Search the files",
  found: "Search the sessions",
};
/** How long typing pauses before a search runs, as in the gpui ADE. */
const SEARCH_DELAY_MS = 150;

export function Palette({
  kind,
  close,
  keys,
  run,
  sessions,
  openSession,
  statuses,
  chat,
  files,
  openFile,
}: {
  kind: PaletteKind | null;
  close: () => void;
  keys: Map<CommandId, Stroke | null>;
  run: (id: CommandId) => void;
  sessions: SessionInfo[];
  openSession: (id: string) => void;
  /** Each session's status as the sidebar shows it; typing a status filters by it. */
  statuses: Map<string, Status>;
  /** The chat's session, whose folder quick open and the file search read. */
  chat: string | undefined;
  /** The chat session's files, `/`-separated. */
  files: string[];
  openFile: (path: string) => void;
}) {
  const [found, setFound] = useState<CommandItem[]>([]);
  const latest = useRef("");
  const search = async (query: string) => {
    latest.current = query;
    if (!query.trim()) return setFound([]);
    const items = kind === "search" ? await fileHits(chat, query) : await sessionHits(sessions, query);
    // A slower search for an older query must not replace the newer one's results.
    if (latest.current === query) setFound(items);
  };
  const commands = COMMANDS.map((command) => {
    const key = keys.get(command.id);
    return { id: command.id, label: command.title, shortcut: key ? label(key) : undefined };
  });
  const jumps = sessions.map((session) => {
    const status = statuses.get(session.id);
    const description = status ? `${STATUS_LABELS[status]} · ${session.folder}` : session.folder;
    return { id: session.id, label: session.title, description };
  });
  const paths = files.map((path) => {
    const cut = path.lastIndexOf("/");
    return { id: path, label: path.slice(cut + 1), description: cut < 0 ? undefined : path.slice(0, cut) };
  });
  const items = { commands, sessions: jumps, files: paths, search: found, found };
  const pick = (item: CommandItem) => {
    close();
    setFound([]);
    if (kind === "sessions" || kind === "found") return openSession(item.id);
    // shortcut: a search hit opens its file at the top, not at its line, until the editor takes a line.
    if (kind === "files" || kind === "search") return openFile(item.id.split("\0")[0]!);
    const command = COMMANDS.find((command) => command.id === item.id);
    if (command) run(command.id);
  };
  return (
    <Dialog open={kind !== null} onOpenChange={(open) => !open && close()}>
      <DialogPopup className="w-[36rem] max-w-[90vw] p-0">
        <DialogTitle className="sr-only">{TITLES[kind ?? "commands"]}</DialogTitle>
        {kind && (
          <CommandPaletteRoot key={kind} autoFocus items={items[kind]} onClose={close} onSelect={pick}>
            <CommandPaletteHeader placeholder={PLACEHOLDERS[kind]} />
            {(kind === "search" || kind === "found") && <QueryWatch onQuery={(query) => void search(query)} />}
            <CommandPaletteList />
          </CommandPaletteRoot>
        )}
      </DialogPopup>
    </Dialog>
  );
}

/** Calls `onQuery` once typing pauses: the palette filters its items itself and has no query callback. */
function QueryWatch({ onQuery }: { onQuery: (query: string) => void }) {
  const { query } = useCommandPalette().state;
  const call = useRef(onQuery);
  useEffect(() => {
    call.current = onQuery;
  });
  useEffect(() => {
    const timer = setTimeout(() => call.current(query), SEARCH_DELAY_MS);
    return () => clearTimeout(timer);
  }, [query]);
  return null;
}

/** Each line holding the query, its text as the description so the palette's own filter keeps it. */
async function fileHits(chat: string | undefined, query: string) {
  if (!chat) return [];
  const hits = await searchFiles(chat, query);
  return hits.map((hit) => ({
    id: `${hit.path}\0${hit.line}`,
    label: `${hit.path}:${hit.line}`,
    description: hit.text,
  }));
}

/** Each session holding the query, newest first as the jump palette lists them. */
async function sessionHits(sessions: SessionInfo[], query: string) {
  const hits = new Map((await searchSessions(query)).map((hit) => [hit.id, hit.line]));
  return sessions.flatMap((session) => {
    const line = hits.get(session.id);
    return line === undefined ? [] : [{ id: session.id, label: session.title, description: line }];
  });
}
