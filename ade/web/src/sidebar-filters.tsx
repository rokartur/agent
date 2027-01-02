// What narrows the list and what acts on a selection: T3 Code 0.1.18's project scope menu with its environment
// filter (`SidebarProjectScopeMenu.tsx`, `SidebarEnvironmentFilter.tsx`, MIT), ADE's status, agent and project chips,
// the bar over picked rows and the undo notice above the footer (`SidebarThreadUndoNotice.tsx`).
import { Popover, PopoverContent, PopoverTrigger } from "@rokartur/ui/popover";
import { cn } from "cn";
import { AnimatePresence, motion } from "motion/react";
import { useEffect, useMemo, useRef, useState, type KeyboardEvent, type MouseEvent } from "react";
import { ChoiceSelect } from "./choice-select";
import { Fold } from "./fold";
import { Icon, IconButton, ToolbarGlyph } from "./icon";
import { IconSwap } from "./icon-swap";
import { useTranslation, type Translate } from "./internationalization";
import type { Row, View } from "./ipc";
import { arriving, leaving } from "./motion";
import { activeSpace, LOCAL_ENVIRONMENT, saveSpace, STATUS_CHIPS, UNDO_MS, type Space } from "./sidebar-model";
import { ProjectMark } from "./sidebar-row";

export type ScopeProject = {
  path: string;
  label: string;
  icon: string | null;
  scratch: boolean;
  pinned: boolean;
  /** The machines its sessions run on. */
  environments: string[];
};

export type Environment = { id: string; label: string };

const ALL = "\u0000all";
const ADD = "\u0000add";

export function environmentLabel(environments: Environment[], hidden: string[], t: Translate) {
  const selected = environments.filter((environment) => !hidden.includes(environment.id));
  if (selected.length === environments.length) return t("All environments");
  if (selected.length === 0) return t("No environments");
  if (selected.length === 1) return selected[0]!.label;
  return t("{count} environments", { count: selected.length });
}

/** The trigger's name: "Project scope", or the scoped projects, then the environments while some are hidden. */
export function scopeLabel(
  projects: ScopeProject[],
  scope: string[],
  environments: Environment[],
  hidden: string[],
  t: Translate,
) {
  const scoped = projects.filter((project) => scope.includes(project.path));
  const name = t("Project scope");
  const label = scoped.length ? `${name}: ${scoped.map((project) => project.label).join(", ")}` : name;
  const filtered = environments.some((environment) => hidden.includes(environment.id));
  return filtered ? `${label} · ${environmentLabel(environments, hidden, t)}` : label;
}

/**
 * The header's project scope: All projects, one project, or several with Shift-click or Shift+Enter (BAR-04), each
 * with its pin and settings; Add project; the environment filter under the list once more than one machine shows
 * (BAR-05). It never re-renders the rows while it is open.
 */
