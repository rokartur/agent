// A bot's own page: its conversations, work, memory, routines, computer and history.
import { Badge } from "@rokartur/ui/badge";
import { Button } from "@rokartur/ui/button";
import { Checkbox } from "@rokartur/ui/checkbox";
import { Input } from "@rokartur/ui/input";
import { SegmentedControlList, SegmentedControlRoot } from "@rokartur/ui/segmented-control";
import { Textarea } from "@rokartur/ui/textarea";
import { useQuery } from "@tanstack/react-query";
import { useLayoutEffect, useRef, useState } from "react";
import { folderName, formatWhen, relativeTime } from "./automations-model";
import { useArrivals } from "./bots-arrivals";
import { CalendarPage } from "./bots-calendar";
import { BotComputer } from "./bots-computer";
import { Figure } from "./bots-figure";
import { Links, Resume } from "./bots-inbox";
import { botsLog, NEW_JOB, newMemory, type Bot, type Job, type Memory } from "./bots-ipc";
import { amount, byBot, dollars, ended, JOB_LABEL, jobTone, STATUS_LABEL, statusOf, type BotTab } from "./bots-model";
import { attend, react } from "./bots-motion";
import { Choice, Empty, Notices, Text, type PageProps } from "./bots-parts";
import { Icon } from "./icon";
import { msg, useTranslation } from "./internationalization";
import { ease, ms, play } from "./motion";

const TABS: { value: BotTab; label: string }[] = [
  { value: "chats", label: msg("Conversations") },
  { value: "work", label: msg("Work") },
  { value: "memory", label: msg("Memory") },
  { value: "routines", label: msg("Routines") },
  { value: "computer", label: msg("Computer") },
  { value: "activity", label: msg("History") },
];

export function BotPage(props: PageProps & { id: string; tab: BotTab }) {
  const t = useTranslation();
  const { view, id, tab, go, acts, openSession } = props;
  const page = useRef<HTMLElement>(null);
  const shown = useRef(tab);
  useLayoutEffect(() => {
    if (shown.current === tab) return;
    shown.current = tab;
    const content = page.current?.lastElementChild;
    if (content)
      play(
        content,
        [
          { opacity: 0, translate: "0 4px" },
          { opacity: 1, translate: "0 0" },
        ],
        {
          duration: ms.fast,
          ease: ease.enter,
        },
      );
  }, [tab]);
  const bot = view.bots.find((one) => one.id === id);
  if (!bot)
    return (
      <section aria-label={t("Bot")} className="bots-page">
        <Empty title={t("This bot no longer exists.")} />
      </section>
    );
  const status = statusOf(bot, byBot(view).get(id));
  const state = (next: Bot["state"], note: string) => acts.change({ type: "state", bot: id, state: next }, note);
  const chat = async () => {
    const made = await acts.change({ type: "open", bot: id, project: "" });
    if (made) openSession(made, "new");
  };
  return (
    <section ref={page} aria-label={bot.name} className="bots-page">
      <header className="bots-head">
        <Figure key={id} avatar={bot.avatar} size={36} status={status} asleep={bot.state === "paused"} />
        <div className="min-w-0 flex-1">
          <h1>{bot.name}</h1>
          <p>
            {[
              bot.captain ? t("Captain") : t("Performer"),
              bot.role,
              bot.group,
              bot.project ? folderName(bot.project) : t("No project"),
              bot.state === "archived" ? t("Archived") : t(STATUS_LABEL[status]),
            ]
              .filter(Boolean)
              .join(" · ")}
          </p>
        </div>
        {bot.state === "active" ? (
          <Button size="sm" disabled={!!acts.busy || view.read_only} onClick={() => void chat()}>
            {t("New conversation")}
          </Button>
        ) : (
          <Button size="sm" disabled={!!acts.busy} onClick={() => void state("active", t("Back to work."))}>
            {bot.state === "paused" ? t("Resume") : t("Restore")}
          </Button>
        )}
        {bot.state === "active" && (
          <Button
            size="sm"
            variant="secondary"
            disabled={!!acts.busy}
            onClick={() => void state("paused", t("Paused. Its running turns were stopped."))}
          >
            {t("Pause")}
          </Button>
        )}
        <Button size="sm" variant="secondary" onClick={() => go({ page: "edit", id })}>
          {t("Edit")}
        </Button>
        {bot.project && (
          <Button
            size="sm"
            variant="ghost"
            title={t("Writes its profile to .agents/bots of the project, without its access, account or agent")}
            disabled={!!acts.busy}
            onClick={() =>
              void acts.change(
                { type: "share", bot: id },
                t("Written to .agents/bots. Commit it, and everyone who works in the project can add this bot."),
              )
            }
          >
            {t("Keep in the repository")}
          </Button>
        )}
        {bot.state !== "archived" && (
          <Button
            size="sm"
            variant="ghost"
            disabled={!!acts.busy}
            onClick={() => void state("archived", t("Archived. Its history and threads stay."))}
          >
            {t("Archive|button")}
          </Button>
        )}
      </header>
      <Notices acts={acts} />
      <SegmentedControlRoot
        label={t("Show")}
        options={TABS.map((one) => ({ ...one, label: t(one.label) }))}
        value={tab}
        onValueChange={(next) => go({ page: "bot", id, tab: next as BotTab })}
      >
        <SegmentedControlList />
      </SegmentedControlRoot>
      {tab === "computer" ? (
        <BotComputer key={id} bot={bot} acts={acts} />
      ) : (
        <div className="bots-scroll" key={`${id}:${tab}`}>
          {tab === "chats" && <Chats bot={bot} {...props} />}
          {tab === "work" && <Jobs bot={bot} {...props} />}
          {tab === "memory" && <Memories bot={bot} {...props} />}
          {tab === "routines" && <CalendarPage {...props} bot={id} />}
          {tab === "activity" && <Log bot={id} {...props} />}
        </div>
      )}
    </section>
  );
}

