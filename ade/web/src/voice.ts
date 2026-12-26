// Voice input for the composer: one recording at a time, from the mic button to text in the draft or a WAV file
// beside it. The engines live in ade/tauri/src/speech.rs; this is the state the composer shows, with the phases, error
// labels and limits of T3 Code's voice input. No DOM and no IPC imports here, so every path runs in a test.
import type { DictationEvent, DictationMode, DictationOptions, VoiceEngine } from "./media-ipc";

export type VoiceMode = DictationMode;
export type VoicePhase = "idle" | "preparing" | "recording" | "transcribing" | "error";

/** The codes speech.rs reports, with T3 Code's short labels. */
export const VOICE_ERRORS = {
  "microphone-blocked": "Mic blocked",
  "microphone-missing": "No mic found",
  "microphone-failed": "Mic failed",
  "speech-blocked": "Speech Recognition blocked",
  unavailable: "Voice input unavailable",
  "start-failed": "Could not start",
  "no-speech": "No speech heard",
  "transcription-failed": "Transcription failed",
  "cloud-failed": "Transcription failed",
  "environment-failed": "Transcription failed",
  interrupted: "Recording interrupted",
} as const;

export type VoiceErrorCode = keyof typeof VOICE_ERRORS;
export type VoiceError = { code: VoiceErrorCode; label: string; message: string };

/** A recording ends by itself after five minutes, as in T3 Code. */
export const MAX_RECORDING_MS = 5 * 60_000;
/** "No speech heard" is a note, not a failure: it goes away by itself. */
export const NO_SPEECH_CLEAR_MS = 2500;
/** The bars of the level meter. */
export const LEVEL_BARS = 24;

/** Turns `code: message` from a rejected start, an error event, or anything thrown into a code, label and sentence. */
export function voiceError(raw: unknown): VoiceError {
  let code = "";
  let message = "";
  if (raw && typeof raw === "object" && "code" in raw && typeof raw.code === "string") {
    code = raw.code;
    message = "message" in raw && typeof raw.message === "string" ? raw.message : "";
  } else {
    const text = raw instanceof Error ? raw.message : String(raw);
    const colon = text.indexOf(": ");
    if (colon > 0 && Object.hasOwn(VOICE_ERRORS, text.slice(0, colon))) {
      code = text.slice(0, colon);
      message = text.slice(colon + 2);
    } else {
      message = text;
    }
  }
  const known = (Object.hasOwn(VOICE_ERRORS, code) ? code : "start-failed") as VoiceErrorCode;
  const label = VOICE_ERRORS[known];
  return { code: known, label, message: message.trim() || label };
}

/** The level history with `level` appended: the last `size` values, each within 0 to 1. */
export function pushLevel(levels: number[], level: number, size = LEVEL_BARS) {
  const value = Number.isNaN(level) ? 0 : Math.min(1, Math.max(0, level));
  return [...levels, value].slice(-size);
}

/** `voice-YYYYMMDD-HHMMSS.wav` in local time. */
export function recordingName(date: Date) {
  const pad = (value: number) => String(value).padStart(2, "0");
  const day = `${date.getFullYear()}${pad(date.getMonth() + 1)}${pad(date.getDate())}`;
  return `voice-${day}-${pad(date.getHours())}${pad(date.getMinutes())}${pad(date.getSeconds())}.wav`;
}