export function ProjectScopeMenu({
  projects,
  scope,
  environments,
  hiddenEnvironments,
  onScope,
  onToggleScope,
  onPin,
  onSettings,
  onAddProject,
  onEnvironments,
  spaces,
  onSpaces,
}: {
  projects: ScopeProject[];
  scope: string[];
  environments: Environment[];
  hiddenEnvironments: string[];
  onScope: (scope: string[]) => void;
  onToggleScope: (project: string) => void;
  onPin: (project: string, pinned: boolean) => void;
  onSettings?: (project: string) => void;
  onAddProject: () => void;
  onEnvironments: (hidden: string[]) => void;
  spaces: Space[];
  onSpaces: (spaces: Space[]) => void;
}) {
  const t = useTranslation();
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [highlight, setHighlight] = useState(0);
  const list = useRef<HTMLDivElement>(null);
  /** The trigger has room for two marks. */
  const shownScope = projects.filter((project) => scope.includes(project.path)).slice(0, 2);
  const filtered = environments.some((environment) => hiddenEnvironments.includes(environment.id));
  const showEnvironments = environments.length > 1 || filtered;
  const needle = query.trim().normalize("NFC").toLowerCase();
  const keys = useMemo(() => {
    const matching = projects
      .filter((project) => !needle || project.label.normalize("NFC").toLowerCase().includes(needle))
      .map((project) => project.path);
    return needle ? matching : [ADD, ALL, ...matching];
  }, [projects, needle]);
  const byPath = new Map(projects.map((project) => [project.path, project]));
  const label = scopeLabel(projects, scope, environments, hiddenEnvironments, t);

  const choose = (key: string, toggle: boolean) => {
    if (key === ADD) {
      setOpen(false);
      onAddProject();
      return;
    }
    if (key === ALL) {
      onScope([]);
      setOpen(false);
      return;
    }
    if (toggle) {
      onToggleScope(key);
      return;
    }
    onScope([key]);
    setOpen(false);
  };
  const onKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.nativeEvent.isComposing) return;
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      const next = Math.max(0, Math.min(keys.length - 1, highlight + (event.key === "ArrowDown" ? 1 : -1)));
      setHighlight(next);
      list.current?.querySelector(`[data-index="${next}"]`)?.scrollIntoView({ block: "nearest" });
    } else if (event.key === "Enter") {
      const key = keys[highlight];
      if (!key) return;
      event.preventDefault();
      choose(key, event.shiftKey && key !== ADD && key !== ALL);
    } else if (event.key === "ContextMenu" || (event.shiftKey && event.key === "F10")) {
      const key = keys[highlight];
      if (key && byPath.has(key) && onSettings) {
        event.preventDefault();
        setOpen(false);
        onSettings(key);
      }
    }
  };

  return (
    <Popover
      open={open}
      onOpenChange={(next) => {
        setOpen(next);
        if (next) {
          setQuery("");
          setHighlight(scope.length ? Math.max(0, [ADD, ALL, ...projects.map((p) => p.path)].indexOf(scope[0]!)) : 1);
        }
      }}
    >
      <PopoverTrigger aria-label={label} title={label} className="window-tool sb-scope-trigger">
        <IconSwap at={shownScope.map((project) => project.path).join("\n")}>
          {shownScope.length > 1 ? (
            <span className="sb-scope-marks">
              {shownScope.map((project) => (
                <ProjectMark key={project.path} label={project.label} icon={project.icon} scratch={project.scratch} />
              ))}
            </span>
          ) : shownScope[0] ? (
            <ProjectMark label={shownScope[0].label} icon={shownScope[0].icon} scratch={shownScope[0].scratch} />
          ) : (
            <ToolbarGlyph name="list-filter" className="size-4" />
          )}
        </IconSwap>
        <ScopeDot shown={filtered} />
      </PopoverTrigger>
      <PopoverContent>
        <div className="sb-scope" aria-label={t("Projects")} role="dialog">
          <input
            className="sb-scope-search"
            aria-label={t("Search projects")}
            placeholder={t("Search projects...")}
            value={query}
            // oxlint-disable-next-line jsx-a11y/no-autofocus -- the popup opens to search, as T3's combobox does.
            autoFocus
            onChange={(event) => {
              setQuery(event.target.value);
              setHighlight(0);
            }}
            onKeyDown={onKeyDown}
          />
          {keys.length === 0 ? (
            <p className="sb-scope-empty">{t("No matching projects.")}</p>
          ) : (
            <div ref={list} role="listbox" aria-label={t("Projects")} aria-multiselectable className="sb-scope-list">
              {keys.map((key, index) => {
                const project = byPath.get(key);
                const selected = project ? scope.includes(key) : key === ALL && scope.length === 0;
                const pick = (event: MouseEvent) => {
                  event.preventDefault();
                  choose(key, event.shiftKey && !!project);
                };
                return (
                  <div
                    key={key}
                    role="option"
                    // Named by the project alone: the pin and settings buttons inside have names of their own.
                    aria-label={key === ADD ? t("Add project") : key === ALL ? t("All projects") : project!.label}
                    data-index={index}
                    aria-selected={key === ADD ? undefined : selected}
                    data-highlighted={index === highlight ? "true" : undefined}
                    className="sb-scope-item"
                    onMouseMove={() => setHighlight(index)}
                    onClick={pick}
                    onContextMenu={(event) => {
                      if (!project || !onSettings) return;
                      event.preventDefault();
                      setOpen(false);
                      onSettings(key);
                    }}
                  >
                    {key === ADD ? (
                      <>
                        <Icon name="folder-plus" className="size-4" />
                        <span className="sb-scope-name">{t("Add project")}</span>
                      </>
                    ) : key === ALL ? (
                      <>
                        <span className="sb-scope-icon" data-selected={selected ? "true" : undefined}>
                          <Icon name="folder" className="size-4" />
                        </span>
                        <span className="sb-scope-name">{t("All projects")}</span>
                      </>
                    ) : (
                      <>
                        <span className="sb-scope-icon" data-selected={selected ? "true" : undefined}>
                          <ProjectMark label={project!.label} icon={project!.icon} scratch={project!.scratch} />
                        </span>
                        <span className="sb-scope-name">{project!.label}</span>
                        <span className="sb-scope-actions">
                          <button
                            type="button"
                            tabIndex={-1}
                            aria-label={t(project!.pinned ? "Unpin project" : "Pin project")}
                            title={t(project!.pinned ? "Unpin project" : "Pin project")}
                            data-pinned={project!.pinned ? "true" : undefined}
                            className="sb-control"
                            onClick={(event) => {
                              event.stopPropagation();
                              onPin(key, !project!.pinned);
                            }}
                          >
                            <Icon name="pin" className="size-3.5" />
                          </button>
                          {onSettings && (
                            <button
                              type="button"
                              tabIndex={-1}
                              aria-label={t("Project settings for {project}", { project: project!.label })}
                              title={t("Project settings for {project}", { project: project!.label })}
                              className="sb-control"
                              onClick={(event) => {
                                event.stopPropagation();
                                setOpen(false);
                                onSettings(key);
                              }}
                            >
                              <Icon name="settings" className="size-3.5" />
                            </button>
                          )}
                        </span>
                      </>
                    )}
                  </div>
                );
              })}
            </div>
          )}
          {scope.length > 0 && <SpaceForm scope={scope} spaces={spaces} onChange={onSpaces} />}
          {showEnvironments && (
            <EnvironmentFilter environments={environments} hidden={hiddenEnvironments} onChange={onEnvironments} />
          )}
        </div>
      </PopoverContent>
    </Popover>
  );
}

