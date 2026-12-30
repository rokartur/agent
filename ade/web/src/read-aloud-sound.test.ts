// The voices whose sound the app makes (VOX-10): the pieces, the order they are asked for, playing, and what a voice
// that is not set up does. The sound and the player are made up; the app's own source runs against a fake `invoke`.
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { createReadAloud } from "./read-aloud";
import { soundSpeechEngine, type VoiceSource } from "./read-aloud-sound";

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
      words: () => Promise.resolve(null),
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
  vi.restoreAllMocks();
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe("a voice whose sound is made first", () => {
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
});