function Chats({ bot, view, now, go, openSession, acts }: PageProps & { bot: Bot }) {
  const t = useTranslation();
  const sessions = view.sessions.filter((session) => session.bot === bot.id).sort((a, b) => b.updated - a.updated);
  const rooms = view.rooms.filter((room) => room.members.includes(bot.id));
  if (!sessions.length && !rooms.length) return <Empty title={t("No conversations yet.")} />;
  return (
    <ul className="bots-stacked">
      {rooms.map((room) => (
        <li key={room.id} className="bots-line-row">
          <Icon name="users" />
          <button type="button" className="bots-link" onClick={() => go({ page: "room", id: room.id })}>
            {room.name}
          </button>
          <time className="bots-quiet">{relativeTime(room.messages.at(-1)?.at ?? room.created, now, t)}</time>
        </li>
      ))}
      {sessions.map((session) => (
        <li key={session.id} className="bots-line-row">
          <Icon name={session.archived ? "archive" : "message-circle"} />
          <button type="button" className="bots-link" onClick={() => openSession(session.id)}>
            {session.title || t("New conversation")}
          </button>
          {session.running && <Badge size="sm">{t("Working")}</Badge>}
          {session.asks && (
            <Badge size="sm" tone="warning">
              {t("Needs you")}
            </Badge>
          )}
          {session.unread && <span role="img" aria-label={t("Unread")} className="bots-dot" />}
          <span className="bots-quiet">{folderName(session.project)}</span>
          <time className="bots-quiet">{relativeTime(session.updated, now, t)}</time>
          <Button
            size="sm"
            variant="ghost"
            disabled={!!acts.busy || session.running}
            onClick={() =>
              void acts.change(
                { type: "attach", session: session.id, bot: "" },
                t("The thread is yours now. Its history stays."),
              )
            }
          >
            {t("Take from the bot")}
          </Button>
        </li>
      ))}
    </ul>
  );
}

