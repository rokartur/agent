// The head of a pull request: where it stands, the button of its next step, the menu of the rest, and the line it folds
// into once the text under it scrolls. Ported from T3 Code (PullRequestDetail.tsx and pullRequestPresentation.tsx at
// 60c5cdd4). Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { Button } from "@rokartur/ui/button";
import { Menu, MenuContent, MenuItem, MenuSeparator, MenuShortcut } from "@rokartur/ui/menu";
import { Popover, PopoverContent, PopoverTrigger } from "@rokartur/ui/popover";
import { useQuery } from "@tanstack/react-query";
import { cn } from "cn";
import { useEffect, useRef, useState, type ReactNode } from "react";
import type { IconName } from "../icons";
import { notify } from "./add-project-toasts";
import { DiffStat } from "./diff-stat";
import { BackButton } from "./forge-ghost";
import { forgeRepo, type ForgeAction, type ForgeItem } from "./forge-ipc";
import { isWeb } from "./forge-model";
import {
  asLink,
  can,
  checkout,
  findingsPrompt,
  isClosed,
  itemOf,
  methods,
  moment,
  ownReview,
  primary,
  repository,
  repositoryUrl,
  standing,
  type Method,
  type Primary,
} from "./forge-panel-model";
import { ago, copy, Face, Hint, LineField, MoreTrigger, pictureOf, TitleRow, type Shown } from "./forge-panel-parts";
import { Icon } from "./icon";
import { DrawnCheck, IconSwap } from "./icon-swap";
import { useTranslation } from "./internationalization";
import { openLink } from "./ipc";
import { label, useKeys } from "./keys";
import { ease, ms, play } from "./motion";
import { linkState, resolvePrompt } from "./thread-links-model";

/** How long the button waits for the press that confirms it. */
const ARMED = 3_000;
const CHECK_STAYS = 1_600;

type Props = Shown & {
  folded: boolean;
  stale: boolean;
  /** The place in the stack, with its menu. */
  stack?: ReactNode;
  back?: () => void;
  showCode: () => void;
  /** Links or unlinks it, and watches it or stops: only for a session. */
  link?: () => void;
  watch?: () => void;
  refresh: () => void;
  /** Does what was confirmed here already. */
  actSure: (action: ForgeAction) => Promise<void>;
  workOn?: () => void;
  explain?: () => void;
  /** A review was begun: this opens it to be finished. Unset while there is none. */
  finish?: () => void;
};

const toneOf = (shown: ForgeItem) =>
  linkState({ state: shown.state, pull: { draft: itemOf(shown).isDraft === true } }).tone;

export function PullHead(props: Props) {
  const { shown, folded, back, stack, number, session } = props;
  const t = useTranslation();
  const [method, setMethod] = useState<Method>();
  const item = itemOf(shown);
  const url = item.url ?? "";
  const home = repositoryUrl(url);
  const ways = methods(shown);
  const chosen =
    ways.find((way) => way.method === method) ?? ways.find((way) => way.method === shown.method) ?? ways[0];
  const open = t(shown.provider === "github" ? "Open on GitHub" : "Open on host");
  return (
    <header className="@container/forge-head flex flex-none flex-col pt-1.5">
      <div className="flex h-7 items-center gap-2 px-4">
        {back && <BackButton kind="pull_requests" back={back} />}
        <div className="flex min-w-0 flex-1 items-center gap-1 text-xs font-medium">
          {!folded && (
            <button
              type="button"
              title={home}
              disabled={!isWeb(home)}
              className="min-w-0 truncate rounded-sm text-muted hover:text-foreground hover:underline"
              onClick={() => void openLink(session, home)}
            >
              {repository(url)}
            </button>
          )}
          <button
            type="button"
            title={open}
            disabled={!isWeb(url)}
            className={cn(
              "flex flex-none items-center gap-0.5 rounded-sm hover:underline pointer-coarse:min-h-11",
              toneOf(shown),
            )}
            onClick={() => void openLink(session, url)}
          >
            #{number}
            <Icon name="external-link" className="size-2.5" />
          </button>
          {folded && <span className="min-w-0 truncate">{item.title}</span>}
        </div>
        {shown.private && (
          <span
            title={t("Private")}
            className="flex h-6 flex-none items-center gap-1 rounded-md border border-border px-1.75 text-xs font-medium text-muted"
          >
            <Icon name="lock" className="size-3.5" />
            <span className={ROOMY}>{t("Private")}</span>
          </span>
        )}
        {stack}
        <Approve {...props} />
        <PrimaryButton {...props} method={chosen} />
        <MoreMenu {...props} method={chosen} pick={setMethod} />
      </div>
      <div className="forge-fold [--forge-swap:-4px]" data-swap inert={folded} data-folded={folded || undefined}>
        <Whole {...props} />
      </div>
      <div className="forge-fold [--forge-swap:4px]" data-swap inert={!folded} data-folded={!folded || undefined}>
        <Line {...props} />
      </div>
      <p role="status" className="sr-only">
        {t(standing(shown))}
      </p>
    </header>
  );
}

