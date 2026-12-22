// One pull request or issue (T3-127…130): Summary, Timeline, Code, Artifacts and Guide, the checks with their logs,
// the stack, line comments drafted on the diff until the review is sent, and the actions menu. Every action that
// merges, closes, deletes or reverts is asked by Rust first; the bar under the header shows the question.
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
import { Popover, PopoverContent, PopoverTrigger } from "@rokartur/ui/popover";
import { Textarea } from "@rokartur/ui/textarea";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { CommentVoice, DiffVoice } from "./review-voice";
import { useEffect, useMemo, useState, useRef } from "react";
import { useProbeInterval } from "./background-probe";
import { ForgeBots } from "./bots-session";
import {
  forgeAct,
  forgeCi,
  forgeGuide,
  forgeItem,
  forgeStack,
  linkSession,
  unlinkSession,
  type ForgeAction,
  type ForgeItem,
  type ForgeKind,
  type ForgeRow,
  type ForgeSettings,
  type ForgeStackOutcome,
  type Stop,
} from "./forge-ipc";
import { artifactDocument, checksSummary, isWeb, lineComments } from "./forge-model";
import { Body, ConfirmBar, Field, KindTab, useConfirmed, type Confirmed } from "./forge-parts";
import { notStarted, toggleWatch, useForgeWatches } from "./forge-watch";
import { openLink } from "./ipc";

// The fields of the host's JSON the page reads; a host leaves out what a repository lacks.
type Login = { login?: string };
type GhComment = {
  id?: string;
  author?: Login;
  body?: string;
  reactionGroups?: { content: string; users?: { totalCount: number } }[];
};
type GhThread = {
  id: string;
  isResolved: boolean;
  path: string;
  line: number | null;
  comments?: { nodes?: { author?: Login; body: string }[] };
};
type GhItem = {
  number: number;
  title?: string;
  body?: string;
  url?: string;
  author?: Login;
  headRefName?: string;
  baseRefName?: string;
  isDraft?: boolean;
  isCrossRepository?: boolean;
  maintainerCanModify?: boolean;
  reviewRequests?: Login[];
  labels?: { name: string }[];
  comments?: GhComment[];
  threads?: GhThread[] | null;
  changedSinceViewed?: string[];
  files?: { path: string }[];
};

export type PullRequestRef = {
  revision?: string;
  number: number;
  title: string;
  url: string;
  head: string;
  base: string;
};
type Act = (action: ForgeAction) => Promise<void>;
type Tab = "summary" | "timeline" | "code" | "artifacts" | "guide";
/** A host that names no state means an open one. */
const isClosed = (shown: ForgeItem) => shown.state === "MERGED" || shown.state === "CLOSED";
const REACTIONS: [content: string, shown: string][] = [
  ["+1", "+1"],
  ["-1", "-1"],
  ["laugh", "Laugh"],
  ["hooray", "Hooray"],
  ["confused", "Confused"],
  ["heart", "Heart"],
  ["rocket", "Rocket"],
  ["eyes", "Eyes"],
];

