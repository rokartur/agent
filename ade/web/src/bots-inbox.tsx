// Inbox: what waits for the user, from every bot. Active work: the jobs that did not end. An answer goes to the one
// job or session it is for, and Rust refuses the second answer to the same question.
import { Badge } from "@rokartur/ui/badge";
import { Button } from "@rokartur/ui/button";
import { SegmentedControlList, SegmentedControlRoot } from "@rokartur/ui/segmented-control";
import { Textarea } from "@rokartur/ui/textarea";
import { listen } from "@tauri-apps/api/event";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useVirtualizer } from "@tanstack/react-virtual";
import { lazy, Suspense, useEffect, useMemo, useRef, useState } from "react";
import { folderName, relativeTime } from "./automations-model";
import {
  activeWork,
  ALL_WORK,
  amount,
  dollars,
  INBOX_LABEL,
  inbox,
  JOB_LABEL,
  jobTone,
  type InboxEntry,
  type InboxKind,
  type WorkEntry,
  type WorkFilter,
} from "./bots-model";
import { BotName, botOptions, Choice, Empty, Notices, PageHead, Text, type PageProps } from "./bots-parts";
import { setBotPrefs, useBotPrefs } from "./bots-prefs";
import { useTranslation } from "./internationalization";
import { answer, sessionRecords, setUnread } from "./ipc";
import { openRequest, storedThread } from "./thread";

const QuestionForm = lazy(async () => ({ default: (await import("./question-form")).QuestionForm }));

const TONE: Record<InboxKind, "warning" | "danger" | "success" | "info"> = {
  question: "warning",
  approval: "warning",
  suggestion: "info",
  rule: "info",
  error: "danger",
  result: "success",
  message: "info",
};

export function InboxPage(props: PageProps) {
  const t = useTranslation();
  const { view, acts } = props;
  const [kind, setKind] = useState("");
  const [bot, setBot] = useState("");
  const all = useMemo(() => inbox(view), [view]);
  const shown = all.filter((entry) => (!kind || entry.kind === kind) && (!bot || entry.bot === bot));
  const readable = shown.filter(
    (entry) => entry.kind === "result" || entry.kind === "error" || entry.kind === "message",
  );
  return (
    <section aria-label="Inbox" className="bots-page">
      <PageHead title="Inbox" note="Questions, approvals, errors and results of every bot.">
        <span role="status" className="bots-quiet">
          {shown.length === all.length ? t("{count} open", { count: all.length }) : `${shown.length} of ${all.length}`}
        </span>
        <Choice
          hideLabel
          label={t("Kind")}
          value={kind}
          options={[["", "Everything"], ...(Object.entries(INBOX_LABEL) as [string, string][])]}
          onChange={setKind}
        />
        <Choice hideLabel label="Bot" value={bot} options={botOptions(view, ["", "Every bot"])} onChange={setBot} />
        <MarkRead entries={readable} {...props} />
      </PageHead>
      <Places {...props} here="inbox" />
      <Notices acts={acts} />
      {shown.length === 0 ? (
        <Empty title={all.length ? "Nothing matches the filter." : "Nothing waits for you."} />
      ) : (
        <List
          label="Inbox entries"
          count={shown.length}
          keyOf={(index) => shown[index]!.key}
          size={132}
          render={(index) => <Entry entry={shown[index]!} {...props} />}
        />
      )}
    </section>
  );
}

/** The Inbox and the active work, which open from one button of the sidebar. */
function Places({ view, go, here }: PageProps & { here: "inbox" | "work" }) {
  const waiting = inbox(view).length;
  const working = activeWork(view).length;
  return (
    <div className="bots-places">
      <SegmentedControlRoot
        label="What to show"
        options={[
          { value: "inbox", label: waiting ? `Inbox (${waiting})` : "Inbox" },
          { value: "work", label: working ? `Active work (${working})` : "Active work" },
        ]}
        value={here}
        onValueChange={(page) => go({ page: page === "work" ? "work" : "inbox" })}
      >
        <SegmentedControlList />
      </SegmentedControlRoot>
    </div>
  );
}

/** A long list draws only what is in sight. */
export function List({
  label,
  count,
  keyOf,
  size,
  render,
}: {
  label: string;
  count: number;
  keyOf: (index: number) => string;
  size: number;
  render: (index: number) => React.ReactNode;
}) {
  const scroll = useRef<HTMLDivElement>(null);
  const virtual = useVirtualizer({
    count,
    getScrollElement: () => scroll.current,
    getItemKey: keyOf,
    estimateSize: () => size,
    overscan: 4,
    initialRect: { width: 800, height: 900 },
  });
  return (
    <div ref={scroll} className="bots-scroll">
      <ul aria-label={label} className="bots-list" style={{ height: virtual.getTotalSize() }}>
        {virtual.getVirtualItems().map((slot) => (
          <li
            key={slot.key}
            data-index={slot.index}
            ref={virtual.measureElement}
            style={{ transform: `translateY(${slot.start}px)` }}
          >
            {render(slot.index)}
          </li>
        ))}
      </ul>
    </div>
  );
}

