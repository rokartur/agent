// Import from Grok Bot, step by step: where the export is, which conversations to take, how the reading goes, then what
// it would change, with the source of every item. Nothing reaches a bot before the last step, and that can be undone.
import { Badge } from "@rokartur/ui/badge";
import { Button } from "@rokartur/ui/button";
import { Checkbox } from "@rokartur/ui/checkbox";
import { Input } from "@rokartur/ui/input";
import { Textarea } from "@rokartur/ui/textarea";
import { useQuery } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { formatWhen } from "./automations-model";
import { zoneOptions } from "./bots-calendar";
import type { Role, Section, Status, Change, Standing, FindingKind } from "./bots-bindings";
import {
  importApply,
  importHistory,
  importLocal,
  importPlan,
  importPrompt,
  importRead,
  importRoutine,
  importRun,
  importTake,
  importUndo,
  type Completeness,
  type Finding,
  type Found,
  type Import,
  type Item,
  type Offer,
  type PlanView,
  type Routine,
} from "./bots-ipc";
import { dayIn, readInPass, timeIn } from "./bots-model";
import { botOptions, Choice, Empty, Notices, PageHead, Text, type PageProps } from "./bots-parts";
import { useLocale, useTranslation } from "./internationalization";
import { pickFolder } from "./project-sources-ipc";

const COMPLETE: Record<Completeness, { label: string; tone: "success" | "warning" | "danger" }> = {
  complete: { label: "Complete", tone: "success" },
  unverified: { label: "Not verified", tone: "warning" },
  incomplete: { label: "Incomplete", tone: "danger" },
};
const PHASE: Record<Import["analysis"]["phase"], string> = {
  reading: "Reading the conversations",
  checking: "Checking what the first pass missed",
  summing: "Writing the summary",
  done: "Read",
};
const FINDING: Record<FindingKind, string> = {
  rule: "Rule",
  preference: "Preference",
  decision: "Decision",
  open: "Open task",
  commitment: "Commitment",
  one_off: "One-off, kept in the history",
  quote: "Quote, kept in the history",
};
const STANDING: Record<Standing, string> = { holds: "Holds", replaced: "Replaced later", withdrawn: "Taken back" };
const SECTION: Record<Section, string> = {
  profile: "Profile",
  rule: "Rules and facts",
  open: "Open tasks",
  summary: "Where the work stands",
  procedure: "Procedures",
  routine: "Routines",
};
const CHANGE: Record<Change, { label: string; tone: "success" | "info" | "neutral" | "warning" | "danger" }> = {
  add: { label: "New", tone: "success" },
  update: { label: "Changed", tone: "info" },
  same: { label: "Already there", tone: "neutral" },
  conflict: { label: "Conflict", tone: "warning" },
  remove: { label: "Taken back in the source", tone: "danger" },
};
const STATUS: Record<Status, { label: string; tone: "success" | "warning" | "danger" }> = {
  restored: { label: "Restored", tone: "success" },
  needs_input: { label: "Needs you", tone: "warning" },
  unsupported: { label: "Not supported", tone: "danger" },
};

export function ImportPage(props: PageProps & { id: string }) {
  const t = useTranslation();
  const { view, id, go } = props;
  const one = view.imports.find((each) => each.id === id);
  return (
    <section aria-label={t("Import from Grok Bot")} className="bots-page">
      <PageHead
        title={one ? `Import of ${one.name}` : t("Import from Grok Bot")}
        note="The source is only read. Passwords and tokens are never taken, and are removed from what an export holds."
      >
        {one && (
          <Button size="sm" variant="secondary" onClick={() => go({ page: "import", id: "" })}>
            All imports
          </Button>
        )}
      </PageHead>
      <Notices acts={props.acts} />
      <div className="bots-scroll">{one ? <One key={one.id} {...props} one={one} /> : <Start {...props} />}</div>
    </section>
  );
}

// ---- Where from, and what -------------------------------------------------------------------------------------------

