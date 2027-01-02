// The composer's voice input: a mic button, and while it records a meter, the words heard so far and the time. The
// words go into the draft at the cursor when the recording ends; Escape drops it; Send while it records ends it,
// adds its words and sends them (T3 Code's voice input, with the engines of ade/host/src/speech.rs). The composer's
// `/voice` starts the same recording through the controls' ref, with the CLI's keys: Enter ends it and leaves the
// words in the draft, Esc or Ctrl+C drops it. Given a `target`, the same controls stand under an agent's question and
// write into its answer instead: only into the field the recording started in, and never into the message.
import { Button, buttonClass } from "@rokartur/ui/button";
import { insertText, matchesHotkey, usePromptInput } from "@rokartur/ui/prompt-input";
import { useQuery } from "@tanstack/react-query";
import { cn } from "cn";
import {
  Fragment,
  useEffect,
  useId,
  useImperativeHandle,
  useMemo,
  useContext,
  useRef,
  useState,
  useSyncExternalStore,
  type Ref,
} from "react";
import { createPortal } from "react-dom";
import { msg, translate, useTranslation } from "./internationalization";
import { Icon, ToolbarGlyph } from "./icon";
import { formatDuration } from "./media";
import {
  dictationAudio,
  dictationAvailable,
  dictationCancel,
  dictationStart,
  dictationStop,
  mediaOpenPrivacy,
  voiceCleanup,
  voiceStatus,
  type PrivacyPane,
} from "./media-ipc";
import { awayEngine, cloudEngine, transcriptWords } from "./voice-filler";
import { correctSpeech, dictionary, speechHints, SpeechProject } from "./speech-dictionary";
import { DEFAULT_OPENROUTER_MODEL, loadPrefs, useMediaPrefs, type MediaPrefs } from "./media-prefs";
import { Tip } from "./tooltip";
import { VoiceMound } from "./voice-mound";
import { isMac } from "./browser-keys";
import { platformContext } from "./keys-context";
import { browserAudio, browserRecorderAvailable } from "./browser-audio";
import {
  DICTATION_REFUSALS,
  LEVEL_BARS,
  createVoiceController,
  requestDictation,
  transcriptInsertion,
  unavailableReason,
  type DictationStart,
  type VoiceController,
  type VoiceError,
  type VoiceErrorCode,
  type VoiceMode,
  type VoicePhase,
  type VoiceSink,
  type VoiceState,
} from "./voice";
import { recordingTurn, type RecordingTurn } from "./voice-windows";

export type { DictationRefusal, DictationStart } from "./voice";

/** T3 Code's `composer.dictation` key. */
export const DICTATION_SHORTCUT = "Mod+Shift+D";

let shared: VoiceController | null = null;
/** The app has one microphone, and each of its windows a controller. */
let turn: RecordingTurn | null = null;
const recordsElsewhere = () => !!turn?.elsewhere();
const subscribeElsewhere = (listener: () => void) => turn?.subscribe(listener) ?? (() => {});
/** The composer, or dialog, whose recording runs. */
let holder: string | null = null;
let generation = 0;
let starting: Promise<void> = Promise.resolve();
let clearHeld: (() => void) | undefined;
/** The project of the recording that starts, for its words. */
let speaking: string | undefined;

// T3's auto mode treats a 300 ms press as push-to-talk. macOS can omit KeyD's
// keyup under Command, so releasing any chord modifier also ends the press.
export function pressDictation(event: KeyboardEvent, toggle: () => void) {
  if (event.repeat || event.isComposing) return;
  const before = generation;
  const mode = loadPrefs().voiceShortcutMode;
  const since = performance.now();
  clearHeld?.();
  toggle();
  if (mode === "toggle" || before === generation) return;
  const current = generation;
  const release = (up?: KeyboardEvent) => {
    if (
      up &&
      (up.code || up.key) !== (event.code || event.key) &&
      !(up.key === "Meta" && event.metaKey) &&
      !(up.key === "Control" && event.ctrlKey) &&
      !(up.key === "Shift" && event.shiftKey) &&
      !(up.key === "Alt" && event.altKey)
    )
      return;
    clearHeld?.();
    if (mode === "hold" || performance.now() - since >= 300) {
      void starting.then(() => {
        if (generation === current) return voiceInput().stop();
      });
    }
  };
  const blur = () => release();
  window.addEventListener("keyup", release, true);
  window.addEventListener("blur", blur);
  clearHeld = () => {
    window.removeEventListener("keyup", release, true);
    window.removeEventListener("blur", blur);
    clearHeld = undefined;
  };
}

