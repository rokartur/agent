// One pull request or issue (T3-127…130). A pull request has its head with the next step, and the tabs Summary, Guide,
// Timeline, Code and Artifacts; line comments drafted on the diff wait there until the review is sent. Every action that
// merges, closes, deletes or reverts is asked by Rust first; the bar under the head shows the question.
import { Button } from "@rokartur/ui/button";
import { Markdown } from "@rokartur/ui/markdown";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useMemo, useState, type UIEvent } from "react";
import { flushSync } from "react-dom";
import { useProbeInterval } from "./background-probe";
import { ForgeBots } from "./bots-session";
import { CodeTab } from "./forge-code";
import { Composer, type Mode } from "./forge-composer";
import { ItemGhost, ItemUnavailable } from "./forge-ghost";
import { PullHead } from "./forge-head";
import {
  forgeAct,
  forgeCi,
  forgeGuide,
  forgeItem,
  linkSession,
  unlinkSession,
  type ForgeAction,
  type ForgeItem,
  type ForgeKind,
  type ForgeOutcome,
  type ForgeRow,
  type ForgeScope,
  type Stop,
} from "./forge-ipc";
import { usePrivateTo, useReviewDraft } from "./forge-drafts";
import { Issue } from "./forge-issue";
import { artifactDocument, lineComments } from "./forge-model";
import { can, itemOf } from "./forge-panel-model";
import type { Act, Shown } from "./forge-panel-parts";
import { ConfirmBar, useConfirmed } from "./forge-parts";
import { ChecksLine, StackMenu, Summary } from "./forge-summary";
import { Timeline, TimelineLine } from "./forge-talk";
import { notStarted, toggleWatch, useForgeWatches } from "./forge-watch";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { openLink } from "./ipc";
import { SlidingFill } from "./sliding-fill";

export type PullRequestRef = {
  revision?: string;
  number: number;
  title: string;
  url: string;
  head: string;
  base: string;
};
type Tab = "summary" | "guide" | "timeline" | "code" | "artifacts";

