// One pull request or issue (T3-127…130). A pull request has its head with the next step, and the tabs Summary, Timeline,
// Code, Artifacts and Guide; line comments drafted on the diff wait there until the review is sent. Every action that
// merges, closes, deletes or reverts is asked by Rust first; the bar under the head shows the question.
import { Badge } from "@rokartur/ui/badge";
import { Button } from "@rokartur/ui/button";
import {
  DiffReviewBody,
  DiffReviewRoot,
  DiffReviewTitle,
  DiffReviewToolbar,
  parsePatch,
  type DiffComment,
} from "@rokartur/ui/diff-review";
import { DropdownMenuPanel, DropdownMenuRoot, DropdownMenuTrigger } from "@rokartur/ui/dropdown-menu";
import { Markdown } from "@rokartur/ui/markdown";
import { Tabs, TabsList, TabsTrigger } from "@rokartur/ui/tabs";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { DiffVoice } from "./review-voice";
import { useEffect, useMemo, useState, useRef, type ReactNode, type UIEvent } from "react";
import { useProbeInterval } from "./background-probe";
import { ForgeBots } from "./bots-session";
import { Composer } from "./forge-composer";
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
  type Stop,
} from "./forge-ipc";
import { useReviewDraft } from "./forge-drafts";
import { artifactDocument, isWeb } from "./forge-model";
import { can, isClosed, itemOf } from "./forge-panel-model";
import { GlyphButton, Removable, type Act, type Shown } from "./forge-panel-parts";
import { Body, ConfirmBar, Field, Pick, useConfirmed } from "./forge-parts";
import { BodyEditor, ChecksLine, Labels, StackMenu, Summary } from "./forge-summary";
import { CommentList, CommentsError, Timeline, TimelineLine } from "./forge-talk";
import { notStarted, toggleWatch, useForgeWatches } from "./forge-watch";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { openLink, type SessionInfo } from "./ipc";

export type PullRequestRef = {
  revision?: string;
  number: number;
  title: string;
  url: string;
  head: string;
  base: string;
};
type Tab = "summary" | "timeline" | "code" | "artifacts" | "guide";