function MarkRead({ entries, acts }: PageProps & { entries: InboxEntry[] }) {
  return (
    <Button
      variant="secondary"
      size="sm"
      disabled={!entries.length || !!acts.busy}
      onClick={() => void read(entries, acts)}
    >
      Mark shown as read
    </Button>
  );
}

async function read(entries: InboxEntry[], acts: PageProps["acts"]) {
  const jobs = entries.flatMap((entry) => (entry.job && entry.key.startsWith("job:") ? [entry.job.id] : []));
  const sessions = entries.flatMap((entry) => (entry.session ? [entry.session] : []));
  if (jobs.length) await acts.change({ type: "read", jobs });
  if (sessions.length) await acts.run(() => setUnread(sessions, false));
}

function Entry({ entry, view, now, go, openSession, acts }: PageProps & { entry: InboxEntry }) {
  const t = useTranslation();
  const bot = view.bots.find((one) => one.id === entry.bot);
  const { job, approval, memory } = entry;
  const locked = !!acts.busy;
  const captain = job?.parent ? view.jobs.find((one) => one.id === job.parent) : undefined;
  return (
    <article className="bots-card" data-kind={entry.kind} aria-label={`${INBOX_LABEL[entry.kind]}: ${entry.title}`}>
      <header>
        <Badge size="sm" tone={TONE[entry.kind]}>
          {INBOX_LABEL[entry.kind]}
        </Badge>
        <BotName bot={bot} onOpen={bot && (() => go({ page: "bot", id: bot.id }))} />
        {captain && <span className="bots-quiet">part of {captain.title}</span>}
        <span className="flex-1" />
        {entry.at > 0 && <time className="bots-quiet">{relativeTime(entry.at, now)}</time>}
      </header>
      <h2>{entry.title || "Untitled"}</h2>
      {entry.kind === "question" && entry.session ? (
        <SessionQuestion session={entry.session} fallback={entry.text} />
      ) : (
        <Text text={entry.text} />
      )}
      {approval && (
        <p className="bots-quiet">
          {approval.repo}
          {approval.number ? ` ${approval.kind === "pr" ? "pull request" : "issue"} #${approval.number}` : ""}
          {approval.head ? ` at ${approval.head.slice(0, 10)}. A newer commit needs a new approval.` : ""}
        </p>
      )}
      {memory?.versions.length ? (
        <p className="bots-quiet">Now: {memory.versions.at(-1)!.text || "forgotten"}</p>
      ) : null}
      {memory?.proposed?.source.quote && <blockquote>{memory.proposed.source.quote}</blockquote>}
      <footer>
        {entry.kind === "approval" && (
          <>
            <Button
              size="sm"
              disabled={locked || view.read_only}
              onClick={() => void acts.change({ type: "approve", approval: approval!.id, yes: true }, "Approved.")}
            >
              {approval!.merge ? "Approve the merge" : t("Approve")}
            </Button>
            <Button
              size="sm"
              variant="secondary"
              disabled={locked}
              onClick={() => void acts.change({ type: "approve", approval: approval!.id, yes: false }, "Refused.")}
            >
              Refuse
            </Button>
          </>
        )}
        {entry.kind === "suggestion" && (
          <>
            <Button
              size="sm"
              disabled={locked}
              onClick={() => void acts.change({ type: "accept", job: job!.id, yes: true }, "Started.")}
            >
              Start
            </Button>
            <Button
              size="sm"
              variant="secondary"
              disabled={locked}
              onClick={() => void acts.change({ type: "accept", job: job!.id, yes: false })}
            >
              Not now
            </Button>
          </>
        )}
        {entry.kind === "rule" && (
          <>
            <Button
              size="sm"
              disabled={locked}
              onClick={() => void acts.change({ type: "decide", memory: memory!.id, accept: true }, "Saved.")}
            >
              Remember
            </Button>
            <Button
              size="sm"
              variant="secondary"
              disabled={locked}
              onClick={() => void acts.change({ type: "decide", memory: memory!.id, accept: false })}
            >
              Do not
            </Button>
            {memory!.kind === "procedure" && (
              <Button
                size="sm"
                variant="ghost"
                disabled={locked || view.read_only}
                onClick={() => void acts.change({ type: "test", memory: memory!.id }, "The test runs in Active work.")}
              >
                Test it first
              </Button>
            )}
          </>
        )}
        {entry.kind === "error" && job && <Resume job={job.id} acts={acts} disabled={view.read_only} />}
        {(entry.kind === "error" || entry.kind === "result" || entry.kind === "message") &&
          (entry.job || entry.key.startsWith("session:")) && (
            <Button size="sm" variant="secondary" disabled={locked} onClick={() => void read([entry], acts)}>
              Mark as read
            </Button>
          )}
        {entry.import && (
          <Button size="sm" variant="secondary" onClick={() => go({ page: "import", id: entry.import!.id })}>
            Open the import
          </Button>
        )}
        {entry.session && (
          <Button size="sm" variant="ghost" onClick={() => openSession(entry.session!)}>
            {t("Open session")}
          </Button>
        )}
      </footer>
    </article>
  );
}