export function Detail({
  session,
  scope = { session },
  kind,
  number,
  rows,
  settings,
  writes = true,
  open,
  openItem,
  back,
  onWorkOn,
  onExplain,
  handOff,
  changed,
}: {
  /** Empty for an item of a project no session works in: it cannot be linked, watched or handed to an agent. */
  session: string;
  /** Where the item is read and changed, when that is not the session. */
  scope?: ForgeScope;
  kind: ForgeKind;
  number: number;
  rows: ForgeRow[];
  settings: { review_guides: boolean } | undefined;
  /** Unset on a paired device that may only read: it shows no control that would change the item on its host. */
  writes?: boolean;
  open: (number: number) => void;
  /** Opens the item at an address beside the list, and says whether it could; else the browser does. */
  openItem?: (url: string) => boolean;
  /** The way back to the list, of an item that has the page to itself. */
  back?: () => void;
  onWorkOn?: (pr: PullRequestRef) => void;
  onExplain?: (pr: PullRequestRef) => void;
  /** Puts a task for the agent in the session's composer. */
  handOff?: (text: string) => void;
  /** Runs after an action, for a list that is not read through the session. */
  changed?: () => void;
}) {
  const t = useTranslation();
  const place = "project" in scope ? scope.project : session;
  const key = ["forge-item", place, kind, number];
  // Read again every minute, so a push made while the review is open is noticed. A pause of the background activity
  // profile holds that repeat alone: opening the item and everything done on it still read at once.
  const every = useProbeInterval(key, 60_000);
  const read = useQuery({ queryKey: key, queryFn: () => forgeItem(scope, kind, number), refetchInterval: every });
  const client = useQueryClient();
  const [chosen, showTab] = useState<Tab>("summary");
  const [loaded, setShown] = useState<ForgeItem>();
  const shown = useMemo(() => (loaded && !writes ? { ...loaded, can: [] } : loaded), [loaded, writes]);
  const page = (shown && itemOf(shown).url) || `${place}#${number}`;
  const review = useReviewDraft(page, usePrivateTo(session));
  const [tour, setTour] = useState<{ head: string; stops: Stop[] }>();
  const guide = tour?.stops ?? [];
  const [stop, setStop] = useState(0);
  const [walking, setWalking] = useState(false);
  const [composing, setComposing] = useState(false);
  const [mode, setMode] = useState<Mode>();
  const [scrolled, setScrolled] = useState(false);
  /** The commit whose diff the Code tab shows; empty for the whole change. */
  const [commit, setCommit] = useState("");
  const state = useConfirmed();
  const watches = useForgeWatches();
  // What is shown stays on the commit it was loaded at: a newer head waits behind "Load new commits".
  useEffect(() => {
    if (read.data && (!loaded || loaded.head === read.data.head)) setShown(read.data);
  }, [read.data, loaded]);
  const refresh = () => {
    changed?.();
    return Promise.all([
      client.invalidateQueries({ queryKey: key }),
      client.invalidateQueries({ queryKey: ["forge", place] }),
      client.invalidateQueries({ queryKey: ["forge-links", session] }),
    ]);
  };
  const request = (action: ForgeAction, taken?: (outcome: ForgeOutcome) => void, sure?: boolean) =>
    state.run(
      (token) =>
        forgeAct(scope, kind, number, action, token).catch((error: unknown) => {
          // A refusal may be news, as a push that came in meanwhile: read it now, so "Load new commits" is there.
          void client.invalidateQueries({ queryKey: key });
          throw error;
        }),
      async (outcome) => {
        if (outcome.done || outcome.posted > 0) taken?.(outcome);
        await refresh();
      },
      sure,
    );
  const act: Act = (action, taken) => request(action, taken);
  if (!shown) {
    const known = { kind, number, row: rows.find((row) => row.number === number), back };
    if (!read.isError) return <ItemGhost {...known} scope={scope} />;
    return (
      <ItemUnavailable
        {...known}
        session={session}
        error={String(read.error)}
        busy={read.isFetching}
        retry={() => void read.refetch()}
      />
    );
  }
  const setGuide = (stops: Stop[]) => setTour({ head: shown.head, stops });
  const fields = itemOf(shown);
  const stale = read.data !== undefined && read.data.head !== shown.head;
  const pr: PullRequestRef = {
    revision: shown.head,
    number,
    title: fields.title ?? "",
    url: fields.url ?? "",
    head: fields.headRefName ?? "",
    base: fields.baseRefName ?? "",
  };
  const linkIt = () =>
    state.run(async () => {
      await (shown.linked ? unlinkSession(session, kind, number) : linkSession(session, kind, number));
      await refresh();
      return { done: true, confirm: null, message: "" };
    });
  // Rust refuses a watch it cannot keep, with why: the bar shows that, and says so when a pull request merged meanwhile.
  const watchIt = () =>
    state.run(async () => {
      const on = !shown.watching;
      try {
        const result = await toggleWatch(client, session, number, on);
        // A watch belongs to a linked pull request, which the session's list shows with its status.
        if (on && result.watching && !shown.linked) await linkSession(session, kind, number);
        return { done: true, confirm: null, message: notStarted(on, result) };
      } finally {
        await refresh();
      }
    });
  const watchNote = kind === "pull_requests" && watches.note(session, number);
  const bars = (
    <>
      {watchNote && (
        <p role="status" aria-label={t("Watch status")} className="text-xs text-secondary">
          {watchNote}
        </p>
      )}
      {stale && (
        <div
          role="alert"
          className="flex items-center gap-2 rounded-panel border border-warning/32 bg-warning/4 px-3.5 py-2.5 text-xs"
        >
          <Icon name="triangle-alert" className="size-4 flex-none text-warning" />
          <span className="min-w-0 flex-1 text-secondary">
            {t("New commits were pushed. A merge or review still applies to {sha}.", { sha: shown.head.slice(0, 7) })}
          </span>
          <Button
            variant="secondary"
            size="sm"
            className="h-6 min-h-6 flex-none rounded-md px-2 text-xs"
            onClick={() => setShown(read.data)}
          >
            {t("Load new commits")}
          </Button>
        </div>
      )}
      <ConfirmBar state={state} />
    </>
  );
  const link = session ? () => void linkIt() : undefined;
  const bots = session && (
    <ForgeBots session={session} kind={kind === "issues" ? "issue" : "pr"} number={number} title={fields.title ?? ""} />
  );
  const panel: Shown = { session, scope, number, page, shown, busy: state.busy, act, handOff };
  if (kind === "issues")
    return (
      <article aria-label={`#${number}`} className="relative flex min-h-0 min-w-0 flex-1 flex-col bg-background">
        <Issue
          {...panel}
          bots={bots}
          back={back}
          link={link}
          refresh={() => void refresh()}
          review={review}
          follow={(url) => {
            if (!openItem?.(url)) void openLink(session, url);
          }}
        >
          {bars}
        </Issue>
      </article>
    );
  const stops = tour?.head === shown.head ? guide : [];
  const setTab = (next: Tab) => {
    showTab(next);
    setScrolled(false);
  };
  // Folding gives the text the head's height back, so less than that much would scroll it straight to the top again. The
  // scroll takes the height off, and the lines being read stay in place.
  const scroll = (event: UIEvent<HTMLElement>) => {
    const view = event.target as HTMLElement;
    if (view.clientHeight * 2 < event.currentTarget.clientHeight) return;
    const high = event.currentTarget.parentElement!.querySelector<HTMLElement>("[data-head-whole]")!.offsetHeight;
    if (view.scrollTop > high + 32 && !scrolled) {
      const before = view.getBoundingClientRect().top;
      flushSync(() => setScrolled(true));
      view.scrollTop += view.getBoundingClientRect().top - before;
    } else if (view.scrollTop < 4) setScrolled(false);
  };
  const tabs: [Tab, string][] = [["summary", "Summary"]];
  if (settings?.review_guides) tabs.push(["guide", "Guide"]);
  tabs.push(["timeline", "Timeline"]);
  if (shown.patch || fields.patchError) tabs.push(["code", "Code"]);
  if (shown.artifacts.length > 0) tabs.push(["artifacts", "Artifacts"]);
  // New commits may take away what a tab showed.
  const tab = tabs.some(([id]) => id === chosen) ? chosen : "summary";
  const started =
    lineComments(review.draft.comments).length > 0 || (mode === "review" && review.draft.text.trim() !== "");
  return (
    <article aria-label={`#${number}`} className="relative flex min-h-0 min-w-0 flex-1 flex-col bg-background">
      <PullHead
        {...panel}
        // A stop of the guide is read in the diff, which needs the room.
        folded={scrolled || (tab === "code" && walking && stops.length > 0)}
        stale={stale}
        back={back}
        stack={<StackMenu scope={scope} number={number} rows={rows} open={open} refresh={refresh} />}
        showCode={() => setTab("code")}
        link={link}
        watch={session ? () => void watchIt() : undefined}
        refresh={() => void refresh()}
        actSure={(action) => request(action, undefined, true)}
        workOn={onWorkOn && (() => onWorkOn(pr))}
        explain={onExplain && (() => onExplain(pr))}
        finish={
          started
            ? () => {
                setMode("review");
                setComposing(true);
              }
            : undefined
        }
      />
      <div className="flex flex-none flex-col gap-2 px-4 not-empty:pb-3">{bars}</div>
      <div className="flex flex-none flex-wrap items-center gap-2 border-y border-border/60 px-4 py-2">
        <div role="tablist" aria-label={t("View")} className="segments">
          <SlidingFill of={tab} />
          {tabs.map(([id, name]) => (
            <button
              key={id}
              data-key={id}
              type="button"
              role="tab"
              aria-selected={tab === id}
              onClick={() => setTab(id)}
            >
              {t(name)}
            </button>
          ))}
        </div>
        <span className="ml-auto flex min-w-0">
          {tab === "summary" && <ChecksLine {...panel} />}
          {tab === "timeline" && <TimelineLine shown={shown} />}
        </span>
      </div>
      <div className="flex min-h-0 flex-1 flex-col" onScrollCapture={scroll}>
        {tab === "summary" && <Summary {...panel} bots={bots} />}
        {tab === "timeline" && (
          <Timeline
            {...panel}
            openCommit={
              can(shown, "commit_diff")
                ? (oid) => {
                    setCommit(oid);
                    setTab("code");
                  }
                : undefined
            }
          />
        )}
        {tab === "code" && (
          <CodeTab
            {...panel}
            commit={commit}
            setCommit={setCommit}
            drafts={review.draft.comments}
            setDrafts={(comments) => review.change({ comments })}
            guide={walking ? stops : []}
            at={stop}
            setAt={setStop}
            leave={() => setWalking(false)}
          />
        )}
        {tab === "artifacts" && (
          <div className="flex min-h-0 flex-1 flex-col px-4 py-3">
            <Artifacts scope={scope} number={number} paths={shown.artifacts} />
          </div>
        )}
        {tab === "guide" && (
          <div className="flex min-h-0 flex-1 flex-col px-4 py-3">
            <GuideTab
              scope={scope}
              number={number}
              guide={guide}
              setGuide={setGuide}
              head={shown.head}
              pending={stale}
              stale={stale || tour?.head !== shown.head}
              go={(at) => {
                setCommit("");
                setStop(at);
                setWalking(true);
                setTab("code");
              }}
            />
          </div>
        )}
      </div>
      <Composer {...panel} review={review} open={composing} onOpenChange={setComposing} mode={mode} setMode={setMode} />
    </article>
  );
}

