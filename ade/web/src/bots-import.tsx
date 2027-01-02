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
import { msg, useLocale, useTranslation, type Translate } from "./internationalization";
import { pickFolder } from "./project-sources-ipc";

const COMPLETE: Record<Completeness, { label: string; tone: "success" | "warning" | "danger" }> = {
  complete: { label: msg("Complete"), tone: "success" },
  unverified: { label: msg("Not verified"), tone: "warning" },
  incomplete: { label: msg("Incomplete"), tone: "danger" },
};
const PHASE: Record<Import["analysis"]["phase"], string> = {
  reading: msg("Reading the conversations"),
  checking: msg("Checking what the first pass missed"),
  summing: msg("Writing the summary"),
  done: msg("Read to the end"),
};
const FINDING: Record<FindingKind, string> = {
  rule: msg("Rule"),
  preference: msg("Preference"),
  decision: msg("Decision"),
  open: msg("Open task"),
  commitment: msg("Commitment"),
  one_off: msg("One-off, kept in the history"),
  quote: msg("Quote, kept in the history"),
};
const STANDING: Record<Standing, string> = {
  holds: msg("Holds"),
  replaced: msg("Replaced later"),
  withdrawn: msg("Taken back"),
};
const SECTION: Record<Section, string> = {
  profile: msg("Profile"),
  rule: msg("Rules and facts"),
  open: msg("Open tasks"),
  summary: msg("Where the work stands"),
  procedure: msg("Procedures"),
  routine: msg("Routines"),
};
const CHANGE: Record<Change, { label: string; tone: "success" | "info" | "neutral" | "warning" | "danger" }> = {
  add: { label: msg("New"), tone: "success" },
  update: { label: msg("Changed"), tone: "info" },
  same: { label: msg("Already there"), tone: "neutral" },
  conflict: { label: msg("Conflict"), tone: "warning" },
  remove: { label: msg("Taken back in the source"), tone: "danger" },
};
const STATUS: Record<Status, { label: string; tone: "success" | "warning" | "danger" }> = {
  restored: { label: msg("Restored"), tone: "success" },
  needs_input: { label: msg("Needs you"), tone: "warning" },
  unsupported: { label: msg("Not supported"), tone: "danger" },
};

export function ImportPage(props: PageProps & { id: string }) {
  const t = useTranslation();
  const { view, id, go } = props;
  const one = view.imports.find((each) => each.id === id);
  return (
    <section aria-label={t("Import from Grok Bot")} className="bots-page">
      <PageHead
        title={one ? t("Import of {name}", { name: one.name }) : t("Import from Grok Bot")}
        note={t(
          "The source is only read. Passwords and tokens are never taken, and are removed from what an export holds.",
        )}
      >
        {one && (
          <Button size="sm" variant="secondary" onClick={() => go({ page: "import", id: "" })}>
            {t("All imports")}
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
  const t = useTranslation();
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
        <section aria-label={t("Imports so far")}>
          <h2 className="bots-subhead">{t("Imports so far")}</h2>
          <ul className="bots-stacked">
            {view.imports.map((one) => (
              <li key={one.id} className="bots-line-row">
                <button type="button" className="bots-link" onClick={() => go({ page: "import", id: one.id })}>
                  {one.name}
                </button>
                <span className="bots-quiet">{whereItIs(one, view, t)}</span>
                <time className="bots-quiet">{formatWhen(one.updated)}</time>
              </li>
            ))}
          </ul>
        </section>
      )}
      <section aria-label={t("Export")} className="bots-card">
        <h2>{t("1. Get an export")}</h2>
        <p>
          {t(
            "Ask Grok Bot for its own export and save the ZIP. The copy its app keeps on this computer often holds only the last messages, so an import of it can say “incomplete”.",
          )}
        </p>
        <footer>
          <Button
            size="sm"
            variant="secondary"
            disabled={!prompt.data}
            onClick={() => void navigator.clipboard.writeText(prompt.data ?? "")}
          >
            {t("Copy the message for Grok Bot")}
          </Button>
          <Button size="sm" variant="ghost" aria-expanded={asking} onClick={() => setAsking(!asking)}>
            {asking ? t("Hide it") : t("Read it")}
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
        <h2>{t("2. Choose what to read")}</h2>
        <Input
          label={t("A ZIP, a transcript.md, or a folder with exports of several bots")}
          value={path}
          onChange={(event) => setPath(event.target.value)}
        />
        <footer>
          <Button size="sm" type="submit" disabled={!path.trim()} loading={acts.busy === "read"}>
            {t("Look inside")}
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
            {t("Choose a folder…")}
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
              {t("Use Grok Bot's copy on this computer")}
            </Button>
          )}
        </footer>
      </form>
      {found && !found.packages.length && <Empty title={t("Nothing to import was found there.")} />}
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

