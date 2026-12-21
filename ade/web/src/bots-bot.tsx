// A bot's own page: its conversations, work, memory, routines, computer and history, and the form its profile is
// changed in.
import { Badge } from "@rokartur/ui/badge";
import { Button } from "@rokartur/ui/button";
import { Checkbox } from "@rokartur/ui/checkbox";
import { Input } from "@rokartur/ui/input";
import { SegmentedControlList, SegmentedControlRoot } from "@rokartur/ui/segmented-control";
import { Switch } from "@rokartur/ui/switch";
import { Textarea } from "@rokartur/ui/textarea";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { folderName, formatWhen, relativeTime } from "./automations-model";
import { CalendarPage } from "./bots-calendar";
import { BotComputer } from "./bots-computer";
import { Figure } from "./bots-figure";
import { avatarOf, COLOR_NAMES, DRAWING_NAMES, FIGURE_COLORS, figureOf } from "./bots-figures";
import { Links, Resume, Text } from "./bots-inbox";
import { botsLog, NEW_BOT, NEW_JOB, newMemory, type Bot, type Job, type Memory } from "./bots-ipc";
import {
  amount,
  byBot,
  ended,
  groupNames,
  JOB_LABEL,
  jobTone,
  STATUS_LABEL,
  statusOf,
  type BotTab,
} from "./bots-model";
import { Choice, Empty, Notices, PageHead, type PageProps } from "./bots-parts";
import { useDeviceState } from "./device-ipc";
import { Icon } from "./icon";
import { agentsOnPath, projects as listProjects } from "./ipc";
import { pickFolder } from "./project-sources-ipc";

const TABS: { value: BotTab; label: string }[] = [
  { value: "chats", label: "Conversations" },
  { value: "work", label: "Work" },
  { value: "memory", label: "Memory" },
  { value: "routines", label: "Routines" },
  { value: "computer", label: "Computer" },
  { value: "activity", label: "History" },
];

