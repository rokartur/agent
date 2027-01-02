// The pull requests and issues linked to a session as a surface of the right panel, after T3 Code's
// ThreadPullRequestsPanel.tsx (MIT, public/licenses/t3-code-MIT.txt), and the dialog that links one.
import { Button } from "@rokartur/ui/button";
import { ContextMenuPanel, ContextMenuRoot, ContextMenuTrigger } from "@rokartur/ui/context-menu";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { Input } from "@rokartur/ui/input";
import { Menu, MenuContent, MenuItem, MenuRadioGroup, MenuRadioItem, MenuTrigger } from "@rokartur/ui/menu";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { cn } from "cn";
import { useState, type MouseEvent } from "react";
import type { IconName } from "../icons";
import { useNow } from "./use-now";
import { useProbeInterval } from "./background-probe";
import { DiffStat } from "./diff-stat";
import { forgeLinks, forgeSettings, linkSession, unlinkSession, type ForgeKind, type ForgeLink } from "./forge-ipc";
import { forgeOpensInApp, isWeb, linkRefusal, parseItemUrl } from "./forge-model";
import { reviewOf, type Review } from "./forge-list-model";
import { moment, repository } from "./forge-panel-model";
import { ago, Face, SmallButton } from "./forge-panel-parts";
import { notStarted, toggleWatch, useForgeWatches } from "./forge-watch";
import { Icon } from "./icon";
import { type Translate, useTranslation } from "./internationalization";
import { openLink } from "./ipc";
import { CheckIcon } from "./thread-links";
import {
  checksState,
  checksText,
  LINK_ORDERS,
  linkMark,
  sortStacks,
  stacks,
  type LinkOrder,
} from "./thread-links-model";

const TINY = "text-2xs text-muted";
const ORDER_KEY = "ade.linked.order";
const savedOrder = () => LINK_ORDERS.find(([id]) => id === localStorage.getItem(ORDER_KEY))?.[0] ?? "added";

/** The state and the checks of a link without pull request details. */
function linkFacts(link: ForgeLink, t: Translate) {
  const state = link.state ? link.state[0] + link.state.slice(1).toLowerCase() : "";
  return [state && t(state), link.checks, link.watching ? t("Watching") : ""].filter(Boolean).join(" · ");
}

const kindOf = (link: ForgeLink): ForgeKind => (link.kind === "pr" ? "pull_requests" : "issues");