function Start({ view, go, acts, into = "" }: PageProps & { into?: string }) {
  const [path, setPath] = useState("");
  const [found, setFound] = useState<{ path: string; packages: Offer[] } | null>(null);
  const [asking, setAsking] = useState(false);
  const local = useQuery({ queryKey: ["bots-import-local"], queryFn: importLocal });
  const prompt = useQuery({ queryKey: ["bots-import-prompt"], queryFn: importPrompt, staleTime: Infinity });
  const read = async (from: string) => {
    setFound(null);
    const packages = await acts.run(() => importRead(from), "", "read");
    if (packages) setFound(packages);
  };
  return (
    <>
      {!into && view.imports.length > 0 && (
        <section aria-label="Imports so far">
          <h2 className="bots-subhead">Imports so far</h2>
          <ul className="bots-stacked">
            {view.imports.map((one) => (
              <li key={one.id} className="bots-line-row">
                <button type="button" className="bots-link" onClick={() => go({ page: "import", id: one.id })}>
                  {one.name}
                </button>
                <span className="bots-quiet">{whereItIs(one, view)}</span>
                <time className="bots-quiet">{formatWhen(one.updated)}</time>
              </li>
            ))}
          </ul>
        </section>
      )}
      <section aria-label="Export" className="bots-card">
        <h2>1. Get an export</h2>
        <p>
          Ask Grok Bot for its own export and save the ZIP. The copy its app keeps on this computer often holds only the
          last messages, so an import of it can say “incomplete”.
        </p>
        <footer>
          <Button
            size="sm"
            variant="secondary"
            disabled={!prompt.data}
            onClick={() => void navigator.clipboard.writeText(prompt.data ?? "")}
          >
            Copy the message for Grok Bot
          </Button>
          <Button size="sm" variant="ghost" aria-expanded={asking} onClick={() => setAsking(!asking)}>
            {asking ? "Hide it" : "Read it"}
          </Button>
        </footer>
        {asking && <pre className="bots-pre">{prompt.data}</pre>}
      </section>
      <form
        className="bots-card"
        onSubmit={(event) => {
          event.preventDefault();
          void read(path);
        }}
      >
        <h2>2. Choose what to read</h2>
        <Input
          label="A ZIP, a transcript.md, or a folder with exports of several bots"
          value={path}
          onChange={(event) => setPath(event.target.value)}
        />
        <footer>
          <Button size="sm" type="submit" disabled={!path.trim()} loading={acts.busy === "read"}>
            Look inside
          </Button>
          <Button
            size="sm"
            type="button"
            variant="secondary"
            onClick={() =>
              void acts
                .run(() => pickFolder(path || null))
                .then((folder) => {
                  if (!folder) return;
                  setPath(folder);
                  void read(folder);
                })
            }
          >
            Choose a folder…
          </Button>
          {local.data && (
            <Button
              size="sm"
              type="button"
              variant="ghost"
              onClick={() => {
                setPath(local.data);
                void read(local.data);
              }}
            >
              Use Grok Bot's copy on this computer
            </Button>
          )}
        </footer>
      </form>
      {found && !found.packages.length && <Empty title="Nothing to import was found there." />}
      {found?.packages.map((offer, index) => (
        <Package
          key={index}
          offer={offer}
          index={index}
          path={found.path}
          into={into}
          go={go}
          acts={acts}
          view={view}
        />
      ))}
    </>
  );
}

function whereItIs({ applied, analysis, bot }: Import, view: PageProps["view"]) {
  if (applied && !applied.undone) return `In ${view.bots.find((each) => each.id === bot)?.name ?? "a removed bot"}`;
  if (analysis.stopped) return "Stopped";
  if (analysis.phase === "done") return "Read, not in a bot yet";
  return PHASE[analysis.phase];
}

function Package({
  offer,
  index,
  path,
  into,
  go,
  acts,
  view,
}: Pick<PageProps, "go" | "acts" | "view"> & { offer: Offer; index: number; path: string; into: string }) {
  const [chosen, setChosen] = useState(() => offer.conversations.map((one) => one.id));
  const target = into || offer.known;
  const known = view.imports.find((one) => one.id === target);
  return (
    <section aria-label={offer.name || "Export"} className="bots-card">
      <h2>{offer.name || "An unnamed bot"}</h2>
      {offer.role && <p>{offer.role}</p>}
      <p className="bots-quiet">
        {offer.memories} memories · {offer.skills} skills · {offer.routines} routines · {offer.formats.join(", ")}
      </p>
      <div role="group" aria-label="Conversations" className="bots-checks">
        {offer.conversations.map((one) => (
          <div key={one.id}>
            <Checkbox
              label={one.title || "Untitled"}
              checked={chosen.includes(one.id)}
              onCheckedChange={(on) =>
                setChosen(on === true ? [...chosen, one.id] : chosen.filter((id) => id !== one.id))
              }
            />
            <Conversation found={one} />
          </div>
        ))}
      </div>
      {offer.skipped.length > 0 && (
        <details>
          <summary>{offer.skipped.length} files were left out</summary>
          <ul>
            {offer.skipped.map((line) => (
              <li key={line} className="bots-quiet">
                {line}
              </li>
            ))}
          </ul>
        </details>
      )}
      <footer>
        <Button
          size="sm"
          disabled={(!chosen.length && offer.conversations.length > 0) || !!acts.busy}
          onClick={() =>
            void acts
              .run(() => importTake(path, index, chosen, target, known?.command ?? []), "", "take")
              .then((changed) => changed && go({ page: "import", id: changed.made }))
          }
        >
          {known ? `Add to the import of ${known.name}` : "Import and read"}
        </Button>
        {known && <span className="bots-quiet">Messages it already has are not taken twice.</span>}
      </footer>
    </section>
  );
}

