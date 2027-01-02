// The bots where the work already is: whose bot a session is, and which bots work on an issue or a pull request.
import { Badge } from "@rokartur/ui/badge";
import { Button } from "@rokartur/ui/button";
import { Checkbox } from "@rokartur/ui/checkbox";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { Popover, PopoverContent, PopoverTrigger } from "@rokartur/ui/popover";
import { Textarea } from "@rokartur/ui/textarea";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { AnimatePresence, motion } from "motion/react";
import { useMemo, useState } from "react";
import { openBots, openBotSession } from "./bots-events";
import { Figure } from "./bots-figure";
import { changeBots, NEW_JOB, useBots, type Bot, type Job } from "./bots-ipc";
import { askedAbout, askedBot, ended, JOB_LABEL, jobsOn, jobTone } from "./bots-model";
import { BotName, Choice, Notices, Text, useActs } from "./bots-parts";
import { Icon } from "./icon";
import { forgeRepo } from "./forge-ipc";
import { GlyphButton, MetaRow } from "./forge-panel-parts";
import { sessions } from "./ipc";
import { rise } from "./motion";
import { useDevicePreferences } from "./settings-store";
import "./bots.css";
import { localeStore, useTranslation } from "./internationalization";

/** The bot of the open session, with what the user can do about it. */
export function SessionBot({ session, project }: { session: string; project: string }) {
  const t = useTranslation();
  const on = useDevicePreferences().showBots;
  const { data: view } = useBots(on);
  const acts = useActs();
  const [open, setOpen] = useState(false);
  if (!on || !view?.bots.length) return null;
  const held = view.sessions.find((one) => one.id === session);
  const bot = view.bots.find((one) => one.id === held?.bot);
  const job = view.jobs.find((one) => one.session === session && !ended(one.state));
  const about = view.jobs.findLast((one) => one.session === session && one.about)?.about;
  const give = (to: string, note: string) =>
    void acts
      .change({ type: "attach", session, bot: to }, note)
      .then((done) => done !== null && to === "" && setOpen(false));
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger
        className="bots-chip"
        title={bot ? t("{name} works here", { name: bot.name }) : t("Give this thread to a bot")}
      >
        {bot ? <Figure avatar={bot.avatar} size={14} /> : <Icon name="bot" className="size-3.5" />}
        <span>{bot?.name ?? t("No bot")}</span>
      </PopoverTrigger>
      <PopoverContent className="bots-filter">
        {bot ? (
          <>
            <Button
              size="sm"
              variant="secondary"
              onClick={() => {
                setOpen(false);
                openBots({ page: "bot", id: bot.id });
              }}
            >
              {t("Open {name}", { name: bot.name })}
            </Button>
            {about && (
              <Button
                size="sm"
                variant="secondary"
                onClick={() => {
                  setOpen(false);
                  openBotSession(about);
                }}
              >
                {t("Open the thread it is about")}
              </Button>
            )}
            <Button
              size="sm"
              variant="secondary"
              disabled={!!job || held?.running || !!acts.busy}
              onClick={() => give("", "")}
            >
              {t("Take it from the bot")}
            </Button>
            {job && <p className="bots-quiet">{t("A job runs here. Cancel it to take the thread.")}</p>}
            <Button
              size="sm"
              variant="secondary"
              disabled={!!acts.busy || view.read_only}
              onClick={() =>
                void acts.change(
                  { type: "learn", bot: bot.id, session, what: "" },
                  t("It writes the steps down. They wait in the Inbox."),
                )
              }
            >
              {t("Learn how this was done")}
            </Button>
          </>
        ) : (
          <Choice
            label={t("Give the thread to")}
            value=""
            disabled={!!acts.busy || view.read_only}
            options={[
              ["", t("Choose a bot")],
              ...ranked(view.bots, project).map((one) => [one.id, one.name] as [string, string]),
            ]}
            onChange={(to) => {
              if (!to) return;
              const account = view.bots.find((one) => one.id === to)?.account;
              const next = t("Its tools and memory come with the next message.");
              const under = account && t("It goes on under the account {account}, with its history.", { account });
              give(to, under ? `${next} ${under}` : next);
            }}
          />
        )}
        <Notices acts={acts} />
      </PopoverContent>
    </Popover>
  );
}

