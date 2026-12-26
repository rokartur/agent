import { describe, expect, test } from "vitest";
import { transcriptWords, withoutFillers } from "./voice-filler";
import { encodeWav } from "./audio";
import type { DictationEvent } from "./media-ipc";
import {
  DICTATION_REFUSALS,
  MAX_RECORDING_MS,
  createVoiceController,
  pushLevel,
  recordingName,
  requestDictation,
  transcriptInsertion,
  unavailableReason,
  voiceError,
  type Clock,
  type DictationRequest,
  type VoiceIpc,
} from "./voice";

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

describe("a dictation from start to text (VO-01, VO-02, VO-04, VO-05)", () => {
  test("prepares, records with levels and partial words, transcribes and hands the text over once", async () => {
    const fake = fakeIpc();
    const time = fakeClock();
    const voice = createVoiceController(fake.ipc, time.clock);
    const out = sink();
    const phases: string[] = [];
    voice.subscribe(() => phases.push(voice.state().phase));
    await voice.start("transcribe", out);
    expect(voice.state()).toMatchObject({ phase: "preparing", mode: "transcribe", startedAt: null });
    fake.emit({ kind: "started", engine: "apple" });
    expect(voice.state()).toMatchObject({ phase: "recording", engine: "apple", startedAt: 1000 });
    fake.emit({ kind: "level", level: 0.4 });
    fake.emit({ kind: "level", level: 7 });
    fake.emit({ kind: "level", level: Number.NaN });
    expect(voice.state().levels.slice(-3)).toEqual([0.4, 1, 0]);
    fake.emit({ kind: "partial", text: "hello wor" });
    expect(voice.state().partial).toBe("hello wor");
    await voice.stop();
    fake.emit({ kind: "transcribing" });
    expect(voice.state().phase).toBe("transcribing");
    fake.emit({ kind: "final", text: " hello world " });
    fake.emit({ kind: "stopped" });
    expect(out.got).toEqual(["text hello world"]);
    expect(voice.state()).toMatchObject({ phase: "idle", partial: "", levels: [], startedAt: null, error: null });
    expect(fake.log).toEqual(["start transcribe", "stop"]);
    expect(new Set(phases)).toEqual(new Set(["preparing", "recording", "transcribing", "idle"]));
  });

  test("a chosen engine and language go to the command", async () => {
    const fake = fakeIpc();
    const voice = createVoiceController(fake.ipc, fakeClock().clock);
    await voice.start("transcribe", sink(), { engine: "whisper", language: "pl" });
    expect(fake.log).toEqual(["start transcribe whisper"]);
  });

  test("a second start while one runs is ignored", async () => {
    const fake = fakeIpc();
    const voice = createVoiceController(fake.ipc, fakeClock().clock);
    await voice.start("transcribe", sink());
    fake.emit({ kind: "started", engine: "fake" });
    await voice.start("audio", sink());
    expect(fake.log).toEqual(["start transcribe"]);
    expect(voice.state().mode).toBe("transcribe");
  });

  test("an engine that heard nothing ends without text", async () => {
    const fake = fakeIpc();
    const voice = createVoiceController(fake.ipc, fakeClock().clock);
    const out = sink();
    await voice.start("transcribe", out);
    fake.emit({ kind: "started", engine: "apple" });
    await voice.stop();
    fake.emit({ kind: "final", text: "   " });
    fake.emit({ kind: "stopped" });
    expect(out.got).toEqual([]);
    expect(voice.state().phase).toBe("idle");
  });
});

