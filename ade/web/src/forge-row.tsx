// One pull request or issue in a list, and the head of a group of them. After T3 Code's PullRequestListRow.tsx,
// PullRequestRow.tsx, IssueRow.tsx and PullRequestListGroups.tsx at 146d4b69. Copyright (c) 2026 T3 Tools Inc. MIT
// license in public/licenses/t3-code-MIT.txt.
import { Button } from "@rokartur/ui/button";
import { Popover, PopoverContent, PopoverTrigger } from "@rokartur/ui/popover";
import { cn } from "cn";
import { useState, type PointerEvent, type ReactNode } from "react";
import type { IconName } from "../icons";
import { DiffStat } from "./diff-stat";
import type { ForgeKind } from "./forge-ipc";
import { checksOf, conflictLabel, rowStatus, type Listed, type Quick } from "./forge-list-model";
import { moment, type Outcome } from "./forge-panel-model";
import { ago, Face, LabelChip, type Picture } from "./forge-panel-parts";
import { ChecksList, HEADINGS } from "./forge-summary";
import { Icon } from "./icon";
import { useLocale, useTranslation } from "./internationalization";
import { CheckIcon } from "./thread-links";
import { linkState } from "./thread-links-model";
import { formatCount } from "./usage-model";

const QUICK: Record<Quick, { label: string; named: string; icon: IconName }> = {
  close: { label: "Close", named: "Close #{number}", icon: "git-pull-request" },
  merge: { label: "Merge", named: "Merge #{number}", icon: "git-merge" },
  ready: { label: "Ready for review", named: "Mark #{number} as ready for review", icon: "eye" },
  reopen: { label: "Reopen", named: "Reopen #{number}", icon: "git-pull-request" },
};

/** What the row of a list shares, whatever its item is: the two lines, their ends, and how it is picked. */
export function ListRow({
  name,
  icon,
  tone,
  warning,
  number,
  title,
  isPrivate = false,
  end,
  meta,
  status,
  updated,
  selected,
  picked,
  open,
  press,
  over,
  actions,
}: {
  /** What the list knows the row by, for its context menu. */
  name: string;
  icon: IconName;
  tone: string;
  /** What stands in its way, on a badge over the corner of the icon. */
  warning?: string;
  number: string;
  title: string;
  isPrivate?: boolean;
  end?: ReactNode;
  meta: ReactNode;
  status?: ReactNode;
  updated: number;
  selected: boolean;
  picked?: boolean;
  open: (event: React.MouseEvent) => void;
  press?: (event: PointerEvent) => void;
  over?: () => void;
  actions?: ReactNode;
}) {
  const t = useTranslation();
  const time = updated > 0 && <span className="flex-none whitespace-nowrap tabular-nums">{ago(updated, t)}</span>;
  return (
    <div
      data-row={name}
      className={cn(
        "flex items-center rounded-md [contain-intrinsic-block-size:56.5px] [content-visibility:auto]",
        selected || picked
          ? "bg-surface-muted [overflow-anchor:none] forced-colors:outline-2 forced-colors:-outline-offset-2 forced-colors:outline-solid"
          : "hover:bg-surface-muted/60",
      )}
    >
      <button
        type="button"
        aria-current={selected ? "true" : undefined}
        aria-pressed={picked || undefined}
        onClick={open}
        onPointerDown={press}
        onPointerEnter={over}
        className="flex min-w-0 flex-1 items-center gap-2 rounded-md px-3 py-2.5 text-left focus-visible:ring-1 focus-visible:ring-ring focus-visible:outline-hidden focus-visible:ring-inset"
      >
        <span className={cn("relative mt-0.75 flex w-4 flex-none self-start", tone)}>
          <Icon name={icon} className="size-4" />
          {warning && (
            <span
              role="img"
              aria-label={warning}
              title={warning}
              className="absolute top-2 -right-1 flex rounded-full bg-background text-danger"
            >
              <Icon name="triangle-alert" className="size-3" />
            </span>
          )}
        </span>
        <span className="min-w-0 flex-1">
          <span className="flex min-w-0 items-center gap-1.5 @max-md/forge-list:flex-wrap @max-md/forge-list:gap-y-1">
            <span className="min-w-0 truncate text-sm @max-md/forge-list:line-clamp-2 @max-md/forge-list:w-full @max-md/forge-list:wrap-anywhere @max-md/forge-list:whitespace-normal">
              {title}
            </span>
            <span className="flex-none font-mono text-xs text-muted tabular-nums">{number}</span>
            {isPrivate && (
              <span role="img" aria-label={t("Private")} title={t("Private")} className="flex flex-none text-muted">
                <Icon name="lock" className="size-3" />
              </span>
            )}
            {end && <span className="ml-auto flex flex-none items-center gap-1.5 text-[11px] leading-4">{end}</span>}
          </span>
          <span className="@container/forge-row-meta flex min-w-0 items-center gap-1.5 overflow-hidden text-[11px] leading-4 text-muted">
            {meta}
            {status ? (
              <span className="ml-auto flex max-w-3/5 min-w-0 flex-none items-center gap-2 pl-2">
                {status}
                {time}
              </span>
            ) : (
              time && <span className="ml-auto flex-none">{time}</span>
            )}
          </span>
        </span>
      </button>
      {actions}
    </div>
  );
}