/** Review guides (beta): the tour's stops as a list; a stop opens on its line in the Code tab. */
function GuideTab({
  scope,
  number,
  guide,
  setGuide,
  head,
  pending,
  stale,
  go,
}: {
  scope: ForgeScope;
  number: number;
  guide: Stop[];
  setGuide: (stops: Stop[]) => void;
  head: string;
  pending: boolean;
  stale: boolean;
  go: (at: number) => void;
}) {
  const t = useTranslation();
  const [writing, setWriting] = useState(false);
  const [error, setError] = useState("");
  const write = async () => {
    setWriting(true);
    try {
      setGuide(await forgeGuide(scope, number, head));
      setError("");
    } catch (failure) {
      setError(String(failure));
    }
    setWriting(false);
  };
  return (
    <div className="flex min-h-0 flex-1 flex-col gap-2 overflow-y-auto">
      <div className="flex items-center gap-2">
        <Button variant="secondary" disabled={writing || pending} onClick={() => void write()}>
          {t(writing ? "Writing the guide..." : guide.length > 0 ? "Rewrite guide" : "Write guide")}
        </Button>
        {stale && guide.length > 0 && (
          <span className="text-xs text-warning">{t("New commits were pushed since this guide was written.")}</span>
        )}
        {error && <span className="text-sm text-danger">{error}</span>}
      </div>
      <ol aria-label={t("Guide")} className="flex flex-col gap-1 text-sm">
        {guide.map((stop, at) => (
          <li key={at}>
            <button
              className="w-full rounded-md px-2 py-1 text-left transition-colors enabled:hover:bg-hover enabled:active:bg-surface-pressed disabled:opacity-50"
              disabled={stale}
              onClick={() => go(at)}
            >
              <span className="text-xs text-secondary">{`${stop.path}:${stop.line}`}</span>
              <br />
              {/^Look closely:/i.test(stop.note) ? (
                <>
                  <strong className="text-warning">{t("Look closely")}</strong> {stop.note.slice(13).trim()}
                </>
              ) : (
                stop.note
              )}
            </button>
          </li>
        ))}
      </ol>
    </div>
  );
}