export function LinkedPanel({ session, open }: { session: string; open: (kind: ForgeKind, number: number) => void }) {
  const t = useTranslation();
  const key = ["forge-links", session];
  const every = useProbeInterval(key, 120_000);
  const links = useQuery({ queryKey: key, queryFn: () => forgeLinks(session), refetchInterval: every });
  const [linking, setLinking] = useState(false);
  const [order, setOrder] = useState<LinkOrder>(savedOrder);
  if (!links.data)
    return (
      <div className="flex h-full items-center justify-center p-6 text-xs">
        {links.isError ? (
          <p role="alert" className="text-danger">
            {String(links.error)}
          </p>
        ) : (
          <p role="status" className="text-muted">
            {t("Loading linked items…")}
          </p>
        )}
      </div>
    );
  const dialog = <LinkDialog session={session} open={linking} onOpenChange={setLinking} />;
  if (links.data.length === 0)
    return (
      <div className="flex h-full flex-col items-center justify-center gap-2 p-6 text-center">
        <Icon name="link" className="size-6 text-muted/60" />
        <p className="text-sm font-medium">{t("No linked pull requests")}</p>
        <p className="max-w-60 text-xs text-muted">
          {t("Pull requests the agent opens from this thread land here. Link one yourself from a URL or a number.")}
        </p>
        <Button variant="secondary" size="sm" onClick={() => setLinking(true)}>
          <Icon name="plus" className="size-3.5" />
          {t("Link pull request")}
        </Button>
        {dialog}
      </div>
    );
  const pulls = links.data.filter((link) => link.kind === "pr");
  const issues = links.data.filter((link) => link.kind !== "pr");
  const chains = sortStacks(stacks(pulls), order);
  const homes = new Set(pulls.map(({ url }) => repository(url)).filter(Boolean));
  const home = homes.size === 1 ? [...homes][0] : "";
  const row = (link: ForgeLink, place?: Partial<Place>) => (
    <LinkedRow key={`${link.kind}-${link.number}`} session={session} link={link} open={open} {...place} />
  );
  const pullRows = chains.flatMap((chain) =>
    chain.map((link, depth) => row(link, { depth, size: chain.length, repo: home ? "" : repository(link.url) })),
  );
  const heading = "px-2 py-1 text-xs font-medium text-muted";
  return (
    <section aria-label={t("Linked items")} className="flex h-full flex-col">
      <div className="min-h-0 flex-1 overflow-y-auto p-1.5">
        {issues.length > 0 && (
          <section>
            <h3 className={heading}>{t("Issues")}</h3>
            <ul aria-label={t("Issues")}>{issues.map((link) => row(link))}</ul>
          </section>
        )}
        {pulls.length > 0 && (
          <section className={issues.length > 0 ? "mt-2 border-t border-border-subtle pt-1" : undefined}>
            {issues.length > 0 && <h3 className={heading}>{t("Pull requests")}</h3>}
            {(home || chains.length > 1) && (
              <div className="flex min-h-6 items-center justify-between gap-2 pb-1 pl-2">
                <span className="min-w-0 truncate font-mono text-xs text-muted" title={home}>
                  {home}
                </span>
                {chains.length > 1 && (
                  <Order
                    order={order}
                    pick={(next) => {
                      setOrder(next);
                      localStorage.setItem(ORDER_KEY, next);
                    }}
                  />
                )}
              </div>
            )}
            <ul aria-label={t("Linked pull requests")}>{pullRows}</ul>
          </section>
        )}
      </div>
      <footer
        className={cn(
          "flex flex-none items-center justify-between gap-2 border-t border-border-subtle px-2 py-1.5",
          TINY,
        )}
      >
        <span className="flex min-w-0 gap-2 tabular-nums">
          {pulls.length > 0 && (
            <>
              <span>{t("{count} linked", { count: pulls.length })}</span>
              <span>{t("{count} open", { count: pulls.filter((link) => link.state === "OPEN").length })}</span>
            </>
          )}
          <Synced at={links.dataUpdatedAt} />
        </span>
        <Button variant="ghost" size="xs" onClick={() => setLinking(true)}>
          <Icon name="plus" className="size-3.5" />
          {t("Link pull request")}
        </Button>
      </footer>
      {dialog}
    </section>
  );
}

function Synced({ at }: { at: number }) {
  const t = useTranslation();
  useNow();
  return <span className="truncate">{t("synced {time}", { time: ago(at, t) })}</span>;
}

function Order({ order, pick }: { order: LinkOrder; pick: (order: LinkOrder) => void }) {
  const t = useTranslation();
  return (
    <Menu>
      <MenuTrigger
        render={
          <SmallButton variant="secondary" icon="sort-descending">
            {t("Sort")}
          </SmallButton>
        }
      />
      <MenuContent align="end">
        <MenuRadioGroup value={order} onValueChange={(next) => pick(next as LinkOrder)}>
          {LINK_ORDERS.map(([id, name]) => (
            <MenuRadioItem key={id} value={id}>
              {t(name)}
            </MenuRadioItem>
          ))}
        </MenuRadioGroup>
      </MenuContent>
    </Menu>
  );
}

const REVIEWS: Record<Review, { label: string; icon: IconName; tone: string } | undefined> = {
  approved: { label: "Approved", icon: "user-check", tone: "text-success" },
  changes: { label: "Changes requested", icon: "user", tone: "text-warning" },
  required: { label: "Awaiting review", icon: "user", tone: "text-muted" },
  none: undefined,
};

type Action = { label: string; icon: IconName; onSelect: () => void };

type Place = {
  /** How many it stands on in its stack, and how many are in it. */
  depth: number;
  size: number;
  /** Its repository, where the rows are of several. */
  repo: string;
};

