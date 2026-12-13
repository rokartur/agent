import { useQuery } from "@tanstack/react-query";
import { memo, useState } from "react";
import { closeSession, finishBench, launchInfo, mark, sendPrompt, startSession, subscribe, type Update } from "./ipc";

const SESSIONS = 8;
const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

export type Session = { done: string[]; draft: string; chunks: number };

/** Each session's text after `updates`: a paragraph ends at a blank line and never changes again. */
export function applyUpdates(sessions: Record<number, Session>, updates: Update[]) {
  const next = { ...sessions };
  for (const { session, event } of updates) {
    if (event.type !== "agent_text") continue;
    const current = next[session] ?? { done: [], draft: "", chunks: 0 };
    const draft = current.draft + event.text;
    next[session] = draft.endsWith("\n\n")
      ? { done: [...current.done, draft.trim()], draft: "", chunks: current.chunks + 1 }
      : { done: current.done, draft, chunks: current.chunks + 1 };
  }
  return next;
}

export function percentile(values: number[], p: number) {
  const sorted = [...values].sort((a, b) => a - b);
  return sorted[Math.min(sorted.length - 1, Math.floor((sorted.length * p) / 100))] ?? 0;
}

// A finished paragraph never renders again: the block-level streaming of mechanic 3 in plans/ade.md.
const Paragraph = memo(function Paragraph({ text }: { text: string }) {
  return <p>{text}</p>;
});

/** One prompt in each of 8 fake agent sessions at once. `--bench-streams` adds the idle phase and prints the report. */
export function Streams() {
  const [sessions, setSessions] = useState<Record<number, Session>>({});
  const run = useQuery({ queryKey: ["streams"], queryFn: () => runStreams(setSessions), staleTime: Infinity });
  return (
    <main className="flex h-screen flex-col gap-2 p-2 text-xs">
      <p role="status">{run.isSuccess ? `done in ${run.data.ms} ms` : run.isError ? String(run.error) : "streaming"}</p>
      <div className="grid min-h-0 flex-1 grid-cols-4 gap-2">
        {Object.entries(sessions).map(([id, session]) => (
          <section key={id} aria-label={`session ${id}`} className="overflow-hidden">
            <h2 className="font-semibold">
              session {id}: {session.chunks} chunks
            </h2>
            {session.done.map((text, n) => (
              <Paragraph key={n} text={text} />
            ))}
            <p>{session.draft}</p>
          </section>
        ))}
      </div>
    </main>
  );
}

async function runStreams(
  setSessions: (update: (sessions: Record<number, Session>) => Record<number, Session>) => void,
) {
  const info = await launchInfo();
  const bench = info.bench === "streams";
  try {
    const report = await streamSessions(info.fake_agent, bench, setSessions);
    if (bench) await finishBench(report);
    return report;
  } catch (error) {
    // A bench that fails reports why instead of waiting for its timeout.
    if (bench) await finishBench({ error: String(error) });
    throw error;
  }
}

async function streamSessions(
  fakeAgent: string[],
  bench: boolean,
  setSessions: (update: (sessions: Record<number, Session>) => Record<number, Session>) => void,
) {
  const pending: Update[] = [];
  let messages = 0;
  let lastMessage = performance.now();
  await subscribe((updates) => {
    messages++;
    lastMessage = performance.now();
    if (pending.length === 0) {
      requestAnimationFrame(() => {
        const batch = pending.splice(0);
        setSessions((sessions) => applyUpdates(sessions, batch));
      });
    }
    pending.push(...updates);
  });
  // `bench/run.ts` slows the page's frames, when asked, on this mark.
  if (bench) {
    await mark("ready");
    await sleep(2_000);
  }
  const sessions = await Promise.all(Array.from({ length: SESSIONS }, () => startSession(fakeAgent, ".")));
  const frames = frameIntervals();
  const started = performance.now();
  await mark("stream_start");
  const stopReasons = await Promise.all(sessions.map((session) => sendPrompt(session, "stream")));
  // A turn's answer can overtake its last events, which wait up to a frame in the coalescer.
  while (performance.now() - lastMessage < 100) await sleep(20);
  const ms = Math.round(performance.now() - started);
  const intervals = frames.stop();
  await mark("stream_end");
  if (bench) {
    await sleep(12_000);
    await mark("idle_start");
    await sleep(10_000);
    await mark("idle_end");
  }
  await Promise.all(sessions.map(closeSession));
  return {
    stopReasons,
    messages,
    ms,
    frame_p50_ms: percentile(intervals, 50),
    frame_p95_ms: percentile(intervals, 95),
    frames: intervals.length,
  };
}

/** The intervals between animation frames from now until `stop`. */
export function frameIntervals() {
  const intervals: number[] = [];
  let last = 0;
  let running = true;
  const tick = (now: number) => {
    if (last) intervals.push(now - last);
    last = now;
    if (running) requestAnimationFrame(tick);
  };
  requestAnimationFrame(tick);
  return {
    stop: () => {
      running = false;
      return intervals;
    },
  };
}
