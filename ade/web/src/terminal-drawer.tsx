// The bottom terminal's toolbar and list, after T3 Code's ThreadTerminalDrawer (MIT, public/licenses/t3-code-MIT.txt).
import { cn } from "cn";
import { Button } from "@rokartur/ui/button";
import { ContextMenuPanel, ContextMenuRoot, type ContextMenuItem } from "@rokartur/ui/context-menu";
import type { PointerEvent, ReactNode } from "react";
import type { IconName } from "../icons";
import { ContextTarget } from "./context-target";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import type { CommandId } from "./keys";
import { tabKey } from "./layout";
import { MOST_PANES, type TerminalRow, type TerminalSet, type TerminalTab } from "./terminal-groups";
import { useTerminalDirectory, useTerminalLabel, useTerminalWorking } from "./terminal-view";
import { Tip } from "./tooltip";

export type TerminalActions = {
  split: (side: "right" | "bottom") => void;
  create: () => void;
  close: () => void;
  /** Only the drawer hides; a terminal in the right panel closes with its tab. */
  hide?: () => void;
  /** No more panes fit. */
  full: boolean;
};

type Entry = { label: string; icon: IconName; command?: CommandId; onClick: () => void; disabled?: boolean };

function useEntries({ split, create, close, hide, full }: TerminalActions): Entry[] {
  const t = useTranslation();
  const max = MOST_PANES;
  const entries: Entry[] = [
    {
      label: full ? t("Split Terminal Horizontally (max {max} per group)", { max }) : t("Split Terminal Horizontally"),
      icon: "square-split-horizontal",
      command: full ? undefined : "terminal::Split",
      onClick: () => split("right"),
      disabled: full,
    },
    {
      label: full ? t("Split Terminal Vertically (max {max} per group)", { max }) : t("Split Terminal Vertically"),
      icon: "square-split-vertical",
      command: full ? undefined : "terminal::SplitVertical",
      onClick: () => split("bottom"),
      disabled: full,
    },
    { label: t("New Terminal"), icon: "plus", command: "terminal::NewTerminal", onClick: create },
    { label: t("Close Terminal"), icon: "delete", onClick: close },
  ];
  if (hide) entries.push(hideEntry(t("Hide Terminal"), hide));
  return entries;
}

const hideEntry = (label: string, hide: () => void): Entry => ({
  label,
  icon: "close",
  command: "terminal::ToggleTerminal",
  onClick: hide,
});

function EntryButtons({ entries, className }: { entries: Entry[]; className: string }) {
  return entries.map(({ label, icon, command, onClick, disabled }) => (
    <Tip key={icon} label={label} command={command} side="bottom">
      <button
        type="button"
        aria-label={label}
        aria-disabled={disabled}
        className={cn(
          "inline-flex items-center border-border/80 text-foreground/90 transition-colors not-first:border-s",
          disabled ? "cursor-not-allowed opacity-64" : "hover:bg-hover",
          className,
        )}
        onClick={disabled ? undefined : onClick}
      >
        <Icon name={icon} className="size-3.25" />
      </button>
    </Tip>
  ));
}

function Floating({ entries }: { entries: Entry[] }) {
  return (
    <div className="pointer-events-none absolute top-2 right-2 z-20">
      <div className="pointer-events-auto inline-flex items-center overflow-hidden rounded-md border border-border/80 bg-background shadow-resting">
        <EntryButtons entries={entries} className="p-1" />
      </div>
    </div>
  );
}

/** What T3 Code has no place for: where the terminal is, a window of its own, its id. */
type RowExtras = { branch?: string; popOut?: () => void; copyId: () => void };

function useMenuItems({ branch, popOut, copyId }: RowExtras, close: () => void): ContextMenuItem[] {
  const t = useTranslation();
  const items: ContextMenuItem[] = [{ id: "close", label: t("Close"), onSelect: close }];
  if (popOut) items.push({ id: "pop-out", label: t("Pop out"), onSelect: popOut });
  items.push({ id: "copy-terminal-id", label: t("Copy terminal ID"), onSelect: copyId });
  if (branch) items.push({ id: "branch", label: branch, icon: <Icon name="git-branch" />, disabled: true });
  return items;
}

/** Over the top right corner of a terminal that has no list beside it. */
export function TerminalToolbar({ actions, extras }: { actions: TerminalActions; extras: RowExtras }) {
  const t = useTranslation();
  const entries = useEntries(actions);
  return (
    <ContextMenuRoot label={t("Terminal")} items={useMenuItems(extras, actions.close)}>
      <ContextTarget>
        {(target) => (
          <div {...target}>
            <Floating entries={entries} />
          </div>
        )}
      </ContextTarget>
      <ContextMenuPanel />
    </ContextMenuRoot>
  );
}

const SETS = {
  row: ["Side by side", "square-split-horizontal"],
  column: ["Stacked", "square-split-vertical"],
  alone: ["Single", "square"],
} as const;

type ListProps = {
  sets: TerminalSet[];
  active: TerminalTab;
  show: (row: TerminalRow) => void;
  close: (tab: TerminalTab) => void;
  drag: (key: string, event: PointerEvent) => void;
  extras: (tab: TerminalTab) => RowExtras;
};