export function Detail({
  session,
  kind,
  number,
  rows,
  settings,
  open,
  onWorkOn,
  onExplain,
}: {
  session: string;
  kind: ForgeKind;
  number: number;
  rows: ForgeRow[];
  settings: Pick<ForgeSettings, "review_guides"> | undefined;
  open: (number: number) => void;
  onWorkOn?: (pr: PullRequestRef) => void;
  onExplain?: (pr: PullRequestRef) => void;
}) {
  const key = ["forge-item", session, kind, number];
  // Read again every minute, so a push made while the review is open is noticed. A pause of the background activity
  // profile holds that repeat alone: opening the item and everything done on it still read at once.
  const every = useProbeInterval(key, 60_000);
  const read = useQuery({ queryKey: key, queryFn: () => forgeItem(session, kind, number), refetchInterval: every });
  const client = useQueryClient();
  const [tab, setTab] = useState<Tab>("summary");
  const [shown, setShown] = useState<ForgeItem>();
  const [drafts, setDrafts] = useState<DiffComment[]>([]);
  const [tour, setTour] = useState<{ head: string; stops: Stop[] }>();
  const guide = tour?.stops ?? [];
  const [stop, setStop] = useState(0);
  const state = useConfirmed();
  const watches = useForgeWatches();
  // What is shown stays on the commit it was loaded at: a newer head waits behind "Load new commits".
  useEffect(() => {
    if (read.data && (!shown || shown.head === read.data.head)) setShown(read.data);
  }, [read.data, shown]);
  const refresh = () =>
    Promise.all([
      client.invalidateQueries({ queryKey: key }),
      client.invalidateQueries({ queryKey: ["forge", session] }),
      client.invalidateQueries({ queryKey: ["forge-links", session] }),
    ]);
  const act: Act = (action) =>
    state.run(
      (token) => forgeAct(session, kind, number, action, token),
      async () => {
        await refresh();
      },
    );
  if (read.isError && !shown)
    return <p className="flex-1 text-sm whitespace-pre-wrap text-danger">{String(read.error)}</p>;
  if (!shown) return <div className="flex-1" />;
  const setGuide = (stops: Stop[]) => setTour({ head: shown.head, stops });
  const fields = shown.item as GhItem;
  const url = fields.url ?? "";
  const can = (what: string) => shown.can.includes(what);
  const stale = read.data !== undefined && read.data.head !== shown.head;
  const pr: PullRequestRef = {
    revision: shown.head,
    number,
    title: fields.title ?? "",
    url,
    head: fields.headRefName ?? "",
    base: fields.baseRefName ?? "",
  };
  const link = async () => {
    await (shown.linked ? unlinkSession(session, kind, number) : linkSession(session, kind, number));
    await refresh();
  };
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
  const watchNote = watches.note(session, number);
  const closed = isClosed(shown);
  const more = [
    kind === "pull_requests" &&
      !closed &&
      can("draft") &&
      (fields.isDraft
        ? { label: "Ready for review", onSelect: () => void act({ type: "ready" }) }
        : { label: "Convert to draft", onSelect: () => void act({ type: "draft" }) }),
    kind === "pull_requests" &&
      shown.auto_merge &&
      can("auto_merge") && { label: "Remove from queue", onSelect: () => void act({ type: "disable_auto_merge" }) },
    kind === "pull_requests" &&
      fields.isCrossRepository &&
      can("maintainer_edits") && {
        label: fields.maintainerCanModify ? "Disallow edits from maintainers" : "Allow edits from maintainers",
        onSelect: () => void act({ type: "maintainer_edits", allow: !fields.maintainerCanModify }),
      },
    kind === "pull_requests" &&
      fields.isCrossRepository &&
      can("approve_workflows") && {
        label: "Approve workflows to run",
        onSelect: () => void act({ type: "approve_workflows" }),
      },
    !closed && can("close") && { label: "Close", onSelect: () => void act({ type: "close" }) },
    kind === "issues" &&
      !closed &&
      shown.provider === "github" && {
        label: "Close as not planned",
        onSelect: () => void act({ type: "close", reason: "not planned" }),
      },
    shown.state === "CLOSED" && can("reopen") && { label: "Reopen", onSelect: () => void act({ type: "reopen" }) },
    kind === "pull_requests" &&
      closed &&
      can("delete_branch") && { label: "Delete branch", onSelect: () => void act({ type: "delete_branch" }) },
    kind === "pull_requests" &&
      shown.state === "MERGED" &&
      can("revert") && { label: "Revert PR", onSelect: () => void act({ type: "revert" }) },
    isWeb(url) && {
      label: "Copy link",
      separatorBefore: true,
      onSelect: () => void navigator.clipboard.writeText(url),
    },
  ].filter((item) => item !== false && item !== undefined) as { label: string; onSelect: () => void }[];
  return (
    <article aria-label={`#${number}`} className="flex min-h-0 min-w-0 flex-1 flex-col gap-3">
      <header className="flex flex-wrap items-center gap-2">
        <span className="text-secondary">#{number}</span>
        <h2 className="min-w-0 flex-1 truncate text-lg font-semibold">{fields.title}</h2>
        {closed && <Badge>{shown.state === "MERGED" ? "Merged" : "Closed"}</Badge>}
        {fields.isDraft && !closed && <Badge>Draft</Badge>}
        <Button variant="secondary" onClick={() => void link()} disabled={shown.linked}>
          {shown.linked ? "Linked to this session" : "Link to this session"}
        </Button>
        {shown.linked && (
          <Button variant="ghost" onClick={() => void link()}>
            Unlink
          </Button>
        )}
        {kind === "pull_requests" && !closed && (
          <Button variant="ghost" aria-pressed={shown.watching} disabled={state.busy} onClick={() => void watch()}>
            {shown.watching ? "Stop watching" : "Watch"}
          </Button>
        )}
        {kind === "pull_requests" && watchNote && (
          <span role="status" aria-label="Watch status" className="text-xs text-secondary">
            {watchNote}
          </span>
        )}
        {kind === "pull_requests" && onWorkOn && (
          <Button variant="ghost" disabled={stale} onClick={() => onWorkOn(pr)}>
            Work on PR
          </Button>
        )}
        {kind === "pull_requests" && onExplain && (
          <Button variant="ghost" onClick={() => onExplain(pr)}>
            Explain this PR
          </Button>
        )}
        {isWeb(url) && (
          <Button variant="ghost" onClick={() => void openLink(session, url)}>
            {shown.provider === "github" ? "Open on GitHub" : "Open on host"}
          </Button>
        )}
        {more.length > 0 && (
          <DropdownMenuRoot>
            <DropdownMenuTrigger label="More" />
            <DropdownMenuPanel items={more} />
          </DropdownMenuRoot>
        )}
      </header>
      {stale && (
        <div role="alert" className="flex items-center gap-2 rounded-md border border-border p-2 text-sm">
          <span className="flex-1">New commits were pushed. Load them before you merge or send a review.</span>
          <Button variant="secondary" onClick={() => setShown(read.data)}>
            Load new commits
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
      {kind === "issues" ? (
        <div className="flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto">
          <Field
            label="Title"
            initial={fields.title ?? ""}
            action="Rename"
            busy={state.busy}
            send={(title) => act({ type: "rename", title })}
          />
          <BodyEditor session={session} text={fields.body ?? ""} busy={state.busy} act={act} />
          <Labels labels={fields.labels ?? []} busy={state.busy} act={act} />
          <Comments shown={shown} busy={state.busy} act={act} />
          <Field label="Comment" action="Comment" busy={state.busy} send={(body) => act({ type: "comment", body })} />
        </div>
      ) : (
        <>
          <div role="tablist" aria-label="View" className="flex gap-1">
            <KindTab label="Summary" selected={tab === "summary"} onSelect={() => setTab("summary")} />
            <KindTab label="Timeline" selected={tab === "timeline"} onSelect={() => setTab("timeline")} />
            <KindTab label="Code" selected={tab === "code"} onSelect={() => setTab("code")} />
            {shown.artifacts.length > 0 && (
              <KindTab label="Artifacts" selected={tab === "artifacts"} onSelect={() => setTab("artifacts")} />
            )}
            {settings?.review_guides && (
              <KindTab label="Guide" selected={tab === "guide"} onSelect={() => setTab("guide")} />
            )}
          </div>
          {tab === "summary" && (
            <Summary
              session={session}
              shown={shown}
              rows={rows}
              state={state}
              act={act}
              open={open}
              refresh={refresh}
            />
          )}
          {tab === "timeline" && (
            <div className="flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto">
              <Timeline shown={shown} />
              <Comments shown={shown} busy={state.busy} act={act} />
              <Threads shown={shown} busy={state.busy} act={act} />
              <ReviewForm
                busy={state.busy}
                drafts={drafts}
                send={async (action) => {
                  await act(action);
                  if (action.type === "review") setDrafts([]);
                }}
                head={shown.head}
              />
            </div>
          )}
          {tab === "code" && (
            <Code
              session={session}
              number={number}
              shown={shown}
              drafts={drafts}
              setDrafts={setDrafts}
              guide={tour?.head === shown.head ? guide : []}
              setGuide={setGuide}
              at={stop}
              setAt={setStop}
              act={act}
            />
          )}
          {tab === "artifacts" && <Artifacts session={session} number={number} paths={shown.artifacts} />}
          {tab === "guide" && (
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
          )}
        </>
      )}
    </article>
  );
}

function Summary({
  session,
  shown,
  rows,
  state,
  act,
  open,
  refresh,
}: {
  session: string;
  shown: ForgeItem;
  rows: ForgeRow[];
  state: Confirmed;
  act: Act;
  open: (number: number) => void;
  refresh: () => Promise<unknown>;
}) {
  const pr = shown.item as GhItem;
  const number = pr.number;
  const busy = state.busy;
  const canMerge = shown.blocked === null && !isClosed(shown);
  const stack = rows.find((row) => row.number === number)?.stack ?? [number];
  const merge = (method: string, auto: boolean) => () => void act({ type: "merge", method, auto, head: shown.head });
  const methods: [method: string, label: string][] = [
    ["squash", "Squash and merge"],
    ["merge", "Create a merge commit"],
    ["rebase", "Rebase and merge"],
  ];
  // The method last used here, or the one Settings name, leads the menu.
  methods.sort((a, b) => Number(b[0] === shown.method) - Number(a[0] === shown.method));
  return (
    <div className="flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto">
      <p className="text-xs text-secondary">
        {`${pr.author?.login ?? ""} wants to merge ${pr.headRefName ?? ""} into ${pr.baseRefName ?? ""}`}
      </p>
      <Field
        label="Title"
        initial={pr.title ?? ""}
        action="Rename"
        busy={busy}
        send={(title) => act({ type: "rename", title })}
      />
      <Field
        label="Base branch"
        initial={pr.baseRefName ?? ""}
        action="Change base"
        busy={busy}
        send={(base) => act({ type: "set_base", base })}
      />
      <div className="flex flex-wrap items-center gap-2">
        {stack.length > 1 && (
          <StackMenu session={session} number={number} stack={stack} rows={rows} open={open} refresh={refresh} />
        )}
        <Checks session={session} number={number} shown={shown} />
        <DropdownMenuRoot>
          <DropdownMenuTrigger label="Merge" />
          <DropdownMenuPanel
            items={[
              ...methods.map(([method, label]) => ({
                label,
                disabled: busy || !canMerge,
                onSelect: merge(method, false),
              })),
              {
                label: "Update branch",
                disabled: busy,
                separatorBefore: true,
                onSelect: () => void act({ type: "update_branch" }),
              },
              {
                label: "Merge when ready (auto-merge)",
                disabled: busy || canMerge || isClosed(shown) || !shown.can.includes("auto_merge"),
                onSelect: merge(shown.method || "squash", true),
              },
            ]}
          />
        </DropdownMenuRoot>
      </div>
      <p role="status" className={canMerge ? "text-sm text-success" : "text-sm text-warning"}>
        {shown.state === "MERGED"
          ? "Merged."
          : shown.state === "CLOSED"
            ? "Closed without merging."
            : (shown.blocked ?? "Ready to merge.")}
      </p>
      <ul aria-label="Changes" className="flex flex-wrap gap-2">
        {shown.breakdown.map((part) => (
          <li key={part.kind} className="min-w-24 rounded-md border border-border p-2">
            <p className="text-xs text-secondary">{`${part.kind}, ${part.files} file${part.files === 1 ? "" : "s"}`}</p>
            <p className="flex gap-2 text-sm">
              <span className="text-success">+{part.added}</span>
              <span className="text-danger">-{part.removed}</span>
            </p>
          </li>
        ))}
      </ul>
      <Removable
        label="Reviewers"
        none="none requested"
        names={(pr.reviewRequests ?? []).map((reviewer) => reviewer.login ?? "").filter(Boolean)}
        busy={busy}
        remove={(login) => act({ type: "remove_reviewer", login })}
      />
      <Field label="Reviewer" action="Add" busy={busy} send={(login) => act({ type: "add_reviewer", login })} />
      <Labels labels={pr.labels ?? []} busy={busy} act={act} />
      <BodyEditor session={session} text={pr.body ?? ""} busy={busy} act={act} />
    </div>
  );
}

function Removable({
  label,
  none,
  names,
  busy,
  remove,
}: {
  label: string;
  none: string;
  names: string[];
  busy: boolean;
  remove: (name: string) => void | Promise<void>;
}) {
  return (
    <p className="flex flex-wrap items-center gap-1 text-xs text-secondary">
      {`${label}: ${names.length === 0 ? none : ""}`}
      {names.map((name) => (
        <span key={name} className="flex items-center gap-1 rounded-md border border-border px-1">
          {name}
          <button aria-label={`Remove ${name}`} disabled={busy} onClick={() => void remove(name)}>
            ×
          </button>
        </span>
      ))}
    </p>
  );
}

function Labels({ labels, busy, act }: { labels: { name: string }[]; busy: boolean; act: Act }) {
  return (
    <>
      <Removable
        label="Labels"
        none="none"
        names={labels.map((label) => label.name)}
        busy={busy}
        remove={(name) => act({ type: "remove_label", name })}
      />
      <Field label="Label" action="Add" busy={busy} send={(name) => act({ type: "add_label", name })} />
    </>
  );
}

/** The description, and its editor behind Edit. */
function BodyEditor({ session, text, busy, act }: { session: string; text: string; busy: boolean; act: Act }) {
  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState(text);
  if (!editing) {
    return (
      <div className="flex flex-col gap-1">
        <Body session={session} text={text} />
        <span>
          <Button
            variant="ghost"
            size="sm"
            onClick={() => {
              setDraft(text);
              setEditing(true);
            }}
          >
            Edit description
          </Button>
        </span>
      </div>
    );
  }
  return (
    <div className="flex flex-col gap-2">
      <Textarea label="Description" rows={8} value={draft} onChange={(event) => setDraft(event.target.value)} />
      <span className="flex gap-2">
        <Button
          variant="secondary"
          disabled={busy}
          onClick={() => {
            setEditing(false);
            void act({ type: "set_body", body: draft });
          }}
        >
          Save description
        </Button>
        <Button variant="ghost" onClick={() => setEditing(false)}>
          Cancel
        </Button>
      </span>
    </div>
  );
}

/** The checks; one that ran on GitHub Actions shows its failed log and runs again from here. */
function Checks({ session, number, shown }: { session: string; number: number; shown: ForgeItem }) {
  const [log, setLog] = useState<{ name: string; text: string }>();
  const [busy, setBusy] = useState(false);
  const ci = async (name: string, action: Parameters<typeof forgeCi>[2]) => {
    setBusy(true);
    try {
      setLog({ name, text: await forgeCi({ session }, number, action) });
    } catch (failure) {
      setLog({ name, text: String(failure) });
    }
    setBusy(false);
  };
  return (
    <Popover>
      <PopoverTrigger render={<Button variant="secondary">{checksSummary(shown.checks)}</Button>} />
      <PopoverContent>
        <ul aria-label="Checks" className="flex w-90 flex-col gap-1 text-sm">
          {shown.checks.map((check) => (
            <li key={check.name} className="flex items-center gap-2">
              <span
                className={
                  check.outcome === "failed"
                    ? "w-14 text-danger"
                    : check.outcome === "passed"
                      ? "w-14 text-success"
                      : "w-14 text-warning"
                }
              >
                {check.outcome}
              </span>
              {check.url ? (
                <button className="flex-1 truncate text-left" onClick={() => void openLink(session, check.url)}>
                  {check.name}
                </button>
              ) : (
                <span className="flex-1 truncate">{check.name}</span>
              )}
              {check.actions && check.outcome === "failed" && (
                <>
                  <Button
                    variant="ghost"
                    size="sm"
                    disabled={busy}
                    onClick={() => void ci(check.name, { type: "logs", url: check.url })}
                  >
                    Logs
                  </Button>
                  <Button
                    variant="ghost"
                    size="sm"
                    disabled={busy}
                    onClick={() => void ci(check.name, { type: "rerun", url: check.url, failed_only: true })}
                  >
                    Rerun failed
                  </Button>
                </>
              )}
            </li>
          ))}
        </ul>
        {log && (
          <pre
            aria-label={`Log of ${log.name}`}
            className="mt-2 max-h-80 w-90 overflow-auto text-xs whitespace-pre-wrap"
          >
            {log.text}
          </pre>
        )}
      </PopoverContent>
    </Popover>
  );
}

/** The layer's place in its stack, the way to the other layers, and Merge stack and Rebase stack. */
function StackMenu({
  session,
  number,
  stack,
  rows,
  open,
  refresh,
}: {
  session: string;
  number: number;
  stack: number[];
  rows: ForgeRow[];
  open: (number: number) => void;
  refresh: () => Promise<unknown>;
}) {
  const state = useConfirmed();
  const [outcome, setOutcome] = useState<ForgeStackOutcome>();
  const run = (action: "merge" | "rebase") =>
    state.run(
      (token) => forgeStack({ session }, number, action, token),
      async (done) => {
        setOutcome(done);
        await refresh();
      },
    );
  return (
    <Popover>
      <PopoverTrigger render={<Button variant="secondary">{`${stack.indexOf(number) + 1}/${stack.length}`}</Button>} />
      <PopoverContent>
        <div className="flex w-90 flex-col gap-2 text-sm">
          <ol aria-label="Stack" className="flex flex-col gap-1">
            {stack.map((layer) => {
              const row = rows.find((each) => each.number === layer);
              const result = outcome?.layers.find((each) => each.number === layer);
              return (
                <li key={layer} aria-current={layer === number ? "true" : undefined}>
                  <button onClick={() => open(layer)}>{`#${layer} ${row?.title ?? ""} onto ${row?.base ?? ""}`}</button>
                  {result && result.result !== "waiting" && (
                    <span className="ml-2 text-xs text-secondary">{`${result.result}${result.detail ? `: ${result.detail}` : ""}`}</span>
                  )}
                </li>
              );
            })}
          </ol>
          <span className="flex gap-2">
            <Button variant="secondary" disabled={state.busy} onClick={() => void run("merge")}>
              Merge stack
            </Button>
            <Button variant="secondary" disabled={state.busy} onClick={() => void run("rebase")}>
              Rebase stack
            </Button>
          </span>
          <ConfirmBar state={state} />
        </div>
      </PopoverContent>
    </Popover>
  );
}

function Timeline({ shown }: { shown: ForgeItem }) {
  const words: Record<string, string> = {
    opened: "opened this",
    commit: "pushed",
    comment: "commented",
    review: "reviewed",
    merged: "Merged",
    closed: "Closed",
  };
  return (
    <ol aria-label="Timeline" className="flex flex-col gap-1 text-xs text-secondary">
      {shown.timeline
        .filter((event) => event.kind !== "comment")
        .map((event, at) => (
          <li key={at} className="flex gap-2">
            <time className="w-36 flex-none">{event.at.replace("T", " ").replace("Z", "")}</time>
            <span className="min-w-0 flex-1 truncate">
              {`${event.author} ${words[event.kind] ?? event.kind}${event.state ? ` (${event.state.toLowerCase().replace("_", " ")})` : ""}${event.text ? `: ${event.text}` : ""}`.trim()}
            </span>
          </li>
        ))}
    </ol>
  );
}

function Comments({ shown, busy, act }: { shown: ForgeItem; busy: boolean; act: Act }) {
  const comments = (shown.item as GhItem).comments ?? [];
  const reacts = shown.can.includes("reactions");
  return (
    <ul aria-label="Comments" className="flex flex-col gap-2">
      {comments.map((comment, at) => {
        const reactions = (comment.reactionGroups ?? [])
          .map((group) => `${group.content} ${group.users?.totalCount ?? 0}`)
          .join("  ");
        return (
          <li key={comment.id ?? at} className="flex flex-col gap-1 rounded-md border border-border p-2">
            <span className="text-xs text-secondary">{comment.author?.login}</span>
            <p className="text-sm whitespace-pre-wrap">{comment.body}</p>
            {reacts && (
              <span className="flex items-center gap-2 text-xs text-secondary">
                {reactions}
                <Button
                  variant="ghost"
                  size="sm"
                  disabled={busy || !comment.id}
                  onClick={() => void act({ type: "react", comment: comment.id! })}
                >
                  +1
                </Button>
                <select
                  aria-label="React"
                  value=""
                  disabled={busy || !comment.id}
                  onChange={(event) => void act({ type: "react", comment: comment.id!, content: event.target.value })}
                >
                  <option value="">React…</option>
                  {REACTIONS.map(([content, label]) => (
                    <option key={content} value={content}>
                      {label}
                    </option>
                  ))}
                </select>
              </span>
            )}
          </li>
        );
      })}
    </ul>
  );
}

function Threads({ shown, busy, act }: { shown: ForgeItem; busy: boolean; act: Act }) {
  const threads = (shown.item as GhItem).threads ?? [];
  return (
    <ul aria-label="Review threads" className="flex flex-col gap-2">
      {threads.map((thread) => (
        <li
          key={thread.id}
          className={`flex flex-col gap-1 rounded-md border border-border p-2 ${thread.isResolved ? "opacity-60" : ""}`}
        >
          <span className="flex items-center gap-2 text-xs text-secondary">
            <span className="flex-1">{`${thread.path}:${thread.line}`}</span>
            <Button
              variant="ghost"
              size="sm"
              disabled={busy}
              onClick={() => void act({ type: thread.isResolved ? "unresolve" : "resolve", thread: thread.id })}
            >
              {thread.isResolved ? "Unresolve" : "Resolve"}
            </Button>
          </span>
          {(thread.comments?.nodes ?? []).map((comment, at) => (
            <p key={at} className="text-sm">{`${comment.author?.login}: ${comment.body}`}</p>
          ))}
          <Field
            label={`Reply on ${thread.path}`}
            action="Reply"
            busy={busy}
            send={(body) => act({ type: "reply", thread: thread.id, body })}
          />
        </li>
      ))}
    </ul>
  );
}

/** The review: its text, its verdict, and the line comments drafted on the Code tab, which stay here until sent. */
function ReviewForm({
  busy,
  drafts,
  head,
  send,
}: {
  busy: boolean;
  drafts: DiffComment[];
  head: string;
  send: (action: ForgeAction) => Promise<void>;
}) {
  const [text, setText] = useState("");
  const [field, setField] = useState<HTMLTextAreaElement | null>(null);
  const comments = lineComments(drafts);
  const review = (verdict: string) => {
    void send({ type: "review", verdict, body: text, comments, head: comments.length > 0 ? head : "" });
    setText("");
  };
  return (
    <div className="flex flex-col gap-2">
      <Textarea ref={setField} label="Review comment" value={text} onChange={(event) => setText(event.target.value)} />
      <CommentVoice field={field} />
      {comments.length > 0 && (
        <p className="text-xs text-secondary">
          {`${comments.length} draft line comment${comments.length === 1 ? "" : "s"} will be sent with the review.`}
        </p>
      )}
      <div className="flex gap-2">
        <Button
          variant="secondary"
          disabled={busy || (!text.trim() && comments.length === 0)}
          onClick={() => {
            if (comments.length > 0) return review("comment");
            void send({ type: "comment", body: text });
            setText("");
          }}
        >
          Comment
        </Button>
        <Button variant="secondary" disabled={busy} onClick={() => review("approve")}>
          Approve
        </Button>
        <Button variant="secondary" disabled={busy} onClick={() => review("request-changes")}>
          Request changes
        </Button>
      </div>
    </div>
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
            author: { name: "Guide" },
          },
        ]
      : []),
  ];
  useEffect(() => {
    if (stop) document.querySelector("[data-slot=diff-review-comment]")?.scrollIntoView({ block: "center" });
  }, [stop]);
  const { files: fileList, changedSinceViewed } = shown.item as GhItem;
  const paths = (fileList ?? []).map((file) => file.path);
  return (
    <div ref={container} className="flex min-h-0 flex-1 flex-col gap-2">
      <DiffVoice container={container} />
      {stop ? (
        <div className="flex items-center gap-2 text-sm">
          <Button variant="ghost" disabled={at === 0} onClick={() => setAt(at - 1)}>
            Previous
          </Button>
          <span
            role="status"
            className="flex-1 truncate"
          >{`Stop ${at + 1}/${guide.length}: ${stop.path}:${stop.line}`}</span>
          <Button variant="ghost" disabled={at + 1 === guide.length} onClick={() => setAt(at + 1)}>
            Next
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
          <ul aria-label="Files viewed" className="flex max-h-40 flex-col overflow-y-auto text-sm">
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
      <DiffReviewRoot
        files={files}
        readOnly={!shown.can.includes("line_comments") || isClosed(shown)}
        comments={comments}
        onCommentsChange={(next) => setDrafts(next.filter((comment) => !comment.id.startsWith("guide-")))}
        author={{ name: "You" }}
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
          <span className="text-xs text-warning">New commits were pushed since this guide was written.</span>
        )}
        {error && <span className="text-sm text-danger">{error}</span>}
      </div>
      <ol aria-label="Guide" className="flex flex-col gap-1 text-sm">
        {guide.map((stop, at) => (
          <li key={at}>
            <button className="text-left" disabled={stale} onClick={() => go(at)}>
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
  return (
    <ul aria-label="Artifacts" className="flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto">
      {paths.map((path) => (
        <Artifact key={path} session={session} number={number} path={path} />
      ))}
    </ul>
  );
}

function Artifact({ session, number, path }: { session: string; number: number; path: string }) {
  const [open, setOpen] = useState(false);
  const html = /\.html?$/i.test(path);
  const [preview, setPreview] = useState(!html);
  const read = useQuery({
    queryKey: ["forge-artifact", session, number, path],
    queryFn: () => forgeCi({ session }, number, { type: "artifact", path }),
    enabled: open,
  });
  return (
    <li className="flex flex-col gap-1 rounded-md border border-border p-2">
      <span className="flex items-center gap-2 text-sm">
        <button className="flex-1 truncate text-left" aria-expanded={open} onClick={() => setOpen(!open)}>
          {path}
        </button>
        {open && (
          <span role="group" aria-label={path} className="flex gap-1">
            <Button variant="ghost" size="sm" aria-pressed={!preview} onClick={() => setPreview(false)}>
              Source
            </Button>
            <Button variant="ghost" size="sm" aria-pressed={preview} onClick={() => setPreview(true)}>
              Preview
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
          className="h-96 w-full rounded-md border border-border"
        />
      )}
    </li>
  );
}
