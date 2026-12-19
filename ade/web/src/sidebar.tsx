import { ContextTarget } from "./context-target";
// The sidebar: every session in the index, grouped by project or sorted by attention into sections, as
// ade-core's sidebar module lists them. Rows pick with cmd-click and shift-click, file by menu or drag, and an archive
// can be undone for 5 s.
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { cn } from "cn";
import { ContextMenuPanel, ContextMenuRoot } from "@rokartur/ui/context-menu";
import { HoverCardContent, HoverCardRoot, HoverCardTrigger } from "@rokartur/ui/hover-card";
import { useCallback, useEffect, useRef, useState, type ComponentProps } from "react";
import { selectRows } from "./selection";
import { Bell } from "./bell";
import { Icon, IconButton } from "./icon";
import {
  dropSession,
  fileSessions,
  restoreSessions,
  sessionCard,
  setProject,
  setUnread,
  sidebar,
  setupToAsk,
  startInWorktree,
  startSession,
  type Filed,
  type Row,
  type Section,
  type SidebarGroup,
  type Status,
  type View,
} from "./ipc";

const UNDO_MS = 5000;
const mac = navigator.userAgent.includes("Mac");
/** The status chip's choices, as `STATUSES` in ade-core's sidebar module. */
const STATUS_CHIPS = ["Needs you", "Working", "Waiting", "Done", "Failed", "Idle"];

type Modifiers = { metaKey: boolean; ctrlKey: boolean; shiftKey: boolean };

type Props = {
  current: string | undefined;
  open: (id: string) => void;
  openInLane: (id: string) => void;
  openPage: (page: "projects" | "settings" | "activity") => void;
};