/** The window's voice input, shared by its composers and the audio recorder. */
export function voiceInput() {
  shared ??= platformContext().isWeb ? createVoiceController(browserAudio()) : deviceVoice();
  return shared;
}

function deviceVoice() {
  const own = (turn = recordingTurn("ade-voice-input"));
  const voice = createVoiceController({
    start: async (options, onEvent) => {
      const prefs = loadPrefs();
      if (options.mode === "transcribe" && prefs.voiceEngine === "off")
        throw new Error("unavailable: " + msg("Transcription is turned off."));
      // The app ends a running recording for a new one, so another window's is asked about first.
      if (!(await own.take())) throw new Error("start-failed: " + DICTATION_REFUSALS.busy);
      return dictationStart(
        {
          ...options,
          translate: options.mode === "transcribe" && prefs.speechTranslateToEnglish,
          acceleration: prefs.speechAcceleration,
          unload_timeout: prefs.speechModelUnloadTimeout,
          streaming: prefs.speechStreaming,
          microphones: prefs.voiceMicrophones,
          silence_filtering: prefs.speechSilenceFiltering !== false,
          ...(cloudEngine(options.engine) && {
            words: speechHints(speaking),
            cloud_model: prefs.voiceOpenRouterModel ?? DEFAULT_OPENROUTER_MODEL,
          }),
        },
        onEvent,
      );
    },
    stop: () => own.whenTaken(dictationStop),
    cancel: () => own.whenTaken(dictationCancel),
    audio: dictationAudio,
  });
  voice.subscribe(() => {
    if (!voice.active()) own.release();
  });
  return voice;
}

/** Starts a recording for `owner`; while it runs, the other composers show a busy microphone. Resolves once the app
 * has answered the start, and never rejects: a refused start is the controller's `error` phase. */
export function startVoice(owner: string, mode: VoiceMode, sink: VoiceSink, project?: string): Promise<void> {
  const voice = voiceInput();
  if (voice.active() || recordsElsewhere()) return Promise.resolve();
  clearHeld?.();
  generation++;
  holder = owner;
  speaking = project;
  const prefs = loadPrefs();
  const engine = prefs.voiceEngine;
  let language = "auto";
  if (mode === "transcribe" && prefs.speechRemoveFillerWords !== false && !platformContext().isWeb) {
    void voiceStatus().then(
      (current) => {
        language = current.model.includes(".en") ? "en" : current.language;
      },
      () => {},
    );
  }
  const target: VoiceSink = {
    audio: sink.audio,
    text: sink.text,
    prepare: (raw) => {
      const actual = voice.state().engine;
      const model = prefs.speechPostProcessingModelSelection;
      const cue = prefs.speechCorrectionWord ?? "";
      const eligible = actual === "whisper" || actual === "fake" || actual === "apple" || awayEngine(actual);
      const clean = eligible && !!model && !platformContext().isWeb;
      const text = transcriptWords(
        raw,
        actual,
        language,
        prefs.speechRemoveFillerWords !== false,
        cue,
        clean,
        (words) => correctSpeech(words, dictionary(), project ? dictionary(project) : []),
      );
      if (!clean || !model || !text) return { text };
      return {
        text,
        clean: () =>
          voiceCleanup(
            model,
            text,
            prefs.speechPostProcessingPrompt ?? "Correct punctuation and spelling without changing meaning.",
            cue,
          ),
      };
    },
  };
  starting = voice.start(mode, target, { engine: engine === "auto" ? null : engine });
  return starting;
}