/** Bots that can work now, those of this project first. */
const ranked = (bots: Bot[], project: string) =>
  bots
    .filter((bot) => bot.state === "active")
    .sort((a, b) => Number(b.project === project) - Number(a.project === project) || a.name.localeCompare(b.name));

const askAbout = (session: string, bot: string, prompt: string): Job => ({
  ...NEW_JOB,
  bot,
  about: session,
  prompt,
  title: prompt.trim().split("\n", 1)[0]!.slice(0, 80),
});

/**
 * The bots a message of `session` can be for, as `@name` at its start, and what sends it to one. `off` for a session
 * that leaves no trace. A bot's own session names none: what is written there is for that bot.
 */
export function useBotsToAsk(session: string, off: boolean) {
  const on = useDevicePreferences().showBots && !off;
  const { data: view } = useBots(on);
  const client = useQueryClient();
  const bots = useMemo(
    // The view stays in the cache when bots are switched off, so `on` is asked too.
    () => (!on || !view || view.sessions.some((one) => one.id === session) ? [] : ranked(view.bots, "")),
    [on, view, session],
  );
  /** False when the message is for the session itself; else a promise that settles once the bot has it. */
  const ask = (message: string, files: string[]): false | Promise<unknown> => {
    const asked = askedBot(message, bots);
    if (!asked) return false;
    if (!asked.text.trim())
      return Promise.reject(
        new Error(localeStore.get().translate("Write what {name} should do.", { name: asked.bot.name })),
      );
    return changeBots(client, {
      type: "start",
      job: askAbout(session, asked.bot.id, asked.text),
      attachments: files,
    });
  };
  return { bots, ask };
}

/** What bots were asked about this session, over its composer, until the user puts the answer away. */
export function BotAnswers({ session, onUse }: { session: string; onUse?: (text: string) => void }) {
  const t = useTranslation();
  const on = useDevicePreferences().showBots;
  const { data: view } = useBots(on);
  const acts = useActs();
  const jobs = on ? askedAbout(view, session) : [];
  if (!view) return null;
  return (
    <section aria-label={t("Bots asked about this thread")} className="bots-answers">
      <AnimatePresence initial={false}>
        {jobs.map((job) => {
          const bot = view.bots.find((one) => one.id === job.bot);
          const over = ended(job.state);
          return (
            <motion.article
              {...rise}
              key={job.id}
              className="bots-card"
              aria-label={`${bot?.name ?? t("A bot")}: ${job.title}`}
            >
              <header>
                <BotName bot={bot} onOpen={bot && (() => openBots({ page: "bot", id: bot.id }))} />
                <Badge size="sm" tone={jobTone(job.state)}>
                  {t(JOB_LABEL[job.state])}
                </Badge>
                <span className="bots-quiet flex-1 truncate">{job.title}</span>
                {job.session && (
                  <Button size="sm" variant="ghost" onClick={() => openBotSession(job.session)}>
                    {job.state === "waiting" ? t("Answer it") : t("Its thread")}
                  </Button>
                )}
                {over ? (
                  <>
                    {onUse && job.state === "done" && (
                      <Button
                        size="sm"
                        variant="secondary"
                        onClick={() => {
                          onUse(`${t("{name} says:", { name: bot?.name ?? t("A bot") })}\n\n${job.report}`);
                          void acts.change({ type: "read", jobs: [job.id] });
                        }}
                      >
                        {t("Use in the message")}
                      </Button>
                    )}
                    <Button
                      size="sm"
                      variant="ghost"
                      disabled={!!acts.busy}
                      onClick={() => void acts.change({ type: "read", jobs: [job.id] })}
                    >
                      {t("Dismiss")}
                    </Button>
                  </>
                ) : (
                  <Button
                    size="sm"
                    variant="ghost"
                    disabled={!!acts.busy}
                    onClick={() => void acts.change({ type: "cancel", job: job.id })}
                  >
                    {t("Cancel")}
                  </Button>
                )}
              </header>
              {over && job.report && (
                <div className="bots-answer" tabIndex={0} role="group" aria-label={t("Its answer")}>
                  <Text text={job.report} />
                </div>
              )}
            </motion.article>
          );
        })}
      </AnimatePresence>
      <Notices acts={acts} />
    </section>
  );
}