export function Sidebar({ current, open, openInLane, openPage }: Props) {
  // As T3 Code's list: what is put away waits folded at the bottom.
  const [view, setView] = useState<View>({ by_project: false, folded: ["Settled", "Snoozed"], query: "" });
  const [picked, setPicked] = useState<string[]>([]);
  const [chips, setChips] = useState(false);
  const [undo, setUndo] = useState<{ message: string; filed: Filed[] } | null>(null);
  const listing = useQuery({ queryKey: ["sidebar", view], queryFn: () => sidebar(view) });
  const queryClient = useQueryClient();
  const refresh = async () => {
    await Promise.all(["sidebar", "sessions"].map((key) => queryClient.invalidateQueries({ queryKey: [key] })));
  };
  const dismissUndo = useCallback(() => setUndo(null), []);
  const newSession = async (cwd: string) => {
    // An empty command starts the default agent, `agent acp`, with the first prompt.
    const id = await startSession([], cwd);
    await refresh();
    open(id);
  };
  const [setup, setSetup] = useState<{ project: string; script: string; file: string } | null>(null);
  const [startError, setStartError] = useState("");
  const createWorktree = async (project: string, consent: string | null) => {
    setSetup(null);
    try {
      const id = await startInWorktree(project, consent);
      await Promise.all([refresh(), queryClient.invalidateQueries({ queryKey: ["sessions"] })]);
      open(id);
    } catch (error) {
      setStartError(String(error));
    }
  };
  const newWorktreeSession = async (project: string) => {
    setStartError("");
    try {
      const ask = await setupToAsk(project);
      if (ask) setSetup({ project, ...ask });
      else await createWorktree(project, null);
    } catch (error) {
      setStartError(String(error));
    }
  };

  const groups = listing.data?.groups ?? [];
  const rows = groups.flatMap((group) => (isFolded(view, group.title) ? [] : group.rows));
  const order = rows.map((row) => row.id);

  const file = async (ids: string[], section: Section | null, archived: boolean, label: string) => {
    const filed = await fileSessions(ids, section, archived);
    setPicked([]);
    setUndo({ message: filed.length === 1 ? label : `${label}: ${filed.length} sessions`, filed });
    await refresh();
  };
  const toggle = (key: "folded" | "crew_shown", value: string) =>
    setView((view) => {
      const list = view[key] ?? [];
      return { ...view, [key]: list.includes(value) ? list.filter((item) => item !== value) : [...list, value] };
    });

  /** A plain click opens; cmd-click (ctrl-click off macOS) picks a row, shift-click the rows from the last picked. */
  const click = (id: string, event: Modifiers) => {
    if (!(mac ? event.metaKey : event.ctrlKey) && !event.shiftKey) {
      setPicked([]);
      open(id);
      return;
    }
    setPicked((picked) => selectRows(picked, current, order, id, event.shiftKey));
  };

  return (
    <aside aria-label="Sessions" className="flex w-72 flex-none flex-col border-r border-border-subtle bg-surface">
      <div className="flex flex-none items-center gap-1 p-2">
        <input
          type="search"
          aria-label="Search sessions"
          placeholder="Search"
          value={view.query}
          onChange={(event) => setView({ ...view, query: event.target.value })}
          className="h-7 min-w-0 flex-1 rounded-md bg-surface-muted px-2 text-sm outline-none placeholder:text-secondary"
        />
        <IconButton
          label={view.by_project ? "Sort by attention" : "Group by project"}
          icon={view.by_project ? "inbox" : "folder"}
          onClick={() => setView({ ...view, by_project: !view.by_project })}
        />
        <IconButton label="Filters" icon="funnel" pressed={chips || hasFilter(view)} onClick={() => setChips(!chips)} />
      </div>
      {(chips || hasFilter(view)) && (
        <Chips view={view} rows={groups.flatMap((group) => group.rows)} setView={setView} />
      )}
      {picked.length > 0 && (
        <SelectionBar
          picked={picked}
          rows={groups.flatMap((group) => group.rows)}
          file={file}
          clear={() => setPicked([])}
          markUnread={async (unread) => {
            await setUnread(picked, unread);
            await refresh();
          }}
        />
      )}
      {(listing.data?.notices.length ?? 0) > 0 && (
        <div role="status" className="mx-2 mb-1 flex flex-col gap-0.5 rounded-md bg-warning/12 px-2 py-1 text-xs">
          {listing.data!.notices.map((notice) => (
            <button key={notice.id} onClick={() => open(notice.id)} className="truncate text-left">
              {notice.text}
            </button>
          ))}
        </div>
      )}
      <div className="min-h-0 flex-1 overflow-y-auto px-1 pb-2">
        {groups.map((group) => (
          <GroupView
            key={group.title}
            group={group}
            view={view}
            current={current}
            picked={picked}
            toggle={toggle}
            click={click}
            openInLane={openInLane}
            file={file}
            refresh={refresh}
            newSession={newSession}
            newWorktreeSession={newWorktreeSession}
          />
        ))}
      </div>
      <div className="flex flex-none items-center gap-1 border-t border-border-subtle p-1">
        <IconButton
          label={view.show_archived ? "Hide archived" : "Show archived"}
          icon="archive"
          pressed={!!view.show_archived}
          onClick={() => setView({ ...view, show_archived: !view.show_archived })}
        />
        <IconButton
          label={view.show_hidden ? "Hide hidden projects" : "Show hidden projects"}
          icon="eye-off"
          pressed={!!view.show_hidden}
          onClick={() => setView({ ...view, show_hidden: !view.show_hidden })}
        />
        <span className="flex-1" />
        <Bell open={open} showActivity={() => openPage("activity")} />
        <IconButton label="Projects" icon="folder-open" onClick={() => openPage("projects")} />
        <IconButton label="Settings" icon="settings" onClick={() => openPage("settings")} />
      </div>
      {startError && (
        <p role="alert" className="p-2 text-xs text-danger">
          {startError}
        </p>
      )}
      <Dialog
        open={setup !== null}
        onOpenChange={(open) => {
          if (!open) setSetup(null);
        }}
      >
        {setup && (
          <DialogPopup>
            <DialogHeader title="Run the worktree setup script?" description={setup.file} />
            <DialogBody>
              <pre className="max-h-64 overflow-auto whitespace-pre-wrap">{setup.script}</pre>
              <div className="mt-4 flex justify-end gap-2">
                <Button variant="ghost" onClick={() => setSetup(null)}>
                  Cancel
                </Button>
                <Button variant="secondary" onClick={() => void createWorktree(setup.project, null)}>
                  Skip setup
                </Button>
                <Button onClick={() => void createWorktree(setup.project, setup.script)}>Run setup</Button>
              </div>
            </DialogBody>
          </DialogPopup>
        )}
      </Dialog>
      {undo && (
        <UndoToast
          key={undo.message + undo.filed.map((filed) => filed.id).join()}
          message={undo.message}
          undo={async () => {
            await restoreSessions(undo.filed);
            setUndo(null);
            await refresh();
          }}
          dismiss={dismissUndo}
        />
      )}
    </aside>
  );
}

type GroupProps = {
  group: SidebarGroup;
  view: View;
  current: string | undefined;
  picked: string[];
  toggle: (key: "folded" | "crew_shown", value: string) => void;
  click: (id: string, event: Modifiers) => void;
  openInLane: (id: string) => void;
  file: (ids: string[], section: Section | null, archived: boolean, label: string) => Promise<void>;
  refresh: () => Promise<void>;
  newSession: (cwd: string) => Promise<void>;
  newWorktreeSession: (project: string) => Promise<void>;
};

