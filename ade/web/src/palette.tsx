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
import { searchFiles, searchSessions, type Row, type SessionInfo } from "./ipc";
import { actionCommand, paletteItems, type Action } from "./worktrees";
import { STATUS_LABELS } from "./sidebar";
import { COMMANDS, label, type CommandId, type Stroke } from "./keys";
import { TRIAGE_ACTION, useStartTriage } from "./diagnostics-triage";
import { useTranslation } from "./internationalization";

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
  actions,
  runScript,
  openMcp,
  popoutTitle,
  sessions,
  openSession,
  rows,
  chat,
  files,
  openFile,
}: {
  kind: PaletteKind | null;
  close: () => void;
  keys: Map<CommandId, Stroke | null>;
  run: (id: CommandId) => void;
  actions: Action[];
  runScript: (action: Action) => void;
  openMcp: () => void;
  popoutTitle?: string;
  sessions: SessionInfo[];
  openSession: (id: string) => void;
  /** Each session's status as the sidebar shows it; typing a status filters by it. */
  rows: Map<string, Row>;
  /** The chat's session, whose folder quick open and the file search read. */
  chat: string | undefined;
  /** The chat session's files, `/`-separated. */
  files: string[];
  openFile: (path: string, line?: number) => void;
}) {
  const t = useTranslation();
  const currentChat = useRef(chat);
  currentChat.current = chat;
  const startTriage = useStartTriage({
    command: sessions.find((session) => session.id === chat)?.command ?? [],
    openSession,
    shouldOpen: () => currentChat.current === chat,
  });
  const [found, setFound] = useState<CommandItem[]>([]);
  const [filters, setFilters] = useState<JumpFilters>({});
  useEffect(() => {
    if (kind !== "sessions") setFilters({});
  }, [kind]);
  const latest = useRef("");
  const search = async (query: string) => {
    latest.current = query;
    if (!query.trim()) return setFound([]);
    const items = kind === "search" ? await fileHits(chat, query) : await sessionHits(sessions, query);
    // A slower search for an older query must not replace the newer one's results.
    if (latest.current === query) setFound(items);
  };
  const commands = COMMANDS.filter((command) => command.id !== "ade::PopOutTab" || popoutTitle).map((command) => {
    const key = keys.get(command.id);
    return {
      id: command.id,
      label: command.id === "ade::PopOutTab" ? popoutTitle! : command.title,
      shortcut: key ? label(key) : undefined,
    };
  });
  const jumps = sessions.flatMap((session) => {
    const row = rows.get(session.id);
    if (FILTERS.some((field) => filters[field] && filters[field]!.value !== row?.[field])) return [];
    const description = row ? `${STATUS_LABELS[row.status]} · ${row.project_label} / ${row.agent}` : session.folder;
    return [{ id: session.id, label: session.title, description, keywords: [session.folder] }];
  });
  const paths = files.map((path) => {
    const cut = path.lastIndexOf("/");
    return { id: path, label: path.slice(cut + 1), description: cut < 0 ? undefined : path.slice(0, cut) };
  });
  const triage: CommandItem = {
    ...TRIAGE_ACTION,
    label: t(TRIAGE_ACTION.label),
    keywords: [...TRIAGE_ACTION.keywords],
  };
  const mcp: CommandItem = {
    id: "connect-agent-mcp",
    label: t("Use Agent in another app (MCP)"),
    keywords: ["OAuth", "MCP", "endpoint"],
  };
  const items = {
    commands: [...commands, triage, mcp, ...paletteItems(actions)],
    sessions: jumps,
    files: paths,
    search: found,
    found,
  };
  const pick = (item: CommandItem) => {
    close();
    setFound([]);
    if (kind === "sessions" || kind === "found") return openSession(item.id);
    if (kind === "files") return openFile(item.id);
    if (kind === "search") {
      const [path, line] = item.id.split("\0");
      return openFile(path!, Number(line));
    }
    if (item.id === mcp.id) return openMcp();
    if (item.id === TRIAGE_ACTION.id) return void startTriage();
    const action = actions.find((action) => actionCommand(action) === item.id);
    if (action) return runScript(action);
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
            {kind === "sessions" && <JumpChips rows={rows} filters={filters} setFilters={setFilters} />}
            <CommandPaletteList />
          </CommandPaletteRoot>
        )}
      </DialogPopup>
    </Dialog>
  );
}

const FILTERS = ["status", "agent", "project"] as const;
type JumpFilters = Partial<Record<(typeof FILTERS)[number], { value: string; label: string }>>;

function JumpChips({
  rows,
  filters,
  setFilters,
}: {
  rows: Map<string, Row>;
  filters: JumpFilters;
  setFilters: (next: JumpFilters) => void;
}) {
  const {
    state: { inputRef },
    actions: { setActiveIndex },
  } = useCommandPalette();
  return FILTERS.map((field) => {
    const options = new Map<string, string>();
    const selected = filters[field];
    for (const row of rows.values()) {
      options.set(
        row[field],
        field === "status" ? STATUS_LABELS[row.status] : field === "project" ? row.project_label : row.agent,
      );
    }
    if (selected) options.set(selected.value, selected.label);
    if (!selected && options.size < 2) return null;
    return (
      <div key={field} role="group" aria-label={`Filter by ${field}`} className="flex flex-wrap gap-1 px-3 py-1">
        {[...options]
          .sort((a, b) => a[1].localeCompare(b[1]))
          .map(([value, name]) => (
            <button
              key={value}
              aria-pressed={selected?.value === value}
              onClick={() => {
                setFilters({ ...filters, [field]: selected?.value === value ? undefined : { value, label: name } });
                setActiveIndex(0);
                inputRef.current?.focus();
              }}
              className="rounded px-2 py-1 text-xs text-secondary aria-pressed:bg-surface-muted aria-pressed:text-foreground"
            >
              {name}
            </button>
          ))}
      </div>
    );
  });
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