/** The title, who wrote it and when, and its branches. */
function Whole(props: Props) {
  const { shown, number } = props;
  const t = useTranslation();
  const item = itemOf(shown);
  const command = checkout(shown.provider, number);
  const updated = moment(item.updatedAt);
  return (
    <div>
      <div data-head-whole className="px-4 pb-4">
        <TitleRow {...props} />
        <div className="mt-2 flex min-h-5 items-center gap-2 text-xs text-muted">
          <span className="flex min-w-0 items-center gap-1.5">
            <Face login={item.author?.login ?? ""} size={16} picture={pictureOf(props, item.author?.login)} />
            <span className="truncate font-medium text-foreground">{item.author?.login}</span>
          </span>
          {updated > 0 && <span className="flex-none">{t("updated {time}", { time: ago(updated, t) })}</span>}
          <span className="flex-1" />
          {command && (
            <button
              type="button"
              title={t("Copy")}
              aria-label={t("Copy {line}", { line: command })}
              className="flex-none rounded-sm font-mono hover:text-foreground pointer-coarse:min-h-11"
              onClick={() => copy(command, t)}
            >
              {command}
            </button>
          )}
        </div>
        <Branches {...props} className="mt-4 text-xs pointer-coarse:mt-0" words />
      </div>
    </div>
  );
}

/** What is left of the head once it is folded. */
function Line(props: Props) {
  const t = useTranslation();
  const item = itemOf(props.shown);
  const updated = moment(item.updatedAt);
  return (
    <div>
      <div className="flex h-7 items-center gap-2 px-4 pb-2 text-xs text-muted">
        <Face login={item.author?.login ?? ""} size={14} picture={pictureOf(props, item.author?.login)} />
        {updated > 0 && (
          <>
            <span className="flex-none">{ago(updated, t)}</span>
            <span className="h-3 w-px flex-none bg-border" />
          </>
        )}
        <Branches {...props} className="flex-1 text-[10px] leading-4" />
      </div>
    </div>
  );
}