describe("discarding and limits (VO-03, VO-07, VO-08)", () => {
  test("cancel drops the recording and never hands text over, even if the engine still sends it", async () => {
    const fake = fakeIpc();
    const voice = createVoiceController(fake.ipc, fakeClock().clock);
    const out = sink();
    await voice.start("transcribe", out);
    fake.emit({ kind: "started", engine: "fake" });
    fake.emit({ kind: "partial", text: "secret" });
    await voice.cancel();
    expect(voice.state()).toMatchObject({ phase: "idle", partial: "" });
    fake.emit({ kind: "final", text: "secret words" });
    fake.emit({ kind: "stopped" });
    expect(out.got).toEqual([]);
    expect(fake.log).toEqual(["start transcribe", "cancel"]);
  });

  test("cancel ends the wait for a start the engine has not answered, so the next command can run", async () => {
    const start = () => new Promise<void>(() => {});
    const voice = createVoiceController({ ...fakeIpc().ipc, start }, fakeClock().clock);
    const started = voice.start("transcribe", sink());
    await voice.cancel();
    await started;
    expect(voice.active()).toBe(false);
  });

  test("cancel with nothing running does not call the engine", async () => {
    const fake = fakeIpc();
    const voice = createVoiceController(fake.ipc, fakeClock().clock);
    await voice.cancel();
    await voice.stop();
    expect(fake.log).toEqual([]);
  });

  test("a recording stops by itself after five minutes and is still transcribed", async () => {
    const fake = fakeIpc();
    const time = fakeClock();
    const voice = createVoiceController(fake.ipc, time.clock);
    const out = sink();
    await voice.start("transcribe", out);
    fake.emit({ kind: "started", engine: "whisper" });
    time.advance(MAX_RECORDING_MS - 1);
    expect(fake.log).toEqual(["start transcribe"]);
    time.advance(1);
    expect(fake.log).toEqual(["start transcribe", "stop"]);
    fake.emit({ kind: "final", text: "long talk" });
    fake.emit({ kind: "stopped" });
    expect(out.got).toEqual(["text long talk"]);
  });

  test("finish waits for the text, so Send can submit it", async () => {
    const fake = fakeIpc();
    const voice = createVoiceController(fake.ipc, fakeClock().clock);
    const out = sink();
    await voice.finish();
    await voice.start("transcribe", out);
    fake.emit({ kind: "started", engine: "fake" });
    let done = false;
    const finishing = voice.finish().then(() => (done = true));
    await Promise.resolve();
    expect(done).toBe(false);
    expect(fake.log).toEqual(["start transcribe", "stop"]);
    fake.emit({ kind: "final", text: "send this" });
    fake.emit({ kind: "stopped" });
    await finishing;
    expect(out.got).toEqual(["text send this"]);
  });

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

describe("errors (VO-06)", () => {
  test("a refused start names the reason and leaves no recording behind", async () => {
    const fake = fakeIpc();
    const voice = createVoiceController(fake.ipc, fakeClock().clock);
    fake.fail("microphone-blocked: Allow Microphone for Agent in System Settings, Privacy & Security.");
    await voice.start("transcribe", sink());
    expect(voice.state()).toMatchObject({
      phase: "error",
      error: {
        code: "microphone-blocked",
        label: "Mic blocked",
        message: "Allow Microphone for Agent in System Settings, Privacy & Security.",
      },
    });
    fake.fail(null);
    await voice.start("transcribe", sink());
    expect(voice.state()).toMatchObject({ phase: "preparing", error: null });
  });

  test("no speech heard clears itself after 2.5 s", async () => {
    const fake = fakeIpc();
    const time = fakeClock();
    const voice = createVoiceController(fake.ipc, time.clock);
    const out = sink();
    await voice.start("transcribe", out);
    fake.emit({ kind: "started", engine: "whisper" });
    await voice.stop();
    fake.emit({ kind: "error", code: "no-speech", message: "Heard nothing." });
    fake.emit({ kind: "stopped" });
    expect(voice.state()).toMatchObject({ phase: "error", error: { label: "No speech heard" } });
    time.advance(2499);
    expect(voice.state().phase).toBe("error");
    time.advance(1);
    expect(voice.state()).toMatchObject({ phase: "idle", error: null });
    expect(out.got).toEqual([]);
  });

  test("a failed transcription stays until dismissed", async () => {
    const fake = fakeIpc();
    const time = fakeClock();
    const voice = createVoiceController(fake.ipc, time.clock);
    await voice.start("transcribe", sink());
    fake.emit({ kind: "started", engine: "whisper" });
    fake.emit({ kind: "error", code: "transcription-failed", message: "whisper-server failed: busy" });
    fake.emit({ kind: "stopped" });
    time.advance(60_000);
    expect(voice.state()).toMatchObject({ phase: "error", error: { label: "Transcription failed" } });
    voice.dismiss();
    expect(voice.state()).toMatchObject({ phase: "idle", error: null });
  });

  test("error text of any shape becomes a code, a label and a sentence", () => {
    expect(voiceError("microphone-missing: No microphone input device is available.")).toEqual({
      code: "microphone-missing",
      label: "No mic found",
      message: "No microphone input device is available.",
    });
    expect(voiceError(new Error("unavailable: Download the model."))).toMatchObject({ code: "unavailable" });
    expect(voiceError("something odd: with a colon")).toEqual({
      code: "start-failed",
      label: "Could not start",
      message: "something odd: with a colon",
    });
    expect(voiceError({ code: "no-speech", message: "" })).toEqual({
      code: "no-speech",
      label: "No speech heard",
      message: "No speech heard",
    });
  });
});

describe("raw audio (VO-09)", () => {
  test("a finished recording arrives as a WAV file", async () => {
    const fake = fakeIpc();
    const voice = createVoiceController(fake.ipc, fakeClock().clock);
    const out = sink();
    await voice.start("audio", out);
    fake.emit({ kind: "started", engine: "recorder" });
    await voice.stop();
    fake.emit({ kind: "audio", name: "voice-20261220-141500.wav", seconds: 0.1 });
    fake.emit({ kind: "stopped" });
    await voice.finish();
    expect(out.got).toEqual(["audio voice-20261220-141500.wav audio/wav 3244"]);
    expect(voice.state().phase).toBe("idle");
  });

  test("the file name carries the local time", () => {
    expect(recordingName(new Date(2026, 11, 20, 14, 15, 0))).toBe("voice-20261220-141500.wav");
    expect(recordingName(new Date(2026, 0, 2, 3, 4, 5))).toBe("voice-20260102-030405.wav");
  });
});

describe("placing the transcript in the draft (VO-02)", () => {
  const insert = (draft: string, transcript: string, start = draft.length, end = start) =>
    draft.slice(0, start) + transcriptInsertion(draft, start, end, transcript) + draft.slice(end);

  test("an empty draft takes the words as they are", () => {
    expect(insert("", "  hello world ")).toBe("hello world");
  });

  test("a space separates the words from the text before and after", () => {
    expect(insert("Fix the bug", "in the parser")).toBe("Fix the bug in the parser");
    expect(insert("Fix the bug ", "in the parser")).toBe("Fix the bug in the parser");
    expect(insert("Fix  parser", "the", 4)).toBe("Fix the parser");
    expect(insert("Fixparser", "the", 3)).toBe("Fix the parser");
    expect(insert("line one\n", "line two")).toBe("line one\nline two");
  });

  test("punctuation keeps its place", () => {
    expect(insert("Done", ", then test")).toBe("Done, then test");
    expect(insert("(", "note", 1)).toBe("(note");
    expect(insert("say .", "this", 4)).toBe("say this.");
  });

  test("a selection is replaced", () => {
    expect(insert("Fix the old parser", "new", 8, 11)).toBe("Fix the new parser");
  });

  test("nothing heard inserts nothing", () => {
    expect(transcriptInsertion("abc", 3, 3, "   ")).toBe("");
  });
});

describe("a start asked for by a command: the composer's /voice (CMD-20, VO-06)", () => {
  const BLOCKED = "Allow Microphone for Agent in System Settings, Privacy & Security.";

  /** A composer that asks: the real controller over the fake commands, the draft as its sink, and what was asked. */
  function asking(change: Partial<DictationRequest> = {}) {
    const fake = fakeIpc();
    const voice = createVoiceController(fake.ipc, fakeClock().clock);
    const draft = sink();
    const asked: string[] = [];
    let owner = "";
    const request: DictationRequest = {
      voice,
      disabled: false,
      mine: () => owner === "this composer",
      available: async () => {
        asked.push("available");
        return true;
      },
      why: async () => {
        asked.push("why");
        return null;
      },
      begin: () => {
        owner = "this composer";
        return voice.start("transcribe", draft);
      },
      ...change,
    };
    /** Another composer of the window starts its own recording. */
    const elsewhere = () => {
      owner = "another composer";
      return voice.start("transcribe", sink());
    };
    return { fake, voice, draft, asked, request, elsewhere };
  }

  test("it starts as the button does, and the words reach the draft only when the recording ends", async () => {
    const { fake, voice, draft, asked, request } = asking();
    expect(await requestDictation(request)).toEqual({ started: true });
    expect(asked).toEqual(["available"]);
    expect(fake.log).toEqual(["start transcribe"]);
    expect(voice.state().phase).toBe("preparing");
    expect(draft.got).toEqual([]);
    fake.emit({ kind: "started", engine: "fake" });
    await voice.stop();
    fake.emit({ kind: "transcribing" });
    fake.emit({ kind: "final", text: "fix the parser" });
    fake.emit({ kind: "stopped" });
    expect(draft.got).toEqual(["text fix the parser"]);
  });

  test("with no engine it is refused with the engine's reason, and nothing is started", async () => {
    const reason = "No model at /home/.agents/models/ggml-base.bin. Download one in Settings, Voice.";
    const named = asking({ available: async () => false, why: async () => `  ${reason}  ` });
    expect(await requestDictation(named.request)).toEqual({ started: false, reason: "unavailable", message: reason });
    expect(named.fake.log).toEqual([]);
    expect(named.draft.got).toEqual([]);
    expect(named.voice.state().phase).toBe("idle");
    // No reason to give, or none to be had: the plain sentence.
    for (const why of [async () => null, async () => "", () => Promise.reject(new Error("no such command"))]) {
      const plain = asking({ available: async () => false, why });
      expect(await requestDictation(plain.request)).toEqual({
        started: false,
        reason: "unavailable",
        message: DICTATION_REFUSALS.unavailable,
      });
    }
    // A build without the speech commands answers the question with an error.
    const broken = asking({ available: () => Promise.reject(new Error("no such command")) });
    expect(await requestDictation(broken.request)).toMatchObject({ started: false, reason: "unavailable" });
    expect(broken.fake.log).toEqual([]);
  });

  test("a composer that takes no input is refused before anything is asked", async () => {
    const { fake, asked, request } = asking({ disabled: true });
    expect(await requestDictation(request)).toEqual({
      started: false,
      reason: "disabled",
      message: DICTATION_REFUSALS.disabled,
    });
    expect(asked).toEqual([]);
    expect(fake.log).toEqual([]);
  });

  test("another thread's recording is not ended for it", async () => {
    const { fake, voice, asked, request, elsewhere } = asking();
    await elsewhere();
    fake.emit({ kind: "started", engine: "fake" });
    expect(await requestDictation(request)).toEqual({
      started: false,
      reason: "busy",
      message: DICTATION_REFUSALS.busy,
    });
    expect(asked).toEqual([]);
    expect(fake.log).toEqual(["start transcribe"]);
    expect(voice.state().phase).toBe("recording");
  });

  test("another thread that starts while the engines are asked wins", async () => {
    const racing = asking();
    const request: DictationRequest = {
      ...racing.request,
      available: async () => {
        await racing.elsewhere();
        return true;
      },
    };
    expect(await requestDictation(request)).toMatchObject({ started: false, reason: "busy" });
    expect(racing.fake.log).toEqual(["start transcribe"]);
  });

  test("its own recording goes on: asking again starts no second one", async () => {
    const { fake, request } = asking();
    expect(await requestDictation(request)).toEqual({ started: true });
    fake.emit({ kind: "started", engine: "fake" });
    expect(await requestDictation(request)).toEqual({ started: true });
    expect(fake.log).toEqual(["start transcribe"]);
  });

  test("a refused microphone is a failure with its code and sentence, and the draft gets nothing", async () => {
    const { fake, voice, draft, request } = asking();
    fake.fail(`microphone-blocked: ${BLOCKED}`);
    expect(await requestDictation(request)).toEqual({
      started: false,
      reason: "failed",
      code: "microphone-blocked",
      message: BLOCKED,
    });
    expect(voice.state()).toMatchObject({ phase: "error", error: { label: "Mic blocked" } });
    expect(voice.active()).toBe(false);
    expect(draft.got).toEqual([]);
    // The next try clears what the last one showed.
    fake.fail(null);
    expect(await requestDictation(request)).toEqual({ started: true });
    expect(voice.state()).toMatchObject({ phase: "preparing", error: null });
  });

  test("an engine that cannot run is unavailable, with what to install", async () => {
    const { fake, draft, request } = asking();
    fake.fail("unavailable: Transcription needs whisper-server. Install it: brew install whisper-cpp");
    expect(await requestDictation(request)).toEqual({
      started: false,
      reason: "unavailable",
      code: "unavailable",
      message: "Transcription needs whisper-server. Install it: brew install whisper-cpp",
    });
    expect(draft.got).toEqual([]);
  });

  test("a start that throws is a failure, never a rejection", async () => {
    const { request } = asking({ begin: () => Promise.reject(new Error("start-failed: The window is closing.")) });
    expect(await requestDictation(request)).toEqual({
      started: false,
      reason: "failed",
      code: "start-failed",
      message: "The window is closing.",
    });
  });

  test("the reason is the chosen engine's, else the one a start without a choice would name", () => {
    const engines = [
      { id: "apple", reason: "Allow Speech Recognition for Agent in System Settings." },
      { id: "whisper", reason: "Recording needs ffmpeg. Install it: brew install ffmpeg" },
    ];
    expect(unavailableReason(engines, "auto")).toBe("Recording needs ffmpeg. Install it: brew install ffmpeg");
    expect(unavailableReason(engines, "apple")).toBe("Allow Speech Recognition for Agent in System Settings.");
    expect(unavailableReason(engines, "cloud")).toBe("Recording needs ffmpeg. Install it: brew install ffmpeg");
    const away = [...engines, { id: "openai", kind: "cloud" as const, reason: "Add your OpenAI API key." }];
    expect(unavailableReason(away, "auto")).toBe("Recording needs ffmpeg. Install it: brew install ffmpeg");
    expect(unavailableReason(away, "openai")).toBe("Add your OpenAI API key.");
    const half = [
      { id: "apple", reason: "Allow Speech Recognition." },
      { id: "whisper", reason: null },
    ];
    expect(unavailableReason(half, "auto")).toBe("Allow Speech Recognition.");
    expect(unavailableReason([{ id: "fake", reason: null }], "auto")).toBeNull();
    expect(unavailableReason([], "whisper")).toBeNull();
  });
});

test("the level history keeps the last bars and clamps what it gets (VO-05)", () => {
  let levels: number[] = [];
  for (let ix = 0; ix < 30; ix++) levels = pushLevel(levels, ix / 10, 24);
  expect(levels).toHaveLength(24);
  expect(levels[0]).toBe(0.6);
  expect(levels.at(-1)).toBe(1);
  expect(pushLevel([], -2)).toEqual([0]);
  expect(pushLevel([], Number.POSITIVE_INFINITY)).toEqual([1]);
});

describe("VOX-07: voice cleanup", () => {
  test("Apple never strips hesitation words and only uses vocabulary in cleanup", () => {
    const spell = (s: string) => s.replace("type script", "TypeScript");
    const words = (engine: string, clean: boolean) =>
      transcriptWords("Uh, type script", engine, "en", true, "", clean, spell);
    expect(words("apple", false)).toBe("Uh, type script");
    expect(words("apple", true)).toBe("Uh, TypeScript");
    expect(words("whisper", false)).toBe("TypeScript");
    expect(words("environment:studio", false)).toBe("TypeScript");
    expect(words("openrouter", false)).toBe("TypeScript");
    expect(words("other", true)).toBe("Uh, type script");
  });
  test("removes standalone hesitations but keeps the correction cue and meaningful syllables", () => {
    expect(withoutFillers("Uh, um, set the number, ah, to 4.", "en-US", "ah")).toBe("set the number, ah, to 4.");
    expect(withoutFillers("Euh, hummus et hummus.", "fr", "")).toBe("hummus et hummus.");
    expect(withoutFillers("ähm, 42 äh 24", "de", "äh")).toBe("42 äh 24");
    expect(withoutFillers("um oito", "pt", "")).toBe("um oito");
    expect(withoutFillers("хм, дом", "ru", "")).toBe("дом");
  });
  for (const action of ["done", "skip", "cancel", "fail"]) {
    test(action + " during cleanup never delivers two transcripts", async () => {
      const fake = fakeIpc();
      const voice = createVoiceController(fake.ipc, fakeClock().clock);
      const out = sink();
      let finish!: (value: string) => void;
      let fail!: () => void;
      const wait = new Promise<string>((resolve, reject) => {
        finish = resolve;
        fail = reject;
      });
      await voice.start("transcribe", { ...out, prepare: (text) => ({ text, clean: () => wait }) });
      fake.emit({ kind: "started", engine: "fake" });
      const finished = voice.finish();
      fake.emit({ kind: "final", text: "draft" });
      fake.emit({ kind: "stopped" });
      expect(voice.state().phase).toBe("transcribing");
      expect(out.got).toEqual([]);
      if (action === "skip") voice.state().skipCleanup?.();
      if (action === "cancel") await voice.cancel();
      if (action === "fail") fail();
      if (action === "done") finish("corrected");
      await finished;
      finish("late result");
      await Promise.resolve();
      expect(out.got).toEqual(action === "cancel" ? [] : [action === "done" ? "text corrected" : "text draft"]);
      expect(voice.active()).toBe(false);
    });
  }
});
