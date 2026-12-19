// The pull requests and issues page (#509): the chat session's repository through `gh`, a list beside the one picked,
// as the gpui ADE's forge page draws it. A pull request opens on its summary, its timeline or its code with the guide.
import { Button } from "@rokartur/ui/button";
import {
  DiffReviewBody,
  DiffReviewRoot,
  DiffReviewToolbar,
  DiffReviewTitle,
  parsePatch,
  type DiffComment,
} from "@rokartur/ui/diff-review";
import { DropdownMenuPanel, DropdownMenuRoot, DropdownMenuTrigger } from "@rokartur/ui/dropdown-menu";
import { Input } from "@rokartur/ui/input";
import { Markdown } from "@rokartur/ui/markdown";
import { Popover, PopoverContent, PopoverTrigger } from "@rokartur/ui/popover";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useMemo, useState } from "react";
import {
  forgeAct,
  forgeGuide,
  forgeItem,
  forgeList,
  linkSession,
  openLink,
  type ForgeAction,
  type ForgeItem,
  type ForgeKind,
  type ForgeRow,
  type Stop,
} from "./ipc";

const GROUPS = ["Changes requested", "Waiting for review", "Approved", "Draft"];

// The fields of `gh`'s JSON the page reads; `gh` leaves out what a repository lacks.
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
  reviewRequests?: Login[];
  labels?: { name: string }[];
  comments?: GhComment[];
  threads?: GhThread[] | null;
};

export function ForgePage({ session, kind: first, close }: { session: string; kind: ForgeKind; close: () => void }) {
  const [kind, setKind] = useState(first);
  const [filter, setFilter] = useState("");
  const [groupFilter, setGroupFilter] = useState("");
  const [shown, setShown] = useState<number>();
  const list = useQuery({ queryKey: ["forge", session, kind], queryFn: () => forgeList(session, kind) });
  const wanted = (row: ForgeRow) =>
    `#${row.number} ${row.title} ${row.author}`.toLowerCase().includes(filter.trim().toLowerCase());
  const rows = (list.data ?? []).filter(
    (row) => wanted(row) && (kind === "issues" || !groupFilter || row.group === groupFilter),
  );
  const pick = (next: ForgeKind) => {
    setKind(next);
    setShown(undefined);
  };
  return (
    <section aria-label="Pull requests and issues" className="flex min-h-0 flex-1 flex-col gap-3 p-4">
      <header className="flex flex-none items-center gap-2">
        <div role="tablist" aria-label="Kind" className="flex gap-1">
          <KindTab label="Pull requests" selected={kind === "pull_requests"} onSelect={() => pick("pull_requests")} />
          <KindTab label="Issues" selected={kind === "issues"} onSelect={() => pick("issues")} />
        </div>
        {kind === "pull_requests" && (
          <select
            aria-label="Review status"
            value={groupFilter}
            onChange={(event) => setGroupFilter(event.target.value)}
          >
            <option value="">All review statuses</option>
            {GROUPS.map((group) => (
              <option key={group}>{group}</option>
            ))}
          </select>
        )}
        <Input
          label="Filter"
          placeholder="Filter by title, author or number"
          value={filter}
          onChange={(event) => setFilter(event.target.value)}
          className="flex-1"
        />
        <Button variant="ghost" onClick={() => void list.refetch()}>
          Refresh
        </Button>
        <Button variant="ghost" onClick={close}>
          Done
        </Button>
      </header>
      {list.isError && <p className="text-sm text-danger">{String(list.error)}</p>}
      {list.data?.length === 0 ? (
        <p className="text-sm text-secondary">
          {kind === "issues" ? "No open issues." : "No open pull requests."} They show here once open in this
          repository.
        </p>
      ) : (
        <div className="flex min-h-0 flex-1 gap-4">
          <nav aria-label="List" className="flex w-[420px] flex-none flex-col gap-0.5 overflow-y-auto">
            {kind === "issues"
              ? rows.map((row) => <ListRow key={row.number} row={row} shown={shown} open={setShown} />)
              : GROUPS.map((group) => {
                  const inGroup = rows.filter((row) => row.group === group);
                  if (inGroup.length === 0) return null;
                  return (
                    <div key={group} className="flex flex-col gap-0.5">
                      <p className="pt-2 pb-1 text-xs font-medium text-secondary">{`${group} (${inGroup.length})`}</p>
                      {inGroup.map((row) => (
                        <ListRow key={row.number} row={row} shown={shown} open={setShown} />
                      ))}
                    </div>
                  );
                })}
          </nav>
          {shown !== undefined && (
            <Detail
              key={`${kind}-${shown}`}
              session={session}
              kind={kind}
              number={shown}
              rows={list.data ?? []}
              open={setShown}
            />
          )}
        </div>
      )}
    </section>
  );
}