/** The dot on a header button whose menu narrows the list. */
export function ScopeDot({ shown }: { shown: boolean }) {
  return (
    <AnimatePresence initial={false}>
      {shown && (
        <motion.span
          aria-hidden
          className="sb-scope-dot"
          initial={{ opacity: 0, scale: 0.6 }}
          animate={{ opacity: 1, scale: 1, transition: arriving }}
          exit={{ opacity: 0, scale: 0.6, transition: leaving }}
        />
      )}
    </AnimatePresence>
  );
}

/** Names the scope as a space, or deletes the space the scope already is. */
export function SpaceForm({
  scope,
  spaces,
  onChange,
}: {
  scope: string[];
  spaces: Space[];
  onChange: (spaces: Space[]) => void;
}) {
  const t = useTranslation();
  const [name, setName] = useState("");
  const active = activeSpace(spaces, scope);
  if (active)
    return (
      <div className="sb-space-form">
        <span className="sb-scope-name">{active.name}</span>
        <button
          type="button"
          className="sb-text-button press"
          onClick={() => onChange(spaces.filter((space) => space !== active))}
        >
          {t("Delete space")}
        </button>
      </div>
    );
  return (
    <form
      className="sb-space-form"
      onSubmit={(event) => {
        event.preventDefault();
        if (!name.trim()) return;
        onChange(saveSpace(spaces, name, scope));
        setName("");
      }}
    >
      <input
        className="sb-scope-search sb-scope-name field rounded-md border"
        aria-label={t("Space name")}
        placeholder={t("Save these projects as a space")}
        maxLength={40}
        value={name}
        onChange={(event) => setName(event.target.value)}
      />
      <button type="submit" className="sb-text-button press" disabled={!name.trim()}>
        {t("Save")}
      </button>
    </form>
  );
}