function Conversation({ found }: { found: Found }) {
  const { label, tone } = COMPLETE[found.completeness];
  return (
    <div className="bots-under">
      <p className="bots-quiet">
        <Badge size="sm" tone={tone}>
          {label}
        </Badge>{" "}
        {found.messages} messages
        {found.first && found.last ? `, ${formatWhen(found.first)} to ${formatWhen(found.last)}` : ""}
        {found.attachments ? `, ${found.attachments} attachments` : ""}
      </p>
      {found.gaps.map((gap) => (
        <p key={gap} className="bots-quiet">
          {gap}
        </p>
      ))}
    </div>
  );
}

// ---- One import -----------------------------------------------------------------------------------------------------

function One(props: PageProps & { one: Import }) {
  const t = useTranslation();
  const { one, view, acts, go } = props;
  const { analysis, applied } = one;
  const [reading, setReading] = useState("");
  const [adding, setAdding] = useState(false);
  const { read, all } = readInPass(one);
  const done = analysis.phase === "done" || one.conversations.length === 0;
  const bot = view.bots.find((each) => each.id === one.bot);
  return (
    <>
      <section aria-label="Progress" className="bots-card">
        <header>
          <h2>{PHASE[analysis.phase]}</h2>
          <span className="flex-1" />
          {!done && (
            <Button
              size="sm"
              variant="secondary"
              disabled={!!acts.busy}
              onClick={() => void acts.run(() => importRun(one.id, !one.running))}
            >
              {one.running ? "Pause" : "Go on"}
            </Button>
          )}
        </header>
        {!done && (
          <>
            <progress aria-label="Messages read" value={read} max={all || 1} />
            <p className="bots-quiet">
              {read} of {all} messages in this pass, {analysis.batches} parts read. It goes on after a restart.
            </p>
          </>
        )}
        {analysis.stopped && !one.running && <p role="alert">{analysis.stopped}</p>}
        {analysis.summary && <Text text={analysis.summary} />}
        {analysis.next_step && (
          <p>
            <strong>Next step:</strong> {analysis.next_step}
          </p>
        )}
      </section>
      {done && <Preview {...props} one={one} />}
      <section aria-label="Conversations">
        <div className="bots-subhead">
          <h2>Conversations</h2>
          <Button size="sm" variant="ghost" onClick={() => setAdding(!adding)}>
            {adding ? t("Close") : "Add a newer export"}
          </Button>
        </div>
        {adding && <Start {...props} into={one.id} />}
        <ul className="bots-stacked">
          {one.conversations.map((each) => (
            <li key={each.id} className="bots-card">
              <header>
                <h2>{each.title || "Untitled"}</h2>
                <span className="flex-1" />
                <Button size="sm" variant="ghost" onClick={() => setReading(reading === each.id ? "" : each.id)}>
                  {reading === each.id ? t("Close") : t("Read")}
                </Button>
              </header>
              <Conversation found={each} />
              {reading === each.id && <History id={one.id} conversation={each.id} />}
            </li>
          ))}
        </ul>
      </section>
      {analysis.findings.length > 0 && <Findings one={one} />}
      {applied && (
        <section aria-label={t("Undo")} className="bots-card">
          <p>
            {applied.undone
              ? "This import was undone. The history stays here."
              : `In ${bot?.name ?? "a removed bot"} since ${formatWhen(applied.at)}.`}
          </p>
          {!applied.undone && (
            <footer>
              {bot && (
                <Button size="sm" variant="secondary" onClick={() => go({ page: "bot", id: bot.id, tab: "memory" })}>
                  {t("Open {name}", { name: bot.name })}
                </Button>
              )}
              <Button
                size="sm"
                variant="ghost"
                disabled={!!acts.busy}
                onClick={() =>
                  void acts.run(
                    () => importUndo(one.id),
                    "Undone. Its routines are gone; the history, your sessions and your own edits stay.",
                  )
                }
              >
                Undo the import
              </Button>
            </footer>
          )}
        </section>
      )}
    </>
  );
}