export function Detail({
  session,
  kind,
  number,
  rows,
  settings,
  writes = true,
  open,
  back,
  onWorkOn,
  onExplain,
  handOff,
}: {
  session: string;
  kind: ForgeKind;
  number: number;
  rows: ForgeRow[];
  settings: { review_guides: boolean } | undefined;
  /** Unset on a paired device that may only read: it shows no control that would change the item on its host. */
  writes?: boolean;
  open: (number: number) => void;
  /** The way back to the list, of an item that has the page to itself. */
  back?: () => void;
  onWorkOn?: (pr: PullRequestRef) => void;
  onExplain?: (pr: PullRequestRef) => void;
  /** Puts a task for the agent in the session's composer. */
  handOff?: (text: string) => void;
}) {
  const t = useTranslation();
  const key = ["forge-item", session, kind, number];
  // Read again every minute, so a push made while the review is open is noticed. A pause of the background activity
  // profile holds that repeat alone: opening the item and everything done on it still read at once.
  const every = useProbeInterval(key, 60_000);
  const read = useQuery({ queryKey: key, queryFn: () => forgeItem(session, kind, number), refetchInterval: every });
  const client = useQueryClient();
  const [tab, showTab] = useState<Tab>("summary");
  const [loaded, setShown] = useState<ForgeItem>();
  const shown = useMemo(() => (loaded && !writes ? { ...loaded, can: [] } : loaded), [loaded, writes]);
  const owner = client.getQueryData<SessionInfo[]>(["sessions"])?.find((row) => row.id === session);
  // One the app does not know yet counts as private. The flag comes with the agent's start, the command before it.
  const ordinary = owner !== undefined && !owner.private && !owner.command.includes("--no-session");
  const review = useReviewDraft((shown && itemOf(shown).url) || `${session}#${number}`, ordinary ? undefined : session);
  const [tour, setTour] = useState<{ head: string; stops: Stop[] }>();
  const guide = tour?.stops ?? [];
  const [stop, setStop] = useState(0);
  const [checksOpen, openChecks] = useState(false);
  const [newest, setNewest] = useState(true);
  const [scrolled, setScrolled] = useState(false);
  const state = useConfirmed();
  const watches = useForgeWatches();
  // What is shown stays on the commit it was loaded at: a newer head waits behind "Load new commits".
  useEffect(() => {
    if (read.data && (!loaded || loaded.head === read.data.head)) setShown(read.data);
  }, [read.data, loaded]);
  const refresh = () =>
    Promise.all([
      client.invalidateQueries({ queryKey: key }),
      client.invalidateQueries({ queryKey: ["forge", session] }),
      client.invalidateQueries({ queryKey: ["forge-links", session] }),
    ]);
  const request = (action: ForgeAction, taken?: (outcome: ForgeOutcome) => void, sure?: boolean) =>
    state.run(
      (token) =>
        forgeAct(session, kind, number, action, token).catch((error: unknown) => {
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
  if (!shown)
    return (
      <div className="flex flex-1 flex-col items-start gap-2 p-4 text-sm">
        {back && <GlyphButton icon="arrow-left" size={16} label={t("Back to the list")} onClick={back} />}
        {read.isError && <p className="whitespace-pre-wrap text-danger">{String(read.error)}</p>}
      </div>
    );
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
  const link = () =>
    state.run(async () => {
      await (shown.linked ? unlinkSession(session, kind, number) : linkSession(session, kind, number));
      await refresh();
      return { done: true, confirm: null, message: "" };
    });
  // Rust refuses a watch it cannot keep, with why: the bar shows that, and says so when a pull request merged meanwhile.
  const watch = () =>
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
        <div role="alert" className="flex items-center gap-2 rounded-panel bg-accent-subtle p-2 pl-3 text-sm">
          <span className="flex-1">{t("New commits were pushed. Load them before you merge or send a review.")}</span>
          <Button variant="secondary" size="sm" onClick={() => setShown(read.data)}>
            {t("Load new commits")}
          </Button>
        </div>
      )}
      <ConfirmBar state={state} />
      <ForgeBots
        session={session}
        kind={kind === "issues" ? "issue" : "pr"}
        number={number}
        title={fields.title ?? ""}
      />
    </>
  );
  const panel: Shown = { session, number, shown, busy: state.busy, act };
  if (kind === "issues")
    return (
      <article aria-label={`#${number}`} className="flex min-h-0 min-w-0 flex-1 flex-col gap-3">
        <Issue {...panel} back={back} link={() => void link()}>
          {bars}
        </Issue>
      </article>
    );
  const stops = tour?.head === shown.head ? guide : [];
  const setTab = (next: Tab) => {
    showTab(next);
    setScrolled(false);
  };
  // Folding gives the text the head's height back, so less than that much would scroll it straight to the top again.
  const scroll = (event: UIEvent<HTMLElement>) => {
    const view = event.target as HTMLElement;
    if (view.clientHeight * 2 < event.currentTarget.clientHeight) return;
    const high = event.currentTarget.parentElement!.querySelector<HTMLElement>("[data-head-whole]")!.offsetHeight;
    if (view.scrollTop > high + 32) setScrolled(true);
    else if (view.scrollTop < 4) setScrolled(false);
  };
  const segment = (id: Tab, name: string) => (
    <TabsTrigger value={id} onClick={() => setTab(id)}>
      {t(name)}
    </TabsTrigger>
  );
  return (
    <article aria-label={`#${number}`} className="relative flex min-h-0 min-w-0 flex-1 flex-col bg-background">
      <PullHead
        {...panel}
        // A stop of the guide is read in the diff, which needs the room.
        folded={scrolled || (tab === "code" && stops.length > 0)}
        stale={stale}
        back={back}
        stack={<StackMenu session={session} number={number} rows={rows} open={open} refresh={refresh} />}
        showCode={() => setTab("code")}
        link={() => void link()}
        watch={() => void watch()}
        refresh={() => void refresh()}
        actSure={(action) => request(action, undefined, true)}
        workOn={onWorkOn && (() => onWorkOn(pr))}
        explain={onExplain && (() => onExplain(pr))}
        handOff={handOff}
      />
      <div className="flex flex-none flex-col gap-2 px-4 not-empty:pb-3">{bars}</div>
      <div className="flex flex-none items-center justify-between gap-2 border-t border-border-subtle px-4 py-2">
        <Tabs value={tab} className="flex min-w-0">
          <TabsList aria-label={t("View")}>
            {segment("summary", "Summary")}
            {segment("timeline", "Timeline")}
            {segment("code", "Code")}
            {segment("artifacts", "Artifacts")}
            {settings?.review_guides && segment("guide", "Guide")}
          </TabsList>
        </Tabs>
        {tab === "summary" && <ChecksLine shown={shown} onClick={() => openChecks(!checksOpen)} />}
        {tab === "timeline" && <TimelineLine shown={shown} newest={newest} turn={() => setNewest(!newest)} />}
      </div>
      <div className="flex min-h-0 flex-1 flex-col" onScrollCapture={scroll}>
        {tab === "summary" && <Summary {...panel} checksOpen={checksOpen} openChecks={openChecks} />}
        {tab === "timeline" && <Timeline {...panel} newest={newest} />}
        {tab === "code" && (
          <div className="flex min-h-0 flex-1 flex-col px-4 pb-3">
            <Code
              session={session}
              number={number}
              shown={shown}
              drafts={review.draft.comments}
              setDrafts={(comments) => review.change({ comments })}
              guide={stops}
              setGuide={setGuide}
              at={stop}
              setAt={setStop}
              act={act}
            />
          </div>
        )}
        {tab === "artifacts" && (
          <div className="flex min-h-0 flex-1 flex-col px-4 pb-3">
            <Artifacts session={session} number={number} paths={shown.artifacts} />
          </div>
        )}
        {tab === "guide" && (
          <div className="flex min-h-0 flex-1 flex-col px-4 pb-3">
            <GuideTab
              session={session}
              number={number}
              guide={guide}
              setGuide={setGuide}
              head={shown.head}
              pending={stale}
              stale={stale || tour?.head !== shown.head}
              go={(at) => {
                setStop(at);
                setTab("code");
              }}
            />
          </div>
        )}
      </div>
      <Composer {...panel} review={review} />
    </article>
  );
}