function whereItIs({ applied, analysis, bot }: Import, view: PageProps["view"], t: Translate) {
  if (applied && !applied.undone)
    return t("In {name}", { name: view.bots.find((each) => each.id === bot)?.name ?? t("a removed bot") });
  if (analysis.stopped) return t("Stopped");
  if (analysis.phase === "done") return t("Read, not in a bot yet");
  return t(PHASE[analysis.phase]);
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
  const t = useTranslation();
  const [chosen, setChosen] = useState(() => offer.conversations.map((one) => one.id));
  const target = into || offer.known;
  const known = view.imports.find((one) => one.id === target);
  return (
    <section aria-label={offer.name || t("Export")} className="bots-card">
      <h2>{offer.name || t("An unnamed bot")}</h2>
      {offer.role && <p>{offer.role}</p>}
      <p className="bots-quiet">
        {t("{memories} memories · {skills} skills · {routines} routines", {
          memories: offer.memories,
          skills: offer.skills,
          routines: offer.routines,
        })}{" "}
        · {offer.formats.join(", ")}
      </p>
      <div role="group" aria-label={t("Conversations")} className="bots-checks">
        {offer.conversations.map((one) => (
          <div key={one.id}>
            <Checkbox
              label={one.title || t("Untitled")}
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
          <summary>{t("{count} files were left out", { count: offer.skipped.length })}</summary>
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
          {known ? t("Add to the import of {name}", { name: known.name }) : t("Import and read")}
        </Button>
        {known && <span className="bots-quiet">{t("Messages it already has are not taken twice.")}</span>}
      </footer>
    </section>
  );
}

function Conversation({ found }: { found: Found }) {
  const t = useTranslation();
  const { label, tone } = COMPLETE[found.completeness];
  return (
    <div className="bots-under">
      <p className="bots-quiet">
        <Badge size="sm" tone={tone}>
          {t(label)}
        </Badge>{" "}
        {t("{count} messages", { count: found.messages })}
        {found.first && found.last
          ? `, ${t("{from} to {to}", { from: formatWhen(found.first), to: formatWhen(found.last) })}`
          : ""}
        {found.attachments ? `, ${t("{count} attachments", { count: found.attachments })}` : ""}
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
      <section aria-label={t("Progress")} className="bots-card">
        <header>
          <h2>{t(PHASE[analysis.phase])}</h2>
          <span className="flex-1" />
          {!done && (
            <Button
              size="sm"
              variant="secondary"
              disabled={!!acts.busy}
              onClick={() => void acts.run(() => importRun(one.id, !one.running))}
            >
              {one.running ? t("Pause") : t("Go on")}
            </Button>
          )}
        </header>
        {!done && (
          <>
            <progress aria-label={t("Messages read")} value={read} max={all || 1} />
            <p className="bots-quiet">
              {t("{read} of {all} messages in this pass, {parts} parts read. It goes on after a restart.", {
                read,
                all,
                parts: analysis.batches,
              })}
            </p>
          </>
        )}
        {analysis.stopped && !one.running && <p role="alert">{analysis.stopped}</p>}
        {analysis.summary && <Text text={analysis.summary} />}
        {analysis.next_step && (
          <p>
            <strong>{t("Next step:")}</strong> {analysis.next_step}
          </p>
        )}
      </section>
      {done && <Preview {...props} one={one} />}
      <section aria-label={t("Conversations")}>
        <div className="bots-subhead">
          <h2>{t("Conversations")}</h2>
          <Button size="sm" variant="ghost" onClick={() => setAdding(!adding)}>
            {adding ? t("Close") : t("Add a newer export")}
          </Button>
        </div>
        {adding && <Start {...props} into={one.id} />}
        <ul className="bots-stacked">
          {one.conversations.map((each) => (
            <li key={each.id} className="bots-card">
              <header>
                <h2>{each.title || t("Untitled")}</h2>
                <span className="flex-1" />
                <Button size="sm" variant="ghost" onClick={() => setReading(reading === each.id ? "" : each.id)}>
                  {reading === each.id ? t("Close") : t("Read it")}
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
              ? t("This import was undone. The history stays here.")
              : t("In {name} since {when}.", { name: bot?.name ?? t("a removed bot"), when: formatWhen(applied.at) })}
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
                    t("Undone. Its routines are gone; the history, your threads and your own edits stay."),
                  )
                }
              >
                {t("Undo the import")}
              </Button>
            </footer>
          )}
        </section>
      )}
    </>
  );
}