/** The pull request's Markdown and HTML files. HTML opens as source; its preview runs in a frame with no network. */
function Artifacts({ scope, number, paths }: { scope: ForgeScope; number: number; paths: string[] }) {
  const t = useTranslation();
  return (
    <ul aria-label={t("Artifacts")} className="flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto">
      {paths.map((path) => (
        <Artifact key={path} scope={scope} number={number} path={path} />
      ))}
    </ul>
  );
}

function Artifact({ scope, number, path }: { scope: ForgeScope; number: number; path: string }) {
  const t = useTranslation();
  const [open, setOpen] = useState(false);
  const html = /\.html?$/i.test(path);
  const [preview, setPreview] = useState(!html);
  const read = useQuery({
    queryKey: ["forge-artifact", scope, number, path],
    queryFn: () => forgeCi(scope, number, { type: "artifact", path }),
    enabled: open,
  });
  return (
    <li className="flex flex-col gap-1 rounded-panel border border-border bg-surface p-2">
      <span className="flex items-center gap-2 text-sm">
        <button className="flex-1 truncate text-left" aria-expanded={open} onClick={() => setOpen(!open)}>
          {path}
        </button>
        {open && (
          <span role="group" aria-label={path} className="flex gap-1">
            <Button variant="ghost" size="sm" aria-pressed={!preview} onClick={() => setPreview(false)}>
              {t("Source")}
            </Button>
            <Button variant="ghost" size="xs" aria-pressed={preview} onClick={() => setPreview(true)}>
              {t("Preview")}
            </Button>
          </span>
        )}
      </span>
      {open && read.isError && <p className="text-sm text-danger">{String(read.error)}</p>}
      {open &&
        read.data !== undefined &&
        !html &&
        (preview ? (
          <Markdown text={read.data} smooth={false} />
        ) : (
          <pre className="overflow-auto whitespace-pre-wrap text-xs">{read.data}</pre>
        ))}
      {open && read.data !== undefined && html && (
        <iframe
          title={path}
          sandbox="allow-scripts"
          referrerPolicy="no-referrer"
          srcDoc={artifactDocument(read.data, preview)}
          className="h-96 w-full rounded-control border border-border"
        />
      )}
    </li>
  );
}