function LinkedRow({
  session,
  link,
  open,
  depth = 0,
  size = 1,
  repo = "",
}: {
  session: string;
  link: ForgeLink;
  open: (kind: ForgeKind, number: number) => void;
} & Partial<Place>) {
  const t = useTranslation();
  const client = useQueryClient();
  const settings = useQuery({ queryKey: ["forge-settings"], queryFn: forgeSettings });
  const watches = useForgeWatches();
  // Why a watch did not start or stop, until the next try.
  const [problem, setProblem] = useState("");
  const { number, pull, url } = link;
  const isPull = link.kind === "pr";
  const refresh = () => client.invalidateQueries({ queryKey: ["forge-links", session] });
  const watch = async () => {
    const on = !link.watching;
    try {
      setProblem(notStarted(on, await toggleWatch(client, session, number, on)));
    } catch (failure) {
      setProblem(String(failure));
    }
    await Promise.all([refresh(), client.invalidateQueries({ queryKey: ["forge-watches"] })]);
  };
  const show = (event: MouseEvent) => {
    // The setting sends a pull request link to the app's own page; Cmd or Ctrl, to the browser.
    const inApp = forgeOpensInApp(event, settings.data ?? { pr_links_open_in_app: true });
    if (!inApp && isWeb(url)) void openLink(session, url);
    else open(kindOf(link), number);
  };
  const actions: Action[] = [];
  if (isWeb(url))
    actions.push({ label: t("Copy link"), icon: "link", onSelect: () => void navigator.clipboard.writeText(url) });
  actions.push({ label: t("Open"), icon: "arrow-up-right", onSelect: () => open(kindOf(link), number) });
  // A watch that runs can always be stopped, even when the host cannot be read just now.
  if (isPull && (link.state === "OPEN" || link.watching))
    actions.push(
      link.watching
        ? { label: t("Stop watching"), icon: "eye-off", onSelect: () => void watch() }
        : { label: t("Watch for changes"), icon: "eye", onSelect: () => void watch() },
    );
  actions.push({
    label: t("Unlink from thread"),
    icon: "close",
    onSelect: () =>
      void unlinkSession(session, kindOf(link), number).then(refresh, (error) => setProblem(String(error))),
  });
  const [icon, tone] = linkMark(link);
  const checks = link.state === "OPEN" ? (pull?.checks ?? []) : [];
  const state = checksState(checks);
  const note = isPull && watches.note(session, number);
  const meta = pull
    ? [repo, `${pull.branch} → ${pull.base}`].filter(Boolean).join(" · ")
    : [linkFacts(link, t), isPull ? "" : link.assignees.join(", ")].filter(Boolean).join(" · ");
  const review = pull && link.state === "OPEN" ? REVIEWS[reviewOf(pull)] : undefined;
  const updated = moment(link.updated);
  return (
    <li className="flex flex-col">
      <ContextMenuRoot
        items={actions.map(({ label, icon: glyph, onSelect }) => ({
          id: label,
          label: t(label),
          icon: <Icon name={glyph} className="size-4" />,
          onSelect,
        }))}
      >
        <ContextMenuTrigger
          className="group relative flex w-full items-center gap-2 rounded-md py-1 pr-1 hover:bg-hover"
          style={{ paddingInlineStart: 8 + Math.min(depth, 3) * 20 }}
        >
          {depth > 0 && <span aria-hidden className="-ml-2 h-6 w-px flex-none bg-border/70" />}
          <button
            type="button"
            aria-label={`${isPull ? "PR" : t("Issue")} #${number} ${link.title}`}
            // An issue that could not be read has no page to go to.
            disabled={!isPull && !!link.error && !url}
            className="flex min-w-0 flex-1 items-center gap-2 text-left"
            onClick={show}
          >
            <span className={cn("relative flex-none", tone)}>
              <Icon name={icon} className="size-4" />
              {pull?.conflicting && link.state === "OPEN" && (
                <span className="absolute -right-1 -bottom-1 rounded-full bg-background text-warning">
                  <Icon name="triangle-alert" className="size-3" />
                </span>
              )}
            </span>
            <span className="flex min-w-0 flex-1 flex-col">
              <span className="flex min-w-0 items-center gap-1.5">
                <span className="flex-none font-mono text-xs text-muted">#{number}</span>
                <span className="min-w-0 truncate text-sm">{link.title}</span>
                <span className={cn("flex flex-none items-center gap-1", TINY)}>
                  {link.watching && (
                    <span
                      role="img"
                      aria-label={t("Watching")}
                      title={t(
                        "Watching: the agent wakes when checks finish, someone comments, or the branch conflicts",
                      )}
                    >
                      <Icon name="eye" className="size-3.5" />
                    </span>
                  )}
                  {state !== "none" && (
                    <span role="img" aria-label={checksText(checks)} title={checksText(checks)}>
                      <CheckIcon state={state} />
                    </span>
                  )}
                  {review && (
                    <span role="img" aria-label={t(review.label)} title={t(review.label)} className={review.tone}>
                      <Icon name={review.icon} className="size-3.5" />
                    </span>
                  )}
                </span>
                {pull && pull.additions + pull.deletions > 0 && (
                  <DiffStat added={pull.additions} removed={pull.deletions} className="ml-auto" />
                )}
              </span>
              <span className={cn("flex min-w-0 items-center gap-1.5", TINY)}>
                {size > 1 && depth === 0 && (
                  <span
                    role="img"
                    aria-label={t("{count} pull requests chained by base branch.", { count: size })}
                    title={t("{count} pull requests chained by base branch.", { count: size })}
                    className="flex flex-none items-center gap-0.5 text-foreground/70"
                  >
                    <Icon name="layers" className="size-3" />
                    {size}
                  </span>
                )}
                {link.author && (
                  <span className="flex flex-none items-center gap-1" title={link.author}>
                    <Face login={link.author} size={14} picture={{ scope: { session }, url: link.picture }} />
                    <span className="max-w-28 truncate">{link.author}</span>
                  </span>
                )}
                <span className={cn("min-w-0 truncate", pull && "font-mono")}>{meta}</span>
                {updated > 0 && (
                  <span className="ml-auto flex-none whitespace-nowrap tabular-nums">{ago(updated, t)}</span>
                )}
              </span>
            </span>
          </button>
          <Menu>
            <MenuTrigger
              aria-label={`${t("Actions for")} #${number}`}
              className="absolute right-1 bottom-1 flex size-5 items-center justify-center rounded-md bg-background opacity-0 group-hover:opacity-100 hover:bg-surface-muted focus-visible:opacity-100 aria-expanded:opacity-100 pointer-coarse:opacity-100"
            >
              <Icon name="ellipsis" className="size-3.5" />
            </MenuTrigger>
            <MenuContent align="end">
              {actions.map(({ label, icon: glyph, onSelect }) => (
                <MenuItem key={label} onSelect={onSelect}>
                  <Icon name={glyph} className="size-4" />
                  {t(label)}
                </MenuItem>
              ))}
            </MenuContent>
          </Menu>
        </ContextMenuTrigger>
        <ContextMenuPanel />
      </ContextMenuRoot>
      {note && (
        <p
          role="status"
          aria-label={t("Watch of {item}", { item: `#${number}` })}
          className={cn("pr-2 pb-1 pl-8", TINY)}
        >
          {note}
        </p>
      )}
      {problem && (
        <p role="alert" className="pr-2 pb-1 pl-8 text-2xs whitespace-pre-wrap text-warning">
          {problem}
        </p>
      )}
      {link.error && <p className="pr-2 pb-1 pl-8 text-2xs text-warning">{link.error}</p>}
    </li>
  );
}