const ROLE: Record<Role, string> = { user: "User", bot: "Bot", tool: "Tool", event: "Event" };

function History({ id, conversation, from }: { id: string; conversation: string; from?: string }) {
  const t = useTranslation();
  const read = useQuery({
    queryKey: ["bots-history", id, conversation],
    queryFn: () => importHistory(id, conversation),
  });
  const [first, setFirst] = useState(0);
  const messages = read.data?.messages ?? [];
  useEffect(() => {
    const at = from ? messages.findIndex((message) => message.id === from) : -1;
    if (at >= 0) setFirst(Math.max(0, at - 3));
    // oxlint-disable-next-line react-hooks/exhaustive-deps -- only when the conversation came
  }, [read.data, from]);
  if (read.isError) return <p role="alert">{String(read.error)}</p>;
  if (read.isPending) return <p role="status">Reading the conversation…</p>;
  const PAGE = 50;
  return (
    <>
      <ol aria-label={t("Messages")} className="bots-messages">
        {messages.slice(first, first + PAGE).map((message) => (
          <li
            key={message.id}
            data-mine={message.role === "user" || undefined}
            data-source={message.id === from || undefined}
          >
            <header>
              <span>{message.author || ROLE[message.role]}</span>
              {message.tool && <span className="bots-quiet">{message.tool}</span>}
              {message.at !== null && <time className="bots-quiet">{formatWhen(message.at)}</time>}
            </header>
            <Text text={message.text} />
            {message.attachments.map((file) => (
              <p key={file.name} className="bots-quiet">
                {file.name}
                {file.path ? "" : ", not in the export"}
              </p>
            ))}
          </li>
        ))}
      </ol>
      {messages.length > PAGE && (
        <div className="bots-bar">
          <Button size="sm" variant="ghost" disabled={first === 0} onClick={() => setFirst(Math.max(0, first - PAGE))}>
            Earlier
          </Button>
          <span className="bots-quiet">
            {first + 1} to {Math.min(messages.length, first + PAGE)} of {messages.length}
          </span>
          <Button
            size="sm"
            variant="ghost"
            disabled={first + PAGE >= messages.length}
            onClick={() => setFirst(first + PAGE)}
          >
            {t("Later")}
          </Button>
        </div>
      )}
    </>
  );
}

function Findings({ one }: { one: Import }) {
  const t = useTranslation();
  const [kind, setKind] = useState("");
  const [open, setOpen] = useState("");
  const { findings } = one.analysis;
  const shown = findings.filter((finding) => !kind || finding.kind === kind);
  const text = new Map(findings.map((finding) => [finding.id, finding.text]));
  return (
    <section aria-label="What was found">
      <div className="bots-subhead">
        <h2>What was found</h2>
        <Choice
          hideLabel
          label={t("Kind")}
          value={kind}
          options={[["", `Everything (${findings.length})`], ...(Object.entries(FINDING) as [string, string][])]}
          onChange={setKind}
        />
      </div>
      <ul className="bots-stacked">
        {shown.slice(0, 200).map((finding: Finding) => (
          <li key={finding.id} className="bots-card">
            <header>
              <Badge size="sm">{FINDING[finding.kind]}</Badge>
              <Badge size="sm" tone={finding.standing === "holds" ? "success" : "neutral"}>
                {STANDING[finding.standing]}
              </Badge>
              {finding.origin !== "user" && (
                <Badge size="sm">
                  {finding.origin === "bot"
                    ? "Proposed by the bot"
                    : finding.origin === "quote"
                      ? "Quoted"
                      : "Inferred"}
                </Badge>
              )}
              {finding.priority === "high" && (
                <Badge size="sm" tone="warning">
                  Important
                </Badge>
              )}
            </header>
            <p>{finding.text}</p>
            {finding.scope && <p className="bots-quiet">When: {finding.scope}</p>}
            {finding.exceptions && <p className="bots-quiet">Except: {finding.exceptions}</p>}
            {finding.ended_by && text.has(finding.ended_by) && (
              <p className="bots-quiet">Now: {text.get(finding.ended_by)}</p>
            )}
            {finding.conflicts.map((id) => (
              <p key={id} className="bots-quiet">
                Contradicts: {text.get(id)}
              </p>
            ))}
            <Button size="sm" variant="ghost" onClick={() => setOpen(open === finding.id ? "" : finding.id)}>
              {open === finding.id
                ? "Close the source"
                : `Source: ${finding.sources.length === 1 ? "1 message" : `${finding.sources.length} messages`}`}
            </Button>
            {open === finding.id && (
              <History id={one.id} conversation={finding.conversation} from={finding.sources[0]} />
            )}
          </li>
        ))}
      </ul>
    </section>
  );
}