/** Whether the running recording, if any, was started by `owner`. */
export const holdsVoice = (owner: string) => holder === owner;

/** The recording's state as `owner` sees it: its own recording, or an idle one that is `busy` elsewhere. */
export function useVoice(owner: string) {
  const voice = voiceInput();
  const state = useSyncExternalStore(voice.subscribe, voice.state, voice.state);
  const elsewhere = useSyncExternalStore(subscribeElsewhere, recordsElsewhere, recordsElsewhere);
  const mine = holder === owner && state.phase !== "idle";
  return { voice, mine, state, busy: !mine && (elsewhere || voice.active()) };
}

const RETRIABLE: VoiceErrorCode[] = [
  "transcription-failed",
  "start-failed",
  "microphone-failed",
  "interrupted",
  "cloud-failed",
  "environment-failed",
];
/** Where the recording was to go is the user's own choice: that it failed there, and what to do, is said in full. */
const NAMED: VoiceErrorCode[] = ["cloud-failed", "environment-failed"];

/** A level as the height of its bar, in percent: quiet speech still shows, loud speech does not clip early. */
export function barHeight(level: number) {
  return Math.round(12 + 88 * Math.min(1, Math.max(0, level)) ** 0.75);
}

/** The level history as bars, newest on the right. With reduced motion a steady dot stands in for it. */
export function LevelMeter({ levels, className }: { levels: number[]; className?: string }) {
  const quiet = Array.from({ length: Math.max(0, LEVEL_BARS - levels.length) }, () => 0);
  const bars = [...quiet, ...levels.slice(-LEVEL_BARS)];
  return (
    <span aria-hidden className={cn("flex h-4 items-center", className)}>
      <span className="flex h-full items-center gap-[3px] in-data-[reduced-motion=true]:hidden">
        {bars.map((level, ix) => (
          <span key={ix} className="w-0.5 rounded-full bg-current" style={{ height: `${barHeight(level)}%` }} />
        ))}
      </span>
      <span className="hidden size-2 rounded-full bg-current in-data-[reduced-motion=true]:inline-block" />
    </span>
  );
}

const glyph = "size-4 shrink-0";

export function VoiceButton({
  phase,
  busy = false,
  disabled = false,
  shortcut,
  onClick,
}: {
  phase: VoicePhase;
  /** Another composer, of this window or another, is recording. */
  busy?: boolean;
  disabled?: boolean;
  shortcut?: string | false;
  onClick: () => void;
}) {
  const t = useTranslation();
  const recording = phase === "preparing" || phase === "recording";
  const label =
    phase === "transcribing"
      ? t("Transcribing voice input")
      : recording
        ? t("Stop voice input")
        : t("Start voice input");
  return (
    <Tip
      label={recording ? t("Stop voice input. Esc discards the recording") : label}
      keys={shortcut && !recording ? shortcut.toLowerCase() : undefined}
    >
      <button
        type="button"
        aria-label={label}
        title={busy ? t("Voice input is recording in another thread") : undefined}
        aria-pressed={recording}
        disabled={disabled || busy || phase === "transcribing"}
        onClick={onClick}
        className={cn(
          buttonClass({ variant: "ghost", size: "icon-sm" }),
          "press shrink-0",
          recording && "aria-pressed:bg-danger/16 aria-pressed:text-danger aria-pressed:hover:bg-danger/22",
        )}
      >
        {phase === "transcribing" ? (
          <Icon name="loader-circle" className={cn(glyph, "animate-spin motion-reduce:animate-none")} />
        ) : recording ? (
          <Icon name="square" className={glyph} />
        ) : (
          // The toolbar's own microphone, so the button matches the composer's other glyphs.
          <ToolbarGlyph name="mic" className="size-4" />
        )}
      </button>
    </Tip>
  );
}

/** What a running recording shows: the phase, the words so far, the voice and the time. With a `look` it takes
 * the place of the message field, without one it is a pill beside the button. */