/** Where it merges from and to, and how much it changes. */
function Branches({ shown, busy, act, showCode, className, words }: Props & { className: string; words?: boolean }) {
  const t = useTranslation();
  const item = itemOf(shown);
  const base = item.baseRefName ?? "";
  const behind = item.mergeStateStatus === "BEHIND";
  const updates = can(shown, "update_branch") && !isClosed(shown);
  const place = (
    <>
      <span className="min-w-0 truncate">{base}</span>
      {behind && <Icon name="triangle-alert" className="size-3.5" />}
    </>
  );
  const look = cn("flex max-w-50 min-w-0 items-center gap-1", behind ? "text-warning" : "text-muted");
  const sum = (of: "files" | "added" | "removed") => shown.breakdown.reduce((total, part) => total + part[of], 0);
  const files = sum("files");
  const parts = shown.breakdown.filter((part) => part.files > 0);
  return (
    <div className={cn("flex min-w-0 items-center gap-2 font-mono text-muted", className)}>
      {updates || can(shown, "base") ? (
        <Popover>
          <PopoverTrigger
            aria-label={t("Base branch: {base}", { base })}
            className={cn(look, "rounded-sm hover:underline pointer-coarse:min-h-11 pointer-coarse:min-w-11")}
          >
            {place}
          </PopoverTrigger>
          <PopoverContent className="flex flex-col gap-2 p-3 font-sans">
            {behind && <p className="text-sm font-medium">{t("This branch is out-of-date with {base}.", { base })}</p>}
            {behind && item.mergeable === "MERGEABLE" && (
              <p className="text-xs text-muted">{t("Changes can be cleanly merged.")}</p>
            )}
            {updates && (
              <span>
                <Button
                  variant="secondary"
                  size="sm"
                  disabled={busy}
                  onClick={() => void act({ type: "update_branch" })}
                >
                  {t("Update branch")}
                </Button>
              </span>
            )}
            {can(shown, "base") && (
              <LineField
                label={t("Base branch")}
                initial={base}
                action={t("Change base")}
                busy={busy}
                send={(next, taken) => act({ type: "set_base", base: next }, taken)}
              />
            )}
          </PopoverContent>
        </Popover>
      ) : (
        <span className={look}>{place}</span>
      )}
      <Icon name="arrow-left" className="size-3.5 flex-none opacity-60" />
      <span className="min-w-0 truncate">{item.headRefName}</span>
      <span className="flex-1" />
      {files > 0 && (
        <Hint
          text={
            <span className="grid grid-cols-[repeat(3,max-content)] gap-x-3 gap-y-1 tabular-nums">
              {parts.map((part) => (
                <span key={part.kind} className="contents">
                  <span className="text-muted">{t(part.kind)}</span>
                  <DiffStat added={part.added} removed={part.removed} className="col-span-2 justify-end" />
                </span>
              ))}
            </span>
          }
        >
          <button
            type="button"
            aria-label={`${t("Changes")}: ${parts.map((part) => `${t(part.kind)} ${t("{count} files", { count: part.files })} +${part.added} -${part.removed}`).join(", ")}`}
            className="flex flex-none items-center gap-1 rounded-sm text-muted tabular-nums"
            onClick={showCode}
          >
            <Icon name="file-text" className="size-3.5" />
            {words ? t(files === 1 ? "{count} file" : "{count} files", { count: files }) : files}
            <DiffStat added={sum("added")} removed={sum("removed")} className="ml-1 text-[length:inherit]" />
          </button>
        </Hint>
      )}
    </div>
  );
}

const STATES: Partial<Record<Primary, [string, string]>> = {
  merged: ["Merged", "bg-tone-violet/8 text-tone-violet dark:bg-tone-violet/16"],
  closed: ["Closed", "bg-danger/8 text-danger dark:bg-danger/16"],
  queued: ["Auto-merge on", "bg-accent-ink/8 text-accent-ink dark:bg-accent-ink/16"],
};

/** Words that give their room to the names in a narrow panel; a screen reader keeps them. */
const ROOMY = "@max-[30rem]/forge-head:sr-only";
const SMALL = "h-6 min-h-6 flex-none gap-1 rounded-md px-2 text-xs";

