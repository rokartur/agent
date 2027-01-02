// Inbox: what waits for the user, from every bot. Active work: the jobs that did not end. An answer goes to the one
// job or session it is for, and Rust refuses the second answer to the same question.
import { Badge } from "@rokartur/ui/badge";
import { Button } from "@rokartur/ui/button";
import { SegmentedControlList, SegmentedControlRoot } from "@rokartur/ui/segmented-control";
import { Textarea } from "@rokartur/ui/textarea";
import { listen } from "@tauri-apps/api/event";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useVirtualizer } from "@tanstack/react-virtual";
import { AnimatePresence, motion } from "motion/react";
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
  withAnswered,
  type InboxEntry,
  type InboxKind,
  type WorkEntry,
  type WorkFilter,
} from "./bots-model";
import { BotName, botOptions, Choice, Empty, Notices, PageHead, Text, type PageProps } from "./bots-parts";
import { setBotPrefs, useBotPrefs } from "./bots-prefs";
import { useTranslation } from "./internationalization";
import { DrawnCheck } from "./icon-swap";
import { answer, sessionRecords, setUnread } from "./ipc";
import { useListMotion } from "./list-motion";
import { arriving, ms, rise } from "./motion";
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
  const answers = useAnswers();
  const all = useMemo(() => inbox(view, t), [view, t]);
  const open = all.filter((entry) => (!kind || entry.kind === kind) && (!bot || entry.bot === bot));
  const shown = withAnswered(
    open,
    answers.all.map(({ entry }) => entry),
  );
  const readable = open.filter(
    (entry) => entry.kind === "result" || entry.kind === "error" || entry.kind === "message",
  );
  return (
    <section aria-label={t("Inbox")} className="bots-page">
      <PageHead title={t("Inbox")} note={t("Questions, approvals, errors and results of every bot.")}>
        <span role="status" className="bots-quiet">
          {open.length === all.length
            ? t("{count} open", { count: all.length })
            : t("{count} of {total}", { count: open.length, total: all.length })}
        </span>
        <Choice
          hideLabel
          label={t("Kind")}
          value={kind}
          options={[
            ["", t("Everything")],
            ...Object.entries(INBOX_LABEL).map(([one, label]) => [one, t(label)] as [string, string]),
          ]}
          onChange={setKind}
        />
        <Choice
          hideLabel
          label={t("Bot")}
          value={bot}
          options={botOptions(view, ["", t("Every bot")])}
          onChange={setBot}
        />
        <MarkRead entries={readable} {...props} />
      </PageHead>
      <Places {...props} here="inbox" />
      <Notices acts={acts} />
      <AnimatePresence initial={false}>
        {shown.length === 0 && (
          <motion.div {...rise} exit={undefined}>
            <Empty title={all.length ? t("Nothing matches the filter.") : t("Nothing waits for you.")} />
          </motion.div>
        )}
      </AnimatePresence>
      {shown.length > 0 && (
        <List
          label={t("Inbox entries")}
          count={shown.length}
          keyOf={(index) => shown[index]!.key}
          size={132}
          scope={`${kind} ${bot}`}
          render={(index) => <Entry entry={shown[index]!} answers={answers} {...props} />}
        />
      )}
    </section>
  );
}

/** An entry and what became of it, once that is known. */
type Answered = { entry: InboxEntry; result: string };
type Answers = ReturnType<typeof useAnswers>;

/** The entries an answer is on its way for, and for a moment those that have it. */
function useAnswers() {
  const [all, setAll] = useState<Answered[]>([]);
  const drop = (key: string) => setAll((now) => now.filter(({ entry }) => entry.key !== key));
  const put = (one: Answered) => setAll((now) => [...now.filter(({ entry }) => entry.key !== one.entry.key), one]);
  return {
    all,
    /** Keeps the entry while `work` answers it, then has it say `result` and go. Null, as an error, leaves it open. */
    give: async <T,>(entry: InboxEntry, result: string, work: Promise<T>): Promise<T> => {
      put({ entry, result: "" });
      const made = await work.catch((failure: unknown) => {
        drop(entry.key);
        throw failure;
      });
      if (made === null) drop(entry.key);
      else {
        put({ entry, result });
        setTimeout(() => drop(entry.key), ms.standard + 500);
      }
      return made;
    },
  };
}