function GroupView({ group, view, ...props }: GroupProps) {
  const folded = isFolded(view, group.title);
  const kind = group.kind;
  // Rows take a drop where it has a meaning: within a project, or into a stored section.
  const dropSection: Section | null | undefined =
    kind.kind === "project" ? null : kind.kind === "section" && kind.section ? kind.section : undefined;
  const heading = (target?: ComponentProps<"div">) => (
    <div
      {...target}
      role="button"
      tabIndex={0}
      aria-label={kind.kind === "project" ? `${kind.label} project` : undefined}
      aria-expanded={!folded}
      onClick={() => props.toggle("folded", group.title)}
      onKeyDown={(event) => {
        if (event.key !== "Enter" && event.key !== " ") return;
        event.preventDefault();
        props.toggle("folded", group.title);
      }}
      className="group/heading flex h-7 items-center gap-1.5 px-2 text-xs text-secondary"
    >
      {kind.kind === "project" && <Monogram letter={kind.monogram} />}
      <span className="truncate font-medium">{kind.kind === "project" ? kind.label : group.title}</span>
      <span className="flex-1">{group.rows.length}</span>
      <Icon name={folded ? "chevron-right" : "chevron-down"} className="size-3.5" />
    </div>
  );
  return (
    <section data-section={group.title} className="mt-1">
      {kind.kind === "project" ? (
        <ContextMenuRoot
          label={`${kind.label} project`}
          items={[
            { id: "new", label: "New session", onSelect: () => void props.newSession(group.title) },
            {
              id: "new-worktree",
              label: "New session in a worktree",
              onSelect: () => void props.newWorktreeSession(group.title),
            },
            {
              id: "pin",
              label: kind.pinned ? "Unpin project" : "Pin project",
              onSelect: () => void setProject(group.title, { pinned: !kind.pinned }).then(props.refresh),
            },
            {
              id: "hide",
              label: kind.hidden ? "Show project" : "Hide project",
              onSelect: () => void setProject(group.title, { hidden: !kind.hidden }).then(props.refresh),
            },
          ]}
        >
          <ContextTarget>{heading}</ContextTarget>
          <ContextMenuPanel />
        </ContextMenuRoot>
      ) : (
        heading()
      )}
      {!folded && (
        <ul className="flex flex-col gap-0.5">
          {group.rows.map((row) => (
            <RowView key={row.id} row={row} view={view} dropSection={dropSection} {...props} />
          ))}
        </ul>
      )}
    </section>
  );
}

