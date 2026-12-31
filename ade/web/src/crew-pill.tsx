// A coordinator's crew at the top of its thread: the question it asks with the answers, and its tasks with their sessions.
import { useQuery } from "@tanstack/react-query";
import { Button } from "@rokartur/ui/button";
import { useState } from "react";
import { ActivityPill } from "./activity-pill";
import { useQueue } from "./composer-queue-store";
import { crewCounts, standingOf, waitsOn, type Crew, type CrewTask } from "./crew";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { sidebar } from "./ipc";
import { STATUS_LABELS, StatusGlyph } from "./sidebar-row";

export function CrewPill({
  id,
  crew,
  answer,
  openSession,
}: {
  id: string;
  crew: Crew;
  answer: (option: string) => Promise<unknown>;
  openSession?: (id: string) => void;
}) {
  const t = useTranslation();
  // The crew's sessions are in the listing only while their coordinator's crew is shown.
  const listing = useQuery({
    queryKey: ["sidebar", "crew", id],
    queryFn: () => sidebar({ by_project: false, folded: [], crew_shown: [id], show_hidden: true, query: "" }),
  });
  const sessions = new Map(
    (listing.data?.groups ?? []).flatMap((group) => group.rows).map((row) => [row.id, row.status]),
  );
  const { gate, tasks } = crew;
  const [folded, setFolded] = useState<{ gate: number | null; open: boolean }>();
  const number = gate?.number ?? null;
  // A new question opens it and the answer folds it, whatever the user did before.
  const open = folded?.gate === number ? folded.open : gate !== null;
  const standings = tasks.map((task) => standingOf(task, sessions));
  const counts = crewCounts(standings)
    .map(([message, count]) => t(message, { count }))
    .join(" · ");
  const asking = gate?.question.split("\n").find((line) => line.trim());
  return (
    <div className="flex px-4 py-2">
      <ActivityPill
        drops
        wide
        icon={gate ? "triangle-alert" : standings.includes("needs_you") ? "circle-question-mark" : "users"}
        iconClass={gate || standings.includes("needs_you") ? "text-warning" : undefined}
        label={gate ? t("Needs your decision") : t("Crew")}
        detail={gate && !open ? asking : counts}
        open={open}
        onToggle={() => setFolded({ gate: number, open: !open })}
      >
        <div className="flex flex-col gap-2">
          {gate && <Gate key={gate.number} id={id} question={gate.question} options={gate.options} answer={answer} />}
          {tasks.length > 0 && (
            <ul aria-label={t("Crew tasks")} className="max-h-56 overflow-y-auto">
              {tasks.map((task, ix) => (
                <TaskRow key={ix} crew={crew} task={task} standing={standings[ix]!} openSession={openSession} />
              ))}
            </ul>
          )}
        </div>
      </ActivityPill>
    </div>
  );
}

function Gate({
  id,
  question,
  options,
  answer,
}: {
  id: string;
  question: string;
  options: string[];
  answer: (option: string) => Promise<unknown>;
}) {
  const t = useTranslation();
  const [queue] = useQueue(id);
  const [answering, setAnswering] = useState(false);
  // An answer picked while the coordinator works waits in the queue: a second one would be sent too.
  const waiting = queue.entries.some((entry) => options.includes(entry.text));
  return (
    <section role="group" aria-label={t("Needs your decision")} className="flex flex-col gap-2">
      <p className="max-h-40 overflow-y-auto px-1 text-[13px]/5 wrap-anywhere whitespace-pre-wrap select-text">
        {question}
      </p>
      {options.length ? (
        <div className="flex flex-wrap gap-1">
          {options.map((option) => (
            <Button
              key={option}
              size="sm"
              variant="secondary"
              disabled={answering || waiting}
              onClick={() => {
                setAnswering(true);
                void answer(option).finally(() => setAnswering(false));
              }}
            >
              {option}
            </Button>
          ))}
        </div>
      ) : (
        <p className="px-1 text-secondary">{t("Answer in the message field.")}</p>
      )}
    </section>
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
      {standing ? <StatusGlyph status={standing} /> : <Icon name="clock" className="size-3.5 text-muted" />}
      <span className="min-w-0 flex-1 truncate text-start">{task.name}</span>
      <span className="max-w-[200px] truncate text-secondary">{note}</span>
    </>
  );
  const { session } = task;
  return (
    <li>
      {session && openSession ? (
        <button
          type="button"
          className="activity-pill-row w-full rounded-md hover:bg-surface"
          onClick={() => openSession(session)}
        >
          {row}
        </button>
      ) : (
        <div className="activity-pill-row">{row}</div>
      )}
    </li>
  );
}
