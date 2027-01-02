// The command palette in a dialog over the window, and the views it opens over itself: a submenu, the threads to jump
// to, the files and the two searches (#510).
import { CommandPaletteRoot, useCommandPalette, type CommandItem } from "@rokartur/ui/command-palette";
import { Dialog, DialogPopup, DialogTitle } from "@rokartur/ui/dialog";
import { useQueryClient } from "@tanstack/react-query";
import { lazy, Suspense, useMemo, useRef, useState } from "react";
import { notify } from "./add-project-toasts";
import { runDesktopCommand } from "./desktop-shell";
import { useStartTriage } from "./diagnostics-triage";
import { useSessionListing } from "./file-listing";
import { msg, useTranslation } from "./internationalization";
import { startCoordinator, type Row } from "./ipc";
import { labelParts, parse, type CommandId } from "./keys";
import type { LinkedCall } from "./linked-hosts-call";
import { usePaletteEntries, type PaletteActions, type PaletteStarts } from "./palette-entries";
import { ContentMatching, ContentResults, useContentSearch } from "./palette-files";
import {
  inGroups,
  NEW_IN,
  phrase,
  searchEntries,
  splitRoot,
  submenuOf,
  suggestions,
  THEME_PICKER,
  THREADS,
  type Entry,
  type PaletteKind,
} from "./palette-model";
import { PaletteFooter, PaletteHeader, PaletteKeys, PaletteLevel, PaletteResults } from "./palette-results";
import { useSessionSearch } from "./palette-search";
import { ForwardedPorts } from "./preview-ports";
import { quickOpenFiles } from "./quick-open";
import { STATUS_LABELS } from "./sidebar";
import { composerField } from "./workspace-focus";

export type { PaletteKind };

const WatchLinkedSession = lazy(async () => ({ default: (await import("./linked-hosts-watch")).WatchLinkedSession }));
const LinkDialog = lazy(async () => ({ default: (await import("./forge-linked-panel")).LinkDialog }));

const TITLES: Record<PaletteKind, string> = {
  commands: "Command palette",
  projects: "New thread in...",
  themes: "Change theme",
  sessions: "Jump to thread",
  files: "Go to file",
  search: "Search project contents",
  found: "Search the threads",
};

/** The views that are a submenu of the commands. */
const MENUS: Partial<Record<PaletteKind, string>> = { projects: NEW_IN, themes: THEME_PICKER };

/** These leave the focus where it was, such as in the editor of a file. */
const FINDERS = new Set<PaletteKind>(["files", "search", "found"]);

type PaletteProps = PaletteActions & {
  /** The view it opens on; null while it is closed. */
  kind: PaletteKind | null;
  close: () => void;
  /** Opens a thread with its find bar on `query`. */
  openSessionAt: (id: string, query: string) => void;
  openFile: (path: string, line?: number) => void;
};

/** The palette, and what one of its rows starts that outlives it. */
export function Palette(props: PaletteProps) {
  const { kind, sessions, openSession, chat, openBrowser } = props;
  const t = useTranslation();
  const client = useQueryClient();
  const [opened, setOpened] = useState({ kind, shown: kind ?? "commands", turn: 0 });
  // The view stays as it was while the dialog fades out, and a new one starts from its top.
  if (kind !== opened.kind) setOpened({ kind, shown: kind ?? opened.shown, turn: opened.turn + (kind ? 1 : 0) });
  const [watch, setWatch] = useState<LinkedCall | null>(null);
  const [ports, setPorts] = useState<string | null>(null);
  const [linking, setLinking] = useState<string | null>(null);
  const active = sessions.find((session) => session.id === chat);
  const currentChat = useRef(chat);
  currentChat.current = chat;
  const triage = useStartTriage({
    command: active?.command ?? [],
    openSession,
    shouldOpen: () => currentChat.current === chat,
  });
  const start: PaletteStarts = {
    triage: () => void triage(),
    ports: () => setPorts(chat ?? null),
    linkPullRequest: () => setLinking(chat ?? null),
    coordinator: (source) =>
      void startCoordinator(source)
        .then((id) => {
          if (currentChat.current === source) openSession(id);
          return Promise.all(["sidebar", "sessions"].map((key) => client.invalidateQueries({ queryKey: [key] })));
        })
        .catch((error: unknown) =>
          notify({ type: "error", title: t("Could not start coordinator"), description: String(error) }),
        ),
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
      {linking && (
        <Suspense fallback={null}>
          <LinkDialog session={linking} open onOpenChange={(open) => !open && setLinking(null)} />
        </Suspense>
      )}
      <Dialog open={kind !== null} onOpenChange={(open) => !open && props.close()}>
        {/* The page a command opened in a modal keeps the focus: it closes after the modal has taken it. */}
        <DialogPopup
          className="palette-popup"
          initialFocus={() => document.querySelector<HTMLElement>(".palette-popup input")}
          finalFocus={() =>
            document.querySelector<HTMLElement>(".page-modal:not([inert])") ??
            (FINDERS.has(opened.shown) ? undefined : composerField())
          }
        >
          <PaletteViews key={opened.turn} {...props} first={opened.shown} start={start} watch={setWatch} />
        </DialogPopup>
      </Dialog>
    </>
  );
}

