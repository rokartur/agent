import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { closeSession, finishBench, launchInfo, sendPrompt, startSession, subscribe, type Update } from "./ipc";

const SESSIONS = 8;

export type Tally = { messages: number; updates: number; chunks: Record<number, number> };

export function countUpdates(tally: Tally, updates: Update[]): Tally {
  const chunks = { ...tally.chunks };
  for (const { session, event } of updates) {
    if (event.type === "agent_text") chunks[session] = (chunks[session] ?? 0) + 1;
  }
  return { messages: tally.messages + 1, updates: tally.updates + updates.length, chunks };
}

/** Streams one prompt in each of 8 fake agent sessions at once; `--bench-streams` prints the report and quits. */
export function Streams() {
  const [tally, setTally] = useState<Tally>({ messages: 0, updates: 0, chunks: {} });
  const run = useQuery({ queryKey: ["streams"], queryFn: () => runStreams(setTally), staleTime: Infinity });
  return (
    <main className="flex flex-col gap-2 p-4 font-mono text-sm">
      <p>
        {tally.updates} updates in {tally.messages} messages
      </p>
      <ul>
        {Object.entries(tally.chunks).map(([session, chunks]) => (
          <li key={session}>
            session {session}: {chunks} chunks
          </li>
        ))}
      </ul>
      <p>{run.isSuccess ? `done in ${run.data.ms} ms` : run.isError ? String(run.error) : "streaming"}</p>
    </main>
  );
}

async function runStreams(onTally: (tally: Tally) => void) {
  const info = await launchInfo();
  try {
    const report = await streamSessions(info.fake_agent, onTally);
    if (info.bench === "streams") await finishBench(report);
    return report;
  } catch (error) {
    // A bench that fails reports why instead of waiting for its timeout.
    if (info.bench === "streams") await finishBench({ error: String(error) });
    throw error;
  }
}

async function streamSessions(fakeAgent: string[], onTally: (tally: Tally) => void) {
  let tally: Tally = { messages: 0, updates: 0, chunks: {} };
  let lastMessage = performance.now();
  await subscribe((updates) => {
    tally = countUpdates(tally, updates);
    lastMessage = performance.now();
    onTally(tally);
  });
  const started = performance.now();
  const sessions = await Promise.all(Array.from({ length: SESSIONS }, () => startSession(fakeAgent, ".")));
  const stopReasons = await Promise.all(sessions.map((session) => sendPrompt(session, "stream")));
  // The turn's answer can overtake its last events, which wait up to a frame in the coalescer.
  while (performance.now() - lastMessage < 100) await new Promise((resolve) => setTimeout(resolve, 20));
  const ms = Math.round(performance.now() - started);
  await Promise.all(sessions.map(closeSession));
  return { ...tally, chunks: sessions.map((session) => tally.chunks[session] ?? 0), stopReasons, ms };
}
