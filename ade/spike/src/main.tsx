import { Channel, invoke } from "@tauri-apps/api/core";
import { memo, useEffect, useLayoutEffect, useState } from "react";
import { createRoot } from "react-dom/client";

const SESSIONS = 8;
const CHUNKS = 2000;
const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

type Session = { done: string[]; draft: string };

// A finished paragraph never renders again: the block-level streaming of mechanic 3.
const Paragraph = memo(function Paragraph({ text }: { text: string }) {
  return <p>{text}</p>;
});

// Each flush's time from setState to the DOM committed: React's render and commit, without layout and paint.
const commits: number[] = [];
let flushedAt = 0;

function percentile(values: number[], p: number) {
  const sorted = [...values].sort((a, b) => a - b);
  return sorted[Math.min(sorted.length - 1, Math.floor((sorted.length * p) / 100))] ?? 0;
}

function App() {
  const [sessions, setSessions] = useState<Session[]>(() => Array.from({ length: SESSIONS }, () => ({ done: [], draft: "" })));

  useLayoutEffect(() => {
    if (flushedAt) commits.push(performance.now() - flushedAt);
    flushedAt = 0;
  }, [sessions]);

  useEffect(() => {
    requestAnimationFrame(() => requestAnimationFrame(() => invoke("mark", { name: "first_paint" })));
    void run(setSessions);
  }, []);

  return (
    <div className="grid">
      {sessions.map((session, ix) => (
        <div className="session" key={ix}>
          {session.done.map((text, n) => (
            <Paragraph key={n} text={text} />
          ))}
          <p>{session.draft}</p>
        </div>
      ))}
    </div>
  );
}

async function run(setSessions: (update: (sessions: Session[]) => Session[]) => void) {
  await sleep(10_000);
  await invoke("mark", { name: "idle_start" });
  await sleep(10_000);
  await invoke("mark", { name: "idle_end" });

  const pending: [number, string][] = [];
  let received = 0;
  let scheduled = false;
  const frames: number[] = [];
  let last = performance.now();
  let streaming = true;
  const tick = (now: number) => {
    frames.push(now - last);
    last = now;
    if (streaming) requestAnimationFrame(tick);
  };
  const flush = () => {
    scheduled = false;
    flushedAt = performance.now();
    const batch = pending.splice(0);
    setSessions((sessions) => {
      const next = sessions.map((session) => ({ done: session.done, draft: session.draft }));
      for (const [ix, chunk] of batch) {
        const session = next[ix];
        session.draft += chunk;
        if (session.draft.endsWith("\n\n")) {
          session.done = [...session.done, session.draft.trim()];
          session.draft = "";
        }
      }
      return next;
    });
  };
  const done = new Promise<void>((resolve) => {
    const channel = new Channel<[number, string][]>();
    channel.onmessage = (batch) => {
      pending.push(...batch);
      received += batch.length;
      if (!scheduled) {
        scheduled = true;
        requestAnimationFrame(flush);
      }
      if (received === SESSIONS * CHUNKS) resolve();
    };
    commits.length = 0;
    void invoke("mark", { name: "stream_start" });
    requestAnimationFrame(tick);
    void invoke("stream", { channel });
  });
  await done;
  await sleep(500);
  streaming = false;
  await invoke("mark", { name: "stream_end" });
  const stream = frames.slice(1);
  await invoke("report", {
    json: JSON.stringify({
      user_agent: navigator.userAgent,
      frame_interval_p50: percentile(stream, 50),
      frame_interval_p95: percentile(stream, 95),
      frame_interval_p99: percentile(stream, 99),
      frames_over_17ms: stream.filter((ms) => ms > 17).length,
      frames: stream.length,
      commit_p50: percentile(commits, 50),
      commit_p95: percentile(commits, 95),
      commits: commits.length,
    }),
  });
  await sleep(12_000);
  await invoke("mark", { name: "idle2_start" });
  await sleep(10_000);
  await invoke("mark", { name: "idle2_end" });
  await invoke("quit");
}

createRoot(document.getElementById("root")!).render(<App />);
