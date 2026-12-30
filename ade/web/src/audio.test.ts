import { describe, expect, test } from "vitest";
import { encodeWav, parseWav } from "./audio";

/** A second of a 440 Hz tone at 16 kHz: artificial sound, never a recording. */
function tone(seconds = 1, rate = 16_000, gain = 0.5) {
  const samples = new Int16Array(Math.round(seconds * rate));
  for (let ix = 0; ix < samples.length; ix++)
    samples[ix] = Math.round(Math.sin((2 * Math.PI * 440 * ix) / rate) * gain * 32767);
  return samples;
}

describe("WAV files (VO-09, AT-04)", () => {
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
});