function Jobs({ bot, view, now, openSession, acts }: PageProps & { bot: Bot }) {
  const t = useTranslation();
  const [prompt, setPrompt] = useState("");
  const [worktree, setWorktree] = useState(false);
  const [noMerge, setNoMerge] = useState(true);
  const jobs = view.jobs.filter((job) => job.bot === bot.id).sort((a, b) => b.created - a.created);
  const list = useRef<HTMLUListElement>(null);
  const form = useRef<HTMLFormElement>(null);
  const head = () => form.current?.closest(".bots-page")?.querySelector(".bots-head");
  useArrivals(
    list,
    jobs.slice(0, 100).map(({ id }) => id),
    () => 6,
  );
  return (
    <>
      {bot.state === "active" && (
        <form
          ref={form}
          className="bots-card"
          onSubmit={(event) => {
            event.preventDefault();
            const job: Job = { ...NEW_JOB, bot: bot.id, prompt, worktree, no_merge: noMerge };
            void acts.change({ type: "start", job, attachments: [] }, t("Queued.")).then((made) => {
              react(head(), made ? "catch" : "shake");
              if (made) setPrompt("");
            });
          }}
        >
          <Textarea
            label={bot.captain ? t("Give the team a job") : t("Give it a job")}
            rows={3}
            value={prompt}
            onChange={(event) => {
              setPrompt(event.target.value);
              attend(head(), event.target);
            }}
          />
          <footer>
            <Checkbox
              label={t("Work in a new worktree")}
              checked={worktree || bot.worktree}
              disabled={!bot.project || bot.worktree}
              onCheckedChange={(on) => setWorktree(on === true)}
            />
            <Checkbox
              label={t("Nothing may be merged")}
              checked={noMerge}
              onCheckedChange={(on) => setNoMerge(on === true)}
            />
            <span className="flex-1" />
            <Button size="sm" type="submit" disabled={!prompt.trim() || view.read_only} loading={acts.busy === "start"}>
              {t("Start")}
            </Button>
          </footer>
        </form>
      )}
      {!jobs.length && <Empty title={t("No jobs yet.")} />}
      <ul ref={list} className="bots-stacked">
        {jobs.slice(0, 100).map((job) => (
          <li key={job.id}>
            <article className="bots-card" aria-label={job.title}>
              <header>
                <Badge size="sm" tone={jobTone(job.state)}>
                  {t(JOB_LABEL[job.state])}
                </Badge>
                {job.parent && (
                  <span className="bots-quiet">
                    {t("part of {title}", { title: view.jobs.find((one) => one.id === job.parent)?.title ?? "" })}
                  </span>
                )}
                <span className="flex-1" />
                <span className="bots-quiet">
                  {amount(job.tokens)} {t("tokens")}
                  {job.cost ? `, ${dollars(job.cost, t)}` : ""}
                </span>
                <time className="bots-quiet">{relativeTime(job.updated, now, t)}</time>
              </header>
              <h2>{job.title}</h2>
              <Links job={job.links} />
              <details>
                <summary>{job.report ? t("Report") : t("Prompt")}</summary>
                <Text text={job.report || job.prompt} />
              </details>
              <footer>
                {(job.state === "failed" || job.state === "cancelled") && (
                  <Resume job={job.id} acts={acts} disabled={view.read_only} />
                )}
                {!ended(job.state) && (
                  <Button
                    size="sm"
                    variant="ghost"
                    disabled={!!acts.busy}
                    onClick={() => void acts.change({ type: "cancel", job: job.id }, t("Cancelled, with its parts."))}
                  >
                    {t("Cancel")}
                  </Button>
                )}
                {job.session && (
                  <Button size="sm" variant="ghost" onClick={() => openSession(job.session)}>
                    {t("Open thread")}
                  </Button>
                )}
              </footer>
            </article>
          </li>
        ))}
      </ul>
    </>
  );
}

// ---- Memory ---------------------------------------------------------------------------------------------------------

