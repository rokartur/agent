// The commands of ade/host/src/{speech,media}.rs. They live here rather than in ipc.ts, which the integrator owns; the
// types are written by hand in the shape of the Rust ones, so the generated bindings can replace them unchanged
// (plans/ade-t3-evidence/media.md, "Kontrakt integracji").
import { Channel, invoke } from "@tauri-apps/api/core";

export type DictationMode = "transcribe" | "audio";

export type DictationOptions = {
  mode: DictationMode;
  translate?: boolean;
  acceleration?: string;
  unload_timeout?: string;
  streaming?: boolean;
  microphones?: string[];
  silence_filtering?: boolean;
  /** The words of the user's dictionaries, for a cloud provider that takes hints. */
  words?: string[];
  /** The OpenRouter model that transcribes. */
  cloud_model?: string;
  /** An engine of `voiceStatus`; null lets the app choose. */
  engine: string | null;
  /** A language code for the whisper engine; null uses `voice_language`. */
  language: string | null;
};

export type DictationEvent =
  | { kind: "started"; engine: string }
  | { kind: "level"; level: number }
  | { kind: "partial"; text: string }
  | { kind: "transcribing" }
  | { kind: "final"; text: string }
  | { kind: "audio"; name: string; seconds: number }
  | { kind: "error"; code: string; message: string }
  | { kind: "stopped" };

export type VoiceEngine = {
  /** `apple`, `whisper`, `environment:<link>`, or a cloud provider's id. */
  id: string;
  /** Where it hears the user; the app itself only ever picks a local one. */
  kind: "local" | "environment" | "cloud";
  label: string;
  available: boolean;
  /** It reports words while the user still speaks. */
  live: boolean;
  /** Why it cannot run, with what to do about it. */
  reason: string | null;
};

export type VoiceModelState = "installed" | "downloading" | "partial" | "missing";

/** A whisper model of the CLI's `/voice settings`, a Parakeet, Canary or Moonshine one this app runs, or a whisper
 * one the user put into `~/.agents/models`. */
export type VoiceModel = {
  name: string;
  /** Its size when complete; of a model the list does not know, the size of its file. */
  bytes: number;
  /** Marks from 1 to 5, the CLI's for a whisper model; 0 for a model the list does not know. */
  speed: number;
  accuracy: number;
  /** Whether the list knows it, and so can fetch it. */
  known: boolean;
  state: VoiceModelState;
  /** The bytes on disk of a download that runs or was cut. */
  received: number;
  /** Why its last download ended without the model, until the next try. */
  problem: string | null;
  /** The languages it hears; none stands for every language of whisper. */
  languages: string[];
  /** It tells the language by itself. */
  detects: boolean;
  /** It can translate what it hears to English. */
  translates: boolean;
  /** What it is published under; empty for a model the list does not know. */
  license: string;
};

export type VoiceStatus = {
  engines: VoiceEngine[];
  /** The engine a start without a choice uses; null when none can run. */
  engine: string | null;
  /** Why raw audio cannot be recorded; null when it can. */
  recorder: string | null;
  /** The model in use. */
  model: string;
  /** The CLI's `voice_model` and `voice_language`. */
  cli_model: string;
  language: string;
  models: VoiceModel[];
};

export type CaptureSource =
  | { kind: "window"; id: number }
  | { kind: "simulator"; id: string }
  | { kind: "android"; id: string };

export type WindowSource = { id: number; app: string; title: string; label: string };
export type DeviceKind = "simulator" | "android";
export type DeviceSource = { id: string; kind: DeviceKind; name: string; detail: string };
export type MediaSources = { windows: WindowSource[]; devices: DeviceSource[]; notes: string[] };
export type MediaFile = { name: string; mime: string; data: string };
export type RecordingInfo = { id: string; name: string; limit_seconds: number };
export type MediaClip = { id: string; name: string; mime: string; bytes: number; seconds: number };
export type Permission = "granted" | "denied" | "unknown";
export type MediaPermissions = {
  screen_recording: Permission;
  accessibility: Permission;
  microphone?: Permission;
  full_disk_access?: Permission;
};
export type PrivacyPane =
  | "screen_recording"
  | "accessibility"
  | "microphone"
  | "speech_recognition"
  | "full_disk_access";