function ListRow({ row, shown, open }: { row: ForgeRow; shown: number | undefined; open: (number: number) => void }) {
  const place = row.stack.indexOf(row.number) + 1;
  const facts = row.group
    ? [row.author, row.checks, row.review, row.ready ? "Ready" : "Blocked", `+${row.additions} -${row.deletions}`]
    : [row.author, row.labels.join(", ")];
  return (
    <button
      aria-current={shown === row.number ? "true" : undefined}
      onClick={() => open(row.number)}
      className="flex flex-col gap-0.5 rounded-md px-2 py-1 text-left aria-current:bg-surface-muted"
    >
      <span className="flex gap-2 text-sm">
        <span className="text-xs text-secondary">#{row.number}</span>
        <span className="flex-1 truncate">{row.title}</span>
        {row.stack.length > 1 && <span className="text-xs text-secondary">{`${place}/${row.stack.length}`}</span>}
      </span>
      <span className="truncate text-xs text-secondary">{facts.filter(Boolean).join(" · ")}</span>
    </button>
  );
}

type Tab = "summary" | "timeline" | "code";

function Detail({
  session,
  kind,
  number,
  rows,
  open,
}: {
  session: string;
  kind: ForgeKind;
  number: number;
  rows: ForgeRow[];
  open: (number: number) => void;
}) {
  const key = ["forge-item", session, kind, number];
  const shown = useQuery({ queryKey: key, queryFn: () => forgeItem(session, kind, number) });
  const client = useQueryClient();
  const [tab, setTab] = useState<Tab>("summary");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const act = async (action: ForgeAction) => {
    setBusy(true);
    try {
      await forgeAct(session, kind, number, action);
      setError("");
    } catch (failure) {
      setError(String(failure));
    }
    setBusy(false);
    await Promise.all([
      client.invalidateQueries({ queryKey: key }),
      client.invalidateQueries({ queryKey: ["forge", session, kind] }),
    ]);
  };
  const link = async () => {
    await linkSession(session, kind, number);
    await client.invalidateQueries({ queryKey: key });
  };
  if (shown.isError) return <p className="flex-1 text-sm text-danger">{String(shown.error)}</p>;
  if (!shown.data) return <div className="flex-1" />;
  const { linked } = shown.data;
  const fields = shown.data.item as GhItem;
  const url = fields.url ?? "";
  return (
    <article aria-label={`#${number}`} className="flex min-h-0 min-w-0 flex-1 flex-col gap-3">
      <header className="flex items-center gap-2">
        <span className="text-secondary">#{number}</span>
        <h2 className="flex-1 truncate text-lg font-semibold">{fields.title}</h2>
        <Button variant="secondary" disabled={linked} onClick={() => void link()}>
          {linked ? "Linked to this session" : "Link to this session"}
        </Button>
        {isWeb(url) && (
          <Button variant="ghost" onClick={() => void openLink(session, url)}>
            Open on GitHub
          </Button>
        )}
      </header>
      {error && <p className="text-sm text-danger">{error}</p>}
      {kind === "issues" ? (
        <div className="flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto">
          <Body session={session} text={fields.body ?? ""} />
          <Comments shown={shown.data} busy={busy} act={act} />
          <Field label="Comment" action="Comment" busy={busy} send={(body) => act({ type: "comment", body })} />
        </div>
      ) : (
        <>
          <div role="tablist" aria-label="View" className="flex gap-1">
            <KindTab label="Summary" selected={tab === "summary"} onSelect={() => setTab("summary")} />
            <KindTab label="Timeline" selected={tab === "timeline"} onSelect={() => setTab("timeline")} />
            <KindTab label="Code" selected={tab === "code"} onSelect={() => setTab("code")} />
          </div>
          {tab === "summary" && (
            <Summary session={session} shown={shown.data} rows={rows} busy={busy} act={act} open={open} />
          )}
          {tab === "timeline" && (
            <div className="flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto">
              <Comments shown={shown.data} busy={busy} act={act} />
              <Threads shown={shown.data} busy={busy} act={act} />
              <ReviewForm busy={busy} act={act} />
            </div>
          )}
          {tab === "code" && <Code session={session} number={number} patch={shown.data.patch} />}
        </>
      )}
    </article>
  );
}