export function VoicePill({
  state,
  elapsed,
  hint,
  look,
  before = "",
  onCancel,
}: {
  state: Pick<VoiceState, "phase" | "partial" | "levels" | "mode" | "skipCleanup">;
  /** Seconds since the recording started. */
  elapsed: number;
  /** The key that ends the recording, where it is not the one the button's tooltip names. */
  hint?: string;
  look?: MediaPrefs["voiceLook"];
  /** The draft up to the cursor, where the words will go. */
  before?: string;
  onCancel: () => void;
}) {
  const t = useTranslation();
  const phase = state.skipCleanup
    ? t("Cleaning transcript…")
    : state.phase === "preparing"
      ? t("Starting…")
      : state.phase === "transcribing"
        ? t("Transcribing…")
        : t("Listening…");
  const recording = state.phase === "recording";
  const heard = recording ? state.partial : "";
  const words = useMemo(() => heard.split(/\s+/).filter(Boolean), [heard]);
  return (
    <div
      role="group"
      aria-label={state.mode === "audio" ? t("Audio recording") : t("Voice input")}
      className={cn(
        "flex min-w-0 gap-2 text-xs text-secondary",
        look
          ? "voice-field"
          : "items-center rounded-control bg-surface-raised py-1 pr-1 pl-3 shadow-raised transition-[opacity,translate] duration-(--duration-standard) ease-enter starting:translate-y-2 starting:opacity-0",
      )}
    >
      {look && <VoiceMound look={look} level={recording ? (state.levels.at(-1) ?? 0) : 0} words={words} />}
      {!look && recording && <LevelMeter levels={state.levels} className="text-danger" />}
      {heard || before ? (
        <>
          <span role="status" className="sr-only">
            {phase}
          </span>
          {/* The words change several times a second: shown, but not read out one by one. */}
          {look ? (
            <span aria-hidden className="voice-words">
              <span className="text-foreground">
                {before && before + " "}
                <bdi>
                  {words.map((word, index) => (
                    <Fragment key={index + word}>
                      <span data-word>{word}</span>{" "}
                    </Fragment>
                  ))}
                </bdi>
              </span>
            </span>
          ) : (
            <span aria-hidden className="max-w-56 truncate text-foreground [direction:rtl]">
              <bdi>{heard}</bdi>
            </span>
          )}
        </>
      ) : (
        <span role="status" className={look && "voice-words"}>
          {phase}
        </span>
      )}
      {recording && <span className="tabular-nums">{formatDuration(elapsed)}</span>}
      {state.skipCleanup && (
        <Button type="button" variant="ghost" size="xs" onClick={state.skipCleanup}>
          {t("Skip")}
        </Button>
      )}
      {hint && state.phase !== "transcribing" && <span className="whitespace-nowrap text-muted">{t(hint)}</span>}
      {state.phase !== "transcribing" && (
        <Tip label={t("Discard recording")} keys="escape">
          <Button type="button" variant="ghost" size="icon-xs" aria-label={t("Discard recording")} onClick={onCancel}>
            <Icon name="close" className="size-3.5" />
          </Button>
        </Tip>
      )}
    </div>
  );
}

/** The page of System Settings where the user allows what an error names. */
const BLOCKED: Partial<Record<VoiceErrorCode, PrivacyPane>> = {
  "microphone-blocked": "microphone",
  "speech-blocked": "speech_recognition",
};

/** Opens the page of System Settings for `code`; undefined where there is none to open. */
export function openVoiceSettings(code: VoiceErrorCode | undefined) {
  const pane = code && BLOCKED[code];
  return pane && isMac() ? () => void mediaOpenPrivacy(pane).catch(() => {}) : undefined;
}

