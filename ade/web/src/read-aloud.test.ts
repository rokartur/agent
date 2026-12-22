import { afterEach, describe, expect, test, vi } from "vitest";
import { claimPlayback } from "./audio";
import {
  READ_ALOUD_SPEEDS,
  createReadAloud,
  speakableText,
  speechChunks,
  systemSpeechEngine,
  wordAt,
  type SpeechEngine,
  type SpeechEvents,
} from "./read-aloud";

function fakeSpeech() {
  const log: string[] = [];
  const spoken: { text: string; rate: number; events: SpeechEvents }[] = [];
  const engine: SpeechEngine = {
    speak: (text, rate, events) => {
      spoken.push({ text, rate, events });
      log.push(`speak ${rate} ${JSON.stringify(text.length > 24 ? `${text.slice(0, 24)}…` : text)}`);
    },
    cancel: () => void log.push("cancel"),
    pause: () => void log.push("pause"),
    resume: () => void log.push("resume"),
  };
  return { engine, log, spoken, last: () => spoken.at(-1)! };
}

describe("what is read (RA-02)", () => {
  test("code blocks are skipped and Markdown marks are not spoken", () => {
    const markdown = [
      "## Plan for `main.rs`",
      "",
      "1. **Fix** the _parser_ and ~~ignore~~ the rest.",
      "- See [the docs](https://example.test/docs) and ![a diagram](d.png).",
      "> quoted line",
      "",
      "```rust",
      "fn main() {}",
      "```",
      "",
      "Keep snake_case_names and 2 * 3 as they are. <b>Done</b>",
    ].join("\n");
    expect(speakableText(markdown)).toBe(
      [
        "Plan for main.rs",
        "",
        "Fix the parser and ignore the rest.",
        "See the docs and a diagram.",
        "quoted line",
        "",
        "Keep snake_case_names and 2 * 3 as they are. Done",
      ].join("\n"),
    );
  });

  test("code is read when asked for, without its fences", () => {
    expect(speakableText("Run:\n\n```sh\ncargo test\n```\n", { skipCodeBlocks: false })).toBe("Run:\n\ncargo test");
    expect(speakableText("~~~\nplain\n~~~", { skipCodeBlocks: false })).toBe("plain");
  });

  test("a reply that is only code leaves nothing to read", () => {
    expect(speakableText("```ts\nconst a = 1;\n```")).toBe("");
    expect(speakableText("   \n\n")).toBe("");
  });

  test("tables are read cell by cell and bare links are named", () => {
    expect(speakableText("| Name | State |\n|---|:--:|\n| a | ok |")).toBe("Name, State\na, ok");
    expect(speakableText("Open https://example.test/a/b?c=1 or <https://example.test>.")).toBe("Open link or link.");
  });

  test("an unclosed fence hides the rest, as the renderer shows it as code", () => {
    expect(speakableText("Before\n```\nconst a = 1;")).toBe("Before");
  });
});

describe("fragments for the voice (RA-03)", () => {
  const rejoin = (text: string, limit: number) => {
    const chunks = speechChunks(text, limit);
    for (const chunk of chunks) {
      expect(chunk.text.length).toBeLessThanOrEqual(limit);
      expect(chunk.text.length).toBeGreaterThan(0);
      expect(text.slice(chunk.start, chunk.start + chunk.text.length)).toBe(chunk.text);
    }
    return chunks.map((chunk) => chunk.text);
  };

  test("a short text is one fragment", () => {
    expect(speechChunks("Hello there.")).toEqual([{ text: "Hello there.", start: 0 }]);
    expect(speechChunks("")).toEqual([]);
    expect(speechChunks("  \n ")).toEqual([]);
  });

  test("a long text is cut at sentence ends", () => {
    expect(rejoin("One two three. Four five six! Seven eight? Nine.", 20)).toEqual([
      "One two three.",
      "Four five six!",
      "Seven eight? Nine.",
    ]);
  });

  test("a sentence over the limit is cut at a space, a word over the limit is cut hard", () => {
    expect(rejoin("alpha beta gamma delta epsilon", 12)).toEqual(["alpha beta", "gamma delta", "epsilon"]);
    expect(rejoin("abcdefghijklmnop", 6)).toEqual(["abcdef", "ghijkl", "mnop"]);
  });

  test("the default limit is 2048 characters", () => {
    const text = `${"word ".repeat(1000).trim()}.`;
    const chunks = speechChunks(text);
    expect(chunks.length).toBe(3);
    expect(Math.max(...chunks.map((chunk) => chunk.text.length))).toBeLessThanOrEqual(2048);
  });
});