function RowView({
  row,
  view,
  current,
  picked,
  toggle,
  click,
  openInLane,
  file,
  refresh,
  dropSection,
}: Omit<GroupProps, "group"> & { row: Row; dropSection: Section | null | undefined }) {
  const [over, setOver] = useState(false);
  const isPicked = picked.includes(row.id);
  const selection = isPicked && picked.length > 1 ? picked : [row.id];
  const section = (label: string, to: Section) =>
    row.section === to && !row.archived
      ? []
      : [{ id: `section-${to}`, label, onSelect: () => void file(selection, to, false, label) }];
  const items = [
    { id: "lane", label: "Open in new lane", onSelect: () => openInLane(row.id) },
    ...section("Pin", "pinned"),
    ...section(row.section === "pinned" ? "Unpin" : "Move to Active", "active"),
    ...section("Settle", "settled"),
    ...section("Snooze", "snoozed"),
    {
      id: "unread",
      label: row.status === "done" ? "Mark read" : "Mark unread",
      onSelect: () => void setUnread(selection, row.status !== "done").then(refresh),
    },
    row.archived
      ? { id: "unarchive", label: "Unarchive", onSelect: () => void file(selection, null, false, "Unarchive") }
      : { id: "archive", label: "Archive", onSelect: () => void file(selection, null, true, "Archive") },
  ];
  const active = row.id === current || isPicked;
  return (
    <li className={cn(row.nested && "ml-3 border-l border-border-subtle pl-1")}>
      <ContextMenuRoot label={`${row.title} session`} items={items}>
        <ContextTarget>
          {(target) => (
            <HoverCardRoot openDelay={500}>
              <HoverCardTrigger>
                <div
                  {...target}
                  role="button"
                  tabIndex={0}
                  data-session={row.id}
                  aria-current={row.id === current ? "true" : undefined}
                  aria-pressed={isPicked}
                  draggable
                  // The context menu's trigger opens on a plain click and the hover card's at once: a click here opens the
                  // session, so neither sees it.
                  onClick={(event) => {
                    event.preventDefault();
                    event.stopPropagation();
                    click(row.id, event);
                  }}
                  onKeyDown={(event) => {
                    if (event.key !== "Enter" && event.key !== " ") return;
                    event.preventDefault();
                    event.stopPropagation();
                    click(row.id, event);
                  }}
                  onDragStart={(event) => event.dataTransfer.setData("application/x-ade-session", row.id)}
                  onDragOver={(event) => {
                    if (dropSection === undefined || !event.dataTransfer.types.includes("application/x-ade-session"))
                      return;
                    event.preventDefault();
                    setOver(true);
                  }}
                  onDragLeave={() => setOver(false)}
                  onDrop={(event) => {
                    setOver(false);
                    const dragged = event.dataTransfer.getData("application/x-ade-session");
                    if (!dragged || dropSection === undefined) return;
                    event.preventDefault();
                    void dropSession(dragged, row.id, dropSection, !!view.by_project).then(refresh);
                  }}
                  className={cn(
                    "flex cursor-default flex-col gap-0.5 rounded-lg border border-transparent p-2 select-none",
                    active
                      ? "bg-foreground/7 dark:bg-foreground/8"
                      : "hover:bg-foreground/4.5 dark:hover:bg-foreground/5",
                    over && "border-accent",
                  )}
                >
                  <div className="flex items-center gap-1.5 text-xs text-secondary">
                    <Monogram letter={row.monogram} />
                    <span className="min-w-0 flex-1 truncate">{row.project_label}</span>
                    <span className="flex-none">{row.ago}</span>
                  </div>
                  <div
                    className={cn(
                      "flex min-w-0 items-center gap-1.5 text-sm",
                      active ? "text-foreground" : "text-foreground/85",
                      row.status === "done" && "font-medium",
                    )}
                  >
                    {row.coordinator && (
                      <span className="flex size-4 flex-none items-center justify-center rounded-full bg-accent text-[9px] text-accent-foreground">
                        {row.title.charAt(0).toUpperCase()}
                      </span>
                    )}
                    <span className="min-w-0 flex-1 truncate">{row.title}</span>
                  </div>
                  <div className="flex items-center gap-1.5 text-xs text-secondary">
                    <Glyph status={row.status} />
                    <span className="min-w-0 flex-1 truncate">{row.state}</span>
                    <span className="flex-none">{row.agent}</span>
                  </div>
                </div>
              </HoverCardTrigger>
              <HoverCardContent side="right" align="start">
                <SessionCard row={row} />
              </HoverCardContent>
            </HoverCardRoot>
          )}
        </ContextTarget>
        <ContextMenuPanel />
      </ContextMenuRoot>
      {row.children > 0 && (
        <button
          onClick={() => toggle(row.coordinator ? "crew_shown" : "folded", row.id)}
          className="ml-3 px-2 text-xs text-secondary hover:text-foreground"
        >
          {row.coordinator
            ? view.crew_shown?.includes(row.id)
              ? "Show only the crew that needs you"
              : `Show the crew (${row.children})`
            : view.folded?.includes(row.id)
              ? `Show ${row.children} more`
              : "Fold"}
        </button>
      )}
    </li>
  );
}

/** Title, project and branch, and the pull request open from the branch with its checks. */
function SessionCard({ row }: { row: Row }) {
  const card = useQuery({ queryKey: ["card", row.cwd], queryFn: () => sessionCard(row.cwd), staleTime: 30_000 });
  const place = [row.project_label, card.data?.branch].filter(Boolean).join(" / ");
  return (
    <div data-card={row.id} className="flex w-72 flex-col gap-1 text-sm">
      <p className="font-medium">{row.title}</p>
      <p className="text-xs text-secondary">{place}</p>
      {card.data?.pr != null && (
        <p className="text-xs text-secondary">
          #{card.data.pr}: {card.data.checks}
        </p>
      )}
    </div>
  );
}

function SelectionBar({
  picked,
  rows,
  file,
  clear,
  markUnread,
}: {
  picked: string[];
  rows: Row[];
  file: GroupProps["file"];
  clear: () => void;
  markUnread: (unread: boolean) => Promise<void>;
}) {
  const archived = picked.every((id) => rows.find((row) => row.id === id)?.archived);
  const label = archived ? "Unarchive" : "Archive";
  return (
    <div
      role="toolbar"
      aria-label="Selected sessions"
      className="mx-2 mb-1 flex items-center gap-1 rounded-md bg-surface-muted px-2 py-1 text-xs"
    >
      <span className="flex-1">{picked.length} selected</span>
      <button data-testid="archive-selected" onClick={() => void file(picked, null, !archived, label)}>
        {label}
      </button>
      <IconButton label="Mark read" icon="eye" onClick={() => void markUnread(false)} />
      <IconButton label="Clear selection" icon="close" onClick={clear} />
    </div>
  );
}