/** The question or permission a session waits on, answered here; its session goes on, and only that one. */
export function SessionQuestion({ session, fallback }: { session: string; fallback: string }) {
  const client = useQueryClient();
  const read = useQuery({
    queryKey: ["bots-question", session],
    queryFn: async () => openRequest(storedThread((await sessionRecords(session)).records, null).rows) ?? null,
    staleTime: 0,
  });
  // Answered elsewhere, or asked something else meanwhile: the open one must not be the old question.
  useEffect(() => {
    const stop = listen<string>("session-progress", ({ payload }) => {
      if (payload === session) void client.invalidateQueries({ queryKey: ["bots-question", session] });
    });
    return () => void stop.then((unlisten) => unlisten());
  }, [client, session]);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const request = read.data;
  if (!request) return <Text text={read.isPending ? "Reading the question…" : fallback} />;
  const reply = async (value: unknown) => {
    await answer(session, request.request, value);
    await client.invalidateQueries({ queryKey: ["bots-question", session] });
    await client.invalidateQueries({ queryKey: ["bots"] });
  };
  if (request.kind === "question")
    return (
      <Suspense fallback={<p role="status">Loading the question…</p>}>
        <QuestionForm
          owner={session}
          requestKey={JSON.stringify(request.request)}
          message={request.message}
          schema={request.schema}
          onReply={reply}
          enterSends={false}
        />
      </Suspense>
    );
  return (
    <div role="group" aria-label={request.title} className="flex flex-wrap items-center gap-2 text-sm">
      <span className="min-w-0 flex-1 break-words">{request.title}</span>
      {request.options.map((option) => (
        <Button
          key={option.id}
          size="sm"
          disabled={busy}
          variant={option.kind.startsWith("allow") ? "primary" : "secondary"}
          onClick={() => {
            setBusy(true);
            setError("");
            reply({ outcome: { outcome: "selected", optionId: option.id } })
              .catch((failure: unknown) => setError(String(failure)))
              .finally(() => setBusy(false));
          }}
        >
          {option.name || option.id}
        </Button>
      ))}
      {error && (
        <p role="alert" className="w-full text-danger">
          {error}
        </p>
      )}
    </div>
  );
}

export function Resume({ job, acts, disabled }: { job: string; acts: PageProps["acts"]; disabled?: boolean }) {
  const t = useTranslation();
  const [open, setOpen] = useState(false);
  const [text, setText] = useState("");
  if (!open)
    return (
      <Button size="sm" disabled={disabled || !!acts.busy} onClick={() => setOpen(true)}>
        Resume…
      </Button>
    );
  return (
    <form
      className="flex w-full flex-col gap-2"
      onSubmit={(event) => {
        event.preventDefault();
        void acts.change({ type: "resume", job, text }, "It goes on.").then((done) => done !== null && setOpen(false));
      }}
    >
      <Textarea
        label="What should it do now?"
        placeholder="Leave it empty to go on where it stopped."
        rows={2}
        value={text}
        onChange={(event) => setText(event.target.value)}
      />
      <div className="flex gap-2">
        <Button size="sm" type="submit" disabled={!!acts.busy}>
          {t("Resume")}
        </Button>
        <Button size="sm" type="button" variant="ghost" onClick={() => setOpen(false)}>
          {t("Cancel")}
        </Button>
      </div>
    </form>
  );
}

// ---- Active work ----------------------------------------------------------------------------------------------------

