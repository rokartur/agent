import { expect, test } from "vitest";
import { safeMicrophoneOrigin, wave, browserAudio } from "./browser-audio";
test("a paired device may only use its microphone on a secure page or loopback", async () => {
  const can = (s: string, secure = true) => safeMicrophoneOrigin(new URL(s), secure);
  expect(can("https://studio.local")).toBe(true);
  expect(can("http://studio.local")).toBe(false);
  expect(can("https://studio.local", false)).toBe(false);
  expect(can("http://localhost:3000")).toBe(true);
  expect(can("http://localhost.example")).toBe(false);
  expect(can("http://[::1]:8000")).toBe(true);
  await expect(browserAudio().start({ mode: "audio", language: null, engine: null }, () => {})).rejects.toThrow(
    "HTTPS",
  );
});
test("raw recording is a bounded PCM16 mono WAV", () => {
  const data = wave(Float32Array.from([-2, 0, 2]), 16000);
  const header = new DataView(data);
  expect(new TextDecoder().decode(data.slice(8, 16))).toEqual("WAVEfmt ");
  expect(header.getUint32(4, true)).toBe(42);
  expect(header.getUint32(24, true)).toBe(16000);
  expect(header.getUint32(40, true)).toBe(6);
  expect([44, 46, 48].map((i) => header.getInt16(i, true))).toEqual([-32768, 0, 32767]);
});