function Summary({
  session,
  shown,
  rows,
  busy,
  act,
  open,
}: {
  session: string;
  shown: ForgeItem;
  rows: ForgeRow[];
  busy: boolean;
  act: (action: ForgeAction) => Promise<void>;
  open: (number: number) => void;
}) {
  const pr = shown.item as GhItem;
  const number = pr.number;
  const canMerge = shown.blocked === null;
  const passed = shown.checks.filter((check) => check.outcome === "passed").length;
  const failed = shown.checks.filter((check) => check.outcome === "failed").length;
  const running = shown.checks.length - passed - failed;
  const stack = rows.find((row) => row.number === number)?.stack ?? [number];
  const reviewers = (pr.reviewRequests ?? []).map((reviewer) => reviewer.login).join(", ");
  const labels = (pr.labels ?? []).map((label) => label.name).join(", ");
  const merge = (method: string, auto: boolean) => () => void act({ type: "merge", method, auto });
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
      <div className="flex items-center gap-2">
        {stack.length > 1 && (
          <Popover>
            <PopoverTrigger
              render={<Button variant="secondary">{`${stack.indexOf(number) + 1}/${stack.length}`}</Button>}
            />
            <PopoverContent>
              <ol aria-label="Stack" className="flex w-90 flex-col gap-1 text-sm">
                {stack.map((layer) => {
                  const row = rows.find((each) => each.number === layer);
                  return (
                    <li key={layer}>
                      <button
                        onClick={() => open(layer)}
                      >{`#${layer} ${row?.title ?? ""} onto ${row?.base ?? ""}`}</button>
                    </li>
                  );
                })}
              </ol>
            </PopoverContent>
          </Popover>
        )}
        <Popover>
          <PopoverTrigger
            render={
              <Button variant="secondary">{`Checks: ${passed} passed, ${failed} failed, ${running} running`}</Button>
            }
          />
          <PopoverContent>
            <ul aria-label="Checks" className="flex w-90 flex-col gap-1 text-sm">
              {shown.checks.map((check) => (
                <li key={check.name} className="flex gap-2">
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
                </li>
              ))}
            </ul>
          </PopoverContent>
        </Popover>
        <DropdownMenuRoot>
          <DropdownMenuTrigger label="Merge" />
          <DropdownMenuPanel
            items={[
              { label: "Squash and merge", disabled: busy || !canMerge, onSelect: merge("squash", false) },
              { label: "Create a merge commit", disabled: busy || !canMerge, onSelect: merge("merge", false) },
              { label: "Rebase and merge", disabled: busy || !canMerge, onSelect: merge("rebase", false) },
              {
                label: "Update branch",
                disabled: busy,
                separatorBefore: true,
                onSelect: () => void act({ type: "update_branch" }),
              },
              { label: "Merge when ready (auto-merge)", disabled: busy || canMerge, onSelect: merge("squash", true) },
            ]}
          />
        </DropdownMenuRoot>
      </div>
      <p role="status" className={canMerge ? "text-sm text-success" : "text-sm text-warning"}>
        {shown.blocked ?? "Ready to merge."}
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
      <p className="text-xs text-secondary">Reviewers: {reviewers || "none requested"}</p>
      <Field label="Reviewer" action="Add" busy={busy} send={(login) => act({ type: "add_reviewer", login })} />
      <p className="text-xs text-secondary">Labels: {labels || "none"}</p>
      <Field label="Label" action="Add" busy={busy} send={(name) => act({ type: "add_label", name })} />
      <Body session={session} text={pr.body ?? ""} />
    </div>
  );
}

function Comments({
  shown,
  busy,
  act,
}: {
  shown: ForgeItem;
  busy: boolean;
  act: (action: ForgeAction) => Promise<void>;
}) {
  const comments = (shown.item as GhItem).comments ?? [];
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
            </span>
          </li>
        );
      })}
    </ul>
  );
}

function Threads({
  shown,
  busy,
  act,
}: {
  shown: ForgeItem;
  busy: boolean;
  act: (action: ForgeAction) => Promise<void>;
}) {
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
              disabled={busy || thread.isResolved}
              onClick={() => void act({ type: "resolve", thread: thread.id })}
            >
              {thread.isResolved ? "Resolved" : "Resolve"}
            </Button>
          </span>
          {(thread.comments?.nodes ?? []).map((comment, at) => (
            <p key={at} className="text-sm">{`${comment.author?.login}: ${comment.body}`}</p>
          ))}
        </li>
      ))}
    </ul>
  );
}