export function WorkPage(props: PageProps) {
  const t = useTranslation();
  const { view, acts } = props;
  const { work } = useBotPrefs();
  const all = useMemo(() => activeWork(view), [view]);
  const shown = useMemo(() => activeWork(view, work), [view, work]);
  const set = (patch: Partial<WorkFilter>) => setBotPrefs({ work: { ...work, ...patch } });
  const projects = [...new Set(all.map((entry) => entry.project).filter(Boolean))];
  const filtered = Object.values(work).some(Boolean);
  return (
    <section aria-label="Active work" className="bots-page">
      <PageHead title="Active work" note="Running, queued and waiting jobs.">
        <span role="status" className="bots-quiet">
          {filtered ? `${shown.length} of ${all.length}` : `${all.length} active`}
        </span>
        <Choice
          hideLabel
          label="Bot"
          value={work.bot}
          options={botOptions(view, ["", "Every bot"])}
          onChange={(bot) => set({ bot })}
        />
        <Choice
          hideLabel
          label="State"
          value={work.state}
          options={[
            ["", "Any state"],
            ["working", "Working"],
            ["queued", t("Queued")],
            ["waiting", "Needs you"],
          ]}
          onChange={(state) => set({ state: state as WorkFilter["state"] })}
        />
        {projects.length > 0 && (
          <Choice
            hideLabel
            label="Project"
            value={work.project}
            options={[["", "Any project"], ...projects.map((path) => [path, folderName(path)] as [string, string])]}
            onChange={(project) => set({ project })}
          />
        )}
        {filtered && (
          <Button variant="ghost" size="sm" onClick={() => setBotPrefs({ work: ALL_WORK })}>
            Show all
          </Button>
        )}
      </PageHead>
      <Places {...props} here="work" />
      <Notices acts={acts} />
      {shown.length === 0 ? (
        <Empty title={all.length ? "Nothing matches the filter." : "No bot works now."} />
      ) : (
        <List
          label="Active jobs"
          count={shown.length}
          keyOf={(index) => shown[index]!.key}
          size={96}
          render={(index) => <Work entry={shown[index]!} {...props} />}
        />
      )}
    </section>
  );
}

function Work({ entry, view, now, go, openSession, acts }: PageProps & { entry: WorkEntry }) {
  const t = useTranslation();
  const { job } = entry;
  const bot = view.bots.find((one) => one.id === entry.bot);
  const [giving, setGiving] = useState(false);
  return (
    <article className="bots-card" data-depth={Math.min(entry.depth, 3)} aria-label={entry.title || "Untitled"}>
      <header>
        <Badge size="sm" tone={jobTone(entry.state)}>
          {JOB_LABEL[entry.state]}
        </Badge>
        <BotName bot={bot} onOpen={bot && (() => go({ page: "bot", id: bot.id }))} />
        {entry.project && <span className="bots-quiet">{folderName(entry.project)}</span>}
        <span className="flex-1" />
        <time className="bots-quiet">{relativeTime(entry.at, now)}</time>
      </header>
      <h2>{entry.title || "Untitled"}</h2>
      {entry.why && <p className="bots-quiet">{entry.why}</p>}
      <p className="bots-quiet">
        {[
          entry.parts.all > 0 && `${entry.parts.done} of ${entry.parts.all} parts ended`,
          job && `${amount(entry.tokens)} tokens${job.budget && !job.parent ? ` of ${amount(job.budget)}` : ""}`,
          entry.cost > 0 && dollars(entry.cost),
          job && job.resumed > 0 && `resumed ${job.resumed} times after a restart`,
          job?.no_merge && "nothing may be merged",
          !job && "a turn in a conversation",
        ]
          .filter(Boolean)
          .join(" · ")}
      </p>
      {job && entry.parts.all > 0 && (
        <progress aria-label="Parts that ended" value={entry.parts.done} max={entry.parts.all} />
      )}
      <Links job={job?.links ?? []} />
      <footer>
        {entry.session && (
          <Button size="sm" variant="secondary" onClick={() => openSession(entry.session)}>
            {entry.state === "waiting" ? "Answer in the session" : t("Open session")}
          </Button>
        )}
        {job && (
          <>
            <Button size="sm" variant="ghost" disabled={view.read_only} onClick={() => setGiving(!giving)}>
              Give to another bot
            </Button>
            <Button
              size="sm"
              variant="ghost"
              disabled={!!acts.busy}
              onClick={() => void acts.change({ type: "cancel", job: job.id }, "Cancelled, with its parts.")}
            >
              {t("Cancel")}
            </Button>
          </>
        )}
        {giving && job && (
          <Choice
            label="Give it to"
            value=""
            options={[
              ["", "Choose a bot"],
              ...view.bots
                .filter((one) => one.state === "active" && one.id !== job.bot)
                .map((one) => [one.id, one.name] as [string, string]),
            ]}
            onChange={(to) => {
              if (!to) return;
              setGiving(false);
              void acts.change({ type: "hand_over", job: job.id, bot: to }, "Handed over.");
            }}
          />
        )}
      </footer>
    </article>
  );
}

export function Links({ job }: { job: { repo: string; kind: string; number: number }[] }) {
  if (!job.length) return null;
  return (
    <p className="bots-quiet">
      {job.map((link) => `${link.repo} ${link.kind === "pr" ? "PR" : "issue"} #${link.number}`).join(" · ")}
    </p>
  );
}
