import { describe, expect, test } from "vitest";
import { encodeWav } from "./audio";
import type { DictationEvent } from "./media-ipc";
import { createVoiceController, type Clock, type VoiceIpc } from "./voice";

function fakeIpc() {
  const log: string[] = [];
  const sessions: ((event: DictationEvent) => void)[] = [];
  let failure: string | null = null;
  const ipc: VoiceIpc = {
    start: async (options, onEvent) => {
      log.push(`start ${options.mode}${options.engine ? ` ${options.engine}` : ""}`);
      if (failure) throw failure;
      sessions.push(onEvent);
    },
    stop: async () => void log.push("stop"),
    cancel: async () => void log.push("cancel"),
    // A synthetic tone, never a recording.
    audio: async () => encodeWav(new Int16Array(1600).fill(1200), 16_000).buffer,
  };
  return {
    ipc,
    log,
    /** To the latest recording, or to the `nth` one started. */
    emit: (event: DictationEvent, nth = sessions.length - 1) => sessions[nth]?.(event),
    fail: (message: string | null) => (failure = message),
  };
}

function fakeClock() {
  let now = 1000;
  let timers: { at: number; run: () => void }[] = [];
  const clock: Clock = {
    now: () => now,
    after: (ms, run) => {
      const timer = { at: now + ms, run };
      timers.push(timer);
      return () => {
        timers = timers.filter((entry) => entry !== timer);
      };
    },
  };
  return {
    clock,
    advance: (ms: number) => {
      now += ms;
      const due = timers.filter((timer) => timer.at <= now);
      timers = timers.filter((timer) => timer.at > now);
      for (const timer of due) timer.run();
    },
  };
}

function sink() {
  const got: string[] = [];
  return {
    got,
    text: (text: string) => void got.push(`text ${text}`),
    audio: (file: File) => void got.push(`audio ${file.name} ${file.type} ${file.size}`),
  };
}

describe("discarding and limits (VO-03, VO-07, VO-08)", () => {
  test("events of an earlier recording do not touch the next one", async () => {
    const fake = fakeIpc();
    const voice = createVoiceController(fake.ipc, fakeClock().clock);
    const first = sink();
    await voice.start("transcribe", first);
    fake.emit({ kind: "started", engine: "fake" });
    await voice.cancel();
    const second = sink();
    await voice.start("transcribe", second);
    fake.emit({ kind: "started", engine: "fake" });
    fake.emit({ kind: "final", text: "old words" }, 0);
    fake.emit({ kind: "stopped" }, 0);
    expect(first.got).toEqual([]);
    expect(second.got).toEqual([]);
    expect(voice.state().phase).toBe("recording");
  });
});
