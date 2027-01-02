import { QueryClient, QueryObserver } from "@tanstack/react-query";
import { expect, test, vi } from "vitest";
import { sessionAction } from "./ipc";
import { readGoal, runningTasks, tasksQuery } from "./thread-now-model";

vi.mock("./ipc", () => ({ sessionAction: vi.fn() }));
// React Query reads nothing on an interval where there is no window.
vi.hoisted(() => Object.assign(globalThis, { window: globalThis }));

test("a goal's state, objective and tokens come from the first lines of /goal", () => {
  expect(readGoal("Goal (paused): Ship 1.5\nTokens used: 1200 of 4000\nEvidence: Tokens used: 3")).toEqual({
    status: "paused",
    objective: "Ship 1.5",
    used: "1200 of 4000",
  });
  expect(readGoal("Goal (active): Ship 1.5\nTokens used: 0 of 4000")?.used).toBe("");
  expect(readGoal("No goal. Set one with /goal <objective>.")).toBeNull();
});

test("only a task that can be stopped still runs", () => {
  const tasks = [
    { kind: "shell", id: "1", summary: "bun run dev" },
    { kind: "agent", id: "2", summary: "Read the logs" },
  ];
  const choices = [{ label: "Stop bun run dev", command: "/tasks stop shell 1" }];
  expect(runningTasks({ tasks, choices } as Parameters<typeof runningTasks>[0])).toEqual([
    { ...tasks[0], stop: "/tasks stop shell 1" },
  ]);
});

test("the list of background tasks is read again after a read that failed", async () => {
  vi.useFakeTimers();
  vi.mocked(sessionAction).mockRejectedValueOnce(new Error("The thread's server is reconnecting."));
  vi.mocked(sessionAction).mockResolvedValue({ tasks: [], choices: [] } as never);
  const observer = new QueryObserver(new QueryClient(), tasksQuery("s1"));
  const stop = observer.subscribe(() => undefined);
  await vi.advanceTimersByTimeAsync(1);
  expect(observer.getCurrentResult().isError).toBe(true);
  await vi.advanceTimersByTimeAsync(5_000);
  expect(observer.getCurrentResult().data).toEqual([]);
  stop();
  vi.useRealTimers();
});
