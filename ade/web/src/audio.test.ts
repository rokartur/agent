import { describe, expect, test } from "vitest";
import { claimPlayback, createAudioPlayer, encodeWav, parseWav, peaks, wavPeaks, type AudioEngine } from "./audio";

/** A second of a 440 Hz tone at 16 kHz: artificial sound, never a recording. */
function tone(seconds = 1, rate = 16_000, gain = 0.5) {
  const samples = new Int16Array(Math.round(seconds * rate));
  for (let ix = 0; ix < samples.length; ix++)
    samples[ix] = Math.round(Math.sin((2 * Math.PI * 440 * ix) / rate) * gain * 32767);
  return samples;
}

describe("WAV files (VO-09, AT-04)", () => {
  test("an encoded tone parses back to its rate, length and duration", () => {
    const wav = encodeWav(tone(0.5), 16_000);
    expect(new TextDecoder().decode(wav.subarray(0, 4))).toBe("RIFF");
    expect(wav.length).toBe(44 + 8000 * 2);
    expect(parseWav(wav)).toEqual({
      sampleRate: 16_000,
      channels: 1,
      bits: 16,
      dataOffset: 44,
      dataLength: 16_000,
      seconds: 0.5,
    });
  });

  test("a LIST chunk before the data is skipped, as ffmpeg writes it", () => {
    const plain = encodeWav(tone(0.25), 16_000);
    const list = new TextEncoder().encode("LIST\x1a\0\0\0INFOISFT\x0e\0\0\0Lavf61.7.100\0\0");
    const wav = new Uint8Array(plain.length + list.length);
    wav.set(plain.subarray(0, 36));
    wav.set(list, 36);
    wav.set(plain.subarray(36), 36 + list.length);
    const info = parseWav(wav);
    expect(info?.dataOffset).toBe(44 + list.length);
    expect(info?.seconds).toBe(0.25);
  });

  test("anything else is not a WAV", () => {
    expect(parseWav(new Uint8Array(10))).toBeNull();
    expect(parseWav(new TextEncoder().encode("RIFF____AVI LIST________________________________"))).toBeNull();
    expect(wavPeaks(new Uint8Array(64), 8)).toBeNull();
  });

  test("a data size larger than the file is cut to what is there", () => {
    const wav = encodeWav(tone(0.5), 16_000);
    const cut = wav.slice(0, 44 + 4000);
    expect(parseWav(cut)?.dataLength).toBe(4000);
  });

  test("the waveform of a tone that fades in rises bar by bar", () => {
    const samples = tone(1);
    for (let ix = 0; ix < samples.length; ix++) samples[ix] = Math.round((samples[ix] * ix) / samples.length);
    const bars = wavPeaks(encodeWav(samples, 16_000), 8)!;
    expect(bars).toHaveLength(8);
    for (let ix = 1; ix < bars.length; ix++) expect(bars[ix]).toBeGreaterThan(bars[ix - 1]);
    expect(Math.max(...bars)).toBeLessThanOrEqual(1);
  });

  test("peaks of silence and of fewer samples than bars", () => {
    expect(peaks(new Float32Array(100), 4)).toEqual([0, 0, 0, 0]);
    expect(peaks(new Float32Array([0.5, -1]), 4)).toEqual([0.5, 1, 0, 0]);
    expect(peaks(new Float32Array(0), 2)).toEqual([0, 0]);
  });
});

describe("one sound at a time (AT-04, RA-05)", () => {
  test("a new source pauses the one that was playing", () => {
    const log: string[] = [];
    const releaseFirst = claimPlayback(() => log.push("pause first"));
    const releaseSecond = claimPlayback(() => log.push("pause second"));
    expect(log).toEqual(["pause first"]);
    releaseFirst();
    claimPlayback(() => log.push("pause third"));
    expect(log).toEqual(["pause first", "pause second"]);
    releaseSecond();
  });

  test("a source that stopped by itself is not paused later", () => {
    const log: string[] = [];
    claimPlayback(() => log.push("pause first"))();
    claimPlayback(() => log.push("pause second"))();
    expect(log).toEqual([]);
  });
});