const KINDS: [Memory["kind"], string, string][] = [
  ["rule", msg("Rules"), msg("New rule")],
  ["fact", msg("Facts"), msg("New fact")],
  ["procedure", msg("Procedures"), msg("New procedure")],
  ["open", msg("Open points"), msg("New open point")],
  ["summary", msg("Where the work stands"), ""],
];
const SCOPES: [string, string][] = [
  ["private", msg("Only this bot")],
  ["team", msg("The captain and its team")],
  ["project", msg("Every bot in the project")],
];

function Memories(props: PageProps & { bot: Bot }) {
  const t = useTranslation();
  const { bot, view, acts } = props;
  const [adding, setAdding] = useState<Memory | null>(null);
  const [what, setWhat] = useState("");
  const [session, setSession] = useState("");
  const own = view.memories.filter((memory) => memory.bot === bot.id);
  // What other bots share with this one, shown so the brief holds no surprise.
  const shared = view.memories.filter(
    (memory) =>
      memory.bot !== bot.id &&
      memory.versions.at(-1)?.text &&
      ((memory.scope === "project" && !!bot.project && memory.project === bot.project) ||
        (memory.scope === "team" && sameTeam(view.bots, memory.bot, bot.id))),
  );
  const sessions = view.sessions.filter((one) => one.bot === bot.id && !one.archived);
  return (
    <>
      {KINDS.map(([kind, title, add]) => {
        const memories = own.filter((memory) => memory.kind === kind);
        return (
          <section key={kind} aria-label={t(title)}>
            <div className="bots-subhead">
              <h2>{t(title)}</h2>
              {add && (
                <Button size="sm" variant="ghost" onClick={() => setAdding(newMemory(bot.id, kind))}>
                  {t(add)}
                </Button>
              )}
            </div>
            {adding?.kind === kind && (
              <MemoryForm memory={adding} acts={acts} project={bot.project} onDone={() => setAdding(null)} />
            )}
            {!memories.length && adding?.kind !== kind && <p className="bots-quiet">{t("None.")}</p>}
            <ul className="bots-stacked">
              {memories.map((memory) => (
                <li key={memory.id}>
                  <MemoryCard memory={memory} {...props} />
                </li>
              ))}
            </ul>
          </section>
        );
      })}
      <section aria-label={t("Show it how")}>
        <div className="bots-subhead">
          <h2>{t("Show it how")}</h2>
        </div>
        <form
          className="bots-card"
          onSubmit={(event) => {
            event.preventDefault();
            void acts
              .change(
                { type: "learn", bot: bot.id, session, what },
                t("It writes the steps down. They wait in the Inbox."),
              )
              .then((made) => made && setWhat(""));
          }}
        >
          <p className="bots-quiet">
            {t(
              "Do the task once in a thread, by hand or with the bot. It reads the thread, writes the steps down and asks you before it keeps them. You can test them first.",
            )}
          </p>
          <Choice
            label={t("Thread")}
            value={session}
            options={[
              ["", t("Choose a thread")],
              ...sessions.map((one) => [one.id, one.title || t("New conversation")] as [string, string]),
            ]}
            onChange={setSession}
          />
          <Input label={t("What to look at")} value={what} onChange={(event) => setWhat(event.target.value)} />
          <footer>
            <Button size="sm" type="submit" disabled={!session || !!acts.busy || view.read_only}>
              {t("Learn from it")}
            </Button>
          </footer>
        </form>
      </section>
      {shared.length > 0 && (
        <section aria-label={t("Shared with it")}>
          <div className="bots-subhead">
            <h2>{t("Shared with it")}</h2>
          </div>
          <ul className="bots-stacked">
            {shared.map((memory) => (
              <li key={memory.id} className="bots-card">
                <p>{memory.versions.at(-1)!.text}</p>
                <p className="bots-quiet">
                  {t(memory.scope === "team" ? "From {name}, for the team" : "From {name}, for the project", {
                    name: view.bots.find((one) => one.id === memory.bot)?.name ?? "",
                  })}
                </p>
              </li>
            ))}
          </ul>
        </section>
      )}
    </>
  );
}

