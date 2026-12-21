// The bots where the work already is: whose bot a session is, and which bots work on an issue or a pull request.
import { Badge } from "@rokartur/ui/badge";
import { Button } from "@rokartur/ui/button";
import { Checkbox } from "@rokartur/ui/checkbox";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { Popover, PopoverContent, PopoverTrigger } from "@rokartur/ui/popover";
import { Textarea } from "@rokartur/ui/textarea";
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { openBots, openBotSession } from "./bots-events";
import { Figure } from "./bots-figure";
import { NEW_JOB, useBots, type Bot } from "./bots-ipc";
import { JOB_LABEL, jobsOn, jobTone } from "./bots-model";
import { BotName, Choice, Notices, useActs } from "./bots-parts";
import { Icon } from "./icon";
import { forgeRepo } from "./forge-ipc";
import { sessions } from "./ipc";
import { useDevicePreferences } from "./settings-store";
import "./bots.css";

/** The bot of the open session, with what the user can do about it. */
export function SessionBot({ session, project }: { session: string; project: string }) {
  const on = useDevicePreferences().bots;
  const { data: view } = useBots(on);
  const acts = useActs();
  const [open, setOpen] = useState(false);
  if (!on || !view?.bots.length) return null;
  const held = view.sessions.find((one) => one.id === session);
  const bot = view.bots.find((one) => one.id === held?.bot);
  const job = view.jobs.find((one) => one.session === session && !["done", "failed", "cancelled"].includes(one.state));
  const give = (to: string, note: string) =>
    void acts
      .change({ type: "attach", session, bot: to }, note)
      .then((done) => done !== null && to === "" && setOpen(false));
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger className="bots-chip" title={bot ? `${bot.name} works here` : "Give this session to a bot"}>
        {bot ? <Figure avatar={bot.avatar} size={14} /> : <Icon name="bot" className="size-3.5" />}
        <span>{bot?.name ?? "No bot"}</span>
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
              Open {bot.name}
            </Button>
            <Button
              size="sm"
              variant="secondary"
              disabled={!!job || held?.running || !!acts.busy}
              onClick={() => give("", "")}
            >
              Take it from the bot
            </Button>
            {job && <p className="bots-quiet">A job runs here. Cancel it to take the session.</p>}
            <Button
              size="sm"
              variant="secondary"
              disabled={!!acts.busy || view.read_only}
              onClick={() =>
                void acts.change(
                  { type: "learn", bot: bot.id, session, what: "" },
                  "It writes the steps down. They wait in the Inbox.",
                )
              }
            >
              Learn how this was done
            </Button>
          </>
        ) : (
          <Choice
            label="Give the session to"
            value=""
            disabled={!!acts.busy || view.read_only}
            options={[
              ["", "Choose a bot"],
              ...ranked(view.bots, project).map((one) => [one.id, one.name] as [string, string]),
            ]}
            onChange={(to) => to && give(to, "Its tools and memory come with the next message.")}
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
  const on = useDevicePreferences().bots;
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
    <div className="flex flex-wrap items-center gap-2">
      <span className="text-sm text-secondary">Bots</span>
      {jobs.map((job) => (
        <span key={job.id} className="flex items-center gap-1">
          <BotName
            bot={view.bots.find((bot) => bot.id === job.bot)}
            onOpen={() => (job.session ? openBotSession(job.session) : openBots({ page: "work" }))}
          />
          <Badge size="sm" tone={jobTone(job.state)}>
            {JOB_LABEL[job.state]}
          </Badge>
        </span>
      ))}
      <Button size="sm" variant="secondary" disabled={view.read_only} onClick={() => setAsking(true)}>
        Give to a bot…
      </Button>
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
    </div>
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
  const acts = useActs();
  const [bot, setBot] = useState(bots[0]?.id ?? "");
  const [text, setText] = useState(TASKS[kind]);
  const [worktree, setWorktree] = useState(true);
  const [noMerge, setNoMerge] = useState(true);
  const what = `${kind === "pr" ? "Pull request" : "Issue"} #${number}`;
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogPopup className="w-[min(96vw,32rem)]">
        <DialogHeader title={`Give ${what.toLowerCase()} to a bot`} description={title} />
        <DialogBody>
          <form
            className="flex flex-col gap-3"
            onSubmit={(event) => {
              event.preventDefault();
              void acts
                .change({
                  type: "start",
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
            <Choice label="Bot" value={bot} options={bots.map((one) => [one.id, one.name])} onChange={setBot} />
            <Textarea label="What to do" rows={4} value={text} onChange={(event) => setText(event.target.value)} />
            <Checkbox
              label="In a new worktree"
              checked={worktree}
              onCheckedChange={(next) => setWorktree(next === true)}
            />
            <Checkbox
              label="Do not merge"
              description="It holds even when every check passes."
              checked={noMerge}
              onCheckedChange={(next) => setNoMerge(next === true)}
            />
            <Notices acts={acts} />
            <div className="flex justify-end gap-2">
              <Button type="button" variant="ghost" onClick={onClose}>
                Cancel
              </Button>
              <Button type="submit" disabled={!bot || !text.trim()} loading={!!acts.busy}>
                Start
              </Button>
            </div>
          </form>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}