const ROLE: Record<Role, string> = { user: msg("User"), bot: msg("Bot"), tool: msg("Tool"), event: msg("Event") };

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
  if (read.isPending) return <p role="status">{t("Reading the conversation…")}</p>;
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
              <span>{message.author || t(ROLE[message.role])}</span>
              {message.tool && <span className="bots-quiet">{message.tool}</span>}
              {message.at !== null && <time className="bots-quiet">{formatWhen(message.at)}</time>}
            </header>
            <Text text={message.text} />
            {message.attachments.map((file) => (
              <p key={file.name} className="bots-quiet">
                {file.path ? file.name : t("{name}, not in the export", { name: file.name })}
              </p>
            ))}
          </li>
        ))}
      </ol>
      {messages.length > PAGE && (
        <div className="bots-bar">
          <Button size="sm" variant="ghost" disabled={first === 0} onClick={() => setFirst(Math.max(0, first - PAGE))}>
            {t("Earlier")}
          </Button>
          <span className="bots-quiet">
            {t("{from} to {to} of {total}", {
              from: first + 1,
              to: Math.min(messages.length, first + PAGE),
              total: messages.length,
            })}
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
    <section aria-label={t("What was found")}>
      <div className="bots-subhead">
        <h2>{t("What was found")}</h2>
        <Choice
          hideLabel
          label={t("Kind")}
          value={kind}
          options={[
            ["", `${t("Everything")} (${findings.length})`],
            ...Object.entries(FINDING).map(([each, label]) => [each, t(label)] as [string, string]),
          ]}
          onChange={setKind}
        />
      </div>
      <ul className="bots-stacked">
        {shown.slice(0, 200).map((finding: Finding) => (
          <li key={finding.id} className="bots-card">
            <header>
              <Badge size="sm">{t(FINDING[finding.kind])}</Badge>
              <Badge size="sm" tone={finding.standing === "holds" ? "success" : "neutral"}>
                {t(STANDING[finding.standing])}
              </Badge>
              {finding.origin !== "user" && (
                <Badge size="sm">
                  {finding.origin === "bot"
                    ? t("Proposed by the bot")
                    : finding.origin === "quote"
                      ? t("Quoted")
                      : t("Inferred")}
                </Badge>
              )}
              {finding.priority === "high" && (
                <Badge size="sm" tone="warning">
                  {t("Important")}
                </Badge>
              )}
            </header>
            <p>{finding.text}</p>
            {finding.scope && (
              <p className="bots-quiet">
                {t("When:")} {finding.scope}
              </p>
            )}
            {finding.exceptions && (
              <p className="bots-quiet">
                {t("Except:")} {finding.exceptions}
              </p>
            )}
            {finding.ended_by && text.has(finding.ended_by) && (
              <p className="bots-quiet">
                {t("Now:")} {text.get(finding.ended_by)}
              </p>
            )}
            {finding.conflicts.map((id) => (
              <p key={id} className="bots-quiet">
                {t("Contradicts:")} {text.get(id)}
              </p>
            ))}
            <Button size="sm" variant="ghost" onClick={() => setOpen(open === finding.id ? "" : finding.id)}>
              {open === finding.id
                ? t("Close the source")
                : finding.sources.length === 1
                  ? t("Source: 1 message")
                  : t("Source: {count} messages", { count: finding.sources.length })}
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
      <h2>{t("What changes")}</h2>
      <Choice
        label={t("Goes to")}
        value={bot}
        options={botOptions(view, ["", t("A new bot")])}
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
        {plan.isError ? (
          <p role="alert">{String(plan.error)}</p>
        ) : (
          <p role="status">{t("Working out what changes…")}</p>
        )}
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
      {open.length === 0 && <Empty title={t("Everything is there already.")} />}
      <div className="bots-card">
        <Checkbox
          label={t("Switch its routines on at once")}
          description={t("Off by default, so a routine does not run twice while Grok Bot still has it.")}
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
                  t("Imported."),
                  "apply",
                )
                .then((result) => {
                  if (!result) return;
                  setChanged({});
                  go({ page: "bot", id: result.made, tab: "memory" });
                })
            }
          >
            {t("Import {count} of {total}", { count: taken.length, total: open.length })}
          </Button>
          {view.read_only && <span className="bots-quiet">{t("Bots are read-only.")}</span>}
        </footer>
      </div>
      {sections.map((section) => {
        const list = items.filter((item) => item.section === section);
        const own = list.filter((item) => item.change !== "same");
        return (
          <section key={section} aria-label={t(SECTION[section])} className="bots-card">
            <header>
              <h2>{t(SECTION[section])}</h2>
              <span className="flex-1" />
              {own.length > 1 && (
                <>
                  <Button size="sm" variant="ghost" onClick={() => set(own, true)}>
                    {t("Take all")}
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
        <section aria-label={t("Routines and when they would run")} className="bots-card">
          <h2>{t("Routines and when they would run")}</h2>
          <p className="bots-quiet">{t("A simulation: nothing is sent and nothing starts.")}</p>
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
  const t = useTranslation();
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
          {t(label)}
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
          {source ? t("Close the source") : t("Source")}
        </Button>
      )}
      {source && <History id={one.id} conversation={item.source.conversation} from={item.source.message} />}
    </div>
  );
}

const WHEN: Record<Routine["when"], string> = {
  cron: msg("By cron"),
  interval: msg("Every number of minutes"),
  once: msg("Once"),
  event: msg("When something happens"),
  unknown: msg("Not known"),
};

function RoutineCard({
  view,
  one,
  acts,
}: {
  view: PlanView["routines"][number];
  one: Import;
  acts: PageProps["acts"];
}) {
  const { translate: t, formattingLocale } = useLocale();
  const { routine, next } = view;
  const [form, setForm] = useState<Routine | null>(null);
  const set = (patch: Partial<Routine>) => setForm((old) => old && { ...old, ...patch });
  const { label, tone } = STATUS[routine.status];
  return (
    <div className="bots-diff">
      <div className="flex items-center gap-2">
        <span className="flex-1">{routine.name}</span>
        <Badge size="sm" tone={tone}>
          {t(label)}
        </Badge>
      </div>
      <p className="bots-quiet">
        {routine.when === "unknown" ? t("No schedule in the source") : `${t(WHEN[routine.when])}: ${routine.schedule}`}
        {routine.when === "cron" || routine.when === "once"
          ? `, ${routine.time_zone || t("no time zone in the source")}`
          : ""}
        {". "}
        {routine.recipients.length ? t("Goes to {names}", { names: routine.recipients.join(", ") }) : t("No recipient")}
      </p>
      {routine.why.map((line) => (
        <p key={line} className="bots-quiet">
          {line}
        </p>
      ))}
      {next.length > 0 && (
        <p className="bots-quiet">
          {t("Next:")}{" "}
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
            void acts.run(() => importRoutine(one.id, form), t("Saved.")).then((done) => done && setForm(null));
          }}
        >
          <Choice
            label={t("Runs")}
            value={form.when}
            options={Object.entries(WHEN).map(([when, name]) => [when, t(name)] as [string, string])}
            onChange={(when) => set({ when: when as Routine["when"] })}
          />
          <Input
            label={t("Schedule")}
            value={form.schedule}
            onChange={(event) => set({ schedule: event.target.value })}
          />
          <Choice
            label={t("Time zone")}
            value={form.time_zone}
            options={zoneOptions(["", t("Not known")])}
            onChange={(time_zone) => set({ time_zone })}
          />
          <Textarea
            label={t("Steps")}
            rows={4}
            value={form.steps}
            onChange={(event) => set({ steps: event.target.value })}
          />
          <Input
            label={t("Recipients")}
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
          {routine.status === "needs_input" ? t("Fill in what is missing") : t("Edit")}
        </Button>
      )}
    </div>
  );
}