function Issue({
  back,
  link,
  children,
  ...panel
}: Shown & { back?: () => void; link: () => void; children: ReactNode }) {
  const { session, number, shown, busy, act } = panel;
  const t = useTranslation();
  const [draft, setDraft] = useState<string>();
  const fields = itemOf(shown);
  const url = fields.url ?? "";
  const closed = isClosed(shown);
  const more: { label: string; onSelect: () => void; separatorBefore?: boolean }[] = [];
  if (!closed && can(shown, "close")) {
    more.push({ label: t("Close"), onSelect: () => void act({ type: "close" }) });
    if (shown.provider === "github")
      more.push({
        label: t("Close as not planned"),
        onSelect: () => void act({ type: "close", reason: "not planned" }),
      });
  }
  if (shown.state === "CLOSED" && can(shown, "reopen"))
    more.push({ label: t("Reopen"), onSelect: () => void act({ type: "reopen" }) });
  if (isWeb(url))
    more.push({
      label: t("Copy link"),
      separatorBefore: more.length > 0,
      onSelect: () => void navigator.clipboard.writeText(url),
    });
  return (
    <>
      <header className="flex flex-wrap items-center gap-2">
        {back && <GlyphButton icon="arrow-left" size={16} label={t("Back to the list")} onClick={back} />}
        <span className="text-secondary">#{number}</span>
        <h2 className="min-w-48 flex-1 truncate text-lg font-semibold">{fields.title}</h2>
        {closed && <Badge>{t("Closed")}</Badge>}
        <Button variant="secondary" onClick={link} disabled={shown.linked}>
          {t(shown.linked ? "Linked to this session" : "Link to this session")}
        </Button>
        {shown.linked && (
          <Button variant="ghost" onClick={link}>
            {t("Unlink")}
          </Button>
        )}
        {isWeb(url) && (
          <Button variant="ghost" onClick={() => void openLink(session, url)}>
            {t(shown.provider === "github" ? "Open on GitHub" : "Open on host")}
          </Button>
        )}
        {more.length > 0 && (
          <DropdownMenuRoot>
            <DropdownMenuTrigger label={t("More")} />
            <DropdownMenuPanel items={more} />
          </DropdownMenuRoot>
        )}
      </header>
      {children}
      <div className="flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto">
        {can(shown, "edit") && (
          <Field
            label={t("Title")}
            initial={fields.title ?? ""}
            action={t("Rename")}
            busy={busy}
            send={(title, taken) => act({ type: "rename", title }, taken)}
          />
        )}
        {can(shown, "states") && (fields.states?.length ?? 0) > 0 && (
          <span>
            <Pick
              label={t("Issue state")}
              value={fields.stateName ?? ""}
              options={(fields.states ?? []).map((each) => each.name)}
              onChange={(name) => {
                if (!busy && name !== fields.stateName) void act({ type: "set_state", name });
              }}
            />
          </span>
        )}
        {draft !== undefined ? (
          <BodyEditor draft={draft} change={setDraft} busy={busy} act={act} />
        ) : (
          <div className="flex flex-col gap-1">
            <Body session={session} text={fields.body ?? ""} />
            {can(shown, "edit") && (
              <span>
                <Button variant="ghost" size="sm" onClick={() => setDraft(fields.body ?? "")}>
                  {t("Edit description")}
                </Button>
              </span>
            )}
          </div>
        )}
        <Removable
          label="Assignees"
          none="none"
          names={(fields.assignees ?? []).map((each) => each.login ?? "").filter(Boolean)}
          busy={busy}
          remove={can(shown, "assignees") ? (login) => act({ type: "remove_assignee", login }) : undefined}
        />
        {can(shown, "assignees") && (
          <Field
            label={t("Assignee")}
            action={t("Assign")}
            busy={busy}
            send={(login, taken) => act({ type: "add_assignee", login }, taken)}
          />
        )}
        <Labels shown={shown} busy={busy} act={act} />
        <CommentsError shown={shown} />
        <CommentList {...panel} />
        {can(shown, "comment") && (
          <Field
            label={t("Comment")}
            action={t("Comment")}
            busy={busy}
            send={(body, taken) => act({ type: "comment", body }, taken)}
          />
        )}
      </div>
    </>
  );
}

