import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { notify } from "./add-project-toasts";
import { downloadFile } from "./file-download";
import { previewSave } from "./file-preview-ipc";
import { interpolate } from "./internationalization";

vi.mock("./add-project-toasts", () => ({ notify: vi.fn() }));
vi.mock("./file-preview-ipc", () => ({ previewSave: vi.fn() }));

beforeEach(() => vi.useFakeTimers());
afterEach(() => {
  vi.useRealTimers();
  vi.resetAllMocks();
});

const after = (wait: number, end: () => string) =>
  vi.mocked(previewSave).mockReturnValue(new Promise((done) => setTimeout(done, wait)).then(end));
const said = () => vi.mocked(notify).mock.calls.map(([notice]) => notice);

test("a slow download is announced, and its end takes the same notice's place", async () => {
  after(2000, () => "/home/sam/Downloads/log (1).txt");
  const done = downloadFile("s1", "log.txt", interpolate);
  await vi.advanceTimersByTimeAsync(300);
  expect(said()).toMatchObject([{ type: "loading", title: "Downloading file…" }]);
  await vi.advanceTimersByTimeAsync(2000);
  await done;
  const [started, ended] = said();
  expect(ended).toMatchObject({ id: started!.id, type: "success", title: "Saved log (1).txt to Downloads." });
});

test("a quick download does not flash, and a failed one says why", async () => {
  after(20, () => {
    throw "No space left on device";
  });
  void downloadFile("s1", "log.txt", interpolate);
  await vi.advanceTimersByTimeAsync(5000);
  expect(said()).toMatchObject([
    { type: "error", title: "Could not download file", description: "No space left on device" },
  ]);
});