/** A view opened over another, and what was typed in the one under it. */
type Step = { kind: PaletteKind; menu?: string; under: string };

function PaletteViews(
  props: PaletteProps & { first: PaletteKind; start: PaletteStarts; watch: (call: LinkedCall) => void },
) {
  const { first, start, sessions, rows, chat, keys } = props;
  const t = useTranslation();
  const [query, setQuery] = useState("");
  const [restored, restore] = useState({ query: "" });
  const [steps, setSteps] = useState<Step[]>(MENUS[first] ? [{ kind: "commands", menu: MENUS[first], under: "" }] : []);
  const [filters, setFilters] = useState<JumpFilters>({});
  const { kind, menu: menuId }: Omit<Step, "under"> = steps.at(-1) ?? { kind: first };
  const closing = props.kind === null;
  const onCommands = kind === "commands";
  const finds = kind === "files" || kind === "search";
  const offered = usePaletteEntries(props, start, !closing);
  const { active, project } = offered;
  const menu = menuId ? submenuOf([...offered.actions, ...offered.found], menuId) : undefined;

  const searched = (onCommands && !menuId && !query.startsWith(">")) || kind === "found";
  const messages = useSessionSearch(searched ? query : "", sessions, offered.entryOf);
  const { listing } = useSessionListing(active, kind === "files");
  const paths = kind === "files" && !listing.isError ? listing.data?.paths : undefined;
  const files = useMemo(() => quickOpenFiles(paths ?? [], query), [paths, query]);
  const [matching, setMatching] = useState({ case: false, word: false, regex: false });
  const contents = useContentSearch(chat, kind === "search" ? query : "", matching);

  const listed = (): Entry[] => {
    if (menu) return searchEntries(menu.submenu!, query);
    if (kind === "search") return contents.entries;
    if (kind === "found") return query.trim() ? messages.matches : offered.recent;
    if (kind === "files") return files.map((file) => ({ ...file, description: file.id, group: project, file: true }));
    if (kind === "sessions") {
      const jumps = sessions
        .filter((session) => {
          const row = rows.get(session.id);
          return FILTERS.every((field) => !filters[field] || filters[field].value === row?.[field]);
        })
        .map((session) => {
          const entry = offered.entryOf(session);
          const words = [entry.place!.project, session.folder, entry.status && t(STATUS_LABELS[entry.status])];
          return { ...entry, group: THREADS, keywords: words.filter((word) => word !== undefined) };
        });
      return searchEntries(jumps, query);
    }
    if (!query.trim()) return [...splitRoot(offered.actions).root, ...offered.recent];
    return searchEntries(
      [...offered.actions, ...suggestions(offered.actions), ...messages.matches, ...offered.found],
      query,
    );
  };
  // Found above, so the kit's own filter keeps them all.
  const entries = inGroups(listed()).map((entry) => ({ ...entry, pinned: true }));
  // The kit copies a group for each row it adds to it: 2,000 threads in one hold each key up for 70 ms.
  const items = entries.flatMap((entry) => (entry.disabled ? [] : [{ ...entry, group: entry.id }]));

  const push = (step: Omit<Step, "under">) => {
    setSteps([...steps, { ...step, under: query }]);
    restore({ query: "" });
  };
  const last = steps.at(-1);
  const back =
    last &&
    (() => {
      setSteps(steps.slice(0, -1));
      restore({ query: last.under });
    });
  const choose = (entry: Entry) => {
    if (entry.submenu) return push({ kind: "commands", menu: entry.id });
    if (entry.view) return push({ kind: entry.view });
    // The rows of the search before stay until the next ones are here.
    if (kind === "search" && contents.searching) return;
    props.close();
    if (kind === "files") return props.openFile(entry.id);
    if (kind === "search") {
      const [path, line] = entry.id.split("\0");
      return props.openFile(path!, Number(line));
    }
    if (entry.linked) return props.watch(entry.linked);
    if (entry.session)
      return entry.hit ? props.openSessionAt(entry.session, phrase(query)) : props.openSession(entry.session);
    entry.select!();
  };

  const placeholder = () => {
    if (menuId) return t("Search...");
    if (kind === "files") return t("Search files…");
    if (kind === "search") return project ? t("Search in {project}", { project }) : t("Search project contents…");
    if (kind === "commands") return t("Search commands, projects, and threads...");
    return t("Search threads...");
  };
  const empty = () => {
    if (kind === "files") {
      if (!active) return t("Open a project to search its files.");
      if (listing.error) return String(listing.error);
      if (listing.isPending) return t(query.trim() ? "Searching workspace files…" : "Indexing workspace files…");
      return query.trim() ? t("No matching files.") : t("No files found.");
    }
    if (messages.searching) return t("Searching thread messages…");
    if (messages.error) return t("Couldn't search thread messages.");
    if (query.startsWith(">")) return t("No matching actions.");
    return t("No matching commands, projects, or threads.");
  };
  const jumpKeys = (place: number) => {
    const key = keys.get(`ade::JumpThread${place}` as CommandId);
    return key ? labelParts(key) : undefined;
  };

  return (
    <>
      <DialogTitle className="sr-only">{t(menu ? menu.label : TITLES[kind])}</DialogTitle>
      <CommandPaletteRoot
        className="palette"
        autoFocus
        items={items as CommandItem[]}
        onClose={props.close}
        onSelect={(item) => choose(item as Entry)}
      >
        <PaletteHeader placeholder={placeholder()} back={finds ? undefined : back}>
          {kind === "search" && <ContentMatching matching={matching} setMatching={setMatching} off={!active} />}
        </PaletteHeader>
        <PaletteKeys
          onQuery={closing ? ignore : setQuery}
          restored={restored}
          back={back}
          close={props.close}
          copy={(session) => {
            runDesktopCommand("desktop::CopyReference", { session });
            props.close();
          }}
        />
        {kind === "sessions" && <JumpChips rows={rows} filters={filters} setFilters={setFilters} />}
        {kind === "search" ? (
          <ContentResults
            entries={entries}
            query={query}
            searching={contents.searching}
            error={contents.error}
            project={!!active}
          />
        ) : (
          <PaletteResults entries={entries} empty={empty()} query={query} jumpKeys={jumpKeys} />
        )}
        <PaletteLevel level={steps.length} />
        <PaletteFooter
          enter={finds ? t("Open file") : t("Select")}
          back={back}
          backspace={!finds}
          copyKeys={COPY}
          status={messages.searching && items.length ? t("Searching messages…") : undefined}
          close={props.close}
        />
      </CommandPaletteRoot>
    </>
  );
}

const COPY = labelParts(parse("mod+c")!);
const ignore = () => {};

const FILTERS = ["status", "agent", "project"] as const;
const FILTER_LABELS: Record<(typeof FILTERS)[number], string> = {
  status: msg("Filter by status"),
  agent: msg("Filter by agent"),
  project: msg("Filter by project"),
};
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
      <div key={field} role="group" aria-label={t(FILTER_LABELS[field])} className="flex flex-wrap gap-1 px-3 py-1">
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
              className="press h-control-xs rounded-md px-2 text-xs font-medium text-secondary hover:bg-hover hover:text-foreground aria-pressed:bg-selected aria-pressed:text-foreground"
            >
              {name}
            </button>
          ))}
      </div>
    );
  });
}
