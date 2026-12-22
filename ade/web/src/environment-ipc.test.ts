import { invoke } from "@tauri-apps/api/core";
import { beforeEach, expect, test, vi } from "vitest";
import { environmentLaunch, LOCAL } from "./environment-ipc";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
const ipc = vi.mocked(invoke);
beforeEach(() => {
  ipc.mockReset();
});

test("starting here never waits for a remote probe", async () => {
  ipc.mockResolvedValueOnce(["agent", "serve"]);
  await expect(environmentLaunch(LOCAL)).resolves.toEqual(["agent", "serve"]);
  expect(ipc).toHaveBeenCalledExactlyOnceWith("environment_launch", { id: "local" });
});

test("a saved host can go offline between the picker and a named launch", async () => {
  const mini = { name: "mini", label: "Build box", online: true };
  const command = ["agent", "serve", "--on", "mini"];
  ipc
    .mockResolvedValueOnce({ hosts: [mini] })
    .mockResolvedValueOnce(command)
    .mockResolvedValueOnce({ hosts: [{ ...mini, online: false }] });
  await expect(environmentLaunch("mini")).resolves.toEqual(command);
  await expect(environmentLaunch("mini")).rejects.toThrow("Build box is offline");
  expect(ipc.mock.calls).toEqual([
    ["environments_refresh"],
    ["environment_launch", { id: "mini" }],
    ["environments_refresh"],
  ]);
});

test("neither a missing computer nor a failed probe can start a session", async () => {
  ipc.mockResolvedValueOnce({ hosts: [] }).mockRejectedValueOnce(new Error("Cannot refresh"));
  await expect(environmentLaunch("other")).rejects.toThrow("not one of your environments");
  await expect(environmentLaunch("other")).rejects.toThrow("Cannot refresh");
  expect(ipc.mock.calls).toEqual([["environments_refresh"], ["environments_refresh"]]);
});
