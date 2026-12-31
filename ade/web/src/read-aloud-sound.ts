// Reading aloud with a voice whose sound the app makes: a local model or a cloud provider (ade/host/src/speech/
// reading.rs). Each piece of a reply comes as a WAV and plays in an audio element, which keeps the pitch at any speed.
// The next piece is asked for while one plays. The last ones are kept, so a jump back to a word, or another speed, is
// neither waited nor paid for twice.
import { msg } from "./internationalization";
import { readAloudModels, readAloudSpeak, readAloudStop, readAloudWords, voiceCloud } from "./media-ipc";
import { loadPrefs, type ReadingChoice } from "./media-prefs";
import type { SpeechEngine, SpeechEvents } from "./read-aloud";
import { spelling, spokenWords, wordStarts, type SpokenWord, type WordTime } from "./read-aloud-words";

/** The error of a voice that is not set up: the user is led to where it is, so the reader has nothing to say. */
export const NOT_SET_UP = "not-set-up";
/** What a device reads with once local voices are chosen, until another is. */
export const DEFAULT_LOCAL_VOICE = "kokoro-82m";
const SET_UP = msg("Set up reading aloud in Settings → Voice.");
const NO_SOUND = msg("The sound does not play. Check the sound output of this computer and try again.");
/** Pieces kept; one is a few sentences, under 2 MB. */
const KEPT = 24;
/** How often the word that sounds is looked for. */
const LOOK = 60;
/** How long a sound that plays may stay at one place, in milliseconds. Opening the output of a computer without a
 * working sound device can hang for minutes, and the web view says nothing of it. */
const STUCK = 10_000;
/** How long a reading that starts amid a piece waits for the places of its words, in milliseconds. */
const PLACING = 3000;

/** What makes the sound. */
export type VoiceSource = {
  /** Tells one choice of a voice from another. */
  choice(): string;
  /** Rejects when the voice chosen cannot read, asked before a reading starts; with `NOT_SET_UP` as its message when
   * the user was led to Settings instead. */
  ready(): Promise<void>;
  say(reading: string, text: string): Promise<ArrayBuffer>;
  /** When each of `words`, spelled for the word timing model, is heard in `sound`; null without that model. */
  words(reading: string, words: string[], sound: Blob): Promise<readonly WordTime[] | null>;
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

type Sound = {
  url?: string;
  made: Promise<string>;
  wav?: Blob;
  words: SpokenWord[];
  /** When the words are heard, null for one that is estimated; missing until the word timing has told. */
  times?: (WordTime | null)[];
  placing?: Promise<void>;
};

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
    reading ||= crypto.randomUUID();
    const kept = sounds.get(at);
    if (kept) {
      sounds.delete(at);
      sounds.set(at, kept);
      return kept;
    }
    const mine = reading;
    ready ??= source.ready();
    const made: Sound = {
      words: spokenWords(text),
      made: ready
        .then(() => source.say(mine, text))
        .then((sound) => {
          made.wav = new Blob([sound], { type: "audio/wav" });
          if (mine === reading) void place(text, made);
          return (made.url = URL.createObjectURL(made.wav));
        }),
    };
    made.made.catch(() => {
      if (sounds.get(at) === made) sounds.delete(at);
    });
    sounds.set(at, made);
    for (const old of [...sounds.keys()].slice(0, -KEPT)) drop(old);
    return made;
  };
  /** Finds the words of `one`. What failed or had no model is asked again when the sound plays again: the model may
   * have come since. */
  const place = (text: string, one: Sound) => {
    if (one.times || !one.wav) return Promise.resolve();
    const spelled = one.words.map(({ index, length }) => spelling(text.slice(index, index + length)));
    const asked = spelled.filter(Boolean);
    if (!asked.length) return Promise.resolve();
    if (one.placing) return one.placing;
    const placing = source
      .words(reading, asked, one.wav)
      .then(
        (found) => {
          if (found?.length !== asked.length) return;
          let next = 0;
          one.times = spelled.map((word) => (word ? found[next++]! : null));
        },
        () => {},
      )
      .finally(() => {
        if (one.placing === placing) one.placing = undefined;
      });
    return (one.placing = placing);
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
    // What was still being made, or its words found, comes to nothing: the next reading asks for its own.
    for (const [at, one] of sounds) {
      one.placing = undefined;
      if (!one.url) sounds.delete(at);
    }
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

  const play = (url: string, one: Sound, rate: number, events: SpeechEvents, from: number, mine: number) => {
    const element = (audio ??= player());
    const { words } = one;
    let at = -1;
    // The times may come while it plays, and then the estimate gives way to them.
    const starts = () => wordStarts(words, element.duration, one.times);
    let [seen, place, still] = [0, 0, 0];
    const look = () => {
      // One look counts at most a second: a computer that slept has not waited for the sound.
      still = element.currentTime === place ? still + Math.min(performance.now() - seen, 1_000) : 0;
      [seen, place] = [performance.now(), element.currentTime];
      if (still >= STUCK) return events.error("audio", NO_SOUND);
      const next = starts().findLastIndex((start) => start <= element.currentTime);
      if (next === at || next < 0) return;
      at = next;
      events.boundary(words[at].index, words[at].length);
    };
    element.onloadedmetadata = () => {
      const first = words.findLastIndex((word) => word.index <= from);
      if (mine === token && from > 0 && first >= 0 && Number.isFinite(element.duration))
        element.currentTime = starts()[first]!;
    };
    element.onplaying = () => {
      if (mine !== token) return;
      events.start();
      [seen, place, still] = [performance.now(), element.currentTime, 0];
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
      const one = sound(text);
      one.made.then(
        async (url) => {
          if (mine !== token) return;
          const placed = place(text, one);
          if (from > 0) await Promise.race([placed, new Promise((resolve) => setTimeout(resolve, PLACING))]);
          if (mine === token) play(url, one, speed, events, from, mine);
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
  words: readAloudWords,
  stop: (reading) => void readAloudStop(reading).catch(() => {}),
};

function chosen(): { engine: string; model?: string; voice?: string } {
  const { readAloudEngine = "system", readAloudChoices } = loadPrefs();
  const own = readAloudChoices?.[readAloudEngine];
  return { engine: readAloudEngine, ...own, ...(readAloudEngine === "local" && { model: localModel(own) }) };
}

/** The local model to read with. */
export const localModel = (choice?: ReadingChoice) => choice?.model ?? DEFAULT_LOCAL_VOICE;