export type CloudProviderId = "openai" | "xai" | "openrouter" | "elevenlabs";
/** The cloud speech providers and where each one's key is; never the key. */
export type CloudVoice = {
  providers: { id: CloudProviderId; label: string; company: string; key: "none" | "saved" | "reference" }[];
  /** Why the keys cannot be changed here; null when they can. */
  locked: string | null;
  onepassword: boolean;
};
export type CloudModel = { id: string; name: string };
export type OpenRouterSignIn = { id: string; paste_code: boolean };
export type OpenRouterSignInStatus = "pending" | "signed-in" | "rejected" | "unavailable" | "expired";

export const voiceCloud = () => invoke<CloudVoice>("voice_cloud");
/** Keeps a key in the system's keychain, or a `keychain:` or `op://` reference as it is. */
export const voiceCloudKeySet = (provider: CloudProviderId, key: string) =>
  invoke<CloudVoice>("voice_cloud_key_set", { provider, key });
export const voiceCloudKeyRemove = (provider: CloudProviderId) =>
  invoke<CloudVoice>("voice_cloud_key_remove", { provider });
/** OpenRouter's transcription models that run with zero data retention. */
export const voiceCloudModels = () => invoke<CloudModel[]>("voice_cloud_models");
/** Opens OpenRouter's sign-in page; with `paste` it shows a code for `voiceOpenrouterFinish`. */
export const voiceOpenrouterSignIn = (paste: boolean) =>
  invoke<OpenRouterSignIn>("voice_openrouter_sign_in", { paste });
export const voiceOpenrouterStatus = (id: string) =>
  invoke<[OpenRouterSignInStatus, string | null]>("voice_openrouter_status", { id });
export const voiceOpenrouterFinish = (id: string, code: string) =>
  invoke<void>("voice_openrouter_finish", { id, code });
export const voiceOpenrouterCancel = (id: string) => invoke<void>("voice_openrouter_cancel", { id });

/** Whether any dictation engine can run now. Asking never opens a system prompt. */
export const dictationAvailable = () => invoke<boolean>("dictation_available");

export const voiceStatus = () => invoke<VoiceStatus>("voice_status");

/** Sets the language, shared with the CLI, and the model in use; what is left out stays. A model must be on this device. */
export const voiceSettingsSet = (change: { language?: string; model?: string }) =>
  invoke<VoiceStatus>("voice_settings_set", { language: change.language ?? null, model: change.model ?? null });

/** Starts fetching a model; `voiceStatus` then tells how far it is. Once here it is the model in use. */
export const voiceModelDownload = (name: string) => invoke<VoiceStatus>("voice_model_download", { name });

export const voiceSilenceModel = (install: boolean) => invoke<boolean>("voice_silence_model", { install });
export const voiceCleanupModels = () => invoke<string[]>("voice_cleanup_models");
export const voiceCleanup = (model: string, text: string, prompt: string, correction: string) =>
  invoke<string>("voice_cleanup", { model, text, prompt, correction });
export const voiceInputs = () => invoke<string[]>("voice_inputs");
export const voiceModelImport = () => invoke<VoiceStatus | null>("voice_model_import");

export const voiceModelUnload = () => invoke<void>("voice_model_unload");

export const voiceModelCancel = (name: string) => invoke<VoiceStatus>("voice_model_cancel", { name });

/** Removes a model or what a cut download left of it; the model in use stays. */
export const voiceModelDelete = (name: string) => invoke<VoiceStatus>("voice_model_delete", { name });

/** Starts a recording; its events arrive in order and end with `stopped`. */
export function dictationStart(options: DictationOptions, onEvent: (event: DictationEvent) => void) {
  const channel = new Channel<DictationEvent>();
  channel.onmessage = onEvent;
  return invoke<void>("dictation_start", { channel, options });
}

/** Ends the recording and asks for its text or audio. */
export const dictationStop = () => invoke<void>("dictation_stop");

/** Drops the recording: no text, no audio. */
export const dictationCancel = () => invoke<void>("dictation_cancel");

/** The WAV of the recording an `audio` event announced, once. */
export const dictationAudio = () => invoke<ArrayBuffer>("dictation_audio");

export const mediaSources = () => invoke<MediaSources>("media_sources");

/** A picture of a window or device screen; a window also gives a note with its accessible text. */
export const mediaCapture = (source: CaptureSource, feedback?: { flash: boolean; includeAccessibility: boolean }) =>
  invoke<MediaFile[]>("media_capture", { source, ...feedback });