/** One click between saved sets of projects. */
export function SpaceBar({
  spaces,
  scope,
  onScope,
}: {
  spaces: Space[];
  scope: string[];
  onScope: (scope: string[]) => void;
}) {
  const t = useTranslation();
  if (!spaces.length) return null;
  const active = activeSpace(spaces, scope);
  return (
    <div role="group" aria-label={t("Spaces")} className="sb-chips">
      <button
        type="button"
        aria-pressed={!scope.length}
        className={cn("sb-chip press", !scope.length && "sb-chip-on")}
        onClick={() => onScope([])}
      >
        {t("All")}
      </button>
      {spaces.map((space) => (
        <button
          key={space.name}
          type="button"
          aria-pressed={space === active}
          title={space.name}
          className={cn("sb-chip sb-space press", space === active && "sb-chip-on")}
          onClick={() => onScope(space.projects)}
        >
          {space.name}
        </button>
      ))}
    </div>
  );
}

/** "All environments" and one check per machine; this machine is marked (BAR-05). */
export function EnvironmentFilter({
  environments,
  hidden,
  onChange,
}: {
  environments: Environment[];
  hidden: string[];
  onChange: (hidden: string[]) => void;
}) {
  const t = useTranslation();
  const selected = environments.filter((environment) => !hidden.includes(environment.id)).length;
  const all = selected === environments.length;
  const [expanded, setExpanded] = useState(!all);
  return (
    <div className="sb-environments">
      <button
        type="button"
        aria-expanded={expanded}
        className="sb-environments-toggle"
        onClick={() => setExpanded(!expanded)}
      >
        <Icon name="hard-drive" className="size-4" />
        <span className="sb-scope-name">{environmentLabel(environments, hidden, t)}</span>
        <Icon name="chevron-down" className="sb-environments-chevron size-3.5" />
      </button>
      <Fold open={expanded}>
        <div role="group" aria-label={t("Filter environments")} className="sb-environments-list">
          <label className="sb-environment-row">
            <input
              type="checkbox"
              checked={all}
              ref={(input) => {
                if (input) input.indeterminate = !all && selected > 0;
              }}
              onChange={(event) =>
                onChange(event.target.checked ? [] : [...new Set([...hidden, ...environments.map((each) => each.id)])])
              }
            />
            <span>{t("All environments")}</span>
          </label>
          {environments.map((environment) => (
            <label key={environment.id} className="sb-environment-row">
              <input
                type="checkbox"
                checked={!hidden.includes(environment.id)}
                onChange={(event) =>
                  onChange(
                    event.target.checked
                      ? hidden.filter((each) => each !== environment.id)
                      : [...new Set([...hidden, environment.id])],
                  )
                }
              />
              <Icon name="hard-drive" className="size-3.5" />
              <span className="sb-scope-name">{environment.label}</span>
              {environment.id === LOCAL_ENVIRONMENT && <span className="sb-environment-tag">{t("This machine")}</span>}
            </label>
          ))}
        </div>
      </Fold>
    </div>
  );
}

/** ADE's chips: status, agent and project, as core's sidebar filters them (BAR-06). */
export function Chips({ view, rows, setView }: { view: View; rows: Row[]; setView: (view: View) => void }) {
  const t = useTranslation();
  const unique = (values: string[]) => [...new Set(values)].sort();
  const chip = (field: "status" | "agent" | "project", name: string, choices: [string, string][]) => (
    <ChoiceSelect
      label={name}
      value={view[field] ?? ""}
      options={[{ value: "", label: name }, ...choices.map(([value, label]) => ({ value, label }))]}
      onChange={(value) => setView({ ...view, [field]: value || null })}
      className={cn("sb-chip", view[field] && "sb-chip-on")}
    />
  );
  return (
    <div className="sb-chips">
      {chip(
        "status",
        t("Status"),
        STATUS_CHIPS.map((label) => [label, t(label)]),
      )}
      {chip(
        "agent",
        t("Agent"),
        unique(rows.map((row) => row.agent)).map((agent) => [agent, agent]),
      )}
      {chip(
        "project",
        t("Project"),
        unique(rows.map((row) => row.project)).map((project) => [
          project,
          rows.find((row) => row.project === project)!.project_label,
        ]),
      )}
      {(view.status || view.agent || view.project) && (
        <button
          type="button"
          className="sb-text-button press"
          onClick={() => setView({ ...view, status: null, agent: null, project: null })}
        >
          {t("Clear filters")}
        </button>
      )}
    </div>
  );
}

