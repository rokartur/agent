// Sound without a URL: WAV bytes, their waveform, and a player that decodes bytes with WebAudio, so an attachment
// plays under the app's content security policy. One sound plays per window: a second pauses the first.
import { msg } from "./internationalization";

export type WavInfo = {
  sampleRate: number;
  channels: number;
  bits: number;
  /** Where the samples start and how many bytes of them the file holds. */
  dataOffset: number;
  dataLength: number;
  seconds: number;
};

/** Mono 16-bit PCM as a WAV file. */
export function encodeWav(samples: Int16Array, sampleRate: number) {
  const bytes = new Uint8Array(44 + samples.length * 2);
  const view = new DataView(bytes.buffer);
  const tag = (offset: number, text: string) => {
    for (let ix = 0; ix < text.length; ix++) bytes[offset + ix] = text.charCodeAt(ix);
  };
  tag(0, "RIFF");
  view.setUint32(4, 36 + samples.length * 2, true);
  tag(8, "WAVE");
  tag(12, "fmt ");
  view.setUint32(16, 16, true);
  view.setUint16(20, 1, true);
  view.setUint16(22, 1, true);
  view.setUint32(24, sampleRate, true);
  view.setUint32(28, sampleRate * 2, true);
  view.setUint16(32, 2, true);
  view.setUint16(34, 16, true);
  tag(36, "data");
  view.setUint32(40, samples.length * 2, true);
  for (let ix = 0; ix < samples.length; ix++) view.setInt16(44 + ix * 2, samples[ix], true);
  return bytes;
}

/** Reads a PCM WAV header, skipping the chunks ffmpeg writes before the samples; null for anything else. */
export function parseWav(bytes: Uint8Array): WavInfo | null {
  if (bytes.length < 12) return null;
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const tag = (offset: number) => String.fromCharCode(...bytes.subarray(offset, offset + 4));
  if (tag(0) !== "RIFF" || tag(8) !== "WAVE") return null;
  let format: Pick<WavInfo, "sampleRate" | "channels" | "bits"> | null = null;
  for (let offset = 12; offset + 8 <= bytes.length;) {
    const size = view.getUint32(offset + 4, true);
    const body = offset + 8;
    if (tag(offset) === "fmt " && body + 16 <= bytes.length) {
      format = {
        channels: view.getUint16(body + 2, true),
        sampleRate: view.getUint32(body + 4, true),
        bits: view.getUint16(body + 14, true),
      };
    } else if (tag(offset) === "data") {
      if (!format || !format.channels || !format.sampleRate || format.bits % 8) return null;
      // A recorder that was cut off leaves a size larger than the file.
      const dataLength = Math.min(size, bytes.length - body);
      const seconds = dataLength / (format.sampleRate * format.channels * (format.bits / 8));
      return { ...format, dataOffset: body, dataLength, seconds };
    }
    offset = body + size + (size % 2);
  }
  return null;
}

/** The loudest sample of each of `bars` equal parts, 0 to 1. */
export function peaks(samples: Float32Array, bars: number) {
  const out = Array.from({ length: bars }, () => 0);
  if (!samples.length) return out;
  const per = Math.max(1, samples.length / bars);
  for (let ix = 0; ix < samples.length; ix++) {
    const bar = Math.min(bars - 1, Math.floor(ix / per));
    const level = Math.min(1, Math.abs(samples[ix]));
    if (level > out[bar]) out[bar] = level;
  }
  return out;
}

/** The waveform of a 16-bit WAV without decoding it through WebAudio; null when the bytes are not one. */
export function wavPeaks(bytes: Uint8Array, bars: number) {
  const info = parseWav(bytes);
  if (!info || info.bits !== 16) return null;
  const view = new DataView(bytes.buffer, bytes.byteOffset + info.dataOffset, info.dataLength - (info.dataLength % 2));
  const frames = Math.floor(view.byteLength / 2 / info.channels);
  const samples = new Float32Array(frames);
  for (let ix = 0; ix < frames; ix++) samples[ix] = view.getInt16(ix * 2 * info.channels, true) / 32768;
  return peaks(samples, bars);
}

let sounding: (() => void) | null = null;

/** Makes the caller the window's one sounding source: whoever played before is paused. Returns its release, to call
 * when the sound stops by itself. */
export function claimPlayback(pause: () => void) {
  const previous = sounding;
  sounding = pause;
  if (previous && previous !== pause) previous();
  return () => {
    if (sounding === pause) sounding = null;
  };
}