const sameTeam = (bots: Bot[], one: string, other: string) =>
  bots.some((bot) => {
    const team = [bot.id, ...bot.team];
    return bot.captain && team.includes(one) && team.includes(other);
  });

function MemoryForm({
  memory,
  acts,
  project,
  onDone,
}: {
  memory: Memory;
  acts: PageProps["acts"];
  project: string;
  onDone: () => void;
}) {
  const t = useTranslation();
  const [text, setText] = useState(memory.versions.at(-1)?.text ?? "");
  const [title, setTitle] = useState(memory.title);
  const [scope, setScope] = useState<string>(memory.scope);
  const scopes = SCOPES.map(([value, label]) => [value, t(label)] as [string, string]);
  return (
    <form
      className="bots-card"
      onSubmit={(event) => {
        event.preventDefault();
        const next = { ...memory, title, scope: scope as Memory["scope"], project: scope === "project" ? project : "" };
        void acts
          .change({ type: "remember", memory: next, text }, t("Saved. The next prompt follows it."))
          .then((made) => made !== null && onDone());
      }}
    >
      {memory.kind === "procedure" && (
        <Input label={t("Name")} value={title} onChange={(event) => setTitle(event.target.value)} />
      )}
      <Textarea
        label={memory.kind === "procedure" ? t("Steps") : t("Text")}
        rows={memory.kind === "procedure" ? 8 : 2}
        value={text}
        onChange={(event) => setText(event.target.value)}
      />
      <Choice
        label={t("Who reads it")}
        value={scope}
        options={project ? scopes : scopes.slice(0, 2)}
        onChange={setScope}
      />
      <footer>
        <Button
          size="sm"
          type="submit"
          disabled={!text.trim() || (memory.kind === "procedure" && !title.trim()) || !!acts.busy}
        >
          {t("Save")}
        </Button>
        <Button size="sm" type="button" variant="ghost" onClick={onDone}>
          {t("Cancel")}
        </Button>
      </footer>
    </form>
  );
}

function MemoryCard({ memory, bot, view, go, openSession, acts }: PageProps & { bot: Bot; memory: Memory }) {
  const t = useTranslation();
  const [editing, setEditing] = useState(false);
  const now = memory.versions.at(-1);
  if (editing) return <MemoryForm memory={memory} acts={acts} project={bot.project} onDone={() => setEditing(false)} />;
  return (
    <article className="bots-card" aria-label={memory.title || now?.text || t("Proposed")}>
      <header>
        {memory.title && <h2>{memory.title}</h2>}
        {!now?.text && now && <Badge size="sm">{t("Forgotten")}</Badge>}
        {memory.proposed && (
          <Badge size="sm" tone="warning">
            {t("Change waits for you")}
          </Badge>
        )}
        <span className="flex-1" />
        <span className="bots-quiet">{t(SCOPES.find(([scope]) => scope === memory.scope)?.[1] ?? "")}</span>
      </header>
      {now?.text &&
        (memory.kind === "procedure" || memory.kind === "summary" ? <Text text={now.text} /> : <p>{now.text}</p>)}
      {memory.proposed && (
        <p>
          <strong>{t("Proposed:")}</strong> {memory.proposed.text || t("forget it")}
        </p>
      )}
      <MemorySource version={now ?? memory.proposed} memory={memory} view={view} go={go} openSession={openSession} />
      {memory.versions.length > 1 && (
        <details>
          <summary>{t("{count} versions", { count: memory.versions.length })}</summary>
          <ol className="bots-versions">
            {[...memory.versions].reverse().map((version, index) => (
              <li key={`${version.at}:${index}`}>
                <time className="bots-quiet">{formatWhen(version.at)}</time> {version.by_user ? t("you") : t("the bot")}
                : {version.text || t("forgotten")}
              </li>
            ))}
          </ol>
        </details>
      )}
      <footer>
        {memory.proposed && (
          <>
            <Button
              size="sm"
              disabled={!!acts.busy}
              onClick={() => void acts.change({ type: "decide", memory: memory.id, accept: true }, t("Saved."))}
            >
              {t("Accept")}
            </Button>
            <Button
              size="sm"
              variant="secondary"
              disabled={!!acts.busy}
              onClick={() => void acts.change({ type: "decide", memory: memory.id, accept: false })}
            >
              {t("Refuse")}
            </Button>
          </>
        )}
        <Button size="sm" variant="ghost" onClick={() => setEditing(true)}>
          {t("Edit")}
        </Button>
        {memory.versions.length > 1 && (
          <Button
            size="sm"
            variant="ghost"
            disabled={!!acts.busy}
            onClick={() => void acts.change({ type: "undo", memory: memory.id }, t("The version before holds again."))}
          >
            {t("Undo the last change")}
          </Button>
        )}
        {memory.kind === "procedure" && (
          <Button
            size="sm"
            variant="ghost"
            disabled={!!acts.busy || view.read_only || bot.state !== "active"}
            onClick={() => void acts.change({ type: "test", memory: memory.id }, t("The test runs in Active work."))}
          >
            {t("Test")}
          </Button>
        )}
        {now?.text && (
          <Button
            size="sm"
            variant="ghost"
            disabled={!!acts.busy}
            onClick={() =>
              void acts.change({ type: "remember", memory, text: "" }, t("Forgotten. Undo brings it back."))
            }
          >
            {t("Forget")}
          </Button>
        )}
      </footer>
    </article>
  );
}

