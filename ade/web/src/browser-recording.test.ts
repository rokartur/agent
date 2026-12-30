import { expect, test, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { recordTab } from "./browser-recording";
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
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