/** Approves with one press; a review that was begun is finished in the composer instead, so none of it is left behind. */
function Approve({ scope, shown, busy, act, finish }: Props) {
  const t = useTranslation();
  // Azure DevOps does not say who is signed in; the setting may.
  const repo = useQuery({
    queryKey: ["forge-repo", "project" in scope ? scope.project : scope.session],
    queryFn: () => forgeRepo(scope),
    staleTime: 60_000,
    retry: false,
    enabled: !shown.viewer,
  });
  const [sending, setSending] = useState(false);
  const own = ownReview(shown, shown.viewer || (repo.data?.account ?? ""));
  if (!own) return null;
  if (finish)
    return (
      <Button variant="secondary" size="sm" className={SMALL} title={t("Finish review")} onClick={finish}>
        <Icon name="message-circle" className="size-3.5" />
        <span className={ROOMY}>{t("Finish review")}</span>
      </Button>
    );
  if (own === "approved")
    return (
      <span
        role="img"
        aria-label={t("You approved")}
        title={t("You approved")}
        className="flex h-6 flex-none items-center gap-1 rounded-md border border-border px-2 text-xs font-medium"
      >
        <Icon name="check" className="size-3.5" />
        <span className={ROOMY}>{t("You approved")}</span>
      </span>
    );
  const approve = async () => {
    setSending(true);
    await act({ type: "review", verdict: "approve", body: "", comments: [], head: shown.head });
    setSending(false);
  };
  return (
    <Button
      variant="secondary"
      size="sm"
      className={SMALL}
      disabled={busy}
      title={t("Approve")}
      onClick={() => void approve()}
    >
      <Icon name="check" className="size-3.5" />
      <span className={ROOMY}>{t(sending ? "Approving..." : "Approve")}</span>
    </Button>
  );
}
function PrimaryButton({
  shown,
  number,
  busy,
  act,
  actSure,
  handOff,
  method,
}: Props & { method?: { method: Method; label: string } }) {
  const t = useTranslation();
  const holder = useRef<HTMLSpanElement>(null);
  // The merge waits for its second press; Escape, a press elsewhere, time and new commits let it go.
  const [armed, arm] = useState<string>();
  const [merging, setMerging] = useState(false);
  const waits = armed === shown.head;
  useEffect(() => {
    if (!waits) return;
    const release = () => arm(undefined);
    const timer = setTimeout(release, ARMED);
    const press = (event: PointerEvent) => {
      if (!holder.current?.contains(event.target as Node)) release();
    };
    const key = (event: KeyboardEvent) => {
      if (event.key === "Escape") release();
    };
    window.addEventListener("pointerdown", press);
    window.addEventListener("keydown", key);
    return () => {
      clearTimeout(timer);
      window.removeEventListener("pointerdown", press);
      window.removeEventListener("keydown", key);
    };
  }, [waits]);
  const what = primary(shown);
  const justMerged = useJustMerged(number, what);
  if (!what || (what === "resolve" && !handOff)) return null;
  const why = t(standing(shown));
  const state = STATES[what];
  if (state)
    return (
      <Hint text={why}>
        <span
          ref={justMerged.badge}
          className={cn("flex h-6 flex-none items-center gap-1 rounded-md px-2 text-xs font-medium", state[1])}
        >
          <IconSwap at={justMerged.fresh}>
            {justMerged.fresh ? <DrawnCheck className="size-3.5" /> : <Icon name="git-merge" className="size-3.5" />}
          </IconSwap>
          {t(state[0])}
        </span>
      </Hint>
    );
  const words = (): [string, IconName] => {
    if (busy && merging) return [t("Merging..."), "git-merge"];
    if (waits) return [what === "auto" ? t("Confirm auto-merge?") : t("Confirm merge?"), "check"];
    if (what === "resolve") return [t("Resolve conflicts"), "wand-sparkles"];
    if (what === "ready") return [t("Ready for review"), "git-pull-request"];
    return [what === "auto" ? t("Auto-merge") : t(method!.label), "git-merge"];
  };
  const press = async () => {
    if (what === "resolve") {
      handOff!(resolvePrompt(asLink(shown, number)));
      notify({ type: "success", title: t("Added to the composer"), description: t("Read the task over, then send.") });
      return;
    }
    if (what === "ready") return act({ type: "ready" });
    if (!waits) return arm(shown.head);
    arm(undefined);
    setMerging(true);
    await actSure({ type: "merge", method: method!.method, auto: what === "auto", head: shown.head });
    setMerging(false);
  };
  const [name, icon] = words();
  const button = (
    // A disabled button hears no pointer, and why it is so shows over the span around it.
    <span ref={holder} className="flex-none" data-takes-escape={waits || undefined}>
      <Button
        variant={what === "ready" || what === "resolve" ? "secondary" : "primary"}
        size="xs"
        disabled={busy || (what === "merge" && shown.blocked !== null)}
        className={SMALL}
        onClick={() => void press()}
      >
        <Icon name={icon} className="size-3.5" />
        {t(name)}
      </Button>
    </span>
  );
  return shown.blocked === null ? button : <Hint text={why}>{button}</Hint>;
}