/** Why voice input did not work, with the next step where there is one. */
export function VoiceNote({
  error,
  explain = false,
  onRetry,
  onSettings,
  onDismiss,
}: {
  error: VoiceError;
  /** Show the sentence too, not only to a screen reader and on hover. */
  explain?: boolean;
  onRetry?: () => void;
  onSettings?: () => void;
  onDismiss: () => void;
}) {
  const t = useTranslation();

  const full = explain || NAMED.includes(error.code);
  return (
    <div
      role="alert"
      title={t(error.message)}
      className={cn(
        "flex min-w-0 items-center gap-1.5 rounded-control bg-surface-raised py-1 pr-1 pl-3 text-xs text-secondary shadow-raised transition-[opacity,translate] duration-(--duration-standard) ease-enter starting:translate-y-2 starting:opacity-0",
        full ? "rounded-control" : "rounded-full",
      )}
    >
      <Icon name="triangle-alert" className="size-3.5 shrink-0" />
      <span className={full ? "min-w-0 break-words" : "truncate"}>
        <span className="font-medium text-foreground">{t(error.label)}</span>
        {error.message !== error.label && <span className={full ? undefined : "sr-only"}>. {t(error.message)}</span>}
      </span>
      {onRetry && RETRIABLE.includes(error.code) && (
        <Button type="button" variant="ghost" size="xs" onClick={onRetry}>
          {error.code === "transcription-failed" ? t("Retry") : t("Try again")}
        </Button>
      )}
      {onSettings && BLOCKED[error.code] && (
        <Button type="button" variant="ghost" size="xs" onClick={onSettings}>
          {t("Open settings")}
        </Button>
      )}
      <Button type="button" variant="ghost" size="icon-xs" aria-label={t("Dismiss")} onClick={onDismiss}>
        <Icon name="close" className="size-3.5" />
      </Button>
    </div>
  );
}

/** Whether a key press is the CLI's Ctrl+C for a recording (KEY-17). With something selected it stays the copy key
 * of Windows and Linux; `selected` is asked only for a Ctrl+C. */
export function cancelsByCopyKey(
  event: Pick<KeyboardEvent, "key" | "ctrlKey" | "metaKey" | "altKey" | "shiftKey">,
  selected: () => boolean,
) {
  const plainCtrl = event.ctrlKey && !event.metaKey && !event.altKey && !event.shiftKey;
  return plainCtrl && event.key.toLowerCase() === "c" && !selected();
}

/** What is asked of a field before the words of a recording go into it. */
export type DictationField = {
  isConnected: boolean;
  disabled: boolean;
  readOnly: boolean;
  /** Null for a field without a caret: a date, an e-mail address. */
  selectionStart: number | null;
  getClientRects(): { length: number };
};

/**
 * Whether the words of a recording may go into `started`, the field it began in: only while that is still the field
 * they are for (`current`), on the page, shown, and one that can be typed in. Otherwise they are dropped: words spoken
 * for one answer never land in another field.
 */
export function takesDictation<Field extends DictationField>(
  started: Field | null,
  current: DictationField | null | undefined,
): started is Field {
  if (!started || started !== current) return false;
  if (!started.isConnected || started.disabled || started.readOnly || started.selectionStart === null) return false;
  return started.getClientRects().length > 0;
}

/** The CLI's line for a `/voice` recording, as short as the pill allows. */
export const VOICE_COMMAND_HINT = msg("Enter to finish");

/** The seconds a recording has run, refreshed while it records. */
export function useElapsed(startedAt: number | null) {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (startedAt === null) return;
    const timer = setInterval(() => setNow(Date.now()), 500);
    return () => clearInterval(timer);
  }, [startedAt]);
  // Until the first tick `now` is the time of an earlier render: the recording then shows 0:00, never a negative time.
  return startedAt === null ? 0 : Math.max(0, (now - startedAt) / 1000);
}

/** What the send key does while a recording runs: `send` ends it, adds its words and sends the message, as the mic
 * button of T3 Code; `stop` ends it and leaves the words in the draft, as Enter in the CLI's `/voice`. */
export type DictationEnter = "send" | "stop";

