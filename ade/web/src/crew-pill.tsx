// A coordinator's crew: its tasks with their sessions at the top of the thread, and over the composer the question it
// asks, with the answers.
import { useQuery } from "@tanstack/react-query";
import { cn } from "cn";
import { useId, useState } from "react";
import { BannerButton, ComposerBanner, ComposerBanners } from "./composer-banner";
import { useQueue } from "./composer-queue-store";
import { crewCounts, standingOf, waitsOn, type Crew, type CrewGate, type CrewTask } from "./crew";
import { Fold } from "./fold";
import { Icon } from "./icon";
import { IconSwap } from "./icon-swap";
import { useTranslation } from "./internationalization";
import { sidebar } from "./ipc";
import { OPTION_ROW, optionTone } from "./option-row";
import { STATUS_LABELS, StatusGlyph } from "./sidebar-row";

export function CrewBanner({ id, crew, openSession }: { id: string; crew: Crew; openSession?: (id: string) => void }) {
  const t = useTranslation();
  const list = useId();
  // The crew's sessions are in the listing only while their coordinator's crew is shown.
  const listing = useQuery({
    queryKey: ["sidebar", "crew", id],
    queryFn: () => sidebar({ by_project: false, folded: [], crew_shown: [id], show_hidden: true, query: "" }),
  });
  const [open, setOpen] = useState(false);
  const { tasks } = crew;
  if (!tasks.length) return null;
  const sessions = new Map(
    (listing.data?.groups ?? []).flatMap((group) => group.rows).map((row) => [row.id, row.status]),
  );
  const standings = tasks.map((task) => standingOf(task, sessions));
  const counts = crewCounts(standings)
    .map(([message, count]) => t(message, { count }))
    .join(" · ");
  const toggle = open ? t("Hide crew tasks") : t("Show crew tasks");
  return (
    <div className="mx-auto w-(--content-width) flex-none pt-2">
      <ComposerBanners detached>
        <ComposerBanner
          icon={
            <IconSwap at={standings.includes("needs_you")}>
              {standings.includes("needs_you") ? (
                <Icon name="circle-question-mark" className="size-3 text-warning" />
              ) : (
                <Icon name="users" className="size-3" />
              )}
            </IconSwap>
          }
          title={t("Crew")}
          description={counts}
          actions={
            <BannerButton
              icon
              aria-label={toggle}
              title={toggle}
              aria-expanded={open}
              aria-controls={list}
              onClick={() => setOpen(!open)}
            >
              <Icon
                name="chevron-down"
                className={cn(
                  "size-3.5 rotate-0 duration-(--duration-standard) ease-spring [transition-property:rotate,scale]",
                  open && "rotate-180",
                )}
              />
            </BannerButton>
          }
        >
          <Fold id={list} open={open}>
            <ul aria-label={t("Crew tasks")} className="max-h-56 overflow-y-auto px-1 pb-1">
              {tasks.map((task, ix) => (
                <TaskRow key={ix} crew={crew} task={task} standing={standings[ix]!} openSession={openSession} />
              ))}
            </ul>
          </Fold>
        </ComposerBanner>
      </ComposerBanners>
    </div>
  );
}

/** The crew's open question, with its answers as the options of an agent's question. */
export function CrewDecision({
  id,
  gate: { question, options },
  answer,
}: {
  id: string;
  gate: CrewGate;
  answer: (option: string) => Promise<unknown>;
}) {
  const t = useTranslation();
  const [queue] = useQueue(id);
  const [answering, setAnswering] = useState(false);
  // An answer picked while the coordinator works waits in the queue: a second one would be sent too.
  const busy = answering || queue.entries.some((entry) => options.includes(entry.text));
  return (
    <ComposerBanner
      variant="warning"
      icon={<Icon name="triangle-alert" className="size-3" />}
      title={t("Needs your decision")}
      description={options.length ? undefined : t("Answer in the message field.")}
    >
      <div role="group" aria-label={t("Needs your decision")} className="composer-banner-body">
        <p className="max-h-40 overflow-y-auto text-sm/[1.625] wrap-anywhere whitespace-pre-wrap select-text">
          {question}
        </p>
        {options.length > 0 && (
          <div className="-ms-1.5 mt-1.5 max-h-40 overflow-y-auto">
            {options.map((option) => (
              <button
                key={option}
                type="button"
                disabled={busy}
                className={cn(OPTION_ROW, optionTone(false, busy))}
                onClick={() => {
                  setAnswering(true);
                  void answer(option).finally(() => setAnswering(false));
                }}
              >
                <span dir="auto" className="text-sm font-medium wrap-anywhere">
                  {option}
                </span>
              </button>
            ))}
          </div>
        )}
      </div>
    </ComposerBanner>
  );
}

function TaskRow({
  crew,
  task,
  standing,
  openSession,
}: {
  crew: Crew;
  task: CrewTask;
  standing: ReturnType<typeof standingOf>;
  openSession?: (id: string) => void;
}) {
  const t = useTranslation();
  const before = waitsOn(crew, task);
  const note = standing
    ? t(STATUS_LABELS[standing])
    : before.length
      ? t("After {tasks}", { tasks: before.join(", ") })
      : t("Queued");
  const row = (
    <>
      <span className="flex size-6 flex-none items-center justify-center">
        {standing ? <StatusGlyph status={standing} /> : <Icon name="clock" className="size-3.5 text-muted" />}
      </span>
      <span className="min-w-0 flex-1 truncate text-start">{task.name}</span>
      <span className="max-w-[200px] truncate text-xs text-muted">{note}</span>
    </>
  );
  const line = "flex h-7 w-full min-w-0 items-center gap-1.5 rounded-md px-0.5 pe-2 text-sm";
  const { session } = task;
  return (
    <li>
      {session && openSession ? (
        <button
          type="button"
          className={cn(line, "hover:bg-[color-mix(in_srgb,var(--foreground)_6%,transparent)]")}
          onClick={() => openSession(session)}
        >
          {row}
        </button>
      ) : (
        <div className={line}>{row}</div>
      )}
    </li>
  );
}
