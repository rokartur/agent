// The voices whose sound the app makes (VOX-10): the pieces, the order they are asked for, playing, and what a voice
// that is not set up does. The sound and the player are made up; the app's own source runs against a fake `invoke`.
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { createReadAloud, speechPieces } from "./read-aloud";
import { NOT_SET_UP, appVoice, soundSpeechEngine, spokenWords, type VoiceSource } from "./read-aloud-sound";

const TEXT = `First sentence here. ${Array.from({ length: 20 }, (_, at) => `Another ${at + 10} follows it now.`).join(" ")}`;

function setup(source: Partial<VoiceSource> = {}) {
  const asked: { reading: string; text: string; answer: () => void; fail: (why: string) => void }[] = [];
  const stopped: string[] = [];
  const player = {
    src: "",
    playbackRate: 1,
    defaultPlaybackRate: 1,
    currentTime: 0,
    duration: 10,
    log: [] as string[],
    play: () => Promise.resolve(void player.log.push(`play ${player.playbackRate}`)),
    pause: () => void player.log.push("pause"),
    onloadedmetadata: null as unknown as () => void,
    onplaying: null as unknown as () => void,
    onended: null as unknown as () => void,
    onerror: null as unknown as () => void,
  };
  let choice = "one";
  const engine = soundSpeechEngine(
    {
      choice: () => choice,
      ready: () => Promise.resolve(),
      say: (reading, text) =>
        new Promise((resolve, reject) =>
          asked.push({
            reading,
            text,
            answer: () => resolve(new ArrayBuffer(4)),
            fail: (why) => reject(new Error(why)),
          }),
        ),
      stop: (reading) => void stopped.push(reading),
      ...source,
    },
    () => player,
  );
  return { asked, stopped, player, engine, reader: createReadAloud(engine), choose: (next: string) => (choice = next) };
}
const settle = () => vi.advanceTimersByTimeAsync(1);

beforeEach(() => void vi.useFakeTimers());
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe("the pieces a sound is made in", () => {
  test("a short first sentence, then whole sentences, each at its place", () => {
    const pieces = speechPieces(TEXT);
    expect(pieces[0]).toEqual({ text: "First sentence here.", start: 0 });
    expect(pieces.length).toBe(3);
    for (const { text, start } of pieces) {
      expect(TEXT.slice(start, start + text.length)).toBe(text);
      expect(text.length).toBeLessThanOrEqual(300);
      expect(text).toMatch(/\.$/);
    }
    expect(pieces.map((piece) => piece.text).join(" ")).toBe(TEXT);
  });

  test("a sentence without an end is parted, Chinese is cut at its own marks, and marks alone are left out", () => {
    const long = "word ".repeat(500).trim();
    expect(speechPieces(long).map((piece) => piece.text.length)).toEqual([999, 999, 499]);
    expect(speechPieces("你好。世界很大！").map((piece) => piece.text)).toEqual(["你好。", "世界很大！"]);
    expect(speechPieces("---\n\n✓ → …\n")).toEqual([]);
    expect(speechPieces("Version 1.2 is out.")).toEqual([{ text: "Version 1.2 is out.", start: 0 }]);
  });

  test("words are placed by their length and the rests between them", () => {
    const words = spokenWords("One, extraordinary two.");
    expect(words.map((word) => word.index)).toEqual([0, 5, 19]);
    expect(words[0]!.start).toBe(0);
    expect(words[2]!.start - words[1]!.start).toBeGreaterThan(words[1]!.start - words[0]!.start);
    expect(words[2]!.start).toBeLessThan(1);
    expect(spokenWords("")).toEqual([]);
  });
});

