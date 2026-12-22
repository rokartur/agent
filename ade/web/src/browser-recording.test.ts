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