describe("the reader (RA-01, RA-04, RA-05, RA-06, RA-07)", () => {
  test("prepares, reads fragment after fragment, reports the word and ends idle", () => {
    const fake = fakeSpeech();
    const reader = createReadAloud(fake.engine, { chunk: 20 });
    const statuses: string[] = [];
    reader.subscribe(() => statuses.push(reader.state().status));
    expect(reader.read("row-1", "One two three. Four five six!")).toBe(true);
    expect(reader.state()).toMatchObject({ status: "loading", owner: "row-1", offset: 0, rate: 1 });
    fake.last().events.start();
    expect(reader.state().status).toBe("playing");
    fake.last().events.boundary(4, 3);
    expect(reader.state()).toMatchObject({ offset: 4, length: 3 });
    expect(wordAt(reader.state())).toBe("two");
    fake.last().events.end();
    expect(fake.last().text).toBe("Four five six!");
    fake.last().events.start();
    fake.last().events.boundary(5, 4);
    expect(reader.state()).toMatchObject({ offset: 20, length: 4 });
    expect(wordAt(reader.state())).toBe("five");
    fake.last().events.end();
    expect(reader.state()).toMatchObject({ status: "idle", owner: null, offset: 0 });
    expect(new Set(statuses)).toEqual(new Set(["loading", "playing", "idle"]));
  });

  test("pause and resume keep the place", () => {
    const fake = fakeSpeech();
    const reader = createReadAloud(fake.engine);
    reader.read("a", "Hello there.");
    fake.last().events.start();
    reader.toggle();
    expect(reader.state().status).toBe("paused");
    reader.toggle();
    expect(reader.state().status).toBe("playing");
    expect(fake.log).toEqual(['speak 1 "Hello there."', "pause", "resume"]);
  });

  test("a new speed restarts the fragment at the last word, and the cut-off voice is not an end", () => {
    const fake = fakeSpeech();
    const reader = createReadAloud(fake.engine);
    reader.read("a", "Hello there my friend.");
    const first = fake.last();
    first.events.start();
    first.events.boundary(6, 5);
    reader.setRate(1.5);
    expect(fake.log.slice(-2)).toEqual(["cancel", 'speak 1.5 "there my friend."']);
    first.events.error("interrupted");
    first.events.end();
    expect(reader.state()).toMatchObject({ status: "loading", rate: 1.5, offset: 6 });
    fake.last().events.start();
    fake.last().events.boundary(6, 2);
    expect(reader.state().offset).toBe(12);
    expect(wordAt(reader.state())).toBe("my");
  });

  test("a speed outside the list is refused, a speed set while idle is used next", () => {
    const fake = fakeSpeech();
    const reader = createReadAloud(fake.engine);
    reader.setRate(3);
    expect(reader.state().rate).toBe(1);
    reader.setRate(READ_ALOUD_SPEEDS[0]);
    reader.read("a", "Slow.");
    expect(fake.last().rate).toBe(0.75);
  });

  test("a second reply replaces the first, and only its owner can stop it by name", () => {
    const fake = fakeSpeech();
    const reader = createReadAloud(fake.engine);
    reader.read("a", "First reply.");
    const first = fake.last();
    first.events.start();
    reader.read("b", "Second reply.");
    expect(fake.log).toEqual(['speak 1 "First reply."', "cancel", 'speak 1 "Second reply."']);
    first.events.end();
    expect(reader.state()).toMatchObject({ status: "loading", owner: "b" });
    reader.stop("a");
    expect(reader.state().owner).toBe("b");
    reader.stop("b");
    expect(reader.state()).toMatchObject({ status: "idle", owner: null });
    fake.last().events.end();
    expect(fake.spoken).toHaveLength(2);
  });

  test("reading from a place starts with the fragment that holds it", () => {
    const fake = fakeSpeech();
    const reader = createReadAloud(fake.engine, { chunk: 20 });
    reader.read("a", "One two three. Four five six!", { from: 20 });
    expect(fake.last().text).toBe("five six!");
    expect(reader.state().offset).toBe(20);
  });

  test("an engine error is shown once and leaves nothing reading", () => {
    const fake = fakeSpeech();
    const reader = createReadAloud(fake.engine);
    reader.read("a", "Hello.");
    fake.last().events.error("synthesis-failed");
    expect(reader.state()).toMatchObject({ status: "error", owner: null, error: "Could not read aloud." });
    reader.read("a", "Again.");
    expect(reader.state()).toMatchObject({ status: "loading", error: "" });
  });

  test("a stop while a fragment is ending does not start the next one", () => {
    const fake = fakeSpeech();
    const reader = createReadAloud(fake.engine, { chunk: 20 });
    reader.read("a", "One two three. Four five six!");
    const first = fake.last();
    first.events.start();
    reader.stop();
    first.events.end();
    expect(fake.spoken).toHaveLength(1);
    expect(reader.state().status).toBe("idle");
  });

  test("nothing to read does not start the voice", () => {
    const fake = fakeSpeech();
    const reader = createReadAloud(fake.engine);
    expect(reader.read("a", "```\ncode only\n```")).toBe(false);
    expect(fake.spoken).toEqual([]);
    expect(reader.state().status).toBe("idle");
  });

  test("code is read when the preference says so", () => {
    const fake = fakeSpeech();
    const reader = createReadAloud(fake.engine, { skipCodeBlocks: () => false });
    expect(reader.read("a", "```\ncode only\n```")).toBe(true);
    expect(fake.last().text).toBe("code only");
  });

  test("without a voice there is nothing to offer", () => {
    const reader = createReadAloud(null);
    expect(reader.available).toBe(false);
    expect(reader.read("a", "Hello.")).toBe(false);
    reader.toggle();
    reader.stop();
    expect(reader.state().status).toBe("idle");
  });

  test("another sound starting pauses the reading", () => {
    const fake = fakeSpeech();
    const reader = createReadAloud(fake.engine);
    reader.read("a", "Hello there.");
    fake.last().events.start();
    claimPlayback(() => {})();
    expect(reader.state().status).toBe("paused");
    expect(fake.log.at(-1)).toBe("pause");
  });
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

  test("there is none without a window, or in a window without utterances", () => {
    expect(systemSpeechEngine()).toBeNull();
    vi.stubGlobal("window", { speechSynthesis: synthesizer([]) });
    expect(systemSpeechEngine()).toBeNull();
    vi.stubGlobal("SpeechSynthesisUtterance", Utterance);
    vi.stubGlobal("window", {});
    expect(systemSpeechEngine()).toBeNull();
  });

  test("it speaks at the asked speed and passes on what the voice reports", () => {
    const said: Utterance[] = [];
    vi.stubGlobal("SpeechSynthesisUtterance", Utterance);
    vi.stubGlobal("window", {
      speechSynthesis: { ...synthesizer([]), speak: (item: Utterance) => void said.push(item) },
    });
    const log: string[] = [];
    systemSpeechEngine()!.speak("Hello there.", 1.25, events(log));
    expect(said.map((item) => [item.text, item.rate])).toEqual([["Hello there.", 1.25]]);
    const [voice] = said;
    voice.onstart?.();
    // Only words move the caption: a sentence mark is not one, and a voice may give a word without its length.
    voice.onboundary?.({ name: "sentence", charIndex: 0 });
    voice.onboundary?.({ name: "word", charIndex: 6, charLength: 5 });
    voice.onboundary?.({ name: "word", charIndex: 6 });
    voice.onerror?.({ error: "interrupted" });
    voice.onend?.();
    expect(log).toEqual(["start", "word 6 5", "word 6 0", "error interrupted", "end"]);
  });

  test("estimates Unicode positions, pauses the estimate, and prefers real boundaries", () => {
    vi.useFakeTimers();
    try {
      const said: Utterance[] = [];
      vi.stubGlobal("SpeechSynthesisUtterance", Utterance);
      vi.stubGlobal("window", { speechSynthesis: { ...synthesizer([]), speak: (item: Utterance) => said.push(item) } });
      const engine = systemSpeechEngine()!;
      const log: string[] = [];
      engine.speak("🍂 مرحبا بكم هنا", 1, events(log));
      said[0].onstart?.();
      vi.advanceTimersByTime(180);
      expect(log).toEqual(["start", "word 3 5"]);
      engine.pause();
      vi.advanceTimersByTime(2000);
      expect(log).toHaveLength(2);
      engine.resume();
      vi.advanceTimersByTime(180);
      expect(log.at(-1)).toBe("word 9 3");
      said[0].onboundary?.({ name: "word", charIndex: 13, charLength: 3 });
      expect(vi.getTimerCount()).toBe(0);
      expect(log.at(-1)).toBe("word 13 3");
      engine.speak("東京 だよ", 1, events(log));
      engine.pause();
      said[1].onstart?.();
      expect(vi.getTimerCount()).toBe(0);
      engine.resume();
      expect(vi.getTimerCount()).toBe(1);
      engine.cancel();
      expect(vi.getTimerCount()).toBe(0);
    } finally {
      vi.useRealTimers();
    }
  });
  test("never substitutes a network voice for a missing local voice", () => {
    vi.stubGlobal("SpeechSynthesisUtterance", Utterance);
    const speak = vi.fn();
    vi.stubGlobal("localStorage", { getItem: () => JSON.stringify({ readAloudVoice: "test-voice" }) });
    const v = { voiceURI: "test-voice", lang: "pl-PL", localService: false };
    vi.stubGlobal("window", { speechSynthesis: { speak, getVoices: () => [v] } });
    const log: string[] = [];
    const engine = systemSpeechEngine()!;
    engine.speak("Ala", 1, events(log));
    expect(log).toEqual(["error voice-unavailable"]);
    expect(speak).not.toHaveBeenCalled();
    v.localService = true;
    engine.speak("Ala", 1, events(log));
    expect(speak.mock.calls[0][0]).toMatchObject({ voice: v, lang: "pl-PL" });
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
