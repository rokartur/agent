import { expect, test, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { recordTab, saveVideo, shortcutLabel, videoSize } from "./browser-recording";
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
test("WEB-10: no frame never writes an empty or header-only recording", async () => {
  expect(await saveVideo([], 0)).toBeNull();
  expect(await saveVideo([new Blob(["header"])], 0)).toBeNull();
  await expect(saveVideo([], 1)).rejects.toThrow("no video data");
  expect(invoke).not.toHaveBeenCalled();
});
test("WEB-10: video dimensions are even, bounded and never upscale a normal viewport", () => {
  expect(videoSize(3840, 2160)).toEqual([1920, 1080]);
  expect(videoSize(999, 701)).toEqual([998, 700]);
  expect(videoSize(1080, 2160)).toEqual([540, 1080]);
});
test("WEB-10: shortcuts label browser commands without text input", () => {
  expect(shortcutLabel("find", true)).toBe("⌘F");
  expect(shortcutLabel("hardReload", false)).toBe("Ctrl+Shift+R");
});

test("WEB-10: stop during the first capture ignores its late result and never starts the encoder", async () => {
  const captureStream = vi.fn();
  const progress = vi.fn();
  const pending = Promise.withResolvers<unknown>();
  vi.mocked(invoke).mockReturnValueOnce(pending.promise);
  vi.stubGlobal("document", { createElement: () => ({ getContext: () => ({}), captureStream }) });
  vi.stubGlobal("MediaRecorder", { isTypeSupported: () => true });
  try {
    const recording = recordTab("tab", { fps: 30, cursor: false, clicks: false, shortcuts: false }, progress);
    recording.stop();
    recording.stop();
    expect(await recording.saved).toBeNull();
    pending.resolve({ data: "", name: "late.png" });
    await pending.promise;
    await Promise.resolve();
    expect(captureStream).not.toHaveBeenCalled();
    expect(progress).not.toHaveBeenCalled();
    expect(invoke).toHaveBeenCalledExactlyOnceWith("browser_capture", { id: "tab" });
  } finally {
    vi.unstubAllGlobals();
    vi.mocked(invoke).mockReset();
  }
});

test("WEB-10: a recording stopped before its first picture is encoded waits for it", async () => {
  const video = new Blob(["picture"]);
  const drawImage = vi.fn();
  const context = { canvas: {}, drawImage, fillRect: vi.fn(), save: vi.fn(), restore: vi.fn(), translate: vi.fn() };
  const canvas = {
    width: 0,
    height: 0,
    getContext: () => context,
    captureStream: () => ({ getTracks: () => [{ stop: vi.fn() }] }),
  };
  const recorder = {
    state: "inactive",
    ondataavailable: null as ((event: { data: Blob }) => void) | null,
    onstop: null as (() => void) | null,
    start: () => void (recorder.state = "recording"),
    stop: () => {
      recorder.state = "inactive";
      recorder.onstop?.();
    },
  };
  function Recorder() {
    return recorder;
  }
  Recorder.isTypeSupported = () => true;
  vi.stubGlobal("window", globalThis);
  vi.stubGlobal("document", { createElement: () => canvas });
  vi.stubGlobal("MediaRecorder", Recorder);
  vi.stubGlobal("createImageBitmap", async () => ({ width: 640, height: 480, close: vi.fn() }));
  vi.mocked(invoke).mockResolvedValue({ data: "", name: "shot.png" });
  const save = vi.fn(async () => "/saved.webm");
  try {
    const drawn = Promise.withResolvers<void>();
    const options = { fps: 30, cursor: false, clicks: false, shortcuts: false };
    const recording = recordTab("tab", options, () => drawn.resolve(), { save });
    await drawn.promise;
    drawImage.mockClear();
    recording.stop();
    expect(recorder.state).toBe("recording");
    await vi.waitFor(() => expect(drawImage).toHaveBeenCalledWith(canvas, 0, 0));
    recorder.ondataavailable?.({ data: video });
    expect(recorder.state).toBe("inactive");
    expect(await recording.saved).toBe("/saved.webm");
    expect(save).toHaveBeenCalledOnce();
  } finally {
    vi.unstubAllGlobals();
    vi.mocked(invoke).mockReset();
  }
});
