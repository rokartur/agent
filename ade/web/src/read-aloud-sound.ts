// Reading aloud with a voice whose sound the app makes: a local model or a cloud provider (ade/tauri/src/speech/
// reading.rs). Each piece of a reply comes as a WAV and plays in an audio element, which keeps the pitch at any speed.
// The next piece is asked for while one plays. The last ones are kept, so a jump back to a word, or another speed, is
// neither waited nor paid for twice.
import { msg } from "./internationalization";
import { readAloudModels, readAloudSpeak, readAloudStop, voiceCloud } from "./media-ipc";
import { loadPrefs, type ReadingChoice } from "./media-prefs";
import type { SpeechEngine, SpeechEvents } from "./read-aloud";

/** The error of a voice that is not set up: the user is led to where it is, so the reader has nothing to say. */
export const NOT_SET_UP = "not-set-up";
/** What a device reads with once local voices are chosen, until another is. */
export const DEFAULT_LOCAL_VOICE = "kokoro-82m";
const SET_UP = msg("Set up reading aloud in Settings → Voice.");
/** Pieces kept; one is a few sentences, under 2 MB. */
const KEPT = 24;
/** How often the word that sounds is looked for. */
const LOOK = 60;

/** What makes the sound. */
export type VoiceSource = {
  /** Tells one choice of a voice from another. */
  choice(): string;
  /** Rejects when the voice chosen cannot read, asked before a reading starts; with `NOT_SET_UP` as its message when
   * the user was led to Settings instead. */
  ready(): Promise<void>;
  say(reading: string, text: string): Promise<ArrayBuffer>;
  stop(reading: string): void;
};

type Player = Pick<
  HTMLAudioElement,
  "src" | "playbackRate" | "defaultPlaybackRate" | "currentTime" | "duration" | "play" | "pause"
> & {
  onloadedmetadata: unknown;
  onplaying: unknown;
  onended: unknown;
  onerror: unknown;
};

type Sound = { reading: string; url?: string; made: Promise<string> };

/** The words of `text`, and where each starts as a part of the whole sound: a voice takes longer over a longer word
 * and rests after a comma or a sentence. */
export function spokenWords(text: string) {
  const words: { index: number; length: number; start: number }[] = [];
  if (typeof Intl.Segmenter !== "function") return words;
  let weight = 0;
  for (const { index, segment, isWordLike } of new Intl.Segmenter(undefined, { granularity: "word" }).segment(text)) {
    if (isWordLike) {
      words.push({ index, length: segment.length, start: weight });
      weight += [...segment].length + 1;
    } else if (/[.!?…。！？\n]/.test(segment)) weight += 6;
    else if (/[,;:，；：—–]/.test(segment)) weight += 3;
  }
  // The rest after the last word is not part of the sound.
  const spoken = words.length ? words.at(-1)!.start + words.at(-1)!.length + 1 : 1;
  return words.map((word) => ({ ...word, start: word.start / Math.max(spoken, 1) }));
}

const said = (error: unknown) => (error instanceof Error ? error.message : String(error));

