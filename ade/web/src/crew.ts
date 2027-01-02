// What a coordinator's records say of its crew: its tasks, and the question that holds them back.
import { msg } from "./internationalization";
import type { Event, Status } from "./ipc";

export type CrewTask = {
  name: string;
  after: string[];
  /** The crew session it was given to. */
  session?: string;
  reported: boolean;
};

/** A question to the user; `number` tells it from the ones before. */
export type CrewGate = { number: number; question: string; options: string[] };

export type Crew = { tasks: CrewTask[]; gate: CrewGate | null; asked: number };

export const NO_CREW: Crew = { tasks: [], gate: null, asked: 0 };

export function crewAfter(crew: Crew, event: Event): Crew {
  switch (event.type) {
    case "task":
      return { ...crew, tasks: [...crew.tasks, { name: event.name, after: event.after ?? [], reported: false }] };
    case "dispatched":
      return withTask(
        crew,
        (task) => task.name === event.task,
        (task) => ({ ...task, session: event.session }),
      );
    case "report":
      return withTask(
        crew,
        (task) => task.session === event.session,
        (task) => ({ ...task, reported: true }),
      );
    case "gate": {
      const asked = crew.asked + 1;
      return { ...crew, asked, gate: { number: asked, question: event.question, options: event.options ?? [] } };
    }
    case "decided":
      return { ...crew, gate: null };
    default:
      return crew;
  }
}

function withTask(crew: Crew, which: (task: CrewTask) => boolean, change: (task: CrewTask) => CrewTask): Crew {
  const at = crew.tasks.findIndex(which);
  return at < 0 ? crew : { ...crew, tasks: crew.tasks.map((task, ix) => (ix === at ? change(task) : task)) };
}

/** A question is open or a task has not reported yet. */
export const crewGoesOn = (crew: Crew) => crew.gate !== null || crew.tasks.some((task) => !task.reported);

/** The tasks `task` still waits on. */
export const waitsOn = (crew: Crew, task: CrewTask) =>
  task.after.filter((name) => !crew.tasks.some((other) => other.name === name && other.reported));

/** Where a task stands; null while it has no session. */
export function standingOf(task: CrewTask, sessions: ReadonlyMap<string, Status>): Status | null {
  if (task.session === undefined) return null;
  if (task.reported) return "done";
  const status = sessions.get(task.session);
  // It ended without a report: it was stopped, or is no longer listed.
  return !status || status === "done" || status === "asleep" ? "idle" : status;
}

const COUNTS: [message: string, standings: (Status | null)[]][] = [
  [msg("{count} waiting for you"), ["needs_you"]],
  [msg("{count} failed"), ["failed"]],
  [msg("{count} working"), ["working", "starting", "waiting"]],
  [msg("{count} idle"), ["idle", "asleep"]],
  [msg("{count} queued"), [null]],
  [msg("{count} done"), ["done"]],
];

/** How many tasks stand where, what needs the user first; nothing of what no task is. */
export function crewCounts(standings: readonly (Status | null)[]): [message: string, count: number][] {
  return COUNTS.map(([message, of]): [string, number] => [
    message,
    standings.filter((standing) => of.includes(standing)).length,
  ]).filter(([, count]) => count > 0);
}