function Chips({ view, rows, setView }: { view: View; rows: Row[]; setView: (view: View) => void }) {
  const unique = (values: string[]) => [...new Set(values)].sort();
  const chip = (field: "status" | "agent" | "project", name: string, choices: [string, string][]) => (
    <select
      aria-label={name}
      value={view[field] ?? ""}
      onChange={(event) => setView({ ...view, [field]: event.target.value || null })}
      className={cn("h-6 rounded-full bg-surface-muted px-2 text-xs", view[field] && "text-accent")}
    >
      <option value="">{name}</option>
      {choices.map(([value, label]) => (
        <option key={value} value={value}>
          {label}
        </option>
      ))}
    </select>
  );
  return (
    <div className="flex flex-none flex-wrap gap-1 px-2 pb-1">
      {chip(
        "status",
        "Status",
        STATUS_CHIPS.map((label) => [label, label]),
      )}
      {chip(
        "agent",
        "Agent",
        unique(rows.map((row) => row.agent)).map((agent) => [agent, agent]),
      )}
      {chip(
        "project",
        "Project",
        unique(rows.map((row) => row.project)).map((project) => [
          project,
          rows.find((row) => row.project === project)!.project_label,
        ]),
      )}
    </div>
  );
}

function UndoToast({ message, undo, dismiss }: { message: string; undo: () => void; dismiss: () => void }) {
  useEffect(() => {
    const timer = setTimeout(dismiss, UNDO_MS);
    return () => clearTimeout(timer);
  }, [dismiss]);
  return (
    <div
      role="status"
      className="fixed bottom-4 left-4 z-50 flex items-center gap-3 rounded-xl border border-border bg-surface px-3 py-2 text-sm shadow-lg"
    >
      <span>{message}</span>
      <button onClick={undo} className="font-medium text-accent">
        Undo
      </button>
    </div>
  );
}

/** A spinner while working, amber needs you, green done and unread, red failed, gray otherwise. */
function Glyph({ status }: { status: Status }) {
  const label = STATUS_LABELS[status];
  const dot = (color: string) => <span className={cn("size-2 rounded-full", color)} />;
  const ring = (color: string) => <span className={cn("size-2 rounded-full border", color)} />;
  const glyph = {
    working: <Spinner />,
    starting: ring("border-foreground"),
    needs_you: dot("bg-warning"),
    done: dot("bg-success"),
    failed: dot("bg-danger"),
    waiting: <Icon name="bell" className="size-3.5" />,
    idle: ring("border-secondary"),
    asleep: <Icon name="moon" className="size-3.5" />,
  }[status];
  return (
    <span
      role="img"
      aria-label={label}
      data-status={status}
      className="flex size-4 flex-none items-center justify-center"
    >
      {glyph}
    </span>
  );
}

export const STATUS_LABELS: Record<Status, string> = {
  needs_you: "Needs you",
  failed: "Failed",
  done: "Done",
  working: "Working",
  waiting: "Waiting",
  starting: "Starting",
  idle: "Idle",
  asleep: "Asleep",
};

/** Mechanic 9: every spinner turns on the compositor's clock, and one off screen stops. */
function Spinner() {
  const ref = useRef<HTMLSpanElement>(null);
  useEffect(() => {
    const spinner = ref.current!;
    offscreen.observe(spinner);
    return () => offscreen.unobserve(spinner);
  }, []);
  return (
    <span
      ref={ref}
      className="size-3 animate-spin rounded-full border-[1.5px] border-secondary/40 border-t-foreground [&[data-offscreen]]:[animation-play-state:paused]"
    />
  );
}

const offscreen = new IntersectionObserver((entries) => {
  for (const entry of entries) entry.target.toggleAttribute("data-offscreen", !entry.isIntersecting);
});

function Monogram({ letter }: { letter: string | null }) {
  return (
    <span className="flex size-4 flex-none items-center justify-center rounded-sm bg-surface-muted text-[9px] text-foreground">
      {letter ?? <Icon name="file-text" className="size-3" />}
    </span>
  );
}

function isFolded(view: View, title: string) {
  return view.folded?.includes(title) ?? false;
}

function hasFilter(view: View) {
  return !!(view.status || view.agent || view.project);
}