export function soundSpeechEngine(source: VoiceSource, player: () => Player = () => new Audio()): SpeechEngine {
  const sounds = new Map<string, Sound>();
  let audio: Player | undefined;
  /** The page's name for the reading that runs, and whether its voice can read. */
  let reading = "";
  let ready: Promise<void> | undefined;
  /** Counts pieces, so a sound that arrives late is not played. */
  let token = 0;
  let paused = false;
  let timer: ReturnType<typeof setInterval> | undefined;

  const key = (text: string) => `${source.choice()}\n${text}`;
  const drop = (at: string) => {
    const url = sounds.get(at)?.url;
    if (url) URL.revokeObjectURL(url);
    sounds.delete(at);
  };
  const sound = (text: string) => {
    const at = key(text);
    const kept = sounds.get(at);
    if (kept) {
      sounds.delete(at);
      sounds.set(at, kept);
      return kept;
    }
    reading ||= crypto.randomUUID();
    const mine = reading;
    ready ??= source.ready();
    const made: Sound = {
      reading: mine,
      made: ready
        .then(() => source.say(mine, text))
        .then((wav) => (made.url = URL.createObjectURL(new Blob([wav], { type: "audio/wav" })))),
    };
    made.made.catch(() => {
      if (sounds.get(at) === made) sounds.delete(at);
    });
    sounds.set(at, made);
    for (const old of [...sounds.keys()].slice(0, -KEPT)) drop(old);
    return made;
  };
  const quiet = () => {
    token++;
    clearInterval(timer);
    audio?.pause();
  };
  const done = () => {
    quiet();
    if (!reading) return;
    source.stop(reading);
    // What was still being made comes to nothing.
    for (const [at, one] of sounds) if (!one.url) sounds.delete(at);
    reading = "";
    ready = undefined;
  };
  const start = (events: SpeechEvents, mine: number) =>
    void audio?.play().catch((error: unknown) => {
      if (mine === token && !paused) events.error("audio", said(error));
    });
  let resume = () => {};
  /** Tells a sound that is on its way of a new speed. */
  let live = (_rate: number) => {};

  const play = (url: string, text: string, rate: number, events: SpeechEvents, from: number, mine: number) => {
    const element = (audio ??= player());
    const words = spokenWords(text);
    let at = -1;
    const look = () => {
      const part = element.currentTime / element.duration;
      const next = words.findLastIndex((word) => word.start <= part);
      if (next === at || next < 0) return;
      at = next;
      events.boundary(words[at].index, words[at].length);
    };
    element.onloadedmetadata = () => {
      const first = words.findLast((word) => word.index <= from);
      if (mine === token && from > 0 && first && Number.isFinite(element.duration))
        element.currentTime = first.start * element.duration;
    };
    element.onplaying = () => {
      if (mine !== token) return;
      events.start();
      clearInterval(timer);
      timer = setInterval(look, LOOK);
    };
    element.onended = () => {
      if (mine !== token) return;
      clearInterval(timer);
      events.end();
    };
    element.onerror = () => {
      if (mine === token) events.error("audio");
    };
    element.src = url;
    // Loading a sound sets the speed back to the default one.
    element.defaultPlaybackRate = rate;
    element.playbackRate = rate;
    resume = () => start(events, mine);
    if (!paused) resume();
  };

  return {
    speak: (text, rate, events, from = 0) => {
      quiet();
      const mine = token;
      paused = false;
      resume = () => {};
      let speed = rate;
      live = (next) => (speed = next);
      sound(text).made.then(
        (url) => {
          if (mine === token) play(url, text, speed, events, from, mine);
        },
        (error: unknown) => {
          if (mine !== token) return;
          const message = said(error);
          events.error(message === NOT_SET_UP ? NOT_SET_UP : "synthesis-failed", message);
        },
      );
    },
    cancel: done,
    pause: () => {
      paused = true;
      clearInterval(timer);
      audio?.pause();
    },
    resume: () => {
      paused = false;
      resume();
    },
    sound: {
      here: (text) => !!sounds.get(key(text))?.url,
      prepare: (text) => void sound(text),
      rate: (rate) => {
        live(rate);
        if (!audio) return;
        audio.defaultPlaybackRate = rate;
        audio.playbackRate = rate;
      },
      done,
    },
  };
}

/** The voice chosen in Settings: a local model of this device, or a cloud provider with its key. */
export const appVoice: VoiceSource = {
  choice: () => {
    const { engine, model, voice } = chosen();
    return [engine, model, voice].join("\n");
  },
  ready: async () => {
    const { engine, model } = chosen();
    const set =
      engine === "local"
        ? (await readAloudModels()).models.some((one) => one.id === model && one.state === "installed")
        : (await voiceCloud()).providers.some((one) => one.id === engine && one.key !== "none");
    if (set) return;
    // A thread's own window has no Settings to open.
    if (window.location.hash.startsWith("#/pop-out")) throw new Error(SET_UP);
    window.location.hash = "/settings/voice#read-aloud";
    throw new Error(NOT_SET_UP);
  },
  say: (reading, text) => {
    const { engine, model, voice } = chosen();
    return readAloudSpeak({ reading, engine, model: model ?? null, voice: voice ?? null, text });
  },
  stop: (reading) => void readAloudStop(reading).catch(() => {}),
};

function chosen(): { engine: string; model?: string; voice?: string } {
  const { readAloudEngine = "system", readAloudChoices } = loadPrefs();
  const own = readAloudChoices?.[readAloudEngine];
  return { engine: readAloudEngine, ...own, ...(readAloudEngine === "local" && { model: localModel(own) }) };
}

/** The local model to read with. */
export const localModel = (choice?: ReadingChoice) => choice?.model ?? DEFAULT_LOCAL_VOICE;