/** Marks a merge that happens in sight: the badge takes its color, and a check is drawn before its glyph is back. */
function useJustMerged(number: number, what: Primary | null | undefined) {
  const [fresh, setFresh] = useState(false);
  const badge = useRef<HTMLSpanElement>(null);
  const before = useRef({ number, what });
  useEffect(() => {
    const old = before.current;
    before.current = { number, what };
    if (what !== "merged" || !old.what || old.what === "merged" || old.number !== number) return;
    setFresh(true);
    const from = { backgroundColor: "var(--accent)", color: "var(--accent-foreground)" };
    play(badge.current!, [from, {}], { duration: ms.considered, ease: ease.standard });
    play(badge.current!, [{ scale: 0.92 }, {}], { duration: ms.considered, ease: ease.pop });
    const timer = setTimeout(() => setFresh(false), CHECK_STAYS);
    return () => clearTimeout(timer);
  }, [number, what]);
  return { fresh, badge };
}

type Step = [name: string, icon: IconName, action: ForgeAction];

/** What moves an open pull request on besides its button. */
function steps(shown: ForgeItem, method: Method | undefined): Step[] {
  const item = itemOf(shown);
  const closed = isClosed(shown);
  const found: Step[] = [];
  if (!closed && can(shown, "draft"))
    found.push(
      item.isDraft
        ? ["Ready for review", "git-pull-request", { type: "ready" }]
        : ["Convert to draft", "git-pull-request-draft", { type: "draft" }],
    );
  if (!closed && can(shown, "auto_merge")) {
    if (shown.auto_merge) found.push(["Remove from queue", "git-merge", { type: "disable_auto_merge" }]);
    else if (method && shown.blocked !== null && primary(shown) !== "auto")
      found.push([
        "Merge when ready (auto-merge)",
        "git-merge",
        { type: "merge", method, auto: true, head: shown.head },
      ]);
  }
  if (!closed && can(shown, "update_branch")) found.push(["Update branch", "git-branch", { type: "update_branch" }]);
  if (item.isCrossRepository && can(shown, "maintainer_edits")) {
    const allowed = item.maintainerCanModify === true;
    found.push([
      allowed ? "Disallow edits from maintainers" : "Allow edits from maintainers",
      "users",
      { type: "maintainer_edits", allow: !allowed },
    ]);
  }
  if (item.isCrossRepository && can(shown, "approve_workflows"))
    found.push(["Approve workflows to run", "play", { type: "approve_workflows" }]);
  return found;
}

/** What is left to do with one that merged or closed. */
function ends(shown: ForgeItem): Step[] {
  const found: Step[] = [];
  if (shown.state === "CLOSED" && can(shown, "reopen")) found.push(["Reopen", "git-pull-request", { type: "reopen" }]);
  if (isClosed(shown) && !itemOf(shown).isCrossRepository && can(shown, "delete_branch"))
    found.push(["Delete branch", "delete", { type: "delete_branch" }]);
  if (shown.state === "MERGED" && can(shown, "revert")) found.push(["Revert PR", "rotate-ccw", { type: "revert" }]);
  return found;
}