/** The controls as the composer holds them by `ref`, for `/voice`. It is there also while no button shows. */
export type DictationHandle = {
  /** Starts voice input as the mic button does and resolves with how that went, once the app has answered. It never
   * rejects and never changes the draft or its attachments: the words go in at the cursor only when a recording
   * ends well. `enter` is `send` unless given. */
  start(options?: { enter?: DictationEnter }): Promise<DictationStart>;
  /** Ends this composer's recording and resolves once its words are in the draft. With none running it does nothing. */
  stop(): Promise<void>;
  /** Drops this composer's recording: no words. */
  cancel(): Promise<void>;
  /** Whether this composer's voice input records or transcribes now. */
  recording(): boolean;
};

type Props = {
  acceptsAudio?: boolean;
  /** The key that starts and ends voice input while the composer has the focus; false for none. */
  shortcut?: string | false;
  disabled?: boolean;
  /**
   * The field the words go to in place of the message: the written answer to an agent's question, while its form
   * holds these controls. Null while that answer has no field: nothing is recorded then. A recording made for an
   * answer writes only to the field it began in, and its sound is not kept as an attachment.
   */
  target?: HTMLTextAreaElement | HTMLInputElement | null;
  /** Where an error shows, over the message field; beside the button without one. A recording then takes the place of
   * the field. */
  rack?: HTMLElement | null;
  ref?: Ref<DictationHandle>;
};