export function PullRow({
  row,
  actions,
  act,
  busy,
  ...rest
}: { row: Listed; actions: Quick[]; act: (action: Quick) => void; busy: boolean } & Pick<
  Parameters<typeof ListRow>[0],
  "selected" | "picked" | "open" | "press" | "over"
>) {
  const t = useTranslation();
  const { icon, tone } = linkState({ state: row.state, pull: row });
  const blocked = row.conflicting && row.state === "OPEN" && !row.draft;
  const place = row.stack.indexOf(row.number) + 1;
  return (
    <ListRow
      {...rest}
      name={row.key}
      icon={icon}
      tone={tone}
      warning={blocked ? t(conflictLabel(row), { base: row.base }) : undefined}
      number={`#${row.number}`}
      title={row.title}
      isPrivate={row.private}
      updated={moment(row.updated)}
      end={
        <>
          {row.stack.length > 1 && (
            <span
              title={t("Stacked pull requests: {numbers}", { numbers: row.stack.map((each) => `#${each}`).join(", ") })}
              className="flex items-center gap-1 text-xs text-muted tabular-nums"
            >
              <Icon name="layers" className="size-3" />
              {`${place}/${row.stack.length}`}
            </span>
          )}
          {row.additions + row.deletions > 0 && <DiffStat added={row.additions} removed={row.deletions} />}
        </>
      }
      meta={
        <>
          <Author {...authorOf(row)} />
          <span className="truncate">{row.repository}</span>
          <Labels names={row.labels} colors={row.label_colors} />
        </>
      }
      status={<Status row={row} />}
      actions={
        actions.length > 0 && (
          <div
            role="group"
            aria-label={t("Quick actions for #{number}", { number: row.number })}
            className="hidden flex-none items-center gap-1 pr-3 group-data-speed/forge-list:flex"
          >
            {actions.map((action) => (
              <Button
                key={action}
                variant="secondary"
                size="sm"
                disabled={busy}
                aria-label={t(QUICK[action].named, { number: row.number })}
                className={cn("h-6 min-h-6 gap-1.5 px-1.75 text-xs", action === "close" && "text-danger")}
                onClick={() => act(action)}
              >
                <Icon name={QUICK[action].icon} className="size-3" />
                {t(QUICK[action].label)}
              </Button>
            ))}
          </div>
        )
      }
    />
  );
}

/** What the row waits on; about its checks, it opens them over the list. */
function Status({ row }: { row: Listed }) {
  const t = useTranslation();
  const status = rowStatus(row);
  if (!status) return null;
  const words = <span className="truncate">{t(status.label, { base: row.base })}</span>;
  if (status.checks) return <RowChecks row={row}>{words}</RowChecks>;
  return (
    <span className="flex min-w-0 items-center gap-1">
      {status.icon && <Icon name={status.icon} className={cn("size-3 flex-none", status.tone)} />}
      {words}
    </span>
  );
}

const OUTCOMES: Partial<Record<string, Outcome>> = { passed: "Passed", failed: "Failed" };
const WORST = { failing: "Failed", pending: "Running", passing: "Passed", none: "Passed" } as const;

function RowChecks({ row, children }: { row: Listed; children: ReactNode }) {
  const t = useTranslation();
  const [side, setSide] = useState<"top" | "bottom">("bottom");
  const state = checksOf(row);
  const checks = row.check_list.map((check) => ({ ...check, outcome: OUTCOMES[check.outcome] ?? "Running" }));
  return (
    <Popover>
      <PopoverTrigger
        // The row is a button, and one button cannot hold another.
        render={<span role="button" tabIndex={0} />}
        className="flex min-w-0 cursor-pointer items-center gap-1 rounded-sm hover:text-foreground"
        onClick={(event) => {
          event.stopPropagation();
          const { top, bottom } = event.currentTarget.getBoundingClientRect();
          setSide(top > window.innerHeight - bottom ? "top" : "bottom");
        }}
        onKeyDown={(event) => {
          if (event.key !== "Enter" && event.key !== " ") return;
          event.preventDefault();
          event.currentTarget.click();
        }}
      >
        <CheckIcon state={state} className="size-3 flex-none animate-none" />
        {children}
        <span className="sr-only">{t("Checks: {summary}", { summary: t(HEADINGS[WORST[state]]) })}</span>
      </PopoverTrigger>
      <PopoverContent
        // The kit would leave the list, with its buttons, inside the row's own button.
        container={document.body}
        side={side}
        className="max-h-96 w-80 max-w-(--available-width) overflow-y-auto p-4"
        onClick={(event) => event.stopPropagation()}
      >
        <p className="mb-2 text-sm font-medium">{t(HEADINGS[WORST[state]])}</p>
        <ChecksList session="" checks={checks} />
      </PopoverContent>
    </Popover>
  );
}