/** The diff with line comments drafted on it, files marked viewed, and the guide's stops one at a time. */
function Code({
  session,
  number,
  shown,
  drafts,
  setDrafts,
  guide,
  setGuide,
  at,
  setAt,
  act,
}: {
  session: string;
  number: number;
  shown: ForgeItem;
  drafts: DiffComment[];
  setDrafts: (drafts: DiffComment[]) => void;
  guide: Stop[];
  setGuide: (stops: Stop[]) => void;
  at: number;
  setAt: (at: number) => void;
  act: Act;
}) {
  const t = useTranslation();
  const container = useRef<HTMLDivElement>(null);
  const files = useMemo(() => parsePatch(shown.patch), [shown.patch]);
  const [writing, setWriting] = useState(false);
  const [error, setError] = useState("");
  const start = async () => {
    setWriting(true);
    try {
      setGuide(await forgeGuide(session, number, shown.head));
      setAt(0);
      setError("");
    } catch (failure) {
      setError(String(failure));
    }
    setWriting(false);
  };
  const stop = guide[at];
  const comments: DiffComment[] = [
    ...drafts,
    ...(stop
      ? [
          {
            id: `guide-${at}`,
            path: stop.path,
            side: "new" as const,
            startSide: "new" as const,
            lines: { start: stop.line, end: stop.line },
            excerpt: "",
            text: stop.note,
            createdAt: 0,
            author: { name: t("Guide") },
            readOnly: true,
          },
        ]
      : []),
  ];
  useEffect(() => {
    if (stop) document.querySelector("[data-slot=diff-review-comment]")?.scrollIntoView({ block: "center" });
  }, [stop]);
  const { files: fileList, changedSinceViewed } = itemOf(shown);
  const paths = (fileList ?? []).map((file) => file.path);
  return (
    <div ref={container} className="flex min-h-0 flex-1 flex-col gap-2">
      <DiffVoice container={container} />
      {stop ? (
        <div className="flex items-center gap-2 text-sm">
          <Button variant="ghost" disabled={at === 0} onClick={() => setAt(at - 1)}>
            {t("Previous")}
          </Button>
          <span
            role="status"
            className="flex-1 truncate"
          >{`Stop ${at + 1}/${guide.length}: ${stop.path}:${stop.line}`}</span>
          <Button variant="ghost" disabled={at + 1 === guide.length} onClick={() => setAt(at + 1)}>
            {t("Next")}
          </Button>
        </div>
      ) : (
        <div className="flex items-center gap-2">
          <Button variant="secondary" disabled={writing} onClick={() => void start()}>
            {writing ? "Writing the guide..." : "Guide me through it"}
          </Button>
          {error && <span className="text-sm text-danger">{error}</span>}
        </div>
      )}
      {shown.can.includes("viewed") && paths.length > 0 && (
        <details>
          <summary className="text-xs text-secondary">{`Viewed ${shown.viewed.length}/${paths.length} files`}</summary>
          <ul aria-label={t("Files viewed")} className="flex max-h-40 flex-col overflow-y-auto text-sm">
            {paths.map((path) => (
              <li key={path}>
                <label className="flex items-center gap-2">
                  <input
                    type="checkbox"
                    checked={shown.viewed.includes(path)}
                    onChange={(event) => void act({ type: "viewed", path, viewed: event.target.checked })}
                  />
                  <span className="truncate">{path}</span>
                  {changedSinceViewed?.includes(path) && <span className="text-xs text-secondary">Changed</span>}
                </label>
              </li>
            ))}
          </ul>
        </details>
      )}
      {itemOf(shown).patchError && (
        <p role="alert" className="text-sm whitespace-pre-wrap text-danger">
          {itemOf(shown).patchError}
        </p>
      )}
      <DiffReviewRoot
        files={files}
        readOnly={!shown.can.includes("line_comments") || isClosed(shown)}
        comments={comments}
        onCommentsChange={(next) => setDrafts(next.filter((comment) => !comment.id.startsWith("guide-")))}
        author={{ name: t("You") }}
        className="min-h-0 flex-1"
      >
        <DiffReviewToolbar>
          <DiffReviewTitle />
        </DiffReviewToolbar>
        <DiffReviewBody />
      </DiffReviewRoot>
    </div>
  );
}