const CLOSING = /^[.,;:!?)\]}%…]/;
const OPENING = /[([{"'“‘]$/;

/** What to put between `start` and `end` of `draft` for a transcript: the words, with a space where they would
 * otherwise run into the text around them. */
export function transcriptInsertion(draft: string, start: number, end: number, transcript: string) {
  const words = transcript.trim().replace(/\s+/g, " ");
  if (!words) return "";
  const before = draft.slice(0, start);
  const after = draft.slice(end);
  const lead = before && !/\s$/.test(before) && !OPENING.test(before) && !CLOSING.test(words) ? " " : "";
  const trail = after && !/^\s/.test(after) && !CLOSING.test(after) ? " " : "";
  return lead + words + trail;
}

/** The speech commands, as the controller uses them. */
export type VoiceIpc = {
  start(options: DictationOptions, onEvent: (event: DictationEvent) => void): Promise<void>;
  stop(): Promise<void>;
  cancel(): Promise<void>;
  audio(): Promise<ArrayBuffer>;
};

/** Where the result of one recording goes: the composer that started it. */
export type VoiceSink = {
  prepare?(text: string): { text: string; clean?: () => Promise<string> };
  text(text: string): void;
  audio(file: File): void;
};

export type Clock = {
  now(): number;
  /** Runs `run` after `ms`; the result cancels it. */
  after(ms: number, run: () => void): () => void;
};

export type VoiceState = {
  skipCleanup?: () => void;
  phase: VoicePhase;
  mode: VoiceMode;
  engine: string | null;
  /** The words heard so far, from an engine that reports them live. */
  partial: string;
  levels: number[];
  startedAt: number | null;
  error: VoiceError | null;
};

export type VoiceController = {
  state(): VoiceState;
  subscribe(listener: () => void): () => void;
  /** Starts a recording unless one runs. Resolves once the engine has answered or the recording is over. Never
   * rejects: a refusal becomes the `error` phase. */
  start(
    mode: VoiceMode,
    sink: VoiceSink,
    options?: { engine?: string | null; language?: string | null },
  ): Promise<void>;
  /** Ends the recording and asks for its result. */
  stop(): Promise<void>;
  /** Drops the recording and its result. */
  cancel(): Promise<void>;
  /** Ends the recording and resolves once its result is in the sink, so Send can include it. */
  finish(): Promise<void>;
  /** Clears a shown error. */
  dismiss(): void;
  active(): boolean;
};

/** Why a start asked for from outside the mic button, such as the composer's `/voice`, began no recording. */
export type DictationRefusal = "unavailable" | "disabled" | "busy" | "failed";

/** How such a start went. A refusal carries a sentence for the user; `code` is there when an engine gave one. */
export type DictationStart =
  | { started: true }
  | { started: false; reason: DictationRefusal; message: string; code?: VoiceErrorCode };

/** The sentences of the refusals no engine words. */
export const DICTATION_REFUSALS = {
  unavailable: "Voice input is not available on this device.",
  disabled: "The composer cannot take voice input right now.",
  busy: "Voice input is recording in another thread. Stop it first.",
} as const;

/** Why no engine can hear the user: the reason of the engine the user chose, else of the last one of this device,
 * which is the one a start without a choice would name (speech.rs, `choose`). */
export function unavailableReason(
  engines: (Pick<VoiceEngine, "id" | "reason"> & Partial<Pick<VoiceEngine, "kind">>)[],
  chosen: string,
) {
  const reasons = engines.map(({ id, kind, reason }) => ({ id, kind, reason: reason?.trim() || null }));
  const own = reasons.find((engine) => engine.id === chosen)?.reason;
  return own ?? reasons.findLast((engine) => engine.reason && (engine.kind ?? "local") === "local")?.reason ?? null;
}

/** What a start from outside the button needs of the composer that asks. */
export type DictationRequest = {
  voice: Pick<VoiceController, "active" | "state" | "dismiss">;
  /** The composer takes no input now. */
  disabled: boolean;
  /** Whether the recording that runs, if one does, is this composer's own. */
  mine(): boolean;
  /** Whether any engine can hear the user now. */
  available(): Promise<boolean>;
  /** Why none can, for the refusal. */
  why(): Promise<string | null>;
  /** Starts this composer's recording and resolves once the app has answered. */
  begin(): Promise<void>;
};

const refused = (reason: keyof typeof DICTATION_REFUSALS): DictationStart => ({
  started: false,
  reason,
  message: DICTATION_REFUSALS[reason],
});

/** Starts voice input for a command instead of a click. It never rejects and never writes to the draft: the words
 * reach the sink only when a recording ends well, so whatever is refused here leaves the draft as it was. */
export async function requestDictation(request: DictationRequest): Promise<DictationStart> {
  const { voice } = request;
  if (request.disabled) return refused("disabled");
  // One microphone: its own dictation goes on, anything else that records must end first.
  const running = (): DictationStart =>
    request.mine() && voice.state().mode === "transcribe" ? { started: true } : refused("busy");
  if (voice.active()) return running();
  if (!(await request.available().catch(() => false))) {
    const reason = await request.why().catch(() => null);
    return { started: false, reason: "unavailable", message: reason?.trim() || DICTATION_REFUSALS.unavailable };
  }
  // The answer took a moment, in which another composer may have started.
  if (voice.active()) return running();
  voice.dismiss();
  try {
    await request.begin();
  } catch (thrown) {
    const failure = voiceError(thrown);
    return { started: false, reason: "failed", code: failure.code, message: failure.message };
  }
  const { phase, error } = voice.state();
  if (phase !== "error" || !error) return { started: true };
  const reason = error.code === "unavailable" ? "unavailable" : "failed";
  return { started: false, reason, code: error.code, message: error.message };
}

const systemClock: Clock = {
  now: () => Date.now(),
  after: (ms, run) => {
    const timer = setTimeout(run, ms);
    return () => clearTimeout(timer);
  },
};

const idle: VoiceState = {
  phase: "idle",
  mode: "transcribe",
  engine: null,
  partial: "",
  levels: [],
  startedAt: null,
  error: null,
};

export function createVoiceController(ipc: VoiceIpc, clock: Clock = systemClock): VoiceController {
  let state = idle;
  const listeners = new Set<() => void>();
  /** Counts recordings, so events of an earlier one are dropped. */
  let session = 0;
  let sink: VoiceSink | null = null;
  let stopLimit = () => {};
  let stopNote = () => {};
  /** The WAV or optional transcript cleanup in progress. Stopped waits for it. */
  let pending: Promise<void> | null = null;
  let stopping = false;
  const waiters: (() => void)[] = [];

  const set = (next: VoiceState) => {
    state = next;
    for (const listener of listeners) listener();
  };
  const active = () => state.phase === "preparing" || state.phase === "recording" || state.phase === "transcribing";
  const end = (next: VoiceState) => {
    stopLimit();
    sink = null;
    set(next);
    for (const done of waiters.splice(0)) done();
  };
  const fail = (raw: unknown) => {
    const error = voiceError(raw);
    end({ ...idle, phase: "error", mode: state.mode, error });
    stopNote();
    if (error.code === "no-speech") {
      const shown = session;
      stopNote = clock.after(NO_SPEECH_CLEAR_MS, () => {
        if (session === shown && state.phase === "error") set(idle);
      });
    }
  };
  const stop = async () => {
    if (stopping || (state.phase !== "preparing" && state.phase !== "recording")) return;
    stopping = true;
    stopLimit();
    await ipc.stop().catch(fail);
  };

  const onEvent = (mine: number, event: DictationEvent) => {
    if (mine !== session || !active()) return;
    switch (event.kind) {
      case "started":
        stopLimit = clock.after(MAX_RECORDING_MS, () => void stop());
        return set({ ...state, phase: "recording", engine: event.engine, startedAt: clock.now() });
      case "level":
        return set({ ...state, levels: pushLevel(state.levels, event.level) });
      case "partial":
        return set({ ...state, partial: event.text });
      case "transcribing":
        return set({ ...state, phase: "transcribing", levels: [] });
      case "final": {
        const text = event.text.trim();
        const target = sink;
        if (!text || !target) return;
        const prepared = target.prepare?.(text) ?? { text };
        if (!prepared.clean) {
          if (prepared.text) target.text(prepared.text);
          return;
        }
        let skip!: () => void;
        const skipped = new Promise<string>((resolve) => {
          skip = () => resolve(prepared.text);
        });
        set({ ...state, phase: "transcribing", skipCleanup: skip });
        pending = Promise.race([skipped, prepared.clean().catch(() => prepared.text)]).then((result) => {
          if (mine === session && active() && result.trim()) target.text(result);
        });
        return;
      }
      case "audio": {
        const target = sink;
        const { name } = event;
        // The bytes come by a second command; `stopped` waits for them, so `finish` resolves with the file attached.
        pending = ipc.audio().then(
          (bytes) => target?.audio(new File([bytes], name, { type: "audio/wav" })),
          (error: unknown) => {
            if (mine === session) fail(`transcription-failed: ${String(error)}`);
          },
        );
        return;
      }
      case "error":
        return fail(event);
      case "stopped": {
        if (!pending) return end(idle);
        const arriving = pending;
        pending = null;
        void arriving.then(() => {
          if (mine === session && active()) end(idle);
        });
        return;
      }
    }
  };

  return {
    state: () => state,
    subscribe: (listener) => {
      listeners.add(listener);
      return () => void listeners.delete(listener);
    },
    active,
    start: async (mode, target, options = {}) => {
      if (active()) return;
      stopNote();
      const mine = ++session;
      sink = target;
      pending = null;
      stopping = false;
      set({ ...idle, phase: "preparing", mode });
      const over = new Promise<void>((resolve) => waiters.push(resolve));
      const request = { mode, engine: options.engine ?? null, language: options.language ?? null };
      try {
        await Promise.race([over, ipc.start(request, (event) => onEvent(mine, event))]);
      } catch (error) {
        if (mine === session) fail(error);
      }
    },
    stop,
    cancel: async () => {
      if (!active()) return;
      // A new number makes every later event of this recording stale.
      session++;
      end(idle);
      await ipc.cancel().catch(() => {});
    },
    finish: async () => {
      if (!active()) return;
      const done = new Promise<void>((resolve) => waiters.push(resolve));
      await stop();
      await done;
    },
    dismiss: () => {
      if (state.phase !== "error") return;
      stopNote();
      set(idle);
    },
  };
}
