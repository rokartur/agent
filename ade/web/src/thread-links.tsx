// The pull requests and issues linked to a session, as rows of the thread details card: the first of each, the rest
// behind "Show more", the checks, the watch and the one step that moves a pull request on. Ported from T3 Code
// (ThreadDetailsPrRow.tsx, ThreadDetailsPrRows.tsx and ThreadDetailsIssueRows.tsx at 146d4b69). Copyright (c) 2026 T3
// Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { Button } from "@rokartur/ui/button";
import { AlertDialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { Popover, PopoverContent, PopoverTrigger } from "@rokartur/ui/popover";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { cn } from "cn";
import { Fragment, useState, type MouseEvent, type ReactNode } from "react";
import { notify } from "./add-project-toasts";
import { useProbeInterval } from "./background-probe";
import { DiffStat } from "./diff-stat";
import { forgeAct, forgeLinks, forgeSettings, type ForgeKind, type ForgeLink } from "./forge-ipc";
import { forgeOpensInApp, isWeb } from "./forge-model";
import { useConfirmed } from "./forge-parts";
import { notStarted, toggleWatch, useForgeWatches } from "./forge-watch";
import { Icon } from "./icon";
import { msg, useTranslation } from "./internationalization";
import { openLink } from "./ipc";
import { Glyph, IconAction, META_LINE, MoreRow, PILL, PILL_DANGER, Tip, TITLE_ROW } from "./thread-details-section";
import {
  checksCount,
  checksState,
  checksText,
  fixPrompt,
  linkAction,
  linkState,
  resolvePrompt,
  type ChecksState,
} from "./thread-links-model";

const EXPANDED = "ade:thread-details:expanded:";
function readExpanded(id: string) {
  try {
    return localStorage.getItem(EXPANDED + id) === "1";
  } catch {
    return false;
  }
}
/** Whether a session's list is open, kept for the next time its card shows. */
function useExpanded(id: string) {
  const [open, setOpen] = useState(() => readExpanded(id));
  const toggle = () => {
    try {
      if (open) localStorage.removeItem(EXPANDED + id);
      else localStorage.setItem(EXPANDED + id, "1");
    } catch {
      // A blocked store keeps the choice while the card stays open.
    }
    setOpen(!open);
  };
  return [open, toggle] as const;
}

export type LinkOpener = (kind: ForgeKind, number: number) => void;

export function ThreadLinks({
  session,
  open,
  handOff,
}: {
  session: string;
  /** Shows the item in the app. */
  open?: LinkOpener;
  /** Puts a task for the agent in the composer. */
  handOff?: (text: string) => void;
}) {
  const t = useTranslation();
  const client = useQueryClient();
  const key = ["forge-links", session];
  const every = useProbeInterval(key, 120_000);
  const links = useQuery({ queryKey: key, queryFn: () => forgeLinks(session), refetchInterval: every });
  const settings = useQuery({ queryKey: ["forge-settings"], queryFn: forgeSettings });
  useForgeWatches();
  const [pullsOpen, togglePulls] = useExpanded(session + ":pullRequests");
  const [issuesOpen, toggleIssues] = useExpanded(session + ":issues");
  const pulls = links.data?.filter((link) => link.kind === "pr") ?? [];
  const issues = links.data?.filter((link) => link.kind !== "pr") ?? [];
  if (!pulls.length && !issues.length) return null;
  const show = (link: ForgeLink) => (event: MouseEvent) => {
    if (event.button > 1) return;
    event.preventDefault();
    const inApp = event.button === 0 && forgeOpensInApp(event, settings.data ?? { pr_links_open_in_app: true });
    if ((!inApp || !open) && isWeb(link.url)) void openLink(session, link.url);
    else open?.(link.kind === "pr" ? "pull_requests" : "issues", link.number);
  };
  const refresh = () => client.invalidateQueries({ queryKey: key });
  const pull = (link: ForgeLink) => (
    <PullRow key={link.number} session={session} link={link} open={show(link)} refresh={refresh} handOff={handOff} />
  );
  return (
    <>
      {pulls.length > 0 && (
        <div role="group" aria-label={t("Pull requests")}>
          {pull(pulls[0]!)}
          {pulls.length > 1 && <MoreRow hidden={pullsOpen ? 0 : pulls.length - 1} onClick={togglePulls} />}
          {pullsOpen && <div data-details-list>{pulls.slice(1).map(pull)}</div>}
        </div>
      )}
      {issues.length > 0 && (
        <div role="group" aria-label={t("Issues")}>
          <IssueRow link={issues[0]!} open={show(issues[0]!)} />
          {issuesOpen && (
            <div data-details-list>
              {issues.slice(1).map((link) => (
                <IssueRow key={link.number} link={link} open={show(link)} />
              ))}
            </div>
          )}
          {issues.length > 1 && <MoreRow hidden={issuesOpen ? 0 : issues.length - 1} onClick={toggleIssues} />}
        </div>
      )}
    </>
  );
}

const CHECK_TONE: Record<ChecksState, string> = {
  none: "",
  passing: "text-success",
  pending: "text-warning",
  failing: "text-danger",
};
export function CheckIcon({ state, className }: { state: ChecksState; className?: string }) {
  return (
    <Icon
      name={state === "failing" ? "circle-x" : state === "passing" ? "circle-check" : "loader-circle"}
      className={cn(
        "size-3.5",
        CHECK_TONE[state],
        state === "pending" && "animate-spin motion-reduce:animate-none",
        className,
      )}
    />
  );
}

const TITLE = "line-clamp-2 min-w-0 flex-1 text-left leading-4.5 wrap-anywhere whitespace-normal";
const LABELS = {
  resolve: [msg("Resolve"), msg("Resolve the conflicts in this thread")],
  ready: ["Ready", msg("Mark this pull request as ready for review")],
  fix: [msg("Fix"), msg("Fix the failing checks in this thread")],
  merge: ["Merge", "Merge this pull request"],
} as const;

function PullRow({
  session,
  link,
  open,
  refresh,
  handOff,
}: {
  session: string;
  link: ForgeLink;
  open: (event: MouseEvent) => void;
  refresh: () => Promise<unknown>;
  handOff?: (text: string) => void;
}) {
  const t = useTranslation();
  const client = useQueryClient();
  const state = useConfirmed();
  const { number, pull } = link;
  const look = linkState(link);
  const checks = pull && link.state === "OPEN" && !pull.conflicting && !pull.draft ? pull.checks : [];
  const possible = linkAction(link);
  const action = (possible === "fix" || possible === "resolve") && !handOff ? null : possible;
  const done = async () => {
    await Promise.all([refresh(), client.invalidateQueries({ queryKey: ["forge-item", session] })]);
  };
  const act = (kind: "ready" | "merge") =>
    void state.run(
      (token) =>
        forgeAct(
          session,
          "pull_requests",
          number,
          kind === "ready" ? { type: "ready" } : { type: "merge", method: pull!.method, auto: false, head: pull!.head },
          token,
        ),
      done,
    );
  const choose = () => {
    if (action === "merge" || action === "ready") act(action);
    else if (action) {
      handOff?.(action === "fix" ? fixPrompt(link) : resolvePrompt(link));
      notify({ type: "success", title: t("Added to the composer"), description: t("Read the task over, then send.") });
    }
  };
  const watch = async () => {
    const on = !link.watching;
    try {
      const why = notStarted(on, await toggleWatch(client, session, number, on));
      if (why) notify({ type: "warning", title: t("Could not watch #{number}", { number }), description: why });
    } catch (error) {
      notify({
        type: "error",
        title: t("Could not change the watch of #{number}", { number }),
        description: String(error),
      });
    }
    await Promise.all([refresh(), client.invalidateQueries({ queryKey: ["forge-watches"] })]);
  };
  const watchable = link.state === "OPEN" || link.watching;
  return (
    <div className="group/pull pb-1.5" data-pull={number}>
      <Tip label={<PullSummary link={link} />}>
        <button
          type="button"
          className={TITLE_ROW}
          aria-label={
            [t("Pull request #{number}", { number }), look.label && t(look.label).toLowerCase()]
              .filter(Boolean)
              .join(", ") +
            ": " +
            link.title
          }
          onClick={open}
          onAuxClick={open}
        >
          <Glyph name={look.icon} className={cn("mt-px", look.tone)} />
          <span className={TITLE}>{link.title || `#${number}`}</span>
        </button>
      </Tip>
      <div className={cn(META_LINE, "gap-0.5")}>
        <span className="me-1 shrink-0 tabular-nums">#{number}</span>
        {checks.length > 0 && <Checks session={session} checks={checks} />}
        {watchable && (
          <IconAction
            label={
              link.watching
                ? t(
                    "Watching: the agent wakes when checks finish, someone comments, or the branch conflicts. Click to stop.",
                  )
                : t("Watch: wake the agent when checks finish, someone comments, or the branch conflicts.")
            }
            aria-pressed={link.watching}
            className={cn(
              "group/watch text-muted",
              // The offer to watch waits for the pointer; a watch that runs always shows.
              !link.watching && "opacity-0 group-hover/pull:opacity-100 focus-visible:opacity-100",
            )}
            onClick={() => void watch()}
          >
            <Icon name="eye" className={cn("size-3.5", link.watching && "group-hover/watch:hidden")} />
            {link.watching && <Icon name="eye-off" className="hidden size-3.5 group-hover/watch:block" />}
          </IconAction>
        )}
        <span className="flex-1" />
        {action && (
          <Tip label={action === "merge" ? `${t(LABELS.merge[1])} (${pull!.method})` : t(LABELS[action][1])}>
            <button
              type="button"
              className={action === "fix" || action === "resolve" ? PILL_DANGER : PILL}
              disabled={state.busy}
              aria-label={`${t(LABELS[action][0])} #${number}`}
              onClick={choose}
            >
              {state.busy ? (action === "merge" ? t("Merging...") : t("Marking...")) : t(LABELS[action][0])}
            </button>
          </Tip>
        )}
      </div>
      {link.error && <p className="ps-9 pe-2.5 text-xs font-normal text-warning">{link.error}</p>}
      {state.error && (
        <p role="alert" className="ps-9 pe-2.5 text-xs font-normal text-danger">
          {state.error}
        </p>
      )}
      {state.ask && (
        <AlertDialog open onOpenChange={(shown) => !shown && !state.busy && state.cancel()}>
          <DialogPopup size="sm">
            <DialogHeader title={state.ask.title} description={state.ask.detail} />
            <DialogBody>
              <div className="flex items-center justify-end gap-2">
                <Button variant="ghost" size="sm" disabled={state.busy} onClick={state.cancel}>
                  {t("Cancel")}
                </Button>
                <Button size="sm" disabled={state.busy} onClick={() => void state.confirm()}>
                  {action === "merge" ? t("Merge") : t("Continue")}
                </Button>
              </div>
            </DialogBody>
          </DialogPopup>
        </AlertDialog>
      )}
    </div>
  );
}

function Checks({ session, checks }: { session: string; checks: NonNullable<ForgeLink["pull"]>["checks"] }) {
  const t = useTranslation();
  const state = checksState(checks);
  const label = checksCount(checks);
  return (
    <Popover>
      <PopoverTrigger
        aria-label={`${t("Open checks")}: ${checksText(checks)}`}
        className={cn(
          "press flex h-6 min-w-0 items-center gap-1 rounded-md px-1.5 text-xs font-normal hover:bg-hover aria-expanded:bg-selected",
          state === "failing" ? "text-danger" : "text-muted",
        )}
      >
        <CheckIcon state={state} />
        {label && <span className="truncate tabular-nums">{label}</span>}
      </PopoverTrigger>
      <PopoverContent align="start" className="flex w-72 max-w-[90vw] flex-col gap-2 p-2 text-sm">
        <p className="px-1 font-medium">{checksText(checks)}</p>
        <ul aria-label={t("Checks")} className="max-h-64 overflow-y-auto text-xs">
          {checks.map((check, index) => (
            <li key={index} className="flex min-h-6 items-center gap-2 px-1">
              <CheckIcon
                state={check.outcome === "failed" ? "failing" : check.outcome === "passed" ? "passing" : "pending"}
              />
              {isWeb(check.url) ? (
                <button
                  type="button"
                  className="min-w-0 truncate text-left hover:underline"
                  onClick={() => void openLink(session, check.url)}
                >
                  {check.name}
                </button>
              ) : (
                <span className="min-w-0 truncate">{check.name}</span>
              )}
            </li>
          ))}
        </ul>
      </PopoverContent>
    </Popover>
  );
}

const Line = ({ icon, children }: { icon: ReactNode; children: ReactNode }) => (
  <span className="flex min-w-0 items-center gap-2">
    {icon}
    <span className="min-w-0 truncate text-foreground/75">{children}</span>
  </span>
);

function PullSummary({ link }: { link: ForgeLink }) {
  const t = useTranslation();
  const { pull } = link;
  const look = linkState(link);
  const checks = pull && link.state === "OPEN" ? pull.checks : [];
  return (
    <span className="flex max-w-80 min-w-0 flex-col gap-2 px-1 py-1.5 text-xs">
      <span className="flex min-w-0 items-baseline gap-1.5">
        <span className="min-w-0 truncate font-medium text-foreground">{link.title}</span>
        <span className="shrink-0 text-muted">#{link.number}</span>
      </span>
      <span className="grid gap-1.5 pl-0.5 text-muted">
        {look.label && (
          <Line icon={<Glyph name={look.icon} className={cn("size-3", look.tone)} />}>{t(look.label)}</Line>
        )}
        {pull && (
          <>
            <Line icon={<Icon name="git-branch" className="size-3" />}>
              {pull.base} ← {pull.branch}
            </Line>
            {checks.length > 0 && (
              <Line icon={<CheckIcon state={checksState(checks)} className="size-3" />}>{checksText(checks)}</Line>
            )}
            {pull.conflicting && (
              <span className="flex min-w-0 items-center gap-2 text-danger">
                <Icon name="triangle-alert" className="size-3" />
                {t("Merge conflicts with {base}", { base: pull.base })}
              </span>
            )}
            <Line icon={<Icon name="file-text" className="size-3" />}>
              {pull.changed_files} {pull.changed_files === 1 ? t("file") : t("files")}{" "}
              <DiffStat added={pull.additions} removed={pull.deletions} />
            </Line>
            {pull.breakdown.some((part) => part.files > 0) && (
              <span className="grid grid-cols-[auto_auto_auto] justify-start gap-x-3 gap-y-1 pl-5 tabular-nums">
                {pull.breakdown.map(
                  (part) =>
                    part.files > 0 && (
                      <Fragment key={part.kind}>
                        <span className="text-foreground/75">{t(part.kind)}</span>
                        <span className="text-right text-success">+{part.added}</span>
                        <span className="text-right text-danger">-{part.removed}</span>
                      </Fragment>
                    ),
                )}
              </span>
            )}
          </>
        )}
      </span>
    </span>
  );
}

function IssueRow({ link, open }: { link: ForgeLink; open: (event: MouseEvent) => void }) {
  const t = useTranslation();
  const closed = link.state === "CLOSED";
  const people = link.assignees.join(", ");
  return (
    <div className="pb-1.5" data-issue={link.number}>
      <Tip label={<span className="block max-w-72">{link.title}</span>}>
        <button
          type="button"
          className={TITLE_ROW}
          aria-label={`${t("Issue #{number}", { number: link.number })}: ${link.title}`}
          onClick={open}
          onAuxClick={open}
        >
          <Glyph
            name={closed ? "check" : "circle-dot"}
            label={closed ? t("Closed") : t("Open|state")}
            className={cn("mt-px", closed ? "text-[#8250df] dark:text-[#a371f7]" : "text-muted")}
          />
          <span className={TITLE}>{link.title || `#${link.number}`}</span>
        </button>
      </Tip>
      <div className={cn(META_LINE, "gap-1.5")}>
        <span className="shrink-0 tabular-nums">#{link.number}</span>
        {link.provider === "github" && <Icon name="github" className="size-3" />}
        {people && (
          <Tip label={t("Assignees: {people}", { people })}>
            <span
              role="img"
              aria-label={t("Assignees: {people}", { people })}
              className="flex shrink-0 items-center -space-x-1"
            >
              {link.assignees.slice(0, 3).map((login) => (
                <span
                  key={login}
                  className="grid size-4 place-items-center rounded-full bg-surface-muted text-2xs font-medium text-secondary uppercase ring-1 ring-surface-raised"
                >
                  {login.slice(0, 1)}
                </span>
              ))}
              {link.assignees.length > 3 && <span className="ps-2">+{link.assignees.length - 3}</span>}
            </span>
          </Tip>
        )}
        {link.comments > 0 && (
          <span
            role="img"
            aria-label={link.comments === 1 ? t("1 comment") : t("{count} comments", { count: link.comments })}
            className="flex shrink-0 items-center gap-0.5 tabular-nums"
          >
            <Icon name="message-circle" className="size-3" />
            {link.comments}
          </span>
        )}
      </div>
      {link.error && <p className="ps-9 pe-2.5 text-xs font-normal text-warning">{link.error}</p>}
    </div>
  );
}