function fakeEngine(duration = 4) {
  const log: string[] = [];
  let at = 0;
  let ended: (() => void) | null = null;
  const engine: AudioEngine = {
    load: async (bytes) => {
      log.push(`load ${bytes.byteLength}`);
      if (bytes.byteLength === 0) throw new Error("EncodingError");
      return { duration, samples: new Float32Array([0, 0.5, -1, 0.25]) };
    },
    play: (from, onEnded) => {
      at = from;
      ended = onEnded;
      log.push(`play ${from}`);
    },
    pause: () => {
      log.push("pause");
      return at;
    },
    position: () => at,
    close: () => log.push("close"),
  };
  return {
    engine,
    log,
    advance: (to: number) => (at = to),
    end: () => ended?.(),
  };
}

describe("the audio player (AT-04)", () => {
  test("loads on the first play, pauses where it is and resumes from there", async () => {
    const fake = fakeEngine();
    const player = createAudioPlayer(fake.engine, async () => new ArrayBuffer(8), 4);
    expect(player.state().status).toBe("idle");
    const seen: string[] = [];
    player.subscribe(() => seen.push(player.state().status));
    await player.toggle();
    expect(player.state()).toMatchObject({ status: "playing", duration: 4, peaks: [0, 0.5, 1, 0.25] });
    expect(seen).toEqual(["loading", "playing"]);
    fake.advance(1.5);
    player.tick();
    expect(player.state().position).toBe(1.5);
    await player.toggle();
    expect(player.state()).toMatchObject({ status: "paused", position: 1.5 });
    await player.toggle();
    expect(fake.log).toEqual(["load 8", "play 0", "pause", "play 1.5"]);
  });

  test("the end rewinds to the start and keeps the file loaded", async () => {
    const fake = fakeEngine();
    const player = createAudioPlayer(fake.engine, async () => new ArrayBuffer(8));
    await player.toggle();
    fake.end();
    expect(player.state()).toMatchObject({ status: "ready", position: 0 });
    await player.toggle();
    expect(fake.log.filter((line) => line.startsWith("load"))).toHaveLength(1);
  });

  test("seeking clamps to the file and restarts a playing sound there", async () => {
    const fake = fakeEngine();
    const player = createAudioPlayer(fake.engine, async () => new ArrayBuffer(8));
    await player.toggle();
    player.seek(99);
    expect(player.state().position).toBe(4);
    player.seek(-1);
    expect(player.state().position).toBe(0);
    expect(fake.log.slice(-2)).toEqual(["pause", "play 0"]);
    await player.toggle();
    player.seek(2);
    expect(player.state()).toMatchObject({ status: "paused", position: 2 });
  });

  test("a file that does not decode says so and can be tried again", async () => {
    const fake = fakeEngine();
    let size = 0;
    const player = createAudioPlayer(fake.engine, async () => new ArrayBuffer(size));
    await player.toggle();
    expect(player.state()).toMatchObject({ status: "error", error: "This audio could not be played." });
    size = 8;
    await player.toggle();
    expect(player.state().status).toBe("playing");
  });

  test("another sound starting pauses this player", async () => {
    const fake = fakeEngine();
    const player = createAudioPlayer(fake.engine, async () => new ArrayBuffer(8));
    await player.toggle();
    fake.advance(2);
    claimPlayback(() => {})();
    expect(player.state()).toMatchObject({ status: "paused", position: 2 });
  });

  test("disposing stops the sound and ignores a late load", async () => {
    const fake = fakeEngine();
    let release!: (bytes: ArrayBuffer) => void;
    const player = createAudioPlayer(fake.engine, () => new Promise<ArrayBuffer>((done) => (release = done)));
    const playing = player.toggle();
    player.dispose();
    release(new ArrayBuffer(8));
    await playing;
    expect(fake.log).toEqual(["close"]);
    expect(player.state().status).toBe("loading");
  });
});