export function BotPage(props: PageProps & { id: string; tab: BotTab }) {
  const { view, id, tab, go, acts, openSession } = props;
  const client = useQueryClient();
  const bot = view.bots.find((one) => one.id === id);
  if (!bot)
    return (
      <section aria-label="Bot" className="bots-page">
        <Empty title="This bot no longer exists." />
      </section>
    );
  const status = statusOf(bot, byBot(view).get(id));
  const state = (next: Bot["state"], note: string) => acts.change({ type: "state", bot: id, state: next }, note);
  const chat = async () => {
    const made = await acts.change({ type: "open", bot: id, project: "" });
    if (!made) return;
    await client.invalidateQueries({ queryKey: ["sessions"] });
    openSession(made);
  };
  return (
    <section aria-label={bot.name} className="bots-page">
      <header className="bots-head">
        <Figure avatar={bot.avatar} size={42} />
        <div className="min-w-0 flex-1">
          <h1>{bot.name}</h1>
          <p>
            {[
              bot.captain ? "Captain" : "Performer",
              bot.role,
              bot.group,
              bot.project ? folderName(bot.project) : "No project",
              bot.state === "archived" ? "Archived" : STATUS_LABEL[status],
            ]
              .filter(Boolean)
              .join(" · ")}
          </p>
        </div>
        {bot.state === "active" ? (
          <Button size="sm" disabled={!!acts.busy || view.read_only} onClick={() => void chat()}>
            New conversation
          </Button>
        ) : (
          <Button size="sm" disabled={!!acts.busy} onClick={() => void state("active", "Back to work.")}>
            {bot.state === "paused" ? "Resume" : "Restore"}
          </Button>
        )}
        {bot.state === "active" && (
          <Button
            size="sm"
            variant="secondary"
            disabled={!!acts.busy}
            onClick={() => void state("paused", "Paused. Its running turns were stopped.")}
          >
            Pause
          </Button>
        )}
        <Button size="sm" variant="secondary" onClick={() => go({ page: "edit", id })}>
          Edit
        </Button>
        {bot.state !== "archived" && (
          <Button
            size="sm"
            variant="ghost"
            disabled={!!acts.busy}
            onClick={() => void state("archived", "Archived. Its history and sessions stay.")}
          >
            Archive
          </Button>
        )}
      </header>
      <Notices acts={acts} />
      <SegmentedControlRoot
        label="Show"
        options={TABS}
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
  const sessions = view.sessions.filter((session) => session.bot === bot.id).sort((a, b) => b.updated - a.updated);
  const rooms = view.rooms.filter((room) => room.members.includes(bot.id));
  if (!sessions.length && !rooms.length) return <Empty title="No conversations yet." />;
  return (
    <ul className="bots-stacked">
      {rooms.map((room) => (
        <li key={room.id} className="bots-line-row">
          <Icon name="users" />
          <button type="button" className="bots-link" onClick={() => go({ page: "room", id: room.id })}>
            {room.name}
          </button>
          <time className="bots-quiet">{relativeTime(room.messages.at(-1)?.at ?? room.created, now)}</time>
        </li>
      ))}
      {sessions.map((session) => (
        <li key={session.id} className="bots-line-row">
          <Icon name={session.archived ? "archive" : "message-circle"} />
          <button type="button" className="bots-link" onClick={() => openSession(session.id)}>
            {session.title || "New conversation"}
          </button>
          {session.running && <Badge size="sm">Working</Badge>}
          {session.asks && (
            <Badge size="sm" tone="warning">
              Needs you
            </Badge>
          )}
          {session.unread && <span role="img" aria-label="Unread" className="bots-dot" />}
          <span className="bots-quiet">{folderName(session.project)}</span>
          <time className="bots-quiet">{relativeTime(session.updated, now)}</time>
          <Button
            size="sm"
            variant="ghost"
            disabled={!!acts.busy || session.running}
            onClick={() =>
              void acts.change(
                { type: "attach", session: session.id, bot: "" },
                "The session is yours now. Its history stays.",
              )
            }
          >
            Take from the bot
          </Button>
        </li>
      ))}
    </ul>
  );
}

function Jobs({ bot, view, now, openSession, acts }: PageProps & { bot: Bot }) {
  const [prompt, setPrompt] = useState("");
  const [worktree, setWorktree] = useState(false);
  const [noMerge, setNoMerge] = useState(true);
  const jobs = view.jobs.filter((job) => job.bot === bot.id).sort((a, b) => b.created - a.created);
  return (
    <>
      {bot.state === "active" && (
        <form
          className="bots-card"
          onSubmit={(event) => {
            event.preventDefault();
            const job: Job = { ...NEW_JOB, bot: bot.id, prompt, worktree, no_merge: noMerge };
            void acts.change({ type: "start", job }, "Queued.").then((made) => made && setPrompt(""));
          }}
        >
          <Textarea
            label={bot.captain ? "Give the team a job" : "Give it a job"}
            rows={3}
            value={prompt}
            onChange={(event) => setPrompt(event.target.value)}
          />
          <footer>
            <Checkbox
              label="Work in a new worktree"
              checked={worktree}
              disabled={!bot.project}
              onCheckedChange={(on) => setWorktree(on === true)}
            />
            <Checkbox
              label="Nothing may be merged"
              checked={noMerge}
              onCheckedChange={(on) => setNoMerge(on === true)}
            />
            <span className="flex-1" />
            <Button size="sm" type="submit" disabled={!prompt.trim() || view.read_only} loading={acts.busy === "start"}>
              Start
            </Button>
          </footer>
        </form>
      )}
      {!jobs.length && <Empty title="No jobs yet." />}
      <ul className="bots-stacked">
        {jobs.slice(0, 100).map((job) => (
          <li key={job.id}>
            <article className="bots-card" aria-label={job.title}>
              <header>
                <Badge size="sm" tone={jobTone(job.state)}>
                  {JOB_LABEL[job.state]}
                </Badge>
                {job.parent && (
                  <span className="bots-quiet">part of {view.jobs.find((one) => one.id === job.parent)?.title}</span>
                )}
                <span className="flex-1" />
                <span className="bots-quiet">{amount(job.tokens)} tokens</span>
                <time className="bots-quiet">{relativeTime(job.updated, now)}</time>
              </header>
              <h2>{job.title}</h2>
              <Links job={job.links} />
              <details>
                <summary>{job.report ? "Report" : "Prompt"}</summary>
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
                    onClick={() => void acts.change({ type: "cancel", job: job.id }, "Cancelled, with its parts.")}
                  >
                    Cancel
                  </Button>
                )}
                {job.session && (
                  <Button size="sm" variant="ghost" onClick={() => openSession(job.session)}>
                    Open session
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
  ["rule", "Rules", "New rule"],
  ["fact", "Facts", "New fact"],
  ["procedure", "Procedures", "New procedure"],
  ["open", "Open", "New open point"],
  ["summary", "Where the work stands", ""],
];
const SCOPES: [string, string][] = [
  ["private", "Only this bot"],
  ["team", "The captain and its team"],
  ["project", "Every bot in the project"],
];

function Memories(props: PageProps & { bot: Bot }) {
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
          <section key={kind} aria-label={title}>
            <div className="bots-subhead">
              <h2>{title}</h2>
              {add && (
                <Button size="sm" variant="ghost" onClick={() => setAdding(newMemory(bot.id, kind))}>
                  {add}
                </Button>
              )}
            </div>
            {adding?.kind === kind && (
              <MemoryForm memory={adding} acts={acts} project={bot.project} onDone={() => setAdding(null)} />
            )}
            {!memories.length && adding?.kind !== kind && <p className="bots-quiet">None.</p>}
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
      <section aria-label="Show it how">
        <div className="bots-subhead">
          <h2>Show it how</h2>
        </div>
        <form
          className="bots-card"
          onSubmit={(event) => {
            event.preventDefault();
            void acts
              .change(
                { type: "learn", bot: bot.id, session, what },
                "It writes the steps down. They wait in the Inbox.",
              )
              .then((made) => made && setWhat(""));
          }}
        >
          <p className="bots-quiet">
            Do the task once in a session, by hand or with the bot. It reads the session, writes the steps down and asks
            you before it keeps them. You can test them first.
          </p>
          <Choice
            label="Session"
            value={session}
            options={[
              ["", "Choose a session"],
              ...sessions.map((one) => [one.id, one.title || "New conversation"] as [string, string]),
            ]}
            onChange={setSession}
          />
          <Input label="What to look at" value={what} onChange={(event) => setWhat(event.target.value)} />
          <footer>
            <Button size="sm" type="submit" disabled={!session || !!acts.busy || view.read_only}>
              Learn from it
            </Button>
          </footer>
        </form>
      </section>
      {shared.length > 0 && (
        <section aria-label="Shared with it">
          <div className="bots-subhead">
            <h2>Shared with it</h2>
          </div>
          <ul className="bots-stacked">
            {shared.map((memory) => (
              <li key={memory.id} className="bots-card">
                <p>{memory.versions.at(-1)!.text}</p>
                <p className="bots-quiet">
                  From {view.bots.find((one) => one.id === memory.bot)?.name}, for{" "}
                  {memory.scope === "team" ? "the team" : "the project"}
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
  const [text, setText] = useState(memory.versions.at(-1)?.text ?? "");
  const [title, setTitle] = useState(memory.title);
  const [scope, setScope] = useState<string>(memory.scope);
  return (
    <form
      className="bots-card"
      onSubmit={(event) => {
        event.preventDefault();
        const next = { ...memory, title, scope: scope as Memory["scope"], project: scope === "project" ? project : "" };
        void acts
          .change({ type: "remember", memory: next, text }, "Saved. The next prompt follows it.")
          .then((made) => made !== null && onDone());
      }}
    >
      {memory.kind === "procedure" && (
        <Input label="Name" value={title} onChange={(event) => setTitle(event.target.value)} />
      )}
      <Textarea
        label={memory.kind === "procedure" ? "Steps" : "Text"}
        rows={memory.kind === "procedure" ? 8 : 2}
        value={text}
        onChange={(event) => setText(event.target.value)}
      />
      <Choice label="Who reads it" value={scope} options={project ? SCOPES : SCOPES.slice(0, 2)} onChange={setScope} />
      <footer>
        <Button
          size="sm"
          type="submit"
          disabled={!text.trim() || (memory.kind === "procedure" && !title.trim()) || !!acts.busy}
        >
          Save
        </Button>
        <Button size="sm" type="button" variant="ghost" onClick={onDone}>
          Cancel
        </Button>
      </footer>
    </form>
  );
}

function MemoryCard({ memory, bot, view, go, openSession, acts }: PageProps & { bot: Bot; memory: Memory }) {
  const [editing, setEditing] = useState(false);
  const now = memory.versions.at(-1);
  if (editing) return <MemoryForm memory={memory} acts={acts} project={bot.project} onDone={() => setEditing(false)} />;
  return (
    <article className="bots-card" aria-label={memory.title || now?.text || "Proposed"}>
      <header>
        {memory.title && <h2>{memory.title}</h2>}
        {!now?.text && now && <Badge size="sm">Forgotten</Badge>}
        {memory.proposed && (
          <Badge size="sm" tone="warning">
            Change waits for you
          </Badge>
        )}
        <span className="flex-1" />
        <span className="bots-quiet">{SCOPES.find(([scope]) => scope === memory.scope)?.[1]}</span>
      </header>
      {now?.text &&
        (memory.kind === "procedure" || memory.kind === "summary" ? <Text text={now.text} /> : <p>{now.text}</p>)}
      {memory.proposed && (
        <p>
          <strong>Proposed:</strong> {memory.proposed.text || "forget it"}
        </p>
      )}
      <MemorySource version={now ?? memory.proposed} memory={memory} view={view} go={go} openSession={openSession} />
      {memory.versions.length > 1 && (
        <details>
          <summary>{memory.versions.length} versions</summary>
          <ol className="bots-versions">
            {[...memory.versions].reverse().map((version, index) => (
              <li key={`${version.at}:${index}`}>
                <time className="bots-quiet">{formatWhen(version.at)}</time> {version.by_user ? "you" : "the bot"}:{" "}
                {version.text || "forgotten"}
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
              onClick={() => void acts.change({ type: "decide", memory: memory.id, accept: true }, "Saved.")}
            >
              Accept
            </Button>
            <Button
              size="sm"
              variant="secondary"
              disabled={!!acts.busy}
              onClick={() => void acts.change({ type: "decide", memory: memory.id, accept: false })}
            >
              Refuse
            </Button>
          </>
        )}
        <Button size="sm" variant="ghost" onClick={() => setEditing(true)}>
          Edit
        </Button>
        {memory.versions.length > 1 && (
          <Button
            size="sm"
            variant="ghost"
            disabled={!!acts.busy}
            onClick={() => void acts.change({ type: "undo", memory: memory.id }, "The version before holds again.")}
          >
            Undo the last change
          </Button>
        )}
        {memory.kind === "procedure" && (
          <Button
            size="sm"
            variant="ghost"
            disabled={!!acts.busy || view.read_only || bot.state !== "active"}
            onClick={() => void acts.change({ type: "test", memory: memory.id }, "The test runs in Active work.")}
          >
            Test
          </Button>
        )}
        {now?.text && (
          <Button
            size="sm"
            variant="ghost"
            disabled={!!acts.busy}
            onClick={() => void acts.change({ type: "remember", memory, text: "" }, "Forgotten. Undo brings it back.")}
          >
            Forget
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
  if (!version) return null;
  const { session, conversation, quote } = version.source;
  const known = view.sessions.some((one) => one.id === session);
  return (
    <>
      {quote && <blockquote>{quote}</blockquote>}
      <p className="bots-quiet">
        {version.by_user ? "Written by you" : memory.import ? "From an import" : "From a conversation"},{" "}
        {formatWhen(version.at)}
        {session && known && (
          <>
            {" · "}
            <button type="button" className="bots-link" onClick={() => openSession(session)}>
              Open its source
            </button>
          </>
        )}
        {conversation && memory.import && (
          <>
            {" · "}
            <button type="button" className="bots-link" onClick={() => go({ page: "import", id: memory.import })}>
              Open the import
            </button>
          </>
        )}
      </p>
    </>
  );
}

function Log({ bot, view, now, openSession }: PageProps & { bot: string }) {
  const log = useQuery({ queryKey: ["bots", "log", bot], queryFn: () => botsLog(bot) });
  if (log.isError) return <p role="alert">The history could not be read. {String(log.error)}</p>;
  if (!log.data?.length)
    return <Empty title={log.isPending ? "Reading the history…" : "It has not changed anything yet."} />;
  return (
    <ul className="bots-stacked" aria-label="History">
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
              Session
            </Button>
          )}
          <time className="bots-quiet">{relativeTime(action.at, now)}</time>
        </li>
      ))}
    </ul>
  );
}

// ---- The profile ----------------------------------------------------------------------------------------------------

const GROUPS: [string, string][] = [
  ["sessions", "Sessions"],
  ["issues", "Issues"],
  ["pull_requests", "Pull requests and CI"],
  ["computer", "Its browser and device"],
];
const lines = (text: string) =>
  text
    .split(/[\n,]/)
    .map((line) => line.trim())
    .filter(Boolean);

export function BotForm({ id, view, go, acts }: PageProps & { id: string }) {
  const saved = view.bots.find((bot) => bot.id === id);
  // Made once: a change that comes in meanwhile must not take the typed text away.
  const [bot, setBot] = useState<Bot>(
    () => saved ?? { ...NEW_BOT, avatar: 1 + Math.floor(Math.random() * DRAWING_NAMES.length * COLOR_NAMES.length) },
  );
  const [skills, setSkills] = useState(bot.skills.join(", "));
  const set = (patch: Partial<Bot>) => setBot((old) => ({ ...old, ...patch }));
  const found = useQuery({ queryKey: ["agents-on-path"], queryFn: agentsOnPath });
  const folders = useQuery({ queryKey: ["projects"], queryFn: listProjects });
  const devices = useDeviceState();
  const { drawing, color } = figureOf(bot.avatar);
  const groups = groupNames(view.bots);
  const command = JSON.stringify(bot.command);
  const save = async () => {
    const made = await acts.change(
      { type: "save", bot: { ...bot, skills: lines(skills) } },
      "Saved. The next prompt uses it.",
    );
    if (made) go({ page: "bot", id: made });
  };
  return (
    <section aria-label={saved ? `Edit ${saved.name}` : "New bot"} className="bots-page">
      <PageHead
        title={saved ? `Edit ${saved.name}` : "New bot"}
        note="Its conversations keep their history whatever you change here."
      >
        {!saved && (
          <Button size="sm" variant="secondary" onClick={() => go({ page: "import", id: "" })}>
            Import from Grok Bot
          </Button>
        )}
      </PageHead>
      <Notices acts={acts} />
      <form
        className="bots-scroll bots-form"
        onSubmit={(event) => {
          event.preventDefault();
          void save();
        }}
      >
        <fieldset>
          <legend>Profile</legend>
          <Input label="Name" value={bot.name} maxLength={60} onChange={(event) => set({ name: event.target.value })} />
          <Input
            label="Role"
            description="One line, shown under the name."
            value={bot.role}
            onChange={(event) => set({ role: event.target.value })}
          />
          <Textarea
            label="Instructions"
            description="Sent with the first prompt of every session, with its memory."
            rows={8}
            value={bot.instructions}
            onChange={(event) => set({ instructions: event.target.value })}
          />
          <div role="radiogroup" aria-label="Figure" className="bots-figures">
            {DRAWING_NAMES.map((name) => (
              <button
                key={name}
                type="button"
                role="radio"
                aria-label={name}
                aria-checked={name === drawing}
                onClick={() => set({ avatar: avatarOf(name, color) })}
              >
                <Figure avatar={avatarOf(name, color)} size={28} />
              </button>
            ))}
          </div>
          <div role="radiogroup" aria-label="Color" className="bots-figures">
            {COLOR_NAMES.map((name) => (
              <button
                key={name}
                type="button"
                role="radio"
                aria-label={name}
                aria-checked={name === color}
                onClick={() => set({ avatar: avatarOf(drawing, name) })}
              >
                <span className="bots-swatch" style={{ background: FIGURE_COLORS[name] }} />
              </button>
            ))}
          </div>
        </fieldset>
        <fieldset>
          <legend>Place</legend>
          <Switch label="Captain" checked={bot.captain} onCheckedChange={(captain) => set({ captain: !!captain })} />
          {bot.captain ? (
            <div role="group" aria-label="Team" className="bots-checks">
              <p className="bots-quiet">Whom it may hand work to:</p>
              {view.bots
                .filter((one) => one.id !== bot.id && one.state !== "archived")
                .map((one) => (
                  <Checkbox
                    key={one.id}
                    label={one.name}
                    checked={bot.team.includes(one.id)}
                    onCheckedChange={(on) =>
                      set({
                        team: on === true ? [...bot.team, one.id] : bot.team.filter((member) => member !== one.id),
                      })
                    }
                  />
                ))}
            </div>
          ) : (
            <Input
              label="Group"
              description="Its heading in the panel. Without one it stands right under the captains."
              list="bots-groups"
              value={bot.group}
              onChange={(event) => set({ group: event.target.value })}
            />
          )}
          <datalist id="bots-groups">
            {groups.map((name) => (
              <option key={name} value={name} />
            ))}
          </datalist>
          <div className="flex items-end gap-2">
            <div className="flex-1">
              <Choice
                label="Project"
                value={bot.project}
                options={[
                  ["", "None: a folder of its own"],
                  ...(folders.data ?? []).map((one) => [one.path, one.name] as [string, string]),
                ]}
                onChange={(project) => set({ project })}
              />
            </div>
            <Button
              type="button"
              variant="secondary"
              onClick={() =>
                void acts.run(() => pickFolder(bot.project || null)).then((path) => path && set({ project: path }))
              }
            >
              Choose a folder…
            </Button>
          </div>
        </fieldset>
        <fieldset>
          <legend>Agent</legend>
          <Choice
            label="Agent"
            value={command === "[]" ? "" : command}
            options={[
              ["", "Agent"],
              ...(found.data ?? []).map((one) => [JSON.stringify(one.command), one.name] as [string, string]),
            ]}
            onChange={(next) => set({ command: next ? (JSON.parse(next) as string[]) : [] })}
          />
          <p className="bots-quiet">A bot needs an agent that speaks ACP on this computer.</p>
          <Input
            label="Model"
            description="As the agent's model list names it. Empty for the agent's own choice."
            value={bot.model}
            onChange={(event) => set({ model: event.target.value })}
          />
          <Input
            label="Agent account"
            description="The account its sessions sign in with. A clone starts without it."
            value={bot.account}
            onChange={(event) => set({ account: event.target.value })}
          />
          <Input
            label="Skills"
            description="Names, separated by commas, it should use when they fit."
            value={skills}
            onChange={(event) => setSkills(event.target.value)}
          />
        </fieldset>
        <fieldset>
          <legend>Access</legend>
          <Choice
            label="What its tools may do"
            value={bot.access}
            options={[
              ["none", "Nothing: talk and work in its own session"],
              ["read", "Read only"],
              ["operate", "Read and change"],
            ]}
            onChange={(access) => set({ access: access as Bot["access"] })}
          />
          {bot.access !== "none" && (
            <div role="group" aria-label="Tools" className="bots-checks">
              {GROUPS.map(([group, label]) => (
                <Checkbox
                  key={group}
                  label={label}
                  checked={!bot.tools.length || bot.tools.includes(group)}
                  onCheckedChange={(on) => {
                    const all = GROUPS.map(([one]) => one);
                    const now = bot.tools.length ? bot.tools : all;
                    const next = on === true ? [...now, group] : now.filter((one) => one !== group);
                    // An empty list means every group, so the last one cannot be taken this way.
                    if (next.length) set({ tools: next.length === all.length ? [] : next });
                  }}
                />
              ))}
            </div>
          )}
          <p className="bots-quiet">
            Merging, an approving review and anything the host asks to confirm always wait for you in the Inbox, for one
            commit.
          </p>
        </fieldset>
        <fieldset>
          <legend>Computer</legend>
          <Choice
            label="Device"
            value={bot.computer.device ? `${bot.computer.host}\n${bot.computer.device}` : ""}
            options={[
              ["", devices.data?.enabled ? "None" : "None. Turn devices on in Settings → Devices"],
              ...(devices.data?.devices ?? []).map((device) => {
                const host = devices.data?.hosts.find((one) => one.id === device.host);
                return [`${device.host}\n${device.id}`, `${device.name}, ${host?.label ?? "this computer"}`] as [
                  string,
                  string,
                ];
              }),
            ]}
            onChange={(next) => {
              const [host = "", device = ""] = next.split("\n");
              set({ computer: { ...bot.computer, host, device } });
            }}
          />
          <p className="bots-quiet">
            Its browser is always its own, with sign-ins no other bot and no tab of yours sees.
          </p>
        </fieldset>
        <div className="flex justify-end gap-2">
          <Button
            type="button"
            variant="ghost"
            onClick={() => go(saved ? { page: "bot", id: saved.id } : { page: "inbox" })}
          >
            Cancel
          </Button>
          <Button type="submit" disabled={!bot.name.trim()} loading={acts.busy === "save"}>
            {saved ? "Save" : "Make the bot"}
          </Button>
        </div>
      </form>
    </section>
  );
}