/** The Inbox and the active work, which open from one button of the sidebar. */
function Places({ view, go, here }: PageProps & { here: "inbox" | "work" }) {
  const t = useTranslation();
  const waiting = inbox(view).length;
  const working = activeWork(view).length;
  return (
    <div className="bots-places">
      <SegmentedControlRoot
        label={t("What to show")}
        options={[
          { value: "inbox", label: waiting ? `${t("Inbox")} (${waiting})` : t("Inbox") },
          { value: "work", label: working ? `${t("Active work")} (${working})` : t("Active work") },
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
  scope,
  render,
}: {
  label: string;
  count: number;
  keyOf: (index: number) => string;
  size: number;
  /** What the list is narrowed to. */
  scope: string;
  render: (index: number) => React.ReactNode;
}) {
  const [scroll, setScroll] = useState<HTMLDivElement | null>(null);
  const [opened] = useState(() => performance.now());
  const virtual = useVirtualizer({
    count,
    getScrollElement: () => scroll,
    getItemKey: keyOf,
    estimateSize: () => size,
    overscan: 4,
    initialRect: { width: 800, height: 900 },
  });
  const height = virtual.getTotalSize();
  const slots = virtual.getVirtualItems();
  useListMotion(scroll, virtual.measurementsCache, {
    key: (slot) => String(slot.key),
    start: (slot) => slot.start,
    size: (slot) => slot.size,
    scope,
    // The questions are read once the list is open, and their cards grow then.
    when: () => performance.now() - opened > 600,
  });
  return (
    <div ref={setScroll} className="bots-scroll">
      <ul aria-label={label} className="bots-list" style={{ height }}>
        {slots.map((slot) => (
          <li
            key={slot.key}
            data-item-key={slot.key}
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
  const t = useTranslation();
  return (
    <Button
      variant="secondary"
      size="sm"
      disabled={!entries.length || !!acts.busy}
      onClick={() => void read(entries, acts)}
    >
      {t("Mark shown as read")}
    </Button>
  );
}

/** Null when it failed. */
async function read(entries: InboxEntry[], acts: PageProps["acts"]) {
  const jobs = entries.flatMap((entry) => (entry.job && entry.key.startsWith("job:") ? [entry.job.id] : []));
  const sessions = entries.flatMap((entry) => (entry.session ? [entry.session] : []));
  if (jobs.length && (await acts.change({ type: "read", jobs })) === null) return null;
  if (sessions.length && (await acts.run(() => setUnread(sessions, false))) === null) return null;
}

function Entry({
  entry,
  answers,
  view,
  now,
  go,
  openSession,
  acts,
}: PageProps & { entry: InboxEntry; answers: Answers }) {
  const t = useTranslation();
  const card = useRef<HTMLElement>(null);
  const result = answers.all.find((one) => one.entry.key === entry.key)?.result;
  const give = async <T,>(said: string, work: Promise<T>) => {
    const next = card.current!.contains(document.activeElement) && nextCard(card.current!);
    const made = await answers.give(entry, said, work);
    // On the card and not on its first button: Enter pressed twice must not approve what was not read.
    if (made !== null && next) next.focus({ preventScroll: true });
    return made;
  };
  /** The page's changes, said on the card in place of the notice over the list. */
  const here: PageProps["acts"] = {
    ...acts,
    change: (change, said = t("Done."), key) => give(said, acts.change(change, "", key)),
  };
  const bot = view.bots.find((one) => one.id === entry.bot);
  const { job, approval, memory } = entry;
  const locked = !!acts.busy;
  const captain = job?.parent ? view.jobs.find((one) => one.id === job.parent) : undefined;
  return (
    <article
      ref={card}
      tabIndex={-1}
      className="bots-card"
      data-kind={entry.kind}
      data-answered={!!result || undefined}
      aria-label={`${t(INBOX_LABEL[entry.kind])}: ${entry.title}`}
    >
      {result && (
        <motion.p
          role="status"
          className="bots-result"
          initial={{ opacity: 0 }}
          animate={{ opacity: 1, transition: arriving }}
        >
          <DrawnCheck className="size-4" />
          {result}
        </motion.p>
      )}
      <header>
        <Badge size="sm" tone={TONE[entry.kind]}>
          {t(INBOX_LABEL[entry.kind])}
        </Badge>
        <BotName bot={bot} onOpen={bot && (() => go({ page: "bot", id: bot.id }))} />
        {captain && <span className="bots-quiet">{t("part of {title}", { title: captain.title })}</span>}
        <span className="flex-1" />
        {entry.at > 0 && <time className="bots-quiet">{relativeTime(entry.at, now, t)}</time>}
      </header>
      <h2>{entry.title || t("Untitled")}</h2>
      {entry.kind === "question" && entry.session ? (
        <SessionQuestion session={entry.session} fallback={entry.text} give={(work) => give(t("Answered."), work)} />
      ) : (
        <Text text={entry.text} />
      )}
      {approval && (
        <p className="bots-quiet">
          {approval.repo}
          {approval.number ? ` ${approval.kind === "pr" ? t("pull request") : t("issue")} #${approval.number}` : ""}
          {approval.head
            ? ` ${t("at {commit}. A newer commit needs a new approval.", { commit: approval.head.slice(0, 10) })}`
            : ""}
        </p>
      )}
      {memory?.versions.length ? (
        <p className="bots-quiet">
          {t("Now:")} {memory.versions.at(-1)!.text || t("forgotten")}
        </p>
      ) : null}
      {memory?.proposed?.source.quote && <blockquote>{memory.proposed.source.quote}</blockquote>}
      <footer>
        {entry.kind === "approval" && (
          <>
            <Button
              size="sm"
              disabled={locked || view.read_only}
              onClick={() => void here.change({ type: "approve", approval: approval!.id, yes: true }, t("Approved."))}
            >
              {approval!.merge ? t("Approve the merge") : t("Approve")}
            </Button>
            <Button
              size="sm"
              variant="secondary"
              disabled={locked}
              onClick={() => void here.change({ type: "approve", approval: approval!.id, yes: false }, t("Refused."))}
            >
              {t("Refuse")}
            </Button>
          </>
        )}
        {entry.kind === "suggestion" && (
          <>
            <Button
              size="sm"
              disabled={locked}
              onClick={() => void here.change({ type: "accept", job: job!.id, yes: true }, t("Started."))}
            >
              {t("Start")}
            </Button>
            <Button
              size="sm"
              variant="secondary"
              disabled={locked}
              onClick={() => void here.change({ type: "accept", job: job!.id, yes: false }, t("Left out."))}
            >
              {t("Not now")}
            </Button>
          </>
        )}
        {entry.kind === "rule" && (
          <>
            <Button
              size="sm"
              disabled={locked}
              onClick={() => void here.change({ type: "decide", memory: memory!.id, accept: true }, t("Saved."))}
            >
              {t("Remember")}
            </Button>
            <Button
              size="sm"
              variant="secondary"
              disabled={locked}
              onClick={() => void here.change({ type: "decide", memory: memory!.id, accept: false }, t("Left out."))}
            >
              {t("Do not")}
            </Button>
            {memory!.kind === "procedure" && (
              <Button
                size="sm"
                variant="ghost"
                disabled={locked || view.read_only}
                onClick={() =>
                  void acts.change({ type: "test", memory: memory!.id }, t("The test runs in Active work."))
                }
              >
                {t("Test it first")}
              </Button>
            )}
          </>
        )}
        {entry.kind === "error" && job && <Resume job={job.id} acts={here} disabled={view.read_only} />}
        {(entry.kind === "error" || entry.kind === "result" || entry.kind === "message") &&
          (entry.job || entry.key.startsWith("session:")) && (
            <Button
              size="sm"
              variant="secondary"
              disabled={locked}
              onClick={() => void give(t("Read."), read([entry], acts))}
            >
              {t("Mark as read")}
            </Button>
          )}
        {entry.import && (
          <Button size="sm" variant="secondary" onClick={() => go({ page: "import", id: entry.import!.id })}>
            {t("Open the import")}
          </Button>
        )}
        {entry.session && (
          <Button size="sm" variant="ghost" onClick={() => openSession(entry.session!)}>
            {t("Open thread")}
          </Button>
        )}
      </footer>
    </article>
  );
}

/** The card under this one, or over it when this is the last. */
function nextCard(card: HTMLElement) {
  const row = card.closest("li")!;
  return (row.nextElementSibling ?? row.previousElementSibling)?.querySelector<HTMLElement>("article");
}

/** The question or permission a session waits on, answered here; its session goes on, and only that one. */
function SessionQuestion({
  session,
  fallback,
  give,
}: {
  session: string;
  fallback: string;
  /** Shows on the card how `work`, which sends the answer, ends. */
  give: (work: Promise<unknown>) => Promise<unknown>;
}) {
  const t = useTranslation();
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
  if (!request) return <Text text={read.isPending ? t("Reading the question…") : fallback} />;
  const reply = async (value: unknown) => {
    await give(answer(session, request.request, value));
    await client.invalidateQueries({ queryKey: ["bots-question", session] });
    await client.invalidateQueries({ queryKey: ["bots"] });
  };
  if (request.kind === "question")
    return (
      <Suspense fallback={<p role="status">{t("Loading the question…")}</p>}>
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
        {t("Resume…")}
      </Button>
    );
  return (
    <form
      className="flex w-full flex-col gap-2"
      onSubmit={(event) => {
        event.preventDefault();
        void acts
          .change({ type: "resume", job, text }, t("It goes on."))
          .then((done) => done !== null && setOpen(false));
      }}
    >
      <Textarea
        label={t("What should it do now?")}
        placeholder={t("Leave it empty to go on where it stopped.")}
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
  const shown = useMemo(() => activeWork(view, work, undefined, t), [view, work, t]);
  const set = (patch: Partial<WorkFilter>) => setBotPrefs({ work: { ...work, ...patch } });
  const projects = [...new Set(all.map((entry) => entry.project).filter(Boolean))];
  const filtered = Object.values(work).some(Boolean);
  return (
    <section aria-label={t("Active work")} className="bots-page">
      <PageHead title={t("Active work")} note={t("Running, queued and waiting jobs.")}>
        <span role="status" className="bots-quiet">
          {filtered
            ? t("{count} of {total}", { count: shown.length, total: all.length })
            : t("{count} active", { count: all.length })}
        </span>
        <Choice
          hideLabel
          label={t("Bot")}
          value={work.bot}
          options={botOptions(view, ["", t("Every bot")])}
          onChange={(bot) => set({ bot })}
        />
        <Choice
          hideLabel
          label={t("State")}
          value={work.state}
          options={[
            ["", t("Any state")],
            ["working", t("Working")],
            ["queued", t("Queued")],
            ["waiting", t("Needs you")],
          ]}
          onChange={(state) => set({ state: state as WorkFilter["state"] })}
        />
        {projects.length > 0 && (
          <Choice
            hideLabel
            label={t("Project")}
            value={work.project}
            options={[["", t("Any project")], ...projects.map((path) => [path, folderName(path)] as [string, string])]}
            onChange={(project) => set({ project })}
          />
        )}
        {filtered && (
          <Button variant="ghost" size="sm" onClick={() => setBotPrefs({ work: ALL_WORK })}>
            {t("Show all")}
          </Button>
        )}
      </PageHead>
      <Places {...props} here="work" />
      <Notices acts={acts} />
      {shown.length === 0 ? (
        <Empty title={all.length ? t("Nothing matches the filter.") : t("No bot works now.")} />
      ) : (
        <List
          label={t("Active jobs")}
          count={shown.length}
          keyOf={(index) => shown[index]!.key}
          size={96}
          scope={JSON.stringify(work)}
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
  const tokens = `${amount(entry.tokens)} ${t("tokens")}`;
  return (
    <article className="bots-card" data-depth={Math.min(entry.depth, 3)} aria-label={entry.title || t("Untitled")}>
      <header>
        <Badge size="sm" tone={jobTone(entry.state)}>
          {t(JOB_LABEL[entry.state])}
        </Badge>
        <BotName bot={bot} onOpen={bot && (() => go({ page: "bot", id: bot.id }))} />
        {entry.project && <span className="bots-quiet">{folderName(entry.project)}</span>}
        <span className="flex-1" />
        <time className="bots-quiet">{relativeTime(entry.at, now, t)}</time>
      </header>
      <h2>{entry.title || t("Untitled")}</h2>
      {entry.why && <p className="bots-quiet">{entry.why}</p>}
      <p className="bots-quiet">
        {[
          entry.parts.all > 0 &&
            t("{count} of {total} parts ended", { count: entry.parts.done, total: entry.parts.all }),
          job &&
            (job.budget && !job.parent ? t("{tokens} of {budget}", { tokens, budget: amount(job.budget) }) : tokens),
          entry.cost > 0 && dollars(entry.cost, t),
          job && job.resumed > 0 && t("resumed {count} times after a restart", { count: job.resumed }),
          job?.no_merge && t("nothing may be merged"),
          !job && t("a turn in a conversation"),
        ]
          .filter(Boolean)
          .join(" · ")}
      </p>
      {job && entry.parts.all > 0 && (
        <progress aria-label={t("Parts that ended")} value={entry.parts.done} max={entry.parts.all} />
      )}
      <Links job={job?.links ?? []} />
      <footer>
        {entry.session && (
          <Button size="sm" variant="secondary" onClick={() => openSession(entry.session)}>
            {entry.state === "waiting" ? t("Answer in the thread") : t("Open thread")}
          </Button>
        )}
        {job && (
          <>
            <Button size="sm" variant="ghost" disabled={view.read_only} onClick={() => setGiving(!giving)}>
              {t("Give to another bot")}
            </Button>
            <Button
              size="sm"
              variant="ghost"
              disabled={!!acts.busy}
              onClick={() => void acts.change({ type: "cancel", job: job.id }, t("Cancelled, with its parts."))}
            >
              {t("Cancel")}
            </Button>
          </>
        )}
        {giving && job && (
          <Choice
            label={t("Give it to")}
            value=""
            options={[
              ["", t("Choose a bot")],
              ...view.bots
                .filter((one) => one.state === "active" && one.id !== job.bot)
                .map((one) => [one.id, one.name] as [string, string]),
            ]}
            onChange={(to) => {
              if (!to) return;
              setGiving(false);
              void acts.change({ type: "hand_over", job: job.id, bot: to }, t("Handed over."));
            }}
          />
        )}
      </footer>
    </article>
  );
}

export function Links({ job }: { job: { repo: string; kind: string; number: number }[] }) {
  const t = useTranslation();
  if (!job.length) return null;
  return (
    <p className="bots-quiet">
      {job.map((link) => `${link.repo} ${link.kind === "pr" ? "PR" : t("issue")} #${link.number}`).join(" · ")}
    </p>
  );
}