function TerminalList({ sets, active, show, close, drag, extras }: ListProps) {
  const t = useTranslation();
  const headed = sets.length > 1 || sets.some((set) => set.rows.length > 1);
  return (
    <div className="min-h-0 flex-1 overflow-y-auto p-1">
      {sets.map(({ axis, rows }) => {
        const [name, icon] = SETS[axis ?? "alone"];
        const current = rows.find((row) => row.tab === active);
        return (
          <div key={tabKey(rows[0]!.tab)} className="pb-0.5">
            {headed && (
              <button
                type="button"
                className={cn(
                  "flex h-5.5 w-full items-center gap-1 rounded-[4px] px-1.5 text-[11px]",
                  current ? "bg-selected text-foreground" : "text-muted hover:bg-hover hover:text-foreground",
                )}
                onClick={() => show(current ?? rows[0]!)}
              >
                <Icon name={icon} className="size-3 shrink-0" />
                <span className="min-w-0 flex-1 truncate text-start">{t(name)}</span>
                <span className="text-[10px] text-muted/70 tabular-nums">{rows.length}</span>
              </button>
            )}
            <div className="flex flex-col gap-0.5">
              {rows.map((row) => (
                <Row
                  key={tabKey(row.tab)}
                  tab={row.tab}
                  active={row.tab === active}
                  show={() => show(row)}
                  close={() => close(row.tab)}
                  drag={(event) => drag(tabKey(row.tab), event)}
                  extras={extras(row.tab)}
                />
              ))}
            </div>
          </div>
        );
      })}
    </div>
  );
}

function Row({
  tab,
  active,
  show,
  close,
  drag,
  extras,
}: {
  tab: TerminalTab;
  active: boolean;
  show: () => void;
  close: () => void;
  drag: (event: PointerEvent) => void;
  extras: RowExtras;
}) {
  const t = useTranslation();
  const label = useTerminalLabel(tab.terminal);
  const directory = useTerminalDirectory(tab.terminal);
  const working = useTerminalWorking(tab.terminal);
  const closeLabel = t("Close {terminal}", { terminal: label });
  return (
    <ContextMenuRoot label={label} items={useMenuItems(extras, close)}>
      <ContextTarget>
        {(target) => (
          <div
            {...target}
            tabIndex={-1}
            data-tab={tabKey(tab)}
            onPointerDown={(event) => event.button === 0 && drag(event)}
            onAuxClick={(event) => event.button === 1 && close()}
            className={cn(
              "flex h-6 w-full items-center gap-0.5 rounded-md ps-1.5 text-xs outline-none select-none",
              active
                ? "bg-selected text-foreground forced-colors:outline-2 forced-colors:-outline-offset-2"
                : "text-muted hover:bg-hover hover:text-foreground",
            )}
          >
            <button
              type="button"
              className="panel-tab-mark"
              aria-label={closeLabel}
              title={closeLabel}
              onPointerDown={(event) => event.stopPropagation()}
              onClick={close}
            >
              <span className="inline-flex">
                <Icon name="square-terminal" className="size-3" />
                {working && <span role="img" aria-label={t("Agent working")} className="panel-tab-dot" />}
              </span>
              <Icon name="close" className="panel-tab-close size-3" />
            </button>
            <button
              type="button"
              aria-pressed={active}
              title={directory ?? undefined}
              className="flex min-w-0 flex-1 items-center self-stretch pe-2 text-start"
              onClick={show}
            >
              <span className="truncate">{label}</span>
            </button>
          </div>
        )}
      </ContextTarget>
      <ContextMenuPanel />
    </ContextMenuRoot>
  );
}

/** The bottom dock while it holds terminals alone: no tabs, and a list once there are two. */
export function TerminalDrawer({
  panes,
  actions,
  hide,
  create,
  ...list
}: Omit<ListProps, "active"> & {
  active?: TerminalTab;
  panes: ReactNode;
  actions?: TerminalActions;
  hide: () => void;
  create: () => void;
}) {
  const t = useTranslation();
  const { active } = list;
  if (!active || !actions)
    return (
      <div className="relative flex min-w-0 flex-1 flex-col items-center justify-center gap-3 bg-background px-4 py-6 text-center text-sm text-muted">
        <Floating entries={[hideEntry(t("Hide Terminal"), hide)]} />
        <p>{t("No terminal sessions for this thread yet.")}</p>
        <Button variant="secondary" size="sm" className="min-h-6 px-2 text-xs" onClick={create}>
          {t("New Terminal")}
        </Button>
      </div>
    );
  const several = list.sets.length > 1 || list.sets[0]!.rows.length > 1;
  return (
    <div className={cn("flex min-h-0 min-w-0 flex-1 bg-background", several && "gap-1.5")}>
      <div className="flex min-h-0 min-w-0 flex-1">{panes}</div>
      {several && (
        <aside
          aria-label={t("Terminals")}
          className="flex w-36 flex-none flex-col border border-t-0 border-border/70 bg-foreground/1"
        >
          <ListHead actions={actions} />
          <TerminalList {...list} active={active} />
        </aside>
      )}
    </div>
  );
}

function ListHead({ actions }: { actions: TerminalActions }) {
  return (
    <div className="flex h-5.5 flex-none items-stretch justify-end border-b border-border/70">
      <EntryButtons entries={useEntries(actions)} className="px-1" />
    </div>
  );
}
