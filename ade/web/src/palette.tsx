// The command palette, the jump palette, quick open and the two searches (#510) in a dialog over the window.
import { restorePaletteFocus } from "./workspace-focus";
import {
  CommandPaletteItem,
  CommandPaletteList,
  CommandPaletteRoot,
  useCommandPalette,
  type CommandItem,
} from "@rokartur/ui/command-palette";
import { Dialog, DialogPopup, DialogTitle } from "@rokartur/ui/dialog";
import { quickOpenFiles } from "./quick-open";
import { cn } from "cn";
import { lazy, Suspense, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { projects, searchFiles, searchSessions, startCoordinator, type Row, type SessionInfo } from "./ipc";
import { actionCommand, paletteItems, type Action } from "./worktrees";
import { restartFor } from "./session-restart";
import { notify } from "./add-project-toasts";
import { useCanMarkUnread, useSidebarPrefs } from "./sidebar-prefs";
import { STATUS_LABELS } from "./sidebar";
import { COMMANDS, labelParts, type CommandId, type Stroke } from "./keys";
import { TRIAGE_ACTION, useStartTriage } from "./diagnostics-triage";
import { useTranslation } from "./internationalization";

import { useSessionSearch } from "./palette-search";
import { LIST, PaletteEmpty, PaletteFooter, PaletteHeader, paletteRow, PaletteResults } from "./palette-results";
import { usePhones } from "./phones";
import {
  actionGroup,
  children,
  commandIcon,
  firstActions,
  NEW_IN,
  recentSessions,
  sessionRow,
  type Entry,
} from "./palette-model";
import { openBots } from "./bots-events";
import { useBots } from "./bots-ipc";
import { roomsOf } from "./bots-model";
import { useDevicePreferences } from "./settings-store";
import { ForwardedPorts, usePreviewPorts } from "./preview-ports";
import type { LinkedCall } from "./linked-hosts-call";
import { appearanceStore, useAppearance } from "./appearance";
import { knownThemes } from "./appearance-store";
import { supportsMode } from "./appearance-themes";
import { builtInSections } from "./settings-sections";
import { useServers } from "./browser-servers";
import { isScratch } from "./navigation";

const WatchLinkedSession = lazy(async () => ({ default: (await import("./linked-hosts-watch")).WatchLinkedSession }));

export type PaletteKind = "commands" | "sessions" | "files" | "search" | "found";

const PLACEHOLDERS = {
  commands: "Search commands, projects, and threads...",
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
const baseName = (path: string) => path.split(/[\\/]/).filter(Boolean).at(-1) ?? path;
/** How long typing pauses before a search runs. */
const SEARCH_DELAY_MS = 150;

export function Palette({
  kind,
  close,
  keys,
  run,
  actions,
  runScript,
  openMcp,
  openProject,
  openProjectSettings,
  openSettings,
  newProjectSession,
  openBrowser,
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
  openProject: (path: string) => void;
  openProjectSettings: (path: string) => void;
  openSettings: (section: string) => void;
  newProjectSession: (path: string) => void;
  openBrowser: (url: string) => void;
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
  const [sidebar, setSidebar, views] = useSidebarPrefs();
  const client = useQueryClient();
  const source = sessions.find((session) => session.id === chat && !session.private && !session.remote_host);
  const active = sessions.find((session) => session.id === chat);
  const local = active && !isScratch(active) && !active.remote_host ? active : undefined;
  const [query, setQuery] = useState("");
  const [parent, setParent] = useState<string | null>(null);
  const [ports, setPorts] = useState<string | null>(null);
  const forwards = usePreviewPorts(active?.remote_host ? active.id : undefined, kind === "commands");
  const [watch, setWatch] = useState<LinkedCall | null>(null);
  const searching = kind === "commands" && !parent;
  const { matches, error } = useSessionSearch(searching ? query : "", sessions, rows, openSession);
  const recent = useQuery({ queryKey: ["projects"], queryFn: projects, enabled: kind === "commands" });
  const servers = useServers(local?.id, kind === "commands");
  const appearance = useAppearance();
  const botsOn = useDevicePreferences().showBots;
  const { data: botsView } = useBots(botsOn && kind === "commands");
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
    setParent(null);
    setQuery("");
    latest.current = "";
    setFound([]);
  }, [kind]);
  const latest = useRef("");
  const search = async (query: string) => {
    latest.current = query;
    if (!query.trim()) return setFound([]);
    const hits = kind === "search" ? fileHits(chat, query) : sessionHits(sessions, query);
    const items = await hits.catch(() => []);
    // A slower search for an older query must not replace the newer one's results.
    if (latest.current === query) setFound(items);
  };
  const unread = views?.sessions.find((session) => session.id === chat)?.unread;
  const canMark = useCanMarkUnread(kind === "commands" && !unread ? chat : undefined);
  const projectReason = local
    ? undefined
    : active?.remote_host
      ? "Choose a local project first."
      : "Open a project first.";
  const threadReason = active ? undefined : "Open a session first.";
  const commands: Entry[] = COMMANDS.filter((command) => !command.id.startsWith("modelPicker.")).map((command) => {
    const key = keys.get(command.id);
    const group = actionGroup(command.id);
    let reason = group === "Session actions" ? threadReason : group === "Project actions" ? projectReason : undefined;
    if (command.id === "ade::ToggleThreadRead" && chat && !unread && !canMark)
      reason = "This session has no messages to mark unread.";
    if (command.id === "ade::PopOutTab" && chat && !popoutTitle) reason = "Enable separate thread windows in Settings.";
    return {
      id: command.id,
      group,
      label: command.id === "ade::PopOutTab" && popoutTitle ? popoutTitle : command.title,
      icon: commandIcon(command.id),
      keys: key ? labelParts(key) : undefined,
      reason,
    };
  });
  const jumps = sessions.flatMap((session) => {
    const row = rows.get(session.id);
    if (FILTERS.some((field) => filters[field] && filters[field]!.value !== row?.[field])) return [];
    const description = row ? `${t(STATUS_LABELS[row.status])} · ${row.project_label} / ${row.agent}` : session.folder;
    return [{ id: session.id, label: session.title, description, keywords: [session.folder] }];
  });
  const paths = useMemo(() => (kind === "files" ? quickOpenFiles(files, query) : []), [kind, files, query]);
  const placed = (entry: Entry): Entry => {
    const session = sessions.find(({ id }) => entry.id === sessionRow({ id, title: "", folder: "" }, "").id);
    if (!session) return entry;
    const row = rows.get(session.id);
    if (entry.under) return { ...entry, time: row?.ago };
    return {
      ...entry,
      time: row?.ago,
      place: {
        project: row?.project_label ?? session.folder,
        mark: sidebar.projectIcons[session.project],
        scratch: isScratch(session),
        host: session.remote_host ?? "",
        branch: session.branch ?? "",
        worktree: !session.remote_host && session.cwd !== session.project,
        agent: row?.agent ?? "",
        current: session.id === chat,
      },
    };
  };
  const triage: Entry = {
    ...TRIAGE_ACTION,
    label: t(TRIAGE_ACTION.label),
    icon: "flask-conical",
    keywords: [...TRIAGE_ACTION.keywords],
  };
  const mcp: Entry = {
    id: "connect-agent-mcp",
    icon: "plug",
    label: t("Use Agent in another app (MCP)"),
    keywords: ["OAuth", "MCP", "endpoint"],
  };
  const coordinator: Entry = {
    id: "action:new-coordinator-session",
    icon: "users",
    label: t("New coordinator session"),
    keywords: ["crew", "tasks", "agents"],
  };
  const restart: Entry = {
    id: "action:restart-agent-session",
    icon: "rotate-cw",
    label: t("Restart agent session"),
    keywords: ["reload", "restart", "skills", "MCP", "plugins"],
  };
  const folders: Entry = {
    id: "action:toggle-boring-sidebar",
    icon: "folder-tree",
    label: sidebar.boring ? t("Turn off boring sidebar") : t("Turn on boring sidebar"),
    keywords: ["toggle boring sidebar", "project folders", "group by project", t("Boring sidebar (group by project)")],
  };
  const newIn: Entry = {
    id: NEW_IN,
    group: "Global commands",
    label: t("New session in..."),
    icon: "square-pen",
    reason: recent.data?.length ? undefined : "Add a project first.",
    submenu: (recent.data ?? []).map(({ name, path }) => ({
      id: "new-in:" + path,
      group: "Projects",
      label: name || path,
      description: path,
      icon: "folder",
      select: () => newProjectSession(path),
    })),
  };
  const projectItems: Entry[] = (recent.data ?? []).map(({ name, path }) => ({
    id: "project:" + path,
    label: name || path,
    description: path,
    group: "Projects",
    icon: "folder",
    submenu: [
      { id: "open", group: name, label: "Open project", icon: "folder", select: () => openProject(path) },
      {
        id: "new",
        group: name,
        label: "New session in project",
        icon: "square-pen",
        select: () => newProjectSession(path),
      },
      {
        id: "settings",
        group: name,
        label: "Project settings",
        icon: "settings",
        select: () => openProjectSettings(path),
      },
    ],
  }));
  const phones = usePhones();
  const sections: Entry[] = builtInSections({ project: !!local, phones }).map((section) => ({
    id: "settings:" + section.id,
    group: "Settings",
    label: t(section.title),
    icon: "settings",
    select: () => openSettings(section.id),
  }));
  const themes: Entry[] = knownThemes(appearance).flatMap((theme) =>
    (["dark", "light"] as const)
      .filter((mode) => supportsMode(theme, mode))
      .map((mode) => ({
        id: "theme:" + mode + ":" + theme.id,
        group: "Themes",
        label: theme.name + " (" + mode + ")",
        icon: mode === "dark" ? "moon" : "sun",
        select: () =>
          appearanceStore().update({
            scheme: mode,
            ...(mode === "dark" ? { darkTheme: theme.id } : { lightTheme: theme.id }),
          }),
      })),
  );
  const bots: Entry[] = (botsView?.bots ?? []).map((bot) => ({
    id: "bot:" + bot.id,
    group: "Bots",
    label: bot.name,
    description: bot.role,
    icon: "bot",
    select: () => openBots({ page: "bot", id: bot.id }),
  }));
  const rooms: Entry[] = (botsView ? roomsOf(botsView) : []).map((room) => ({
    id: "bot:" + room.id,
    group: "Group conversations",
    label: room.name,
    description: room.members.flatMap((id) => botsView?.bots.find((bot) => bot.id === id)?.name ?? []).join(", "),
    icon: "users",
    select: () => openBots({ page: "room", id: room.id }),
  }));
  const all: Entry[] = [
    ...commands,
    { ...triage, group: "Global commands" },
    { ...mcp, group: "Global commands" },
    {
      ...coordinator,
      group: "Session actions",
      reason: source ? undefined : "Open a local, non-private session first.",
    },
    {
      ...restart,
      group: "Session actions",
      reason: restartFor(chat) ? undefined : "Connect an Agent session first.",
    },
    { ...folders, group: "Global commands", reason: views ? undefined : "Wait for the sidebar to load." },
    ...paletteItems(actions).map((item) => ({ ...item, group: "Project actions", icon: "play" as const })),
    newIn,
    ...projectItems,
    {
      id: "current-project",
      label: "Current project",
      group: "Project actions",
      icon: "folder",
      reason: projectReason,
      submenu: [
        {
          id: "new",
          group: "Current project",
          label: "New session in project",
          icon: "square-pen",
          select: () => local && newProjectSession(local.project),
        },
        {
          id: "settings",
          group: "Current project",
          label: "Project settings",
          icon: "settings",
          select: () => local && openProjectSettings(local.project),
        },
      ],
    },
    { id: "theme-picker", label: "Choose a theme", group: "Settings", icon: "palette", submenu: themes },
    ...sections,
    ...themes,
    {
      id: "ports",
      group: "Forwarded ports",
      label: t("Forwarded ports"),
      icon: "network",
      keywords: ["preview tunnel", "remote localhost"],
      reason: !active?.remote_host
        ? "Open a session on a remote computer first."
        : (forwards.data?.reason ?? (forwards.isError ? "Forwarding is unavailable on this device." : undefined)),
      select: () => setPorts(chat ?? null),
    },
    ...(forwards.data?.items ?? []).map((item) => ({
      id: "forward:" + item.port,
      group: "Forwarded ports",
      label: "Open localhost:" + item.port,
      icon: "network" as const,
      description: active?.remote_host ?? undefined,
      select: () => openBrowser("http://127.0.0.1:" + item.local),
    })),
    ...(servers.data ?? []).map((server) => ({
      id: "local:" + server.port,
      group: "Local servers",
      label: "localhost:" + server.port,
      icon: "globe" as const,
      description: server.command,
      select: () => openBrowser("http://localhost:" + server.port),
    })),
    ...bots,
    ...rooms,
    ...matches.map(placed),
  ];
  const projectName =
    local && (recent.data?.find(({ path }) => path === local.project)?.name || baseName(local.project));
  const first = [
    ...firstActions(all, projectName && `${t("New session in")} ${projectName}`),
    ...recentSessions(sessions).map((session) =>
      placed({ ...sessionRow(session, "Recent threads"), select: () => openSession(session.id) }),
    ),
  ];
  const byGroup = new Map<string, Entry[]>();
  for (const entry of query.trim() ? all : first) {
    const group = entry.group ?? "Global commands";
    if (!byGroup.has(group)) byGroup.set(group, []);
    byGroup.get(group)!.push(entry);
  }
  const menu = parent ? all.find((item) => item.id === parent) : undefined;
  const items = {
    commands: menu ? children(menu) : [...byGroup.values()].flat(),
    sessions: jumps,
    files: paths,
    search: found,
    found,
  };
  const pick = (item: Entry) => {
    if (item.reason) return;
    if (item.submenu) {
      setParent(item.id);
      setQuery("");
      return;
    }
    close();
    setFound([]);
    if (kind === "sessions" || kind === "found") return openSession(item.id);
    if (kind === "files") return openFile(item.id);
    if (kind === "search") {
      const [path, line] = item.id.split("\0");
      return openFile(path!, Number(line));
    }
    if (item.linked) return setWatch(item.linked);
    if (item.select) return item.select();
    if (item.id === folders.id) {
      void setSidebar("boring", !sidebar.boring).catch((error: unknown) =>
        notify({ type: "error", title: t("Could not save sidebar settings"), description: String(error) }),
      );
      return;
    }
    if (item.id === coordinator.id && source) {
      void startCoordinator(source.id)
        .then((id) => {
          if (currentChat.current === source.id) openSession(id);
          return Promise.all(["sidebar", "sessions"].map((key) => client.invalidateQueries({ queryKey: [key] })));
        })
        .catch((error: unknown) =>
          notify({ type: "error", title: t("Could not start coordinator"), description: String(error) }),
        );
      return;
    }
    if (item.id === restart.id) return restartFor(chat)?.();
    if (item.id === mcp.id) return openMcp();
    if (item.id === TRIAGE_ACTION.id) return void startTriage();
    const action = actions.find((action) => actionCommand(action) === item.id);
    if (action) return runScript(action);
    const command = COMMANDS.find((command) => command.id === item.id);
    if (command) run(command.id);
  };
  return (
    <>
      {watch && (
        <Suspense fallback={null}>
          <WatchLinkedSession started={watch} onClose={() => setWatch(null)} />
        </Suspense>
      )}
      {ports && active?.remote_host && ports === active.id && (
        <ForwardedPorts id={ports} host={active.remote_host} open={openBrowser} close={() => setPorts(null)} />
      )}
      <Dialog open={kind !== null} onOpenChange={(open) => !open && close()}>
        <DialogPopup
          className="w-[36rem] max-w-[90vw] rounded-2xl border-0 p-0"
          // The page a command opened in a modal keeps the focus: it closes after the modal has taken it.
          finalFocus=".page-modal:not([inert])"
          onKeyDownCapture={(event) => {
            if (event.key === "Escape" && (kind === "commands" || kind === "sessions"))
              requestAnimationFrame(restorePaletteFocus);
          }}
        >
          <DialogTitle className="sr-only">{t(TITLES[kind ?? "commands"])}</DialogTitle>
          {kind && (
            <CommandPaletteRoot
              key={menu?.id ?? kind}
              className="palette rounded-2xl"
              autoFocus
              items={items[kind] as CommandItem[]}
              onClose={close}
              onSelect={(item) => pick(item as Entry)}
            >
              <PaletteHeader placeholder={menu?.label ?? PLACEHOLDERS[kind]} />
              {(kind === "search" || kind === "found") && <QueryWatch onQuery={(query) => void search(query)} />}
              {kind === "files" && <QuickOpenQuery onQuery={setQuery} />}
              {kind === "sessions" && <JumpChips rows={rows} filters={filters} setFilters={setFilters} />}
              {kind === "commands" ? (
                <PaletteResults
                  queryChanged={setQuery}
                  back={
                    menu
                      ? () => {
                          setParent(null);
                          setQuery("");
                        }
                      : undefined
                  }
                  warning={error}
                />
              ) : kind === "search" ? (
                <FileResults />
              ) : (
                <CommandPaletteList className={LIST} renderItem={paletteRow} empty={<PaletteEmpty key="empty" />} />
              )}
              <PaletteFooter
                nested={!!menu}
                close={() => {
                  close();
                  if (kind === "commands" || kind === "sessions") requestAnimationFrame(restorePaletteFocus);
                }}
              />
            </CommandPaletteRoot>
          )}
        </DialogPopup>
      </Dialog>
    </>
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
  const t = useTranslation();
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
        field === "status" ? t(STATUS_LABELS[row.status]) : field === "project" ? row.project_label : row.agent,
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

function QuickOpenQuery({ onQuery }: { onQuery: (value: string) => void }) {
  const {
    state: { query },
  } = useCommandPalette();
  useLayoutEffect(() => onQuery(query), [query, onQuery]);
  return null;
}

function FileResults() {
  const {
    state: { filtered, query, listRef, inputId },
  } = useCommandPalette();
  const needle = query.trim().toLowerCase();
  return (
    <div
      ref={listRef}
      role="listbox"
      aria-label="File results"
      id={inputId + "-results"}
      className={cn("overflow-auto", LIST)}
    >
      {!filtered.length && <PaletteEmpty />}
      {filtered.map((item, index) => {
        const text = item.description ?? "";
        const start = text.toLowerCase().indexOf(needle);
        const end = start + needle.length;
        return (
          <CommandPaletteItem key={item.id} item={item} index={index}>
            <span className="truncate text-sm">{item.label}</span>
            <span className="min-w-0 flex-1 truncate text-sm text-secondary">
              {start < 0 || !needle ? (
                text
              ) : (
                <>
                  {text.slice(0, start)}
                  <mark>{text.slice(start, end)}</mark>
                  {text.slice(end)}
                </>
              )}
            </span>
          </CommandPaletteItem>
        );
      })}
    </div>
  );
}