export function LinkDialog({
  session,
  open,
  onOpenChange,
}: {
  session: string;
  open: boolean;
  onOpenChange: (open: boolean) => void;
}) {
  const t = useTranslation();
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogPopup size="sm" aria-label={t("Link pull request")}>
        <DialogHeader title={t("Link pull request")} description={t("Paste a pull request URL or enter 123 / #123.")} />
        <DialogBody>
          <LinkForm session={session} close={() => onOpenChange(false)} />
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

function LinkForm({ session, close }: { session: string; close: () => void }) {
  const t = useTranslation();
  const client = useQueryClient();
  const [typed, setTyped] = useState("");
  // What is wrong with the text is said once Enter was pressed or the text was changed.
  const [touched, touch] = useState(false);
  const [linking, setLinking] = useState(false);
  const [error, setError] = useState("");
  const refused = linkRefusal(typed);
  const submit = async () => {
    touch(true);
    const item = parseItemUrl(typed);
    if (!item || linking) return;
    setLinking(true);
    setError("");
    try {
      await linkSession(session, item.kind, item.number);
      await client.invalidateQueries({ queryKey: ["forge-links", session] });
      close();
    } catch (failure) {
      setError(String(failure));
      setLinking(false);
    }
  };
  return (
    <form
      className="flex flex-col gap-4"
      onSubmit={(event) => {
        event.preventDefault();
        void submit();
      }}
    >
      <Input
        autoFocus
        label={t("Pull request URL or number")}
        hideLabel
        placeholder={t("Pull request URL or #42")}
        value={typed}
        disabled={linking}
        error={(touched && refused && t(refused)) || error || undefined}
        onChange={(event) => {
          touch(true);
          setTyped(event.target.value);
        }}
      />
      <div className="flex justify-end gap-2">
        <Button type="button" variant="secondary" size="sm" disabled={linking} onClick={close}>
          {t("Cancel")}
        </Button>
        <Button type="submit" size="sm" disabled={linking || !!refused}>
          {t(linking ? "Linking..." : "Link")}
        </Button>
      </div>
    </form>
  );
}
