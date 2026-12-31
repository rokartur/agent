// Reading a reply aloud: what is read (Markdown without its marks and, by default, without code blocks), in fragments
// short enough for the voice, at T3 Code's four speeds. The voice is the system's, here, or one the app makes the sound
// of (read-aloud-sound.ts), as chosen in Settings. One reader per window; the thread's `useReadAloud` keeps the shape
// it had, the bar and the buttons of read-aloud-bar.tsx show the same reader.
import { isTauri } from "@tauri-apps/api/core";
import { useEffect, useId, useSyncExternalStore } from "react";
import { claimPlayback } from "./audio";
import { isMac } from "./browser-keys";
import { msg } from "./internationalization";
import { systemVoiceAct, systemVoiceSpeak, systemVoices, type SystemVoice } from "./media-ipc";
import { loadPrefs, savePrefs, useMediaPrefs } from "./media-prefs";
import { NOT_SET_UP, appVoice, soundSpeechEngine } from "./read-aloud-sound";

/** T3 Code's read-aloud speeds. */
export const READ_ALOUD_SPEEDS = [0.75, 1, 1.25, 1.5] as const;
export type ReadAloudSpeed = (typeof READ_ALOUD_SPEEDS)[number];

/** Chromium's synthesizer drops the end of a long utterance; the earlier ADE cut at the same length. */
export const SPEECH_CHUNK = 2048;

