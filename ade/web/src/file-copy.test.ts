import { invoke } from "@tauri-apps/api/core";
import { afterEach, expect, test, vi } from "vitest";
import { notify } from "./add-project-toasts";
import { copyFile } from "./file-copy";
import { interpolate } from "./internationalization";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("./add-project-toasts", () => ({ notify: vi.fn() }));
afterEach(() => vi.resetAllMocks());

const said = () => vi.mocked(notify).mock.calls.map(([notice]) => notice);

test("the app is asked for the file itself, and a refusal says why", async () => {
  vi.mocked(invoke).mockResolvedValueOnce(undefined);
  await copyFile("s1", "docs/Zażółć (1).pdf", interpolate);
  expect(vi.mocked(invoke).mock.calls).toEqual([["copy_session_file", { id: "s1", path: "docs/Zażółć (1).pdf" }]]);
  vi.mocked(invoke).mockRejectedValueOnce("Only a regular file can be copied.");
  await copyFile("s1", "docs", interpolate);
  expect(said()).toMatchObject([
    { type: "success", title: "File copied" },
    { type: "error", title: "Could not copy file", description: "Only a regular file can be copied." },
  ]);
});
