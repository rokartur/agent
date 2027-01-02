// The card's branch row: T3 Code's BranchToolbarBranchSelector and BranchPicker (apps/web/src/components at 146d4b69).
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { Popover, PopoverContent, PopoverTrigger } from "@rokartur/ui/popover";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { cn } from "cn";
import { useId, useRef, useState, type KeyboardEvent } from "react";
import { notify } from "./add-project-toasts";
import { BranchMenu } from "./branch-menu";
import { errorText } from "./desktop-ipc";
import { forgeGit, forgeGitStatus, type ForgeGitAction } from "./forge-ipc";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import type { SessionInfo } from "./ipc";
import { branchRows, newBranch, type BranchRow } from "./thread-details-branch-rows";
import { ROW } from "./thread-details-section";
import { useDetailsSource } from "./thread-details-source";
import { worktreeOptions } from "./worktrees-ipc";

export function DetailsBranch({ session, branch }: { session: SessionInfo; branch: string }) {
  const t = useTranslation();
  const client = useQueryClient();
  const working = useDetailsSource(session.id)?.working;
  const [open, setOpen] = useState(false);
  const change = useMutation({
    mutationFn: (action: ForgeGitAction) => forgeGit({ session: session.id }, action),
    onSuccess: () =>
      Promise.all(
        [
          ["sessions"],
          ["worktree-options", session.project],
          ...["forge-git", "forge", "review-checkouts", "review-snapshot"].map((key) => [key, session.id]),
        ].map((queryKey) => client.invalidateQueries({ queryKey })),
      ),
    onError: (failure, action) =>
      notify({
        type: "error",
        title: t(action.type === "create_branch" ? "Failed to create and switch ref." : "Failed to switch ref."),
        description: errorText(failure),
      }),
  });
  const run = (action: ForgeGitAction) => {
    setOpen(false);
    if (working)
      return notify({ type: "warning", title: t("Wait for the current turn to finish before changing branches.") });
    change.mutate(action);
  };
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <BranchMenu branch={branch}>
        <PopoverTrigger
          type="button"
          disabled={change.isPending}
          aria-label={t("Branch: {branch}", { branch })}
          title={branch}
          className={cn(ROW, "data-popup-open:bg-selected")}
        >
          <Icon name="git-branch" className="text-muted" />
          <span className="min-w-0 flex-1 truncate">{branch}</span>
          <Icon name="chevron-down" className="-me-0.5 text-muted" />
        </PopoverTrigger>
      </BranchMenu>
      <PopoverContent
        aria-label={t("Branch")}
        className="w-(--anchor-width) max-w-(--available-width) overflow-hidden p-0"
        // The card closes on Escape too, and it hears the key first.
        onKeyDown={(event) => {
          if (event.key !== "Escape") return;
          event.preventDefault();
          event.stopPropagation();
          setOpen(false);
        }}
      >
        <BranchList
          session={session}
          branch={branch}
          onPick={(row) =>
            row.badge === "current" ? setOpen(false) : run({ type: "switch_branch", name: row.target })
          }
          onCreate={(name) => run({ type: "create_branch", name })}
        />
      </PopoverContent>
    </Popover>
  );
}

function BranchList({
  session,
  branch,
  onPick,
  onCreate,
}: {
  session: SessionInfo;
  branch: string;
  onPick: (row: BranchRow) => void;
  onCreate: (name: string) => void;
}) {
  const t = useTranslation();
  const id = useId();
  const list = useRef<HTMLDivElement>(null);
  const [query, setQuery] = useState("");
  const [at, setAt] = useState(0);
  const options = useQuery({
    queryKey: ["worktree-options", session.project],
    queryFn: () => worktreeOptions(session.project),
  });
  const git = useQuery({
    queryKey: ["forge-git", session.id],
    queryFn: () => forgeGitStatus({ session: session.id }),
  });
  const refs = options.data?.refs ?? [];
  const thread = { branch, cwd: session.cwd };
  const rows = branchRows(refs, options.data?.existing ?? [], thread, git.data?.default_branch, query);
  const fresh = options.data && newBranch(refs, query);
  const count = rows.length + Number(!!fresh);
  const pick = (index: number) => {
    const row = rows[index];
    if (row && !row.disabled) onPick(row);
    if (!row && fresh) onCreate(fresh);
  };
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.nativeEvent.isComposing) return;
    const step = { ArrowDown: 1, ArrowUp: -1 }[event.key];
    if (step && count) {
      const next = (at + step + count) % count;
      setAt(next);
      list.current?.children[next]?.scrollIntoView({ block: "nearest" });
    } else if (event.key === "Enter") pick(at);
    else return;
    event.preventDefault();
  };
  const option = (index: number, disabled: boolean) => ({
    id: `${id}-${index}`,
    role: "option",
    tabIndex: -1,
    "aria-disabled": disabled || undefined,
    onMouseMove: () => setAt(index),
    onClick: () => pick(index),
    onKeyDown,
    className: cn(
      "flex min-h-7 items-center gap-2 rounded-sm px-2 text-sm aria-disabled:opacity-60",
      index === at && "bg-foreground/9",
    ),
  });
  const empty = options.isLoading
    ? t("Loading refs...")
    : options.error
      ? errorText(options.error)
      : t("No refs found.");
  return (
    <>
      <label className="mx-3 mt-2.5 flex h-8 items-center gap-1.5 border-b border-border/70 focus-within:border-ring">
        <Icon name="search" className="text-muted" />
        <input
          role="combobox"
          aria-expanded
          aria-controls={id}
          aria-activedescendant={count ? `${id}-${at}` : undefined}
          aria-label={t("Search refs...")}
          placeholder={t("Search refs...")}
          autoComplete="off"
          autoCorrect="off"
          spellCheck={false}
          // oxlint-disable-next-line jsx-a11y/no-autofocus -- the popup opens to search, as T3's combobox does.
          autoFocus
          value={query}
          onChange={(event) => {
            setQuery(event.target.value);
            setAt(0);
          }}
          onKeyDown={onKeyDown}
          className="min-w-0 flex-1 bg-transparent text-sm placeholder:text-muted focus-visible:[--focus-outline-width:0px]"
        />
      </label>
      <div
        ref={list}
        id={id}
        role="listbox"
        aria-label={t("Branch")}
        className={cn("max-h-56 overflow-y-auto overscroll-y-contain px-1 py-2", count === 0 && "hidden")}
      >
        {rows.map((row, index) => (
          <div key={row.name} {...option(index, row.disabled)} aria-selected={row.badge === "current"}>
            <span className="min-w-0 flex-1 truncate" title={row.name}>
              {row.name}
            </span>
            {row.badge && <span className="shrink-0 text-[10px] text-muted">{t(row.badge)}</span>}
          </div>
        ))}
        {fresh && (
          <div {...option(rows.length, false)} aria-selected={false}>
            <span className="truncate">{t('Create new ref "{name}"', { name: fresh })}</span>
          </div>
        )}
      </div>
      {count === 0 && <p className="px-3 py-3 text-center text-sm text-muted">{empty}</p>}
    </>
  );
}
