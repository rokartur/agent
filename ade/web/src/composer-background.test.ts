import { expect, test, vi } from "vitest";
import { backgroundRows } from "./composer-background";
import type { SessionReply_Deserialize } from "./bindings";

const action = vi.hoisted(() => vi.fn<() => Promise<SessionReply_Deserialize>>());
vi.mock("./ipc", () => ({ sessionAction: action }));

const shell = { kind: "shell", id: "bt-1", summary: "running" };
const agent = { kind: "agent", id: "sa-1", summary: "working" };
const workflow = {
  id: "wf-1",
  name: "Inspect",
  status: "running",
  summary: "Sorting",
  description: "",
  logs: [],
  phases: [],
};
const choice = (command: string) => ({ label: command, command });

test("Down ignores empty replies, finished tasks and names containing running status words", async () => {
  for (const tasks of [[], [shell, agent]]) {
    action
      .mockResolvedValueOnce({ tasks, choices: [choice("/tasks show shell bt-1")] })
      .mockResolvedValueOnce({ workflows: [{ ...workflow, status: "stopped" }], choices: [] });
    expect(await backgroundRows("here")).toEqual([]);
  }
});

test("the selection follows footer order, puts active shells first and excludes workflow agents", async () => {
  const runningShell = { ...shell, id: "bt-2" };
  const session = { kind: "session", id: "123", summary: "idle" };
  const job = { kind: "job", id: "cr-1", summary: "midnight" };
  const phase = {
    title: "Sorting",
    summary: "",
    steps: [{ agent: agent.id, label: "step", summary: "", status: "running" }],
  };
  const stop = "/workflows stop wf-1";
  action
    .mockResolvedValueOnce({
      tasks: [job, agent, shell, runningShell, session],
      choices: [choice("/tasks stop shell bt-2"), choice("/tasks stop agent sa-1")],
    })
    .mockResolvedValueOnce({
      workflows: [
        { ...workflow, phases: [phase] },
        { ...workflow, id: "wf-2", status: "paused" },
      ],
      choices: [choice(stop)],
    });
  const rows = await backgroundRows("here");
  expect(rows.map((row) => row.target().scope)).toEqual(["shell", "session", "job", undefined, undefined]);
  expect(rows[0].target().reply.tasks?.filter((task) => task.kind === "shell")).toEqual([runningShell, shell]);
  expect(rows[3].stop).toBe(stop);
  expect(rows[4].stop).toBeUndefined();
  expect(rows[4].target().reply.workflows?.[0].id).toBe("wf-2");
});

test("an older host without workflows can still open agents", async () => {
  action
    .mockResolvedValueOnce({ tasks: [agent], choices: [choice("/tasks stop agent sa-1")] })
    .mockRejectedValueOnce(new Error("Unknown command"));
  expect((await backgroundRows("here")).map((row) => row.target().scope)).toEqual(["agent"]);
});