/** What decodes and sounds the bytes: WebAudio in the app, a fake in tests. */
export type AudioEngine = {
  /** Decodes the file and resolves with its length in seconds and the samples of its first channel. */
  load(bytes: ArrayBuffer): Promise<{ duration: number; samples: Float32Array }>;
  /** Starts the sound at `from` seconds; `ended` runs when it reaches the end by itself. */
  play(from: number, ended: () => void): void;
  /** Silences the sound and tells where it was. */
  pause(): number;
  position(): number;
  close(): void;
};

export type AudioPlayerState = {
  status: "idle" | "loading" | "ready" | "playing" | "paused" | "error";
  duration: number;
  position: number;
  peaks: number[];
  error: string;
};

export type AudioPlayer = {
  state(): AudioPlayerState;
  subscribe(listener: () => void): () => void;
  /** Plays or pauses; the first play loads the file, a play after an error loads it again. */
  toggle(): Promise<void>;
  seek(seconds: number): void;
  /** Reads the position from the engine, for a frame of the progress bar. */
  tick(): void;
  dispose(): void;
};

export function createAudioPlayer(engine: AudioEngine, bytes: () => Promise<ArrayBuffer>, bars = 48): AudioPlayer {
  let state: AudioPlayerState = { status: "idle", duration: 0, position: 0, peaks: [], error: "" };
  const listeners = new Set<() => void>();
  let release = () => {};
  let disposed = false;
  const set = (patch: Partial<AudioPlayerState>) => {
    state = { ...state, ...patch };
    for (const listener of listeners) listener();
  };
  const pause = () => {
    if (state.status !== "playing") return;
    const position = engine.pause();
    release();
    set({ status: "paused", position });
  };
  const play = (from: number, loaded: Partial<AudioPlayerState> = {}) => {
    release = claimPlayback(pause);
    engine.play(from, () => {
      if (disposed || state.status !== "playing") return;
      release();
      set({ status: "ready", position: 0 });
    });
    set({ ...loaded, status: "playing", position: from });
  };
  return {
    state: () => state,
    subscribe: (listener) => {
      listeners.add(listener);
      return () => void listeners.delete(listener);
    },
    toggle: async () => {
      if (disposed || state.status === "loading") return;
      if (state.status === "playing") return pause();
      if (state.status === "ready" || state.status === "paused") return play(state.position);
      set({ status: "loading", error: "" });
      try {
        const data = await bytes();
        if (disposed) return;
        const loaded = await engine.load(data);
        if (disposed) return;
        play(0, { duration: loaded.duration, peaks: peaks(loaded.samples, bars) });
      } catch {
        if (!disposed) set({ status: "error", error: msg("This audio could not be played.") });
      }
    },
    seek: (seconds) => {
      const position = Math.min(Math.max(0, seconds), state.duration);
      if (state.status === "playing") {
        engine.pause();
        play(position);
      } else if (state.status === "ready" || state.status === "paused") {
        set({ status: "paused", position });
      }
    },
    tick: () => {
      if (state.status !== "playing") return;
      const position = Math.min(engine.position(), state.duration);
      if (position !== state.position) set({ position });
    },
    dispose: () => {
      if (disposed) return;
      disposed = true;
      release();
      listeners.clear();
      engine.close();
    },
  };
}

/** The app's engine: an AudioContext made on the first play, so no sound device is opened before the user asks. */
export function webAudioEngine(): AudioEngine {
  let context: AudioContext | null = null;
  let buffer: AudioBuffer | null = null;
  let source: AudioBufferSourceNode | null = null;
  let startedAt = 0;
  let offset = 0;
  const position = () => (context && source ? offset + context.currentTime - startedAt : offset);
  const silence = () => {
    if (!source) return;
    source.onended = null;
    source.stop();
    source.disconnect();
    source = null;
  };
  return {
    load: async (bytes) => {
      context ??= new AudioContext();
      // decodeAudioData takes the buffer over, so the caller's bytes are copied.
      buffer = await context.decodeAudioData(bytes.slice(0));
      return { duration: buffer.duration, samples: buffer.getChannelData(0) };
    },
    play: (from, ended) => {
      if (!context || !buffer) return;
      silence();
      void context.resume();
      const node = context.createBufferSource();
      node.buffer = buffer;
      node.connect(context.destination);
      node.onended = () => {
        if (source !== node) return;
        source = null;
        offset = 0;
        ended();
      };
      offset = from;
      startedAt = context.currentTime;
      source = node;
      node.start(0, from);
    },
    pause: () => {
      offset = position();
      silence();
      return offset;
    },
    position,
    close: () => {
      silence();
      void context?.close();
      context = null;
      buffer = null;
    },
  };
}