// ---- What it would change -------------------------------------------------------------------------------------------

function Preview({ one, view, acts, go }: PageProps & { one: Import }) {
  const t = useTranslation();
  const [bot, setBot] = useState(one.bot);
  const [enable, setEnable] = useState(false);
  const [changed, setChanged] = useState<Record<string, boolean>>({});
  const plan = useQuery({
    queryKey: ["bots-plan", one.id, bot, view.revision],
    queryFn: () => importPlan(one.id, bot),
    // The choices stay while the plan of the same bot is worked out again. Another bot's plan is not this one's.
    placeholderData: (before, query) =>
      query?.queryKey[1] === one.id && query.queryKey[2] === bot ? before : undefined,
  });
  const head = (
    <div className="bots-subhead">
      <h2>What changes</h2>
      <Choice
        label="Goes to"
        value={bot}
        options={botOptions(view, ["", "A new bot"])}
        onChange={(next) => {
          setBot(next);
          setChanged({});
        }}
      />
    </div>
  );
  if (!plan.data)
    return (
      <section aria-label={t("Preview")}>
        {head}
        {plan.isError ? <p role="alert">{String(plan.error)}</p> : <p role="status">Working out what changes…</p>}
      </section>
    );
  const { items, routines } = plan.data;
  const chosen = (item: Item) => changed[item.id] ?? item.chosen;
  const open = items.filter((item) => item.change !== "same");
  const taken = open.filter(chosen);
  const set = (list: Item[], on: boolean) =>
    setChanged({ ...changed, ...Object.fromEntries(list.map((item) => [item.id, on])) });
  const sections = [...new Set(items.map((item) => item.section))];
  return (
    <section aria-label={t("Preview")}>
      {head}
      {plan.isError && <p role="alert">{String(plan.error)}</p>}
      {open.length === 0 && <Empty title="Everything is there already." />}
      <div className="bots-card">
        <Checkbox
          label="Switch its routines on at once"
          description="Off by default, so a routine does not run twice while Grok Bot still has it."
          checked={enable}
          onCheckedChange={(on) => setEnable(on === true)}
        />
        <footer>
          <Button
            disabled={!taken.length || view.read_only || !!acts.busy || plan.isError}
            onClick={() =>
              void acts
                .run(
                  () =>
                    importApply(
                      one.id,
                      bot,
                      taken.map((item) => item.id),
                      enable,
                    ),
                  "Imported.",
                  "apply",
                )
                .then((result) => {
                  if (!result) return;
                  setChanged({});
                  go({ page: "bot", id: result.made, tab: "memory" });
                })
            }
          >
            {`Import ${taken.length} of ${open.length}`}
          </Button>
          {view.read_only && <span className="bots-quiet">Bots are read-only.</span>}
        </footer>
      </div>
      {sections.map((section) => {
        const list = items.filter((item) => item.section === section);
        const own = list.filter((item) => item.change !== "same");
        return (
          <section key={section} aria-label={SECTION[section]} className="bots-card">
            <header>
              <h2>{SECTION[section]}</h2>
              <span className="flex-1" />
              {own.length > 1 && (
                <>
                  <Button size="sm" variant="ghost" onClick={() => set(own, true)}>
                    Take all
                  </Button>
                  <Button size="sm" variant="ghost" onClick={() => set(own, false)}>
                    {t("None")}
                  </Button>
                </>
              )}
            </header>
            <ul className="bots-stacked">
              {list.map((item) => (
                <li key={item.id}>
                  <Diff item={item} one={one} chosen={chosen(item)} set={(on) => set([item], on)} />
                </li>
              ))}
            </ul>
          </section>
        );
      })}
      {routines.length > 0 && (
        <section aria-label="Routines and when they would run" className="bots-card">
          <h2>Routines and when they would run</h2>
          <p className="bots-quiet">A simulation: nothing is sent and nothing starts.</p>
          <ul className="bots-stacked">
            {routines.map((each) => (
              <li key={each.routine.id}>
                <RoutineCard view={each} one={one} acts={acts} />
              </li>
            ))}
          </ul>
        </section>
      )}
    </section>
  );
}