describe("a voice whose sound is made first", () => {
  test("the next piece is made while one plays, and it follows without a word of preparing", async () => {
    const { asked, stopped, player, reader } = setup();
    const seen: string[] = [];
    reader.subscribe(() => seen.push(reader.state().status));
    expect(reader.read("a", TEXT)).toBe(true);
    await settle();
    expect(asked.map((one) => one.text)).toEqual(["First sentence here."]);
    expect(reader.state().status).toBe("loading");
    asked[0]!.answer();
    await settle();
    player.onplaying();
    expect(reader.state().status).toBe("playing");
    expect(asked.length).toBe(1);
    await settle();
    expect(asked.length).toBe(2);
    expect(new Set(asked.map((one) => one.reading)).size).toBe(1);
    asked[1]!.answer();
    await settle();
    seen.length = 0;
    player.onended();
    await settle();
    player.onplaying();
    expect(new Set(seen)).toEqual(new Set(["playing"]));
    expect(reader.state().offset).toBe(TEXT.indexOf("Another"));
    await settle();
    asked[2]!.answer();
    await settle();
    player.onended();
    await settle();
    player.onended();
    expect(reader.state().status).toBe("idle");
    expect(stopped).toEqual([asked[0]!.reading]);
  });

  test("the word that sounds is marked, and reading from a word starts there", async () => {
    const { asked, player, reader } = setup();
    reader.read("a", "One two three four five.", { from: 8 });
    await settle();
    // The whole sentence is made: a voice reads a cut one badly.
    expect(asked[0]!.text).toBe("One two three four five.");
    asked[0]!.answer();
    await settle();
    player.onloadedmetadata();
    expect(player.currentTime).toBeGreaterThan(2);
    player.onplaying();
    await vi.advanceTimersByTimeAsync(100);
    expect(reader.state()).toMatchObject({ offset: 8, length: 5 });
    player.currentTime = 9.9;
    await vi.advanceTimersByTimeAsync(100);
    expect(reader.state()).toMatchObject({ offset: 19, length: 4 });
  });

  test("another speed changes the sound that plays and makes no new one", async () => {
    const { asked, player, reader } = setup();
    reader.read("a", "One sentence.");
    reader.setRate(1.25);
    await settle();
    asked[0]!.answer();
    await settle();
    expect(player.log).toContain("play 1.25");
    player.onplaying();
    reader.setRate(1.5);
    expect([player.playbackRate, player.defaultPlaybackRate, asked.length]).toEqual([1.5, 1.5, 1]);
  });

  test("a pause before the sound arrives holds it, and a resume plays it", async () => {
    const { asked, player, reader } = setup();
    reader.read("a", "One sentence.");
    reader.pause();
    await settle();
    asked[0]!.answer();
    await settle();
    expect(player.log.some((line) => line.startsWith("play"))).toBe(false);
    reader.resume();
    expect(player.log.at(-1)).toBe("play 1");
  });

  test("a stop ends the work, a sound that comes after it is dropped, and a kept one is not made again", async () => {
    const { asked, stopped, player, reader, choose } = setup();
    reader.read("a", "One sentence.");
    await settle();
    reader.stop();
    expect(stopped).toEqual([asked[0]!.reading]);
    asked[0]!.answer();
    await settle();
    expect(player.src).toBe("");
    expect(reader.state().status).toBe("idle");
    reader.read("a", "One sentence.");
    await settle();
    expect(asked.length).toBe(2);
    expect(asked[1]!.reading).not.toBe(asked[0]!.reading);
    asked[1]!.answer();
    await settle();
    player.onended();
    reader.read("a", "One sentence.");
    await settle();
    expect(asked.length).toBe(2);
    expect(player.src).toMatch(/^blob:/);
    reader.stop();
    choose("two");
    reader.read("a", "One sentence.");
    await settle();
    expect(asked.length).toBe(3);
  });

  test("why it failed is told once, and the next try asks again", async () => {
    const { asked, reader } = setup();
    reader.read("a", "One sentence.");
    await settle();
    asked[0]!.fail("xAI rejected this API key.");
    await settle();
    expect(reader.state()).toMatchObject({ status: "error", error: "xAI rejected this API key.", owner: null });
    reader.read("a", "One sentence.");
    await settle();
    expect(asked.length).toBe(2);
  });

  test("a voice that is not set up reads nothing and says nothing over the reply", async () => {
    const { asked, reader } = setup({ ready: () => Promise.reject(new Error(NOT_SET_UP)) });
    reader.read("a", "One sentence.");
    await settle();
    expect(reader.state().status).toBe("idle");
    expect(asked).toEqual([]);
  });
});

describe("the voice of the app", () => {
  const app = (prefs: object, hash: string, answers: Record<string, unknown>) => {
    const location = { hash };
    const calls: [string, unknown][] = [];
    vi.stubGlobal("window", {
      location,
      __TAURI_INTERNALS__: {
        invoke: (command: string, args: unknown) => {
          calls.push([command, args]);
          return Promise.resolve(answers[command]);
        },
      },
    });
    vi.stubGlobal("localStorage", { getItem: () => JSON.stringify(prefs), setItem: () => {} });
    return { location, calls };
  };

  test("a provider without a key leads to its settings before anything is sent", async () => {
    const without = { voice_cloud: { providers: [{ id: "xai", key: "none" }] } };
    const { location, calls } = app({ readAloudEngine: "xai" }, "#/session/1", without);
    await expect(appVoice.ready()).rejects.toThrow(NOT_SET_UP);
    expect(location.hash).toBe("/settings/voice#read-aloud");
    expect(calls.map(([command]) => command)).toEqual(["voice_cloud"]);
    const popped = app({ readAloudEngine: "xai" }, "#/pop-out/1", without);
    await expect(appVoice.ready()).rejects.toThrow("Set up reading aloud in Settings → Voice.");
    expect(popped.location.hash).toBe("#/pop-out/1");
    app({ readAloudEngine: "xai" }, "", { voice_cloud: { providers: [{ id: "xai", key: "reference" }] } });
    await expect(appVoice.ready()).resolves.toBeUndefined();
  });

  test("a local voice is Kokoro until another is chosen, and must be on this device", async () => {
    const models = (state: string) => ({ read_aloud_models: { models: [{ id: "kokoro-82m", state }] } });
    app({ readAloudEngine: "local" }, "", models("partial"));
    await expect(appVoice.ready()).rejects.toThrow(NOT_SET_UP);
    app({ readAloudEngine: "local" }, "", models("installed"));
    await expect(appVoice.ready()).resolves.toBeUndefined();
    const { calls } = app({ readAloudEngine: "local", readAloudChoices: { local: { voice: "af_sky" } } }, "", {});
    void appVoice.say("r", "Hi.");
    expect(calls[0]).toEqual([
      "read_aloud_speak",
      { reading: "r", engine: "local", model: "kokoro-82m", voice: "af_sky", text: "Hi." },
    ]);
  });
});