function MoreMenu({
  shown,
  number,
  session,
  busy,
  stale,
  act,
  link,
  watch,
  refresh,
  workOn,
  explain,
  handOff,
  method,
  pick,
}: Props & { method?: { method: Method }; pick: (method: Method) => void }) {
  const t = useTranslation();
  const item = itemOf(shown);
  const url = item.url ?? "";
  const closed = isClosed(shown);
  const copyKey = useKeys().get("ade::CopyPullRequestNumber");
  const row = (name: string, icon: IconName, run: () => void, disabled = false) => (
    <MenuItem key={name} disabled={disabled} onSelect={run}>
      <Icon name={icon} className="size-4" />
      {t(name)}
    </MenuItem>
  );
  const told = (name: string, icon: IconName, line: string, run: () => void) => (
    <MenuItem className="items-start py-1.25" onSelect={run}>
      <Icon name={icon} className="mt-0.5 size-4" />
      <span className="flex min-w-0 flex-col">
        {t(name)}
        <span className="text-2xs text-muted">{t(line)}</span>
      </span>
    </MenuItem>
  );
  const does = (rows: Step[]) => rows.map(([name, icon, action]) => row(name, icon, () => void act(action), busy));
  const findings = !closed && findingsPrompt(shown, number);
  const moves = steps(shown, method?.method);
  const ways = closed ? [] : methods(shown);
  const last = ends(shown);
  return (
    <Menu>
      <MoreTrigger />
      <MenuContent align="end">
        {link &&
          (shown.linked
            ? row("Unlink from this thread", "link-2-off", link)
            : row("Link to this thread", "link-2", link))}
        {watch &&
          !closed &&
          (shown.watching ? row("Stop watching", "eye-off", watch, busy) : row("Watch", "eye", watch, busy))}
        {row("Refresh", "refresh-cw", refresh)}
        <MenuSeparator />
        {handOff &&
          told("Ask a question", "circle-question-mark", "Adds the pull request to this thread's composer.", () =>
            handOff(`PR #${number}: ${(item.title ?? "").replace(/\s+/g, " ")}\n${url}\n\n`),
          )}
        {explain && told("Explain this PR", "book-open", "A walk through the diff and what to read closely.", explain)}
        {findings &&
          handOff &&
          row("Fix findings in this thread", "wand-sparkles", () => {
            handOff(findings);
            notify({
              type: "success",
              title: t("Added to the composer"),
              description: t("Read the task over, then send."),
            });
          })}
        {workOn && row("Work on PR", "git-branch", workOn, stale)}
        {moves.length > 0 && <MenuSeparator />}
        {does(moves)}
        {ways.length > 0 && <MenuSeparator />}
        {ways.map((way) => (
          <MenuItem
            key={way.method}
            role="menuitemradio"
            aria-checked={way.method === method?.method}
            onSelect={() => pick(way.method)}
          >
            <Icon name="git-merge" className="size-4" />
            {t(way.label)}
            {way.method === method?.method && <Icon name="check" className="ml-auto size-4" />}
          </MenuItem>
        ))}
        <MenuSeparator />
        {isWeb(url) && (
          <>
            {row(
              shown.provider === "github" ? "Open on GitHub" : "Open on host",
              "arrow-up-right",
              () => void openLink(session, url),
            )}
            {row("Copy link", "link", () => void navigator.clipboard.writeText(url))}
          </>
        )}
        <MenuItem onSelect={() => void navigator.clipboard.writeText(`#${number}`)}>
          <Icon name="copy" className="size-4" />
          {t("Copy PR number")}
          {copyKey && <MenuShortcut>{label(copyKey)}</MenuShortcut>}
        </MenuItem>
        {last.length > 0 && <MenuSeparator />}
        {does(last)}
        {!closed && can(shown, "close") && (
          <>
            <MenuSeparator />
            <MenuItem variant="danger" disabled={busy} onSelect={() => void act({ type: "close" })}>
              <Icon name="git-pull-request" className="size-4" />
              {t("Close pull request")}
            </MenuItem>
          </>
        )}
      </MenuContent>
    </Menu>
  );
}