export function IssueRow({
  row,
  many,
  ...rest
}: { row: Listed; /** The list spans more than one repository. */ many: boolean } & Pick<
  Parameters<typeof ListRow>[0],
  "selected" | "picked" | "open" | "press" | "over"
>) {
  const { formattingLocale } = useLocale();
  const closed = row.state === "CLOSED";
  return (
    <ListRow
      {...rest}
      name={row.key}
      icon={closed ? "circle-check" : "circle-dot"}
      tone={closed ? linkState({ state: "MERGED" }).tone : linkState({ state: "OPEN" }).tone}
      number={`#${row.number}`}
      title={row.title}
      updated={moment(row.updated)}
      end={
        <>
          <Faces
            logins={row.assignees}
            pictures={row.assignee_pictures.map((url): Picture => ({ scope: row.scope, url }))}
          />
          {row.comments > 0 && (
            <span className="flex items-center gap-0.5 tabular-nums">
              <Icon name="message-circle" className="size-3" />
              {formatCount(row.comments, formattingLocale)}
            </span>
          )}
        </>
      }
      meta={
        <>
          <Author {...authorOf(row)} />
          {many && <span className="truncate">{row.repository}</span>}
          <Labels names={row.labels} colors={row.label_colors} />
        </>
      }
    />
  );
}

/** Who wrote a row, as `Author` takes it. */
const authorOf = ({ author, author_name, picture, scope }: Listed) => ({
  login: author,
  name: author_name,
  picture: { scope, url: picture },
});

export function Faces({ logins, pictures = [] }: { logins: string[]; pictures?: Picture[] }) {
  const t = useTranslation();
  if (logins.length === 0) return null;
  const names = t("Assigned to {names}", { names: logins.join(", ") });
  return (
    <span role="img" aria-label={names} title={names} className="flex items-center -space-x-1">
      {logins.slice(0, 3).map((login, at) => (
        <Face key={login} login={login} size={16} picture={pictures[at]} className="ring-1 ring-background" />
      ))}
    </span>
  );
}

export function Author({ login, name = "", picture }: { login: string; name?: string; picture?: Picture }) {
  if (!login) return null;
  return (
    <span
      className="flex max-w-40 min-w-3.5 items-center gap-1"
      title={name && name !== login ? `${name} (@${login})` : login}
    >
      <Face login={login} size={14} picture={picture} />
      <span className="sr-only truncate @xs/forge-row-meta:not-sr-only @xs/forge-row-meta:truncate">{login}</span>
    </span>
  );
}

const SLOTS = [
  { chip: "inline-flex", rest: "@xl/forge-row-meta:hidden" },
  { chip: "hidden @xl/forge-row-meta:inline-flex", rest: "@3xl/forge-row-meta:hidden" },
  { chip: "hidden @3xl/forge-row-meta:inline-flex", rest: "" },
];
/** Up to three labels by the room there is, the last one with how many are left. */
export function Labels({ names, colors = [] }: { names: string[]; colors?: string[] }) {
  if (names.length === 0) return null;
  return (
    <span className="flex min-w-0 items-center gap-1" title={names.join(", ")}>
      {names.slice(0, SLOTS.length).map((name, at) => (
        <LabelChip
          key={name}
          name={name}
          color={colors[at]}
          className={cn("h-4 max-w-40 text-[10px] leading-4", SLOTS[at]!.chip)}
        >
          {names.length > at + 1 && <span className={cn("flex-none", SLOTS[at]!.rest)}>+{names.length - at - 1}</span>}
        </LabelChip>
      ))}
    </span>
  );
}

export function GroupHead({
  icon,
  label,
  note,
  count,
}: {
  icon: ReactNode;
  label: string;
  note?: string;
  count?: number;
}) {
  return (
    <div className="flex items-center gap-2 px-3 pb-1 text-xs font-medium text-muted/70">
      {icon}
      <h2 className="flex-none">{label}</h2>
      {note && <span className="min-w-0 truncate font-normal">{note}</span>}
      {count !== undefined && <span className="flex-none text-muted/50 tabular-nums">{count}</span>}
      <Line className="min-w-2 flex-1" />
    </div>
  );
}

export const Line = ({ className }: { className?: string }) => (
  <span aria-hidden className={cn("block h-px bg-border", className)} />
);

/** The state glyph of a kind, for the places that stand for the whole list. */
export const kindIcon = (kind: ForgeKind): IconName => (kind === "issues" ? "circle-dot" : "git-pull-request");
