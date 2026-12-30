import { afterEach, describe, expect, test, vi } from "vitest";
import { systemSpeechEngine, type SpeechEvents } from "./read-aloud";

describe("the window's synthesizer (RA-08)", () => {
  /** An utterance as the engine fills it in. */
  class Utterance {
    rate = 1;
    onstart: (() => void) | null = null;
    onboundary: ((event: { name: string; charIndex: number; charLength?: number }) => void) | null = null;
    onend: (() => void) | null = null;
    onerror: ((event: { error: string }) => void) | null = null;
    constructor(public text: string) {}
  }
  const events = (log: string[]): SpeechEvents => ({
    start: () => void log.push("start"),
    boundary: (index, length) => void log.push(`word ${index} ${length}`),
    end: () => void log.push("end"),
    error: (reason) => void log.push(`error ${reason}`),
  });
  /** A synthesizer that writes down what it is asked. */
  const synthesizer = (log: string[]) => ({
    speak: (item: Utterance) => void log.push(`speak ${item.text}`),
    cancel: () => void log.push("cancel"),
    pause: () => void log.push("pause"),
    resume: () => void log.push("resume"),
  });
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  test("it asks the window for its synthesizer at each call, and one that cannot pause still stops", () => {
    vi.stubGlobal("SpeechSynthesisUtterance", Utterance);
    const first: string[] = [];
    const page: { speechSynthesis: object } = { speechSynthesis: synthesizer(first) };
    vi.stubGlobal("window", page);
    const engine = systemSpeechEngine()!;
    engine.speak("one", 1, events([]));
    engine.pause();
    engine.resume();
    engine.cancel();
    // A cancel while paused would leave Chromium's queue paused: the resume after it clears that.
    expect(first).toEqual(["speak one", "pause", "resume", "cancel", "resume"]);

    const second: string[] = [];
    const { speak, cancel } = synthesizer(second);
    page.speechSynthesis = { speak, cancel };
    engine.speak("two", 1, events([]));
    engine.pause();
    engine.resume();
    engine.cancel();
    expect(second).toEqual(["speak two", "cancel"]);
    expect(first).toHaveLength(5);
  });
});