function Diff({ item, one, chosen, set }: { item: Item; one: Import; chosen: boolean; set: (on: boolean) => void }) {
  const [source, setSource] = useState(false);
  const { label, tone } = CHANGE[item.change];
  return (
    <div className="bots-diff">
      <div className="flex items-center gap-2">
        {item.change === "same" ? (
          <span className="flex-1">{item.title}</span>
        ) : (
          <div className="min-w-0 flex-1">
            <Checkbox label={item.title} checked={chosen} onCheckedChange={(on) => set(on === true)} />
          </div>
        )}
        <Badge size="sm" tone={tone}>
          {label}
        </Badge>
      </div>
      {item.change !== "same" && (
        <>
          {item.old && <pre data-side="old">{item.old}</pre>}
          {item.new && <pre data-side="new">{item.new}</pre>}
        </>
      )}
      {item.why && <p className="bots-quiet">{item.why}</p>}
      {item.source.conversation && (
        <Button size="sm" variant="ghost" onClick={() => setSource(!source)}>
          {source ? "Close the source" : "Source"}
        </Button>
      )}
      {source && <History id={one.id} conversation={item.source.conversation} from={item.source.message} />}
    </div>
  );
}

function RoutineCard({
  view,
  one,
  acts,
}: {
  view: PlanView["routines"][number];
  one: Import;
  acts: PageProps["acts"];
}) {
  const t = useTranslation();
  const { formattingLocale } = useLocale();
  const { routine, next } = view;
  const [form, setForm] = useState<Routine | null>(null);
  const set = (patch: Partial<Routine>) => setForm((old) => old && { ...old, ...patch });
  const { label, tone } = STATUS[routine.status];
  return (
    <div className="bots-diff">
      <div className="flex items-center gap-2">
        <span className="flex-1">{routine.name}</span>
        <Badge size="sm" tone={tone}>
          {label}
        </Badge>
      </div>
      <p className="bots-quiet">
        {routine.when === "unknown" ? "No schedule in the source" : `${routine.when}: ${routine.schedule}`}
        {routine.when === "cron" || routine.when === "once"
          ? `, ${routine.time_zone || "no time zone in the source"}`
          : ""}
        {routine.recipients.length ? `. Goes to ${routine.recipients.join(", ")}` : ". No recipient"}
      </p>
      {routine.why.map((line) => (
        <p key={line} className="bots-quiet">
          {line}
        </p>
      ))}
      {next.length > 0 && (
        <p className="bots-quiet">
          Next:{" "}
          {next
            .map((at) => `${dayIn(at, routine.time_zone)} ${timeIn(at, routine.time_zone, formattingLocale)}`)
            .join(", ")}
        </p>
      )}
      {form ? (
        <form
          className="flex flex-col gap-2"
          onSubmit={(event) => {
            event.preventDefault();
            void acts.run(() => importRoutine(one.id, form), "Saved.").then((done) => done && setForm(null));
          }}
        >
          <Choice
            label="Runs"
            value={form.when}
            options={[
              ["cron", "By cron"],
              ["interval", "Every number of minutes"],
              ["once", "Once"],
              ["event", "When something happens"],
              ["unknown", "Not known"],
            ]}
            onChange={(when) => set({ when: when as Routine["when"] })}
          />
          <Input label="Schedule" value={form.schedule} onChange={(event) => set({ schedule: event.target.value })} />
          <Choice
            label="Time zone"
            value={form.time_zone}
            options={zoneOptions(["", "Not known"])}
            onChange={(time_zone) => set({ time_zone })}
          />
          <Textarea
            label="Steps"
            rows={4}
            value={form.steps}
            onChange={(event) => set({ steps: event.target.value })}
          />
          <Input
            label="Recipients"
            value={form.recipients.join(", ")}
            onChange={(event) =>
              set({
                recipients: event.target.value
                  .split(",")
                  .map((each) => each.trim())
                  .filter(Boolean),
              })
            }
          />
          <div className="flex gap-2">
            <Button size="sm" type="submit" disabled={!!acts.busy}>
              {t("Save")}
            </Button>
            <Button size="sm" type="button" variant="ghost" onClick={() => setForm(null)}>
              {t("Cancel")}
            </Button>
          </div>
        </form>
      ) : (
        <Button size="sm" variant="ghost" onClick={() => setForm(routine)}>
          {routine.status === "needs_input" ? "Fill in what is missing" : t("Edit")}
        </Button>
      )}
    </div>
  );
}