/** The picked rows' bar: archive or unarchive, pin, settle, read, clear (BAR-51). */
export function SelectionBar({
  count,
  archived,
  pinned,
  settled,
  onArchive,
  onPin,
  onSettle,
  onSnooze,
  onMarkRead,
  onClear,
}: {
  count: number;
  archived: boolean;
  pinned: boolean;
  settled: boolean;
  onArchive: () => void;
  onPin: () => void;
  onSettle: () => void;
  onSnooze: () => void;
  onMarkRead: () => void;
  onClear: () => void;
}) {
  const t = useTranslation();
  return (
    <div role="toolbar" aria-label={t("Selected threads")} className="sb-selection">
      <span className="sb-grow">{t("{n} selected", { n: count })}</span>
      {!archived && (
        <>
          <IconButton label={t(pinned ? "Unpin selected" : "Pin selected")} icon="pin" onClick={onPin} />
          <IconButton label={t("Snooze selected")} icon="clock" onClick={onSnooze} />
          <IconButton label={t(settled ? "Un-settle selected" : "Settle selected")} icon="check" onClick={onSettle} />
        </>
      )}
      <button type="button" data-testid="archive-selected" className="sb-text-button press" onClick={onArchive}>
        {t(archived ? "Unarchive" : "Archive|button")}
      </button>
      <IconButton label={t("Mark read")} icon="eye" onClick={onMarkRead} />
      <IconButton label={t("Clear selection")} icon="close" onClick={onClear} />
    </div>
  );
}

/** Without `undo` it only tells. */
export type UndoEntry = {
  key: number;
  summary: string;
  message: string;
  /** The discarded draft that is deleted once the notice is gone. */
  draft?: string;
  undo?: () => Promise<void>;
};

/**
 * T3's undo notice, on a line above the footer: "Settled," or "Archived 3," beside Undo, for 5 s; screen readers hear
 * the whole sentence. A new action replaces the last one.
 */
export function UndoNotice({ entry, ...props }: Omit<NoticeProps, "entry"> & { entry: UndoEntry | null }) {
  return (
    <Fold open={!!entry} className="flex-none">
      {entry && <Notice key={entry.key} entry={entry} {...props} />}
    </Fold>
  );
}

type NoticeProps = {
  entry: UndoEntry;
  onDone: (key: number) => void;
  /** The key that undoes it too, as the button's tooltip. */
  shortcut?: string | null;
};

function Notice({ entry, onDone, shortcut }: NoticeProps) {
  const t = useTranslation();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // The pointer or the focus on it holds the time.
  const [held, setHeld] = useState(false);
  const left = useRef(UNDO_MS);
  useEffect(() => {
    if (held) return;
    const from = performance.now();
    const timer = setTimeout(() => onDone(entry.key), left.current);
    return () => {
      clearTimeout(timer);
      left.current -= performance.now() - from;
    };
  }, [held, entry, onDone]);
  const { undo } = entry;
  return (
    <div
      role="status"
      aria-label={entry.message}
      className="sb-undo"
      data-held={held ? "true" : undefined}
      onPointerEnter={() => setHeld(true)}
      onPointerLeave={() => setHeld(false)}
      onFocus={() => setHeld(true)}
      onBlur={() => setHeld(false)}
    >
      <span aria-hidden className="sb-undo-left" style={{ animationDuration: `${UNDO_MS}ms` }} />
      <span className="sb-undo-text" title={entry.message}>
        {error ?? entry.summary}
      </span>
      {undo && (
        <button
          type="button"
          className="sb-undo-button press"
          title={shortcut ? `${t("Undo")} (${shortcut})` : undefined}
          disabled={busy}
          onClick={async () => {
            setBusy(true);
            try {
              await undo();
              onDone(entry.key);
            } catch (reason) {
              setError(`${t("Undo failed")}: ${String(reason)}`);
            } finally {
              setBusy(false);
            }
          }}
        >
          <Icon name="undo-2" className="size-3.5" />
          {t("Undo")}
        </button>
      )}
    </div>
  );
}