function ReviewForm({ busy, act }: { busy: boolean; act: (action: ForgeAction) => Promise<void> }) {
  const [text, setText] = useState("");
  const send = (action: ForgeAction) => {
    setText("");
    void act(action);
  };
  return (
    <div className="flex flex-col gap-2">
      <Input label="Review comment" value={text} onChange={(event) => setText(event.target.value)} />
      <div className="flex gap-2">
        <Button
          variant="secondary"
          disabled={busy || !text.trim()}
          onClick={() => send({ type: "comment", body: text })}
        >
          Comment
        </Button>
        <Button
          variant="secondary"
          disabled={busy}
          onClick={() => send({ type: "review", verdict: "approve", body: text })}
        >
          Approve
        </Button>
        <Button
          variant="secondary"
          disabled={busy}
          onClick={() => send({ type: "review", verdict: "request-changes", body: text })}
        >
          Request changes
        </Button>
      </div>
    </div>
  );
}

/** A field whose text goes through `send` on its button; it empties after unless it started with `initial`. */
function Field({
  label,
  initial = "",
  action,
  busy,
  send,
}: {
  label: string;
  initial?: string;
  action: string;
  busy: boolean;
  send: (text: string) => Promise<void>;
}) {
  const [text, setText] = useState(initial);
  useEffect(() => setText(initial), [initial]);
  return (
    <div className="flex gap-2">
      <Input label={label} value={text} onChange={(event) => setText(event.target.value)} className="flex-1" />
      <Button
        variant="secondary"
        disabled={busy || !text.trim()}
        onClick={() => {
          if (!initial) setText("");
          void send(text.trim());
        }}
      >
        {action}
      </Button>
    </div>
  );
}

/** A pull request's or issue's text, which anyone can write on a public repository: only its web links open. */
function Body({ session, text }: { session: string; text: string }) {
  if (!text) return null;
  const click = (event: React.MouseEvent) => {
    const link = (event.target as HTMLElement).closest("a[href]");
    if (!link) return;
    event.preventDefault();
    const href = link.getAttribute("href")!;
    if (isWeb(href)) void openLink(session, href);
  };
  return (
    <div onClick={click} className="text-sm">
      <Markdown text={text} smooth={false} />
    </div>
  );
}

/** The diff, and the guide: a side turn's stops, one at a time, its note under its line. */
function Code({ session, number, patch }: { session: string; number: number; patch: string }) {
  const files = useMemo(() => parsePatch(patch), [patch]);
  const [guide, setGuide] = useState<Stop[]>([]);
  const [at, setAt] = useState(0);
  const [writing, setWriting] = useState(false);
  const [error, setError] = useState("");
  const start = async () => {
    setWriting(true);
    try {
      setGuide(await forgeGuide(session, number));
      setAt(0);
      setError("");
    } catch (failure) {
      setError(String(failure));
    }
    setWriting(false);
  };
  const stop = guide[at];
  // shortcut: the stop shows as a diff comment, whose edit and delete buttons do nothing; a read-only annotation needs @rokartur/ui.
  const comments: DiffComment[] = stop
    ? [
        {
          id: `guide-${at}`,
          path: stop.path,
          side: "new",
          startSide: "new",
          lines: { start: stop.line, end: stop.line },
          excerpt: "",
          text: stop.note,
          createdAt: 0,
          author: { name: "Guide" },
        },
      ]
    : [];
  useEffect(() => {
    if (stop) document.querySelector("[data-slot=diff-review-comment]")?.scrollIntoView({ block: "center" });
  }, [stop]);
  return (
    <div className="flex min-h-0 flex-1 flex-col gap-2">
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
      <DiffReviewRoot
        files={files}
        readOnly
        comments={comments}
        onCommentsChange={() => {}}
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

function KindTab({ label, selected, onSelect }: { label: string; selected: boolean; onSelect: () => void }) {
  return (
    <button
      role="tab"
      aria-selected={selected}
      onClick={onSelect}
      className="rounded-md px-2 py-1 text-sm text-secondary aria-selected:bg-surface-muted aria-selected:text-foreground"
    >
      {label}
    </button>
  );
}

/** Whether a link someone else wrote opens: a custom scheme or a file URL opened on a click can run code. */
function isWeb(url: string) {
  return ["https://", "http://", "mailto:"].some((scheme) => url.startsWith(scheme));
}