/** Review guides (beta): the tour's stops as a list; a stop opens on its line in the Code tab. */
function GuideTab({
  session,
  number,
  guide,
  setGuide,
  head,
  pending,
  stale,
  go,
}: {
  session: string;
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
      setGuide(await forgeGuide(session, number, head));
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
          {writing ? "Writing the guide..." : guide.length > 0 ? "Rewrite guide" : "Write guide"}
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
                  <strong className="text-warning">Look closely</strong> {stop.note.slice(13).trim()}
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
function Artifacts({ session, number, paths }: { session: string; number: number; paths: string[] }) {
  const t = useTranslation();
  if (paths.length === 0)
    return (
      <div className="flex flex-1 flex-col items-center justify-center gap-2 text-sm font-medium">
        <Icon name="file-text" className="size-5 text-muted" />
        {t("No artifacts for this revision")}
      </div>
    );
  return (
    <ul aria-label="Artifacts" className="flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto">
      {paths.map((path) => (
        <Artifact key={path} session={session} number={number} path={path} />
      ))}
    </ul>
  );
}

function Artifact({ session, number, path }: { session: string; number: number; path: string }) {
  const t = useTranslation();
  const [open, setOpen] = useState(false);
  const html = /\.html?$/i.test(path);
  const [preview, setPreview] = useState(!html);
  const read = useQuery({
    queryKey: ["forge-artifact", session, number, path],
    queryFn: () => forgeCi({ session }, number, { type: "artifact", path }),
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
            <Button variant="ghost" size="xs" aria-pressed={!preview} onClick={() => setPreview(false)}>
              Source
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
