// The project's scripts as one row of the thread details card: the last one run, and the others behind the chevron.
// Ported from T3 Code (ProjectScriptsControl.tsx at 146d4b69). Copyright (c) 2026 T3 Tools Inc. MIT license in
// public/licenses/t3-code-MIT.txt.
import {
  DropdownMenuItem,
  DropdownMenuPanel,
  DropdownMenuRoot,
  DropdownMenuShortcut,
  DropdownMenuTrigger,
} from "@rokartur/ui/dropdown-menu";
import { cn } from "cn";
import { useState, type SyntheticEvent } from "react";
import type { IconName } from "../icons";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { titled } from "./key-title";
import { label, useKeyState } from "./keys";
import { never } from "./keys-rules";
import { ROW, SPLIT_CHEVRON, SPLIT_PRIMARY, SplitRow } from "./thread-details-section";
import { primaryAction, type Action } from "./worktrees";

const ICONS: Record<string, IconName> = {
  debug: "square-terminal",
  test: "circle-check",
  configure: "settings-2",
  lint: "search",
  build: "building-2",
};
const iconOf = (action: Action) => ICONS[action.icon] ?? "play";

const LAST = "ade:last-script:";
function readLast(project: string) {
  try {
    return localStorage.getItem(LAST + project);
  } catch {
    return null;
  }
}
function saveLast(project: string, id: string) {
  try {
    localStorage.setItem(LAST + project, id);
  } catch {
    // A blocked store keeps the choice while the card stays open.
  }
}

export function DetailsScripts({
  project,
  actions,
  run,
  edit,
}: {
  project: string;
  actions: Action[];
  run: (action: Action) => void;
  /** Opens the editor of one script, or of a new one. */
  edit: (id?: string) => void;
}) {
  const t = useTranslation();
  const { rules } = useKeyState();
  const [last, setLast] = useState(() => readLast(project));
  const [open, setOpen] = useState(false);
  const manual = actions.filter((action) => !action.run_on_settle && !action.run_on_worktree_create);
  const primary = manual.find((action) => action.id === last) ?? primaryAction(manual);
  const keyOf = (action: Action) =>
    rules.findLast((rule) => rule.command === `script.${action.id}.run` && !never(rule.when))?.stroke;
  const start = (action: Action) => {
    setLast(action.id);
    saveLast(project, action.id);
    run(action);
  };
  if (!primary)
    return (
      <button type="button" className={ROW} onClick={() => edit()}>
        <Icon name="plus" className="size-4 text-muted" />
        <span className="truncate">{t("Add project script")}</span>
      </button>
    );
  const name = t("Run {name}", { name: primary.name });
  return (
    <SplitRow
      label={t("Project scripts")}
      end={
        <DropdownMenuRoot open={open} onOpenChange={setOpen}>
          <DropdownMenuTrigger
            label={t("Script actions")}
            aria-label={t("Script actions")}
            title={t("Script actions")}
            className={SPLIT_CHEVRON}
          >
            <Icon name="chevron-down" className="size-4" />
          </DropdownMenuTrigger>
          <DropdownMenuPanel className="max-h-(--available-height) w-65.5 overflow-y-auto">
            {manual.map((action) => (
              <ScriptItem
                key={action.id}
                action={action}
                shortcut={keyOf(action)}
                run={() => start(action)}
                edit={() => {
                  setOpen(false);
                  edit(action.id);
                }}
              />
            ))}
            <DropdownMenuItem
              item={{
                label: t("Add project script"),
                icon: <Icon name="plus" className="size-4" />,
                onSelect: () => edit(),
              }}
            />
          </DropdownMenuPanel>
        </DropdownMenuRoot>
      }
    >
      <button
        type="button"
        className={SPLIT_PRIMARY}
        aria-label={name}
        title={titled(name, keyOf(primary))}
        onClick={() => start(primary)}
      >
        <Icon name={iconOf(primary)} className="size-4 shrink-0 text-muted" />
        <span className="truncate">{primary.name}</span>
      </button>
    </SplitRow>
  );
}

function ScriptItem({
  action,
  shortcut,
  run,
  edit,
}: {
  action: Action;
  shortcut?: Parameters<typeof label>[0];
  run: () => void;
  edit: () => void;
}) {
  const t = useTranslation();
  const name = t("Edit {name}", { name: action.name });
  // The menu row would run the script on the same press.
  const keep = (event: SyntheticEvent) => event.stopPropagation();
  return (
    <DropdownMenuItem item={{ label: action.name, onSelect: run }} className="group/script">
      <Icon name={iconOf(action)} className="size-4 shrink-0 text-secondary" />
      <span className="min-w-0 flex-1 truncate">{t("Run {name}", { name: action.name })}</span>
      <span className="relative ms-auto flex h-6 min-w-6 shrink-0 items-center justify-end">
        {shortcut && (
          <DropdownMenuShortcut className="group-hover/script:opacity-0">{label(shortcut)}</DropdownMenuShortcut>
        )}
        <button
          type="button"
          tabIndex={-1}
          aria-label={name}
          title={name}
          className={cn(
            "absolute end-0 grid size-6 place-items-center rounded-md opacity-0 hover:bg-foreground/10",
            "group-hover/script:opacity-100 group-data-highlighted/script:opacity-100",
          )}
          onPointerDown={keep}
          onPointerUp={keep}
          onClick={(event) => {
            keep(event);
            edit();
          }}
        >
          <Icon name="settings-2" className="size-3.5" />
        </button>
      </span>
    </DropdownMenuItem>
  );
}