export const mediaRecordStart = (source: CaptureSource) => invoke<RecordingInfo>("media_record_start", { source });

export const mediaRecordStop = (id: string) => invoke<MediaClip>("media_record_stop", { id });

export const mediaRecordCancel = (id: string) => invoke<void>("media_record_cancel", { id });

/** The bytes of a finished recording, once. */
export const mediaClip = (id: string) => invoke<ArrayBuffer>("media_clip", { id });

/** The bytes of an attachment kept in the app's store, for its player. */
export const mediaAttachment = (path: string) => invoke<ArrayBuffer>("media_attachment", { path });

export const mediaAttachmentSize = (path: string) => invoke<number>("media_attachment_size", { path });

export const mediaOpen = (path: string) => invoke<void>("media_open", { path });

/** Copies an attachment to the Downloads folder and resolves with the copy's path. */
export const mediaSave = (path: string) => invoke<string>("media_save", { path });

export const checkMacAccess = () => invoke<MediaPermissions>("media_permissions", { detailed: true });
export const mediaPermissions = () => invoke<MediaPermissions>("media_permissions");

export const mediaOpenPrivacy = (pane: PrivacyPane) => invoke<void>("media_open_privacy", { pane });

/** A local voice model of ade/host/src/speech/voices.rs. */
export type ReadingModel = {
  id: string;
  name: string;
  /** All it needs, with the engine and what it shares with others, and how much of that is on this device. */
  bytes: number;
  received: number;
  state: VoiceModelState;
  problem: string | null;
  voices: { id: string; name: string }[];
  languages: string[];
  license: string;
};
/** `unavailable` says why this computer runs none of them. */
export type ReadingModels = {
  models: ReadingModel[];
  /** The model that finds the word that sounds; not a voice. */
  word_timing: ReadingModel;
  unavailable: string | null;
};
/** What a cloud provider can read with; the first of each is the default. A model with `voices` has only those. */
export type SpeechChoices = {
  models: { id: string; name: string; voices: string[] }[];
  voices: { id: string; name: string }[];
};

/** `text` as a WAV, for the reading `reading`; `readAloudStop` ends the work on it. */
export const readAloudSpeak = (ask: {
  reading: string;
  engine: string;
  model: string | null;
  voice: string | null;
  text: string;
}) => invoke<ArrayBuffer>("read_aloud_speak", ask);
/** When each of `words` starts and ends in `sound`, in seconds; null until the word timing model is on this device. */
export const readAloudWords = async (reading: string, words: string[], sound: Blob) =>
  invoke<[number, number][] | null>("read_aloud_words", new Uint8Array(await sound.arrayBuffer()), {
    headers: { reading, words: words.join(" ") },
  });
export const readAloudStop = (reading: string) => invoke<void>("read_aloud_stop", { reading });

export type SystemVoice = { id: string; name: string; language: string };

/** What a voice of macOS says of its utterance; a word has its place and length in UTF-16 units. */
export type SystemVoiceTold = "started" | { word: [number, number] } | "ended";

/** The voices of macOS (ade/src/voices.rs); on the other systems the page has its own. */
export const systemVoices = () => invoke<SystemVoice[]>("system_voices");

/** False when the voice is not on this computer. */
export function systemVoiceSpeak(
  text: string,
  voice: string | undefined,
  rate: number,
  tell: (told: SystemVoiceTold) => void,
) {
  const told = new Channel<SystemVoiceTold>();
  told.onmessage = tell;
  return invoke<boolean>("system_voice_speak", { text, voice, rate, told });
}

export const systemVoiceAct = (act: "pause" | "resume" | "stop") => invoke<void>("system_voice_act", { act });
export const readAloudChoices = (engine: string) => invoke<SpeechChoices>("read_aloud_choices", { engine });
export const readAloudModels = () => invoke<ReadingModels>("read_aloud_models");
export const readAloudModelDownload = (id: string) => invoke<ReadingModels>("read_aloud_model_download", { id });
export const readAloudModelCancel = (id: string) => invoke<ReadingModels>("read_aloud_model_cancel", { id });
export const readAloudModelDelete = (id: string) => invoke<ReadingModels>("read_aloud_model_delete", { id });
/** Asks for a model file and takes it; resolves with the model it is, or null when nothing was picked. */
export const readAloudModelImport = () => invoke<[string, ReadingModels] | null>("read_aloud_model_import");
