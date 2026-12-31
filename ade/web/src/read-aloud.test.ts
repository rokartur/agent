import { afterEach, describe, expect, test, vi } from "vitest";
import { systemVoiceAct, systemVoiceSpeak, type SystemVoiceTold } from "./media-ipc";
import { macSpeechEngine, systemSpeechEngine, voiceOf, type SpeechEvents } from "./read-aloud";

vi.mock("./media-ipc", async (original) => ({
  ...(await original<object>()),
  systemVoiceAct: vi.fn(),
  systemVoiceSpeak: vi.fn(),
}));

const events = (log: string[]): SpeechEvents => ({
  start: () => void log.push("start"),
  boundary: (index, length) => void log.push(`word ${index} ${length}`),
  end: () => void log.push("end"),
  error: (reason) => void log.push(`error ${reason}`),
});

test("a voice of macOS tells of its words, and one that is gone reads nothing", async () => {
  const speak = vi.mocked(systemVoiceSpeak);
  let tell = (_told: SystemVoiceTold) => {};
  speak.mockImplementation(async (_text, _voice, _rate, told) => {
    tell = told;
    return true;
  });
  const log: string[] = [];
  const engine = macSpeechEngine();
  engine.speak("one two", 1.25, events(log));
  expect(speak.mock.lastCall!.slice(0, 3)).toEqual(["one two", undefined, 1.25]);
  tell("started");
  tell({ word: [4, 3] });
  tell("ended");
  expect(log).toEqual(["start", "word 4 3", "end"]);
  engine.cancel();
  expect(systemVoiceAct).toHaveBeenLastCalledWith("stop");

  speak.mockResolvedValue(false);
  const gone: string[] = [];
  engine.speak("one", 1, events(gone));
  await vi.waitFor(() => expect(gone).toEqual(["error voice-unavailable"]));
});

test("a voice kept by its name is the one of that name", () => {
  const zosia = { id: "com.apple.voice.compact.pl-PL.Zosia", name: "Zosia", language: "pl-PL" };
  expect(voiceOf([zosia], "Zosia")).toBe(zosia);
  expect(voiceOf([zosia], zosia.id)).toBe(zosia);
  expect(voiceOf([zosia], undefined)).toBeUndefined();
});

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
