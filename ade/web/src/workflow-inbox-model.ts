// The Workflows page's queue, after T3 Code's workflowInbox.logic.ts (MIT): what waits on the user or every run, narrowed
// by words and kind, and where the selection goes once a question is answered.
import type { Question, Run } from "./automations-ipc";
import { ended, needsYou, openQuestion, workflowStatus, type Tone } from "./automations-model";

export type InboxRow = {
  run: Run;
  /** What can be decided here now. */
  question: Question | null;
  /** The choice given on this page, by the question it answers. */
  answered: string | null;
};
export type InboxFilter = { text: string; kind: string | null; oldest: boolean };
/** Answers given on this page, by question. */
export type Answers = ReadonlyMap<string, { run: Run; choice: string }>;

const answerOf = (run: Run, answers: Answers) => (run.question && answers.get(run.question.id)?.choice) || null;

function rowOf(run: Run, answers: Answers): InboxRow {
  const answered = answerOf(run, answers);
  return { run, question: answered ? null : openQuestion(run), answered };
}

/** An answered run keeps its place, so the rows around it do not move. */
export function queueRows(runs: Run[], answers: Answers): InboxRow[] {
  const waiting = needsYou(runs).filter((run) => !answerOf(run, answers));
  const ids = new Set(waiting.map((run) => run.id));
  const kept = [...answers.values()].map(({ run }) => run).filter((run) => !ids.has(run.id));
  return [...waiting, ...new Map(kept.map((run) => [run.id, run])).values()].map((run) => rowOf(run, answers));
}

export const runRows = (runs: Run[], answers: Answers) => runs.map((run) => rowOf(run, answers));

/** What a row waits for: the question's kind, or why the run stands. */
export const kindOf = ({ run }: InboxRow) =>
  run.question ? run.question.kind_label || run.question.kind || "Question" : workflowStatus(run).label;

const askedAt = ({ run }: InboxRow) => run.question?.asked_at ?? run.created_at;

export function filterRows(rows: readonly InboxRow[], { text, kind, oldest }: InboxFilter): InboxRow[] {
  return matching(rows, text)
    .filter((row) => kind === null || kindOf(row) === kind)
    .toSorted((a, b) => (oldest ? 1 : -1) * (askedAt(a) - askedAt(b)));
}

export function matching(rows: readonly InboxRow[], text: string): InboxRow[] {
  const words = text.toLowerCase().split(/\s+/).filter(Boolean);
  return rows.filter(({ run }) => {
    const said = [run.title, run.workflow, run.question?.title].join(" ").toLowerCase();
    return words.every((word) => said.includes(word));
  });
}

/** The next row that waits after `from`, else the nearest one before it. */
export function nextWaiting(rows: readonly InboxRow[], from: string): string | null {
  const at = rows.findIndex((row) => row.run.id === from);
  const waits = (row: InboxRow) => row.answered === null && row.run.id !== from;
  return (rows.slice(at + 1).find(waits) ?? rows.slice(0, Math.max(at, 0)).findLast(waits))?.run.id ?? null;
}

/** What a run does and since when: the step it is on while it works, else its state. */
export function phaseOf(run: Run): { text: string; tone: Tone; since: number } {
  const { label, tone } = workflowStatus(run);
  const step = run.status === "running" && typeof run.checkpoint?.name === "string" ? run.checkpoint.name : null;
  return {
    text: step?.replaceAll(/[-_]/g, " ") ?? label,
    tone,
    since: (ended(run) ? run.ended_at : run.started_at) ?? run.created_at,
  };
}

export const TRACK_SLOTS = 8;

/** How many dots of a run's track are filled. A run that goes on keeps one for the step it is on. */
export function trackFilled(run: Run): number {
  const done = Object.keys(run.checkpoint?.history ?? {}).length;
  return Math.min(done, ended(run) ? TRACK_SLOTS : TRACK_SLOTS - 1);
}