/** Asks a bot about a session, or hands the session to it. */
export function GiveSession({
  session,
  title,
  project,
  onClose,
}: {
  session: string;
  title: string;
  project: string;
  onClose: () => void;
}) {
  const t = useTranslation();
  const { data: view } = useBots();
  const acts = useActs();
  const owner = view?.sessions.find((one) => one.id === session)?.bot ?? "";
  const bots = ranked(view?.bots ?? [], project).filter((bot) => bot.id !== owner);
  const [picked, setPicked] = useState("");
  const [how, setHow] = useState("ask");
  const [text, setText] = useState("");
  const bot = picked || (bots[0]?.id ?? "");
  const hand = how === "hand";
  const account = hand && bots.find((one) => one.id === bot)?.account;
  const give = async () => {
    if (hand && (await acts.change({ type: "attach", session, bot })) === null) return;
    const job = hand ? { ...askAbout(session, bot, text), about: "", session } : askAbout(session, bot, text);
    if (text.trim() && (await acts.change({ type: "start", job, attachments: [] })) === null) return;
    onClose();
    if (hand) openBotSession(session);
  };
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogPopup className="w-[min(96vw,32rem)]">
        <DialogHeader title={t("Give to a bot")} description={title} />
        <DialogBody>
          <form
            className="flex flex-col gap-3"
            onSubmit={(event) => {
              event.preventDefault();
              void give();
            }}
          >
            {bots.length ? (
              <Choice
                label={t("Bot")}
                value={bot}
                options={bots.map((one) => [one.id, one.name])}
                onChange={setPicked}
              />
            ) : (
              <p className="bots-quiet">{t("No bot can take it now. Make one, or resume a paused one.")}</p>
            )}
            <Choice
              label={t("How")}
              value={how}
              options={[
                ["ask", t("Ask it: the thread stays yours and the answer comes back")],
                ["hand", t("Hand it over: the bot goes on in this thread")],
              ]}
              onChange={setHow}
            />
            {account && (
              <p className="bots-quiet">
                {t("It goes on under the account {account}, with its history.", { account })}
              </p>
            )}
            <Textarea
              label={hand ? t("What to do next (optional)") : t("What to do")}
              rows={4}
              value={text}
              onChange={(event) => setText(event.target.value)}
            />
            <Notices acts={acts} />
            <div className="flex justify-end gap-2">
              <Button type="button" variant="ghost" onClick={onClose}>
                {t("Cancel")}
              </Button>
              <Button type="submit" disabled={!bot || view?.read_only || (!hand && !text.trim())} loading={!!acts.busy}>
                {hand ? t("Hand it over") : t("Ask")}
              </Button>
            </div>
          </form>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

/** The bots on an issue or a pull request, and a way to order work on it. Its assignees on the host are not touched. */
export function ForgeBots({
  session,
  kind,
  number,
  title,
}: {
  session: string;
  kind: "issue" | "pr";
  number: number;
  title: string;
}) {
  const t = useTranslation();
  const on = useDevicePreferences().showBots;
  const { data: view } = useBots(on);
  const repo = useQuery({
    queryKey: ["forge-repo", session, ""],
    queryFn: () => forgeRepo({ session }),
    enabled: on,
  });
  const list = useQuery({ queryKey: ["sessions"], queryFn: sessions, enabled: on });
  const project = list.data?.find((one) => one.id === session)?.project ?? "";
  const [asking, setAsking] = useState(false);
  if (!on || !view?.bots.length || !repo.data?.remote) return null;
  const { host, owner, name } = repo.data.remote;
  const key = `${host}/${owner}/${name}`.toLowerCase();
  const jobs = jobsOn(view, key, kind, number);
  return (
    <MetaRow icon="bot" label={t("Bots")}>
      {jobs.map((job) => (
        <span key={job.id} className="flex items-center gap-1">
          <BotName
            bot={view.bots.find((bot) => bot.id === job.bot)}
            onOpen={() => (job.session ? openBotSession(job.session) : openBots({ page: "work" }))}
          />
          <Badge size="sm" tone={jobTone(job.state)}>
            {t(JOB_LABEL[job.state])}
          </Badge>
        </span>
      ))}
      {jobs.length === 0 && t("None")}
      <GlyphButton icon="plus" label={t("Give to a bot…")} disabled={view.read_only} onClick={() => setAsking(true)} />
      {asking && (
        <Order
          bots={ranked(view.bots, project)}
          kind={kind}
          number={number}
          title={title}
          repo={key}
          project={project}
          onClose={() => setAsking(false)}
        />
      )}
    </MetaRow>
  );
}

const TASKS = {
  issue: "Do what the issue asks, open a pull request that names it and report what you did and what is left.",
  pr: "Review the pull request, fix what you find on its branch, answer the open threads and report.",
};

function Order({
  bots,
  kind,
  number,
  title,
  repo,
  project,
  onClose,
}: {
  bots: Bot[];
  kind: "issue" | "pr";
  number: number;
  title: string;
  repo: string;
  project: string;
  onClose: () => void;
}) {
  const t = useTranslation();
  const acts = useActs();
  const [bot, setBot] = useState(bots[0]?.id ?? "");
  const [text, setText] = useState(TASKS[kind]);
  const [worktree, setWorktree] = useState(true);
  const [noMerge, setNoMerge] = useState(true);
  const own = !!bots.find((one) => one.id === bot)?.worktree;
  const what = `${kind === "pr" ? t("Pull request") : t("Issue")} #${number}`;
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogPopup className="w-[min(96vw,32rem)]">
        <DialogHeader title={t("Give {what} to a bot", { what: what.toLowerCase() })} description={title} />
        <DialogBody>
          <form
            className="flex flex-col gap-3"
            onSubmit={(event) => {
              event.preventDefault();
              void acts
                .change({
                  type: "start",
                  attachments: [],
                  job: {
                    ...NEW_JOB,
                    bot,
                    title: `#${number} ${title}`,
                    prompt: `${what} of ${repo}: ${title}\n\n${text}`,
                    links: [{ repo, kind, number }],
                    project,
                    worktree,
                    no_merge: noMerge,
                  },
                })
                .then((made) => made && onClose());
            }}
          >
            <Choice label={t("Bot")} value={bot} options={bots.map((one) => [one.id, one.name])} onChange={setBot} />
            <Textarea label={t("What to do")} rows={4} value={text} onChange={(event) => setText(event.target.value)} />
            <Checkbox
              label={t("In a new worktree")}
              checked={worktree || own}
              disabled={own}
              onCheckedChange={(next) => setWorktree(next === true)}
            />
            <Checkbox
              label={t("Do not merge")}
              description={t("It holds even when every check passes.")}
              checked={noMerge}
              onCheckedChange={(next) => setNoMerge(next === true)}
            />
            <Notices acts={acts} />
            <div className="flex justify-end gap-2">
              <Button type="button" variant="ghost" onClick={onClose}>
                {t("Cancel")}
              </Button>
              <Button type="submit" disabled={!bot || !text.trim()} loading={!!acts.busy}>
                {t("Start")}
              </Button>
            </div>
          </form>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}