/** The mic button of a composer, for `PromptInputActions`. Nothing shows when the app has no voice engine. */
export function DictationControls({
  shortcut = DICTATION_SHORTCUT,
  disabled = false,
  acceptsAudio = false,
  target,
  rack,
  ref,
}: Props) {
  const t = useTranslation();
  const owner = useId();
  const project = useContext(SpeechProject);
  const prefs = useMediaPrefs();
  const wantsAudio = prefs.rawAudio && acceptsAudio && target === undefined;
  const web = platformContext().isWeb;
  const recorder = useQuery({
    queryKey: ["voice-status"],
    queryFn: voiceStatus,
    enabled: wantsAudio && !web,
    retry: false,
  });
  const raw = wantsAudio && (web ? browserRecorderAvailable() : !!recorder.data && !recorder.data.recorder);
  const prompt = usePromptInput();
  const { voice, mine, state, busy } = useVoice(owner);
  const elapsed = useElapsed(mine ? state.startedAt : null);
  // A build without the speech commands answers with an error: then there is no button, and no retry storm.
  const available = useQuery({
    queryKey: ["dictation-available"],
    queryFn: () => dictationAvailable().catch(() => false),
    staleTime: 10_000,
  });

  // The composer's state changes with every key; the listeners below read the latest through this.
  const composer = useRef(prompt);
  composer.current = prompt;
  const sink = useMemo<VoiceSink>(
    () => ({
      text: (text) => {
        const now = composer.current;
        const field = now.textareaRef.current;
        if (!field) return;
        const start = field.selectionStart;
        const end = field.selectionEnd;
        const words = transcriptInsertion(field.value, start, end, text);
        if (!words) return;
        insertText(field, words, start, end);
        now.announce(translate("Voice input added to the message."));
      },
      audio: (file) => composer.current.addFiles([file]),
    }),
    [],
  );
  /** The answer's field as of the latest render; undefined while the words are for the message. */
  const aim = useRef(target);
  aim.current = target;
  const root = useRef<HTMLDivElement>(null);
  // The form's own live region is hidden with the message field while an answer is written: said here instead.
  const [said, setSaid] = useState("");
  /** The sink of a recording for an answer: its words go into the field it started in, or nowhere. */
  const answerSink = (started: HTMLTextAreaElement | HTMLInputElement): VoiceSink => ({
    text: (text) => {
      if (!takesDictation(started, aim.current)) {
        setSaid(msg("Voice input was discarded: its answer is no longer shown."));
        return;
      }
      const start = started.selectionStart ?? started.value.length;
      const end = started.selectionEnd ?? start;
      const words = transcriptInsertion(started.value, start, end, text);
      if (!words) return;
      // The kit's insertion asks of the field only what a one-line text field has too.
      insertText(started as HTMLTextAreaElement, words, start, end);
      setSaid(msg("Voice input added to the answer."));
    },
    // An answer takes no recording yet, and the message's attachments are not the place for one made here.
    audio: () => setSaid(msg("The recording was not kept: an answer takes text only.")),
  });
  /** Whether a recording can start now: always for the message, for an answer only while its field takes words. */
  const ready = () => aim.current === undefined || takesDictation(aim.current, aim.current);
  /** What the send key does in the recording that runs; each start sets it. The listeners read the ref, the pill
   * the state. */
  const enter = useRef<DictationEnter>("send");
  const [enterKey, setEnterKey] = useState<DictationEnter>("send");
  const begin = (mode: DictationEnter) => {
    const field = aim.current;
    // In an answer Enter only ends the recording: sending the answer is its form's own step.
    // A microphone click with raw audio enabled adds a file for review. /voice and answers always dictate.
    const audio = field === undefined && raw && mode === "send";
    const key = field === undefined && !audio ? mode : "stop";
    enter.current = key;
    setEnterKey(key);
    if (field === undefined) return startVoice(owner, audio ? "audio" : "transcribe", sink, project);
    setSaid("");
    if (!takesDictation(field, field)) return Promise.resolve();
    return startVoice(owner, "transcribe", answerSink(field), project);
  };
  const off = disabled || prompt.disabled || target === null || (wantsAudio && !web && recorder.isPending);
  const toggle = () => {
    if (off || busy) return;
    if (mine && (state.phase === "preparing" || state.phase === "recording")) return void voice.stop();
    if (mine && state.phase === "transcribing") return;
    if (!ready()) return setSaid(msg("The answer cannot take voice input right now."));
    // Idle, or showing an error: a click starts over.
    voice.dismiss();
    void begin("send");
  };
  const latest = useRef({ toggle, shortcut, off, begin, ready });
  latest.current = { toggle, shortcut, off, begin, ready };

  const { refetch } = available;
  useImperativeHandle(
    ref,
    (): DictationHandle => ({
      start: (options = {}) =>
        requestDictation({
          voice: { ...voice, active: () => voice.active() || recordsElsewhere() },
          disabled: latest.current.off || !latest.current.ready(),
          mine: () => holder === owner && voice.active(),
          // Asked again, not read from the last answer: a model or a permission may have arrived since.
          available: async () => (await refetch()).data === true,
          why: async () => unavailableReason((await voiceStatus()).engines, loadPrefs().voiceEngine),
          begin: () => {
            const mode = options.enter ?? "send";
            const field = aim.current;
            // Enter and Esc reach the recording through the field the words are for.
            (field ?? composer.current.textareaRef.current)?.focus();
            const keys = msg("Recording. Enter ends it, Esc or Ctrl+C discards it.");
            if (field) setSaid(keys);
            else if (mode === "stop") composer.current.announce(translate(keys));
            return latest.current.begin(mode);
          },
        }),
      stop: () => (holder === owner ? voice.finish() : Promise.resolve()),
      cancel: () => (holder === owner ? voice.cancel() : Promise.resolve()),
      recording: () => holder === owner && voice.active(),
    }),
    [owner, voice, refetch],
  );

  const shows = mine || raw || (available.data === true && prefs.voiceEngine !== "off");
  useEffect(() => {
    const recording = () => holder === owner && voice.active();
    const take = (event: Event) => {
      event.preventDefault();
      event.stopPropagation();
    };
    if (target !== undefined) {
      if (!target) return;
      // The part of the page that holds both the field and these controls: the form of the question.
      let scope: Element = target;
      const own = root.current;
      while (own && !scope.contains(own) && scope.parentElement) scope = scope.parentElement;
      const onAnswerKey = (event: Event) => {
        if (!(event instanceof KeyboardEvent)) return;
        const now = latest.current;
        if (shows && now.shortcut && matchesHotkey(event, now.shortcut)) {
          take(event);
          pressDictation(event, now.toggle);
          return;
        }
        if (!recording()) return;
        const selected = () => target.selectionStart !== target.selectionEnd || !!getSelection()?.toString();
        if (event.key === "Escape" || cancelsByCopyKey(event, selected)) {
          // The question would be dismissed, or the turn stopped, on Escape: the recording takes the key first.
          take(event);
          void voice.cancel();
          return;
        }
        // Enter in the answer ends the recording and leaves the words there; a button keeps its own Enter.
        if (event.key !== "Enter" || event.shiftKey || event.altKey || event.isComposing) return;
        if (event.target !== target) return;
        take(event);
        void voice.stop();
      };
      scope.addEventListener("keydown", onAnswerKey, true);
      return () => scope.removeEventListener("keydown", onAnswerKey, true);
    }
    const form = prompt.textareaRef.current?.form;
    if (!form) return;
    // Send while recording: the words first, then the message. After `/voice` the words only, as in the CLI.
    const send = (event: Event) => {
      if (!recording()) return;
      take(event);
      if (enter.current === "stop") return void voice.stop();
      void voice.finish().then(() => setTimeout(() => composer.current.submit(), 50));
    };
    const onKey = (event: KeyboardEvent) => {
      const now = latest.current;
      if (shows && now.shortcut && matchesHotkey(event, now.shortcut)) {
        take(event);
        pressDictation(event, now.toggle);
        return;
      }
      if (!recording()) return;
      const field = composer.current;
      const selected = () => {
        const input = field.textareaRef.current;
        return (!!input && input.selectionStart !== input.selectionEnd) || !!getSelection()?.toString();
      };
      if (event.key === "Escape" || cancelsByCopyKey(event, selected)) {
        // The composer would stop the running turn on Escape: the recording takes the key first.
        take(event);
        void voice.cancel();
        return;
      }
      if (event.key !== "Enter" || event.shiftKey || event.altKey || event.isComposing || field.menu) return;
      const mod = event.metaKey || event.ctrlKey;
      // After `/voice` Enter ends the recording whatever key sends a message.
      const sends = field.submitOn === "enter" && !matchMedia("(pointer: coarse)").matches;
      if (mod || sends || enter.current === "stop") send(event);
    };
    form.addEventListener("keydown", onKey, true);
    form.addEventListener("submit", send, true);
    return () => {
      form.removeEventListener("keydown", onKey, true);
      form.removeEventListener("submit", send, true);
    };
    // `shows`: the controls are on the page once an engine answered, and an answer's keys are looked for around them.
  }, [owner, voice, prompt.textareaRef, target, shows]);

  // A composer that goes away takes its recording with it: no microphone stays open without a button to stop it.
  useEffect(
    () => () => {
      if (holder === owner && voice.active()) void voice.cancel();
    },
    [owner, voice],
  );

  if (!shows) return null;
  const shown = mine;
  const field = prompt.textareaRef.current;
  const place = rack && (state.error ? rack : field?.form);
  const recording =
    shown &&
    (state.error ? (
      <VoiceNote
        error={state.error}
        // Without a page of settings to open, the sentence is all that says what to do.
        explain={state.error.code === "microphone-blocked" && !isMac()}
        onRetry={toggle}
        onSettings={openVoiceSettings(state.error.code)}
        onDismiss={voice.dismiss}
      />
    ) : (
      <VoicePill
        state={state}
        elapsed={elapsed}
        hint={enterKey === "stop" ? VOICE_COMMAND_HINT : undefined}
        look={place ? prefs.voiceLook : undefined}
        before={place ? field?.value.slice(0, field.selectionStart).trimEnd() : undefined}
        onCancel={() => void voice.cancel()}
      />
    ));
  return (
    <div ref={root} className="flex min-w-0 items-center gap-1.5" data-voice={shown ? state.phase : "idle"}>
      {target !== undefined && (
        <span role="status" className="sr-only">
          {t(said)}
        </span>
      )}
      {place ? createPortal(recording, place) : recording}
      <VoiceButton
        phase={shown ? state.phase : "idle"}
        busy={busy}
        disabled={off}
        shortcut={shortcut}
        onClick={toggle}
      />
    </div>
  );
}