const FENCE = /^\s{0,3}(```|~~~)/;
const TABLE_RULE = /^\s*\|?\s*:?-{2,}:?\s*(\|\s*:?-{2,}:?\s*)*\|?\s*$/;

function spokenLine(line: string) {
  let text = line
    .replace(/^\s{0,3}(>\s?)+/, "")
    .replace(/^\s{0,3}#{1,6}\s+/, "")
    .replace(/\s+#+\s*$/, "")
    .replace(/^\s*([-*+]|\d+[.)])\s+(\[[ xX]\]\s+)?/, "");
  if (/^\s*([-*_]\s*){3,}$/.test(text)) return "";
  if (/^\s*\|.*\|\s*$/.test(text)) {
    text = text
      .split("|")
      .map((cell) => cell.trim())
      .filter(Boolean)
      .join(", ");
  }
  return text
    .replace(/!\[([^\]]*)\]\([^)]*\)/g, "$1")
    .replace(/\[([^\]]+)\]\([^)]*\)/g, "$1")
    .replace(/\[([^\]]+)\]\[[^\]]*\]/g, "$1")
    .replace(/<https?:\/\/[^>\s]+>/g, "link")
    .replace(/https?:\/\/[^\s<>)\]]*[^\s<>)\].,;:!?]/g, "link")
    .replace(/<\/?[a-zA-Z][^>\n]*>/g, "")
    .replace(/`([^`\n]+)`/g, "$1")
    .replace(/(\*\*|\*)(?=\S)([^*\n]+?)(?<=\S)\1/g, "$2")
    .replace(/(?<![A-Za-z0-9])(__|_)(?=\S)([^_\n]+?)(?<=\S)\1(?![A-Za-z0-9])/g, "$2")
    .replace(/~~(.+?)~~/g, "$1")
    .trimEnd();
}

/** The text of a Markdown reply as a voice should say it. */
export function speakableText(markdown: string, options: { skipCodeBlocks?: boolean } = {}) {
  const skip = options.skipCodeBlocks ?? true;
  const lines: string[] = [];
  let fence: string | null = null;
  for (const line of markdown.split("\n")) {
    const mark = FENCE.exec(line)?.[1];
    if (fence) {
      if (mark === fence) fence = null;
      else if (!skip) lines.push(line);
    } else if (mark) {
      fence = mark;
    } else if (!TABLE_RULE.test(line)) {
      // A table's rule line, like a thematic break, says nothing.
      lines.push(spokenLine(line));
    }
  }
  return lines
    .join("\n")
    .replace(/\n{3,}/g, "\n\n")
    .trim();
}

export type SpeechChunk = { text: string; start: number };

/** `text` in pieces of at most `limit` characters, cut after a sentence where one ends in reach, else at a space, else
 * anywhere. `start` is the piece's place in `text`. */
export function speechChunks(text: string, limit = SPEECH_CHUNK): SpeechChunk[] {
  const chunks: SpeechChunk[] = [];
  let at = 0;
  while (at < text.length) {
    while (at < text.length && /\s/.test(text[at])) at++;
    if (at >= text.length) break;
    let end = text.length;
    if (end - at > limit) {
      // One character past the limit, so a sentence that ends exactly at it still sees its space.
      const reach = text.slice(at, at + limit + 1);
      let cut = 0;
      for (const hit of reach.matchAll(/[.!?…]["')\]]*(?=\s)|\n/g)) {
        const stop = (hit.index ?? 0) + hit[0].length;
        if (stop <= limit) cut = stop;
      }
      for (let ix = limit; !cut && ix > 0; ix--) if (/\s/.test(reach[ix])) cut = ix;
      end = at + (cut || limit);
    }
    const piece = text.slice(at, end).trimEnd();
    if (piece) chunks.push({ text: piece, start: at });
    at = end;
  }
  return chunks;
}

/** How much of a text is made into sound at once, and the longest sentence that is not parted. */
const PIECE = 300;
const LONGEST_SENTENCE = 1000;

/** `text` in the pieces its sound is made in: whole sentences, for a voice reads one by its end. The first is short, so
 * reading starts soon. A piece without a letter or a digit has no sound. */
export function speechPieces(text: string): SpeechChunk[] {
  const ends = [...text.matchAll(/[.!?…]+["'”’»)\]]*(?=\s)|[。！？]+|\n+/g)].map((hit) => hit.index + hit[0].length);
  const pieces: SpeechChunk[] = [];
  let at = 0;
  let last = 0;
  const cut = (end: number) => {
    for (const piece of speechChunks(text.slice(at, end), LONGEST_SENTENCE))
      if (/[\p{L}\p{N}]/u.test(piece.text)) pieces.push({ text: piece.text, start: at + piece.start });
    at = end;
  };
  for (const end of [...ends, text.length]) {
    if (last > at && end - at > (pieces.length ? PIECE : 0)) cut(last);
    last = end;
  }
  cut(text.length);
  return pieces;
}

export type SpeechEvents = {
  start(): void;
  /** The voice reached the word at `index` of the spoken text. */
  boundary(index: number, length: number): void;
  end(): void;
  /** `message` is what the user is told; without one the reader has its own words. */
  error(reason: string, message?: string): void;
};

/** What a voice can do whose sound is made first and played then. */
export type SoundVoice = {
  /** Whether the sound of `text` is here already. */
  here(text: string): boolean;
  /** Makes the sound of `text` ahead of its turn. */
  prepare(text: string): void;
  /** Changes the speed of what plays now. */
  rate(rate: number): void;
  /** The reading is over. */
  done(): void;
};

/** What speaks: the system synthesizer or the app's own sound, a fake in tests. */
export type SpeechEngine = {
  /** `from` is given to one with `sound` alone: it plays the sound of the whole text from there. */
  speak(text: string, rate: number, events: SpeechEvents, from?: number): void;
  cancel(): void;
  pause(): void;
  resume(): void;
  sound?: SoundVoice;
};

export type ReadAloudState = {
  status: "idle" | "loading" | "playing" | "paused" | "error";
  /** Who asked for the reading: a reply's row, or a thread's hook. */
  owner: string | null;
  detached?: boolean;
  skipCode?: boolean;
  /** The whole spoken text; `offset` and `length` mark the current word in it. */
  text: string;
  offset: number;
  length: number;
  rate: ReadAloudSpeed;
  error: string;
};

export type ReadAloud = {
  /** False when reading is off or the window has no voice: then nothing offers reading. */
  readonly available: boolean;
  state(): ReadAloudState;
  subscribe(listener: () => void): () => void;
  /** Reads `markdown` for `owner`, replacing any reading. False when there is nothing to read. */
  read(owner: string, markdown: string, options?: { from?: number; plain?: boolean }): boolean;
  /** Stops the reading; with an owner, only when it is that owner's. */
  stop(owner?: string): void;
  pause(): void;
  resume(): void;
  toggle(): void;
  setRate(rate: number): void;
  follow(enabled: boolean): void;
};

type Options = {
  chunk?: number;
  rate?: () => number;
  skipCodeBlocks?: () => boolean;
  onRate?: (rate: ReadAloudSpeed) => void;
};

const isSpeed = (rate: number): rate is ReadAloudSpeed => (READ_ALOUD_SPEEDS as readonly number[]).includes(rate);

/** `voice` is the engine, or what picks one for each reading. */
export function createReadAloud(
  voice: SpeechEngine | null | (() => SpeechEngine | null),
  options: Options = {},
): ReadAloud {
  const pick = typeof voice === "function" ? voice : () => voice;
  let engine = pick();
  const saved = options.rate?.() ?? 1;
  let state: ReadAloudState = {
    status: "idle",
    owner: null,
    text: "",
    offset: 0,
    length: 0,
    rate: isSpeed(saved) ? saved : 1,
    error: "",
  };
  const listeners = new Set<() => void>();
  let chunks: SpeechChunk[] = [];
  /** Counts utterances, so the events of a cancelled one are dropped. */
  let token = 0;
  let release = () => {};
  /** The speed changed while paused: the fragment starts again at the new speed on resume. */
  let restart = false;
  const set = (patch: Partial<ReadAloudState>) => {
    state = { ...state, ...patch };
    for (const listener of listeners) listener();
  };
  const rest = (patch: Partial<ReadAloudState> = {}) => {
    token++;
    release();
    engine?.sound?.done();
    chunks = [];
    restart = false;
    set({ status: "idle", owner: null, text: "", offset: 0, length: 0, error: "", ...patch });
  };
  const pause = () => {
    if (state.status !== "playing" && state.status !== "loading") return;
    engine?.pause();
    set({ status: "paused" });
  };
  /** Speaks from `offset` of the text to the end of its fragment, then the fragments after it. */
  const speak = (offset: number, goesOn = false) => {
    const at = chunks.findIndex((chunk) => offset < chunk.start + chunk.text.length);
    if (!engine || at < 0) return rest();
    const chunk = chunks[at];
    const from = Math.max(offset, chunk.start);
    const mine = ++token;
    const { sound } = engine;
    const next = chunks[at + 1];
    // Sound that is here already goes on without a word of preparing.
    set({ ...(goesOn && sound?.here(chunk.text) ? {} : { status: "loading" }), offset: from, length: 0 });
    const events: SpeechEvents = {
      start: () => {
        if (mine !== token) return;
        if (state.status === "loading") set({ status: "playing" });
        if (next) sound?.prepare(next.text);
      },
      boundary: (index, length) => {
        if (mine !== token) return;
        const place = (sound ? chunk.start : from) + index;
        // Some voices give no length: the word then runs to the next space.
        set({ offset: place, length: length || (/^\S+/.exec(state.text.slice(place))?.[0].length ?? 0) });
      },
      end: () => {
        if (mine !== token) return;
        if (next) speak(next.start, true);
        else rest();
      },
      error: (reason, message) => {
        // The synthesizer reports its own cancel as an error.
        if (mine !== token || reason === "interrupted" || reason === "canceled") return;
        if (reason === NOT_SET_UP) return rest();
        rest({ status: "error", error: message || msg("Could not read aloud.") });
      },
    };
    if (sound) engine.speak(chunk.text, state.rate, events, from - chunk.start);
    else engine.speak(chunk.text.slice(from - chunk.start), state.rate, events);
  };
  const resume = () => {
    if (state.status !== "paused" || !engine) return;
    release = claimPlayback(pause);
    if (restart) {
      restart = false;
      engine.cancel();
      return speak(state.offset);
    }
    engine.resume();
    set({ status: "playing" });
  };
  return {
    get available() {
      return pick() !== null;
    },
    state: () => state,
    subscribe: (listener) => {
      listeners.add(listener);
      return () => void listeners.delete(listener);
    },
    read: (owner, markdown, { from = 0, plain = false } = {}) => {
      const chosen = pick();
      if (!chosen) return false;
      const skipCode = options.skipCodeBlocks?.() ?? true;
      const text = plain ? markdown : speakableText(markdown, { skipCodeBlocks: skipCode });
      const next = chosen.sound ? speechPieces(text) : speechChunks(text, options.chunk);
      if (!next.length) return false;
      if (state.owner !== null) engine?.cancel();
      engine = chosen;
      token++;
      release();
      restart = false;
      chunks = next;
      release = claimPlayback(pause);
      state = { ...state, owner, text, detached: false, skipCode, error: "" };
      speak(Math.min(Math.max(0, from), text.length - 1));
      return true;
    },
    stop: (owner) => {
      if (state.owner === null) {
        if (state.status === "error" && owner === undefined) rest();
        return;
      }
      if (owner !== undefined && owner !== state.owner) return;
      engine?.cancel();
      rest();
    },
    pause,
    resume,
    toggle: () => (state.status === "paused" ? resume() : pause()),
    follow: (enabled) => {
      if (state.owner && Boolean(state.detached) === enabled) set({ detached: !enabled });
    },
    setRate: (rate) => {
      if (!isSpeed(rate) || rate === state.rate) return;
      options.onRate?.(rate);
      set({ rate });
      if (!engine || state.owner === null) return;
      if (engine.sound) return engine.sound.rate(rate);
      if (state.status === "paused") {
        restart = true;
        return;
      }
      engine.cancel();
      speak(state.offset);
    },
  };
}

/** The current word of a reading, for a caption or a highlight. */
export function wordAt(state: Pick<ReadAloudState, "text" | "offset" | "length">) {
  return state.text.slice(state.offset, state.offset + state.length);
}

/** What the engine needs of a synthesizer. One that cannot pause still reads and stops. */
type Synthesizer = Pick<SpeechSynthesis, "speak" | "cancel"> & Partial<Pick<SpeechSynthesis, "pause" | "resume">>;

/** On macOS the app speaks: WebKit names a page only the voices the system came with. */
const appSpeaks = () => isTauri() && isMac();

/** The voices of this computer. */
export async function listVoices(): Promise<SystemVoice[]> {
  if (appSpeaks()) return systemVoices();
  return localVoices().map((voice) => ({ id: voice.voiceURI, name: voice.name, language: voice.lang }));
}

/** The one the settings mean by `selected`: an earlier version kept a voice by its name. */
export const voiceOf = (voices: readonly SystemVoice[], selected: string | undefined) =>
  voices.find((voice) => voice.id === selected || voice.name === selected);

/** The voice URI is stable across changes to the ordering of the system list. */
function localVoices() {
  const voices = typeof window !== "undefined" ? (window.speechSynthesis?.getVoices?.() ?? []) : [];
  return voices.filter(
    (voice, index) =>
      voice.localService &&
      voice.voiceURI &&
      voices.findIndex((v) => v.localService && v.voiceURI === voice.voiceURI) === index,
  );
}

/** Some system voices emit no word boundaries. Estimate positions using Unicode word
 * segments until the first reported boundary, which takes precedence for the whole utterance. */
function estimatedWords(text: string, rate: number, events: SpeechEvents) {
  let timer: ReturnType<typeof setTimeout> | undefined;
  let next: Iterator<Intl.SegmentData> | undefined;
  let finished = false;
  let paused = false;
  const stop = () => {
    clearTimeout(timer);
    finished = true;
  };
  const advance = () => {
    if (finished || paused || !next) return;
    let item = next.next();
    while (!item.done && !item.value.isWordLike) item = next.next();
    if (item.done) return stop();
    const { index, segment } = item.value;
    events.boundary(index, segment.length);
    timer = setTimeout(advance, Math.min(780, 220 + [...segment].length * 34) / rate);
  };
  return {
    start() {
      if (typeof Intl.Segmenter !== "function" || finished) return;
      next = new Intl.Segmenter(undefined, { granularity: "word" }).segment(text)[Symbol.iterator]();
      if (!paused) timer = setTimeout(advance, 120);
    },
    pause() {
      paused = true;
      clearTimeout(timer);
    },
    resume() {
      if (paused && !finished && next) timer = setTimeout(advance, 120);
      paused = false;
    },
    stop,
  };
}

/** The window's speech synthesizer, or null where there is none (a test, a webview without voices). */
export function systemSpeechEngine(): SpeechEngine | null {
  if (typeof window === "undefined" || !("speechSynthesis" in window)) return null;
  if (typeof SpeechSynthesisUtterance !== "function") return null;
  // Asked for at each call, not kept: the reader outlives whatever the window has for a synthesizer now.
  const synth = (): Synthesizer => window.speechSynthesis;
  let estimate: ReturnType<typeof estimatedWords> | undefined;
  return {
    speak: (text, rate, events) => {
      const utterance = new SpeechSynthesisUtterance(text);
      utterance.rate = rate;
      const selected = loadPrefs().readAloudVoice;
      if (selected) {
        const voice = localVoices().find((v) => v.voiceURI === selected || v.name === selected);
        // Never silently substitute a network voice for an explicitly local one.
        if (!voice) return events.error("voice-unavailable");
        utterance.voice = voice;
        utterance.lang = voice.lang;
      }
      estimate?.stop();
      const timing = estimatedWords(text, rate, events);
      estimate = timing;
      utterance.onstart = () => {
        events.start();
        timing.start();
      };
      utterance.onboundary = (event) => {
        if (event.name === "word") {
          timing.stop();
          events.boundary(event.charIndex, event.charLength ?? 0);
        }
      };
      utterance.onend = () => {
        timing.stop();
        events.end();
      };
      utterance.onerror = (event) => {
        timing.stop();
        events.error(event.error);
      };
      synth().speak(utterance);
    },
    // A cancel while paused leaves Chromium's queue paused; the resume clears that.
    cancel: () => {
      estimate?.stop();
      synth().cancel();
      synth().resume?.();
    },
    pause: () => {
      estimate?.pause();
      synth().pause?.();
    },
    resume: () => {
      estimate?.resume();
      synth().resume?.();
    },
  };
}

/** The voices of macOS, which the app speaks with. */
export function macSpeechEngine(): SpeechEngine {
  let estimate: ReturnType<typeof estimatedWords> | undefined;
  return {
    speak: (text, rate, events) => {
      estimate?.stop();
      const timing = estimatedWords(text, rate, events);
      estimate = timing;
      const spoken = systemVoiceSpeak(text, loadPrefs().readAloudVoice, rate, (told) => {
        if (told === "started") {
          events.start();
          timing.start();
        } else {
          timing.stop();
          if (told === "ended") events.end();
          else events.boundary(...told.word);
        }
      });
      spoken.then(
        (found) => {
          if (!found) events.error("voice-unavailable");
        },
        (error) => events.error(String(error)),
      );
    },
    cancel: () => {
      estimate?.stop();
      void systemVoiceAct("stop");
    },
    pause: () => {
      estimate?.pause();
      void systemVoiceAct("pause");
    },
    resume: () => {
      estimate?.resume();
      void systemVoiceAct("resume");
    },
  };
}

/** A web view built without voices, as WebKitGTK may be: reading is offered, and says that it could not. */
const voiceless: SpeechEngine = {
  speak: (_text, _rate, events) => events.error("voice-unavailable"),
  cancel: () => {},
  pause: () => {},
  resume: () => {},
};

/** The engine chosen in Settings for this window; null when reading is off or has no voice here. */
function chosenEngine() {
  const system = appSpeaks() ? macSpeechEngine() : (systemSpeechEngine() ?? (isTauri() ? voiceless : null));
  const sound = typeof window === "undefined" ? null : soundSpeechEngine(appVoice);
  return () => {
    const { readAloudEngine = "system" } = loadPrefs();
    if (readAloudEngine === "off") return null;
    return readAloudEngine === "system" ? system : sound;
  };
}

let shared: ReadAloud | null = null;

/** The window's reader: its side-by-side threads, the bar and every reply's button share one voice. */
export function readAloud() {
  shared ??= createReadAloud(chosenEngine(), {
    rate: () => loadPrefs().readAloudRate,
    skipCodeBlocks: () => loadPrefs().skipCodeBlocks,
    onRate: (rate) => void savePrefs({ readAloudRate: rate }),
  });
  return shared;
}

/** Whether to offer reading, as the choice in Settings stands now. */
export function useCanReadAloud() {
  useMediaPrefs();
  return readAloud().available;
}

export function useReadAloudState() {
  const reader = readAloud();
  return useSyncExternalStore(reader.subscribe, reader.state, reader.state);
}

/** A thread's spoken reply. Starting another stops the old one; leaving its thread stops the voice. */
export function useReadAloud() {
  const reader = readAloud();
  const owner = useId();
  const state = useReadAloudState();
  const available = useCanReadAloud();
  useEffect(() => () => reader.stop(owner), [reader, owner]);
  return {
    reading: state.owner === owner,
    read: available ? (text: string) => void reader.read(owner, text) : undefined,
    stop: () => reader.stop(owner),
  };
}