function MemorySource({
  version,
  memory,
  view,
  go,
  openSession,
}: Pick<PageProps, "view" | "go" | "openSession"> & {
  version: Memory["versions"][number] | null | undefined;
  memory: Memory;
}) {
  const t = useTranslation();
  if (!version) return null;
  const { session, conversation, quote } = version.source;
  const known = view.sessions.some((one) => one.id === session);
  return (
    <>
      {quote && <blockquote>{quote}</blockquote>}
      <p className="bots-quiet">
        {version.by_user ? t("Written by you") : memory.import ? t("From an import") : t("From a conversation")},{" "}
        {formatWhen(version.at)}
        {session && known && (
          <>
            {" · "}
            <button type="button" className="bots-link" onClick={() => openSession(session)}>
              {t("Open its source")}
            </button>
          </>
        )}
        {conversation && memory.import && (
          <>
            {" · "}
            <button type="button" className="bots-link" onClick={() => go({ page: "import", id: memory.import })}>
              {t("Open the import")}
            </button>
          </>
        )}
      </p>
    </>
  );
}

function Log({ bot, view, now, openSession }: PageProps & { bot: string }) {
  const t = useTranslation();
  const log = useQuery({ queryKey: ["bots", "log", bot], queryFn: () => botsLog(bot) });
  if (log.isError)
    return (
      <p role="alert">
        {t("The history could not be read.")} {String(log.error)}
      </p>
    );
  if (!log.data?.length)
    return <Empty title={log.isPending ? t("Reading the history…") : t("It has not changed anything yet.")} />;
  return (
    <ul className="bots-stacked" aria-label={t("History")}>
      {log.data.slice(0, 300).map((action, index) => (
        <li key={`${action.at}:${index}`} className="bots-line-row">
          <Icon name={action.ok ? "check" : "circle-alert"} className={action.ok ? undefined : "text-danger"} />
          <div className="min-w-0 flex-1">
            <p>
              {action.what || action.tool} <span className="bots-quiet">{action.tool}</span>
            </p>
            {action.result && <p className="bots-quiet">{action.result}</p>}
          </div>
          {view.sessions.some((one) => one.id === action.session) && (
            <Button size="sm" variant="ghost" onClick={() => openSession(action.session)}>
              {t("Thread")}
            </Button>
          )}
          <time className="bots-quiet">{relativeTime(action.at, now, t)}</time>
        </li>
      ))}
    </ul>
  );
}
