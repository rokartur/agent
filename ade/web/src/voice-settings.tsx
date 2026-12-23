import { GeneratorChoice, useTextGenerators } from "./text-generators";
// The Voice page of Settings, and where the composer's `/voice settings` leads: the engine voice input uses on this
// device, the CLI's `/voice settings` (the language and the local model, with its downloads) and how replies are read
// aloud. The language and a whisper model live in ~/.agents/settings.json, so the CLI and the app share them; a model
// the CLI cannot run is the app's own setting, and the engine and the read-aloud choices are this device's own
// (media-prefs.ts).
import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import {
  SelectControl,
  SelectDescription,
  SelectLabel,
  SelectPopup,
  SelectRoot,
  SelectTrigger,
} from "@rokartur/ui/select";
import { Switch } from "@rokartur/ui/switch";
import { matchesKeyboardEvent } from "@tanstack/react-hotkeys";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import {
  mediaOpenPrivacy,
  voiceSilenceModel,
  voiceCleanupModels,
  voiceModelCancel,
  voiceModelDelete,
  voiceModelImport,
  voiceModelUnload,
  voiceModelDownload,
  voiceSettingsSet,
  voiceStatus,
  type PrivacyPane,
  type VoiceStatus,
} from "./media-ipc";
import { savePrefs, useMediaPrefs, unloadTimes, type MediaPrefs } from "./media-prefs";
import { VoiceDestination } from "./voice-settings-destination";
import { SpeechDictionary } from "./settings-speech-dictionary";
import { MicrophoneTests } from "./microphone-tests";
import { useTranslation } from "./internationalization";
import { localVoices, readAloud } from "./read-aloud";
import {
  SPEED_CHOICES,
  actionLabel,
  engineChoices,
  engineLine,
  filterChoices,
  languageChoices,
  languageNote,
  meter,
  modelLanguages,
  modelRows,
  modelSize,
  type Choice,
  type ModelAction,
  type ModelRow,
} from "./voice-settings-model";

/** What the page asks for; each is one press or one choice. */
export type VoiceSettingsActions = {
  engine(id: string): void;
  translate(on: boolean): void;
  rawAudio(on: boolean): void;
  runtime(
    change: Partial<Pick<MediaPrefs, "speechAcceleration" | "speechModelUnloadTimeout" | "speechStreaming">>,
  ): void;
  importing: boolean;
  importModel(): void;
  unload(): void;
  shortcut(mode: MediaPrefs["voiceShortcutMode"]): void;
  language(code: string): void;
  model(action: ModelAction, name: string): void;
  rate(rate: number): void;
  skipCode(skip: boolean): void;
  privacy(pane: PrivacyPane): void;
};

function Choose({
  label,
  description,
  choices,
  value,
  onChange,
}: {
  label: string;
  description?: string;
  choices: Choice[];
  value: string;
  onChange: (value: string) => void;
}) {
  return (
    <SelectRoot label={label} description={description} options={choices} value={value} onValueChange={onChange}>
      <SelectLabel />
      <SelectControl>
        <SelectTrigger />
        <SelectPopup />
      </SelectControl>
      <SelectDescription />
    </SelectRoot>
  );
}

function SystemVoice({ selected }: { selected?: string }) {
  const t = useTranslation();
  const [voices, setVoices] = useState(localVoices);
  useEffect(() => {
    const synth = window.speechSynthesis;
    const refresh = () => setVoices(localVoices());
    synth?.addEventListener?.("voiceschanged", refresh);
    refresh();
    return () => synth?.removeEventListener?.("voiceschanged", refresh);
  }, []);
  const missing = selected && !voices.some((v) => v.voiceURI === selected);
  return (
    <Choose
      label={t("System voice")}
      description={
        missing
          ? t("This voice is no longer available. Choose another voice to read aloud.")
          : t("Word timing is estimated when the voice does not report word boundaries.")
      }
      value={selected ? "local:" + selected : "auto"}
      onChange={(v) => savePrefs({ readAloudVoice: v === "auto" ? undefined : v.slice(6) })}
      choices={[
        { value: "auto", label: t("System default") },
        ...(missing ? [{ value: "local:" + selected, label: t("Voice unavailable"), disabled: true }] : []),
        ...voices.map((v) => ({ value: "local:" + v.voiceURI, label: v.name + " (" + v.lang + ")" })),
      ]}
    />
  );
}
function ModelLine({
  row,
  confirming,
  onAction,
}: {
  row: ModelRow;
  /** Its Delete was pressed once: the next press deletes. */
  confirming: boolean;
  onAction: (action: ModelAction) => void;
}) {
  const t = useTranslation();
  const { model } = row;
  const languages = modelLanguages(model);
  const size = modelSize(model.bytes);
  return (
    <li
      aria-label={model.name}
      tabIndex={-1}
      className="flex flex-col gap-1 rounded-md px-2 py-1.5 hover:bg-surface-muted focus:bg-surface-muted"
    >
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
        <span className="min-w-44 flex-1 font-mono text-xs">{model.name}</span>
        {languages && (
          <span className="text-xs text-secondary" title={languages.all}>
            {t(...languages.short)}
          </span>
        )}
        {model.license && <span className="text-xs text-secondary">{model.license}</span>}
        {model.known && (
          <span
            role="img"
            aria-label={`Speed ${model.speed} of 5, accuracy ${model.accuracy} of 5`}
            className="text-xs whitespace-nowrap text-secondary"
          >
            speed {meter(model.speed)} accuracy {meter(model.accuracy)}
          </span>
        )}
        {size && <span className="w-16 text-right text-xs text-secondary tabular-nums">{size}</span>}
        {row.status && (
          <span data-model-state={model.state} className="text-xs font-medium whitespace-nowrap">
            {t(row.status)}
          </span>
        )}
        {row.actions.map((action) => (
          <Button
            key={action}
            size="sm"
            variant={action === "use" || action === "download" || action === "resume" ? "secondary" : "ghost"}
            aria-label={`${actionLabel(action, confirming)} ${model.name}`}
            onClick={() => onAction(action)}
          >
            {actionLabel(action, confirming)}
          </Button>
        ))}
      </div>
      {model.problem && (
        <p role="alert" className="text-xs break-words text-danger">
          {model.problem}
        </p>
      )}
    </li>
  );
}

function Cleanup({ apple }: { apple: boolean }) {
  const generators = useTextGenerators().data;
  const t = useTranslation();
  const prefs = useMediaPrefs();
  const vad = useQuery({
    queryKey: ["voice-silence-model"],
    queryFn: () => voiceSilenceModel(false),
    retry: false,
    enabled: !apple,
  });
  const models = useQuery({
    queryKey: ["voice-cleanup-models"],
    queryFn: voiceCleanupModels,
    enabled: false,
    retry: false,
  });
  const [installing, setInstalling] = useState(false);
  const [problem, setProblem] = useState("");
  const model = prefs.speechPostProcessingModelSelection || "";
  const choices = Array.from(new Set([...(models.data ?? []), ...(model ? [model] : [])])).filter(
    (v) => v !== "ade:text-generator",
  );
  const install = () => {
    setInstalling(true);
    setProblem("");
    void voiceSilenceModel(true)
      .then(
        () => vad.refetch(),
        (error: unknown) => setProblem(String(error)),
      )
      .finally(() => setInstalling(false));
  };
  return (
    <section aria-label={t("Transcript cleanup")} className="flex flex-col gap-2">
      <h2 className="text-sm font-medium">{t("Transcript cleanup")}</h2>
      {apple && (
        <p className="text-xs text-secondary">
          {t("Apple Speech skips filtering and only uses dictionaries with cleanup.")}
        </p>
      )}
      <Switch
        label={t("Filter silence")}
        checked={!apple && !!vad.data && prefs.speechSilenceFiltering !== false}
        disabled={apple || !vad.data}
        onCheckedChange={(speechSilenceFiltering) => {
          savePrefs({ speechSilenceFiltering });
          void voiceModelUnload().catch(() => {});
        }}
      />
      {!apple && !vad.data && (
        <Button size="sm" variant="secondary" disabled={installing || vad.isFetching} onClick={install}>
          {installing ? t("Installing…") : t("Install Silero VAD (885 KB)")}
        </Button>
      )}
      {problem && <p role="alert">{problem}</p>}
      <Switch
        label={t("Remove filler words")}
        checked={!apple && prefs.speechRemoveFillerWords !== false}
        disabled={apple}
        onCheckedChange={(speechRemoveFillerWords) => savePrefs({ speechRemoveFillerWords })}
      />
      <p className="text-xs text-secondary">
        {t("Choose an installed Ollama model to edit transcripts locally. Skip keeps the original text.")}
      </p>
      <Button variant="secondary" size="sm" disabled={models.isFetching} onClick={() => void models.refetch()}>
        {t("Find local Ollama models")}
      </Button>
      {models.error && <p role="alert">{String(models.error)}</p>}
      {models.data?.length === 0 && <p role="status">{t("No local GGUF models found.")}</p>}
      <GeneratorChoice task="voice" />
      <Choose
        label={t("Cleanup model")}
        value={model || "off"}
        choices={[
          { value: "off", label: t("Off") },
          ...(generators?.voice || generators?.default || model === "ade:text-generator"
            ? [{ value: "ade:text-generator", label: "Text generator" }]
            : []),
          ...choices.map((value) => ({ value, label: value })),
        ]}
        onChange={(value) => savePrefs({ speechPostProcessingModelSelection: value === "off" ? "" : value })}
      />
      {model && (
        <>
          <Input
            label={t("Cleanup instructions")}
            maxLength={2048}
            value={prefs.speechPostProcessingPrompt ?? "Correct punctuation and spelling without changing meaning."}
            onChange={(e) => savePrefs({ speechPostProcessingPrompt: e.currentTarget.value })}
          />
          <Input
            label={t("Correction word")}
            maxLength={64}
            value={prefs.speechCorrectionWord ?? ""}
            onChange={(e) => savePrefs({ speechCorrectionWord: e.currentTarget.value })}
          />
        </>
      )}
    </section>
  );
}

/** The page itself, given what the app answered: every label and state is here, and nothing that asks the app. */
export function VoiceSettingsView({
  project,
  status,
  prefs,
  problem,
  privacy,
  microphone,
  destination,
  actions,
}: {
  status: VoiceStatus;
  project?: string;
  prefs: MediaPrefs;
  /** Why the last change was refused; empty for none. */
  problem: string;
  /** Whether this system has privacy pages to open for the microphone and for speech recognition. */
  privacy: boolean;
  microphone?: React.ReactNode;
  /** What the chosen place away from this device needs. */
  destination?: React.ReactNode;
  actions: VoiceSettingsActions;
}) {
  const [query, setQuery] = useState("");
  /** The model whose Delete was pressed once. */
  const [confirmation, setConfirmation] = useState<{ name: string; action: ModelAction } | null>(null);
  const [notice, setNotice] = useState("");
  const [filter, setFilter] = useState("auto");
  const rows = modelRows(status, query, filter);
  const model = status.models.find((model) => model.name === status.model);
  const note = model && languageNote(model, status.language);
  const act = (action: ModelAction, name: string) => {
    // A model is hundreds of megabytes that take minutes to fetch again, so deleting takes a second press.
    if (action === "delete" && (confirmation?.name !== name || confirmation.action !== action))
      return setConfirmation({ name, action });
    setConfirmation(null);
    actions.model(action, name);
  };
  const t = useTranslation();
  const canTranslate = !!model?.translates;
  const heading = "text-sm font-medium";
  return (
    <div className="flex flex-col gap-6" data-voice-settings="">
      {problem && (
        <p role="alert" className="text-sm break-words text-danger">
          {problem}
        </p>
      )}
      <section aria-label="Voice input" className="flex flex-col gap-3">
        <h2 className={heading}>Voice input</h2>
        <Choose
          label={t("Transcribe with")}
          description="What listens when you press the microphone or run /voice. Saved on this device."
          choices={[
            ...engineChoices(status, prefs.voiceEngine === "off" ? "auto" : prefs.voiceEngine),
            { value: "off", label: t("Off") },
          ]}
          value={prefs.voiceEngine}
          onChange={actions.engine}
        />
        {destination}
        <ul aria-label="Voice engines" className="flex flex-col gap-1 text-sm">
          {status.engines.map((engine) => (
            <li key={engine.id} data-available={engine.available}>
              <span className="font-medium">{engine.label}</span>
              <span className="text-secondary">
                {" "}
                — {engineLine(engine.id === "whisper" ? { ...engine, live: prefs.speechStreaming } : engine)}
              </span>
            </li>
          ))}
        </ul>
        <Switch label={t("Raw audio")} checked={prefs.rawAudio} onCheckedChange={actions.rawAudio} />
        <p className="text-sm text-secondary">
          {t("Attach a WAV recording instead of transcribing. Models without audio input use dictation.")}
        </p>
        {status.recorder && <p className="text-sm text-secondary">Audio recordings: {status.recorder}</p>}
        {privacy && (
          <div className="flex flex-wrap gap-2">
            <Button size="sm" variant="ghost" onClick={() => actions.privacy("microphone")}>
              Open Microphone settings
            </Button>
            <Button size="sm" variant="ghost" onClick={() => actions.privacy("speech_recognition")}>
              Open Speech Recognition settings
            </Button>
          </div>
        )}
      </section>
      {microphone}
      <SpeechDictionary />
      <section aria-label={t("Advanced")} className="flex flex-col gap-3">
        <h2 className={heading}>{t("Advanced")}</h2>
        <Choose
          label={t("Dictation shortcut")}
          description={
            prefs.voiceShortcutMode === "auto"
              ? t("Tap to toggle, hold to talk.")
              : prefs.voiceShortcutMode === "hold"
                ? t("Record while held.")
                : t("Tap to start, tap to stop.")
          }
          choices={[
            { value: "auto", label: t("Auto") },
            { value: "hold", label: t("Hold") },
            { value: "toggle", label: t("Toggle") },
          ]}
          value={prefs.voiceShortcutMode}
          onChange={(mode) => {
            if (mode === "hold" || mode === "toggle" || mode === "auto") actions.shortcut(mode);
          }}
        />
        {project && <SpeechDictionary key={project} project={project} />}
      </section>
      <section aria-label={t("Local models")} className="flex flex-col gap-3">
        <h2 className={heading}>{t("Local models")}</h2>
        <Choose
          label={t("Speech acceleration")}
          description={t("If acceleration fails, the model runs once more on CPU.")}
          choices={[
            { value: "auto", label: t("Auto") },
            { value: "gpu:default", label: t("GPU") },
            { value: "cpu", label: t("CPU") },
          ]}
          value={prefs.speechAcceleration}
          onChange={(v) => {
            if (v === "auto" || v === "gpu:default" || v === "cpu") actions.runtime({ speechAcceleration: v });
          }}
        />
        <Choose
          label={t("Unload model")}
          choices={unloadTimes.map((value, i) => ({
            value,
            label: [
              t("Immediately"),
              t("2 minutes"),
              t("5 minutes"),
              t("10 minutes"),
              t("15 minutes"),
              t("1 hour"),
              t("Never"),
            ][i]!,
          }))}
          value={prefs.speechModelUnloadTimeout}
          onChange={(v) => {
            const timeout = unloadTimes.find((t) => t === v);
            if (timeout) actions.runtime({ speechModelUnloadTimeout: timeout });
          }}
        />
        <div>
          <Button size="sm" variant="secondary" onClick={() => actions.unload()}>
            {t("Unload now")}
          </Button>
        </div>
        <Switch
          label={t("Streaming transcription")}
          checked={prefs.speechStreaming}
          onCheckedChange={(speechStreaming) => actions.runtime({ speechStreaming })}
        />
        <p className="text-sm text-secondary">
          {t(
            "The language and a Whisper model are shared with /voice in Agent CLI. A Parakeet, Canary or Moonshine model is used by this app only. Models are kept in ~/.agents/models.",
          )}
        </p>
        <Choose
          label="Language"
          description={t("The language the model listens for.")}
          choices={languageChoices(status.language, model)}
          value={status.language}
          onChange={actions.language}
        />
        <Switch
          label={t("Translate to English")}
          disabled={!canTranslate}
          checked={canTranslate && prefs.speechTranslateToEnglish}
          onCheckedChange={actions.translate}
        />
        <p className="text-xs text-secondary">
          {t("Translation requires a multilingual Whisper model other than Turbo, or a Canary model.")}
        </p>
        {note && (
          <p role="status" className="text-sm text-secondary">
            {t(...note)}
          </p>
        )}
        <p className="text-sm">
          Model in use: <span className="font-mono text-xs">{status.model}</span>
        </p>
        <Button size="sm" variant="secondary" disabled={actions.importing} onClick={actions.importModel}>
          {actions.importing ? t("Checking model…") : t("Use existing")}
        </Button>
        <p className="text-xs text-secondary">
          {t(
            "Select a file of a model in the list: Whisper as GGML (.bin), or Parakeet, Canary or Moonshine as GGUF (.gguf). Downloads check Handy and Hugging Face caches first.",
          )}
        </p>
        <Choose
          label={t("Filter by language")}
          choices={[{ value: "auto", label: t("All languages") }, ...filterChoices(status.models)]}
          value={filter}
          onChange={setFilter}
        />
        <div
          className="flex flex-col gap-2"
          onBlur={() => {
            setConfirmation(null);
            setNotice("");
          }}
          onKeyDown={(event) => {
            // Releasing and pressing Control again between the two strokes is normal.
            if (event.nativeEvent.isComposing || event.defaultPrevented || event.key === "Control") return;
            const target = event.target as HTMLElement;
            const list = event.currentTarget.querySelector("ul");
            const item = target.closest("li");
            const index = item && list ? Array.from(list.children).indexOf(item) : -1;
            const row = rows[Math.max(0, index)];
            const remove = matchesKeyboardEvent(event.nativeEvent, "Control+D");
            if (remove && event.repeat) {
              event.preventDefault();
              return;
            }
            setNotice("");
            if (!remove) setConfirmation(null);
            if (event.key === "Escape" && (item || confirmation)) {
              event.preventDefault();
              event.stopPropagation();
              event.currentTarget.querySelector("input")?.focus();
              return;
            }
            if (!row) return;
            if (event.key === "ArrowDown" || event.key === "ArrowUp") {
              event.preventDefault();
              const next = Math.min(rows.length - 1, Math.max(0, index + (event.key === "ArrowDown" ? 1 : -1)));
              (list?.children[next] as HTMLElement | undefined)?.focus();
            } else if (remove) {
              event.preventDefault();
              event.stopPropagation();
              const name = row.model.name;
              if (row.inUse) {
                setConfirmation(null);
                setNotice("In use: pick another model first");
                return;
              }
              const action = row.actions.find((a) => a === "cancel" || a === "delete");
              if (!action) return setConfirmation(null);
              if (confirmation?.name !== name || confirmation.action !== action) {
                setConfirmation({ name, action });
                setNotice(
                  action === "cancel"
                    ? `Press Ctrl+D again to cancel the download of ${name}.`
                    : `Press Ctrl+D again to delete ${name}.`,
                );
              } else act(action, name);
            } else if (event.key === "Enter" && !target.closest("button")) {
              event.preventDefault();
              const primary = row.actions.find((a) => a === "use" || a === "download" || a === "resume");
              if (primary && !event.repeat) act(primary, row.model.name);
            }
          }}
        >
          <Input
            label="Find a model"
            type="search"
            value={query}
            onChange={(event) => {
              setConfirmation(null);
              setNotice("");
              setQuery(event.target.value);
            }}
            placeholder="tiny, large, q5, parakeet, canary, moonshine"
          />
          <p className="text-xs text-secondary">
            ↑ ↓ to select · Enter to use or download · Ctrl+D twice to delete or cancel
          </p>
          {notice && (
            <p role="status" className="text-sm text-secondary">
              {notice}
            </p>
          )}
          <ul aria-label={t("Local models")} data-voice-models="" className="flex flex-col">
            {rows.map((row) => (
              <ModelLine
                key={row.model.name}
                row={row}
                confirming={confirmation?.name === row.model.name && confirmation.action === "delete"}
                onAction={(action) => act(action, row.model.name)}
              />
            ))}
          </ul>
          {rows.length === 0 && <p className="text-sm text-secondary">No matching models.</p>}
        </div>
      </section>
      <section aria-label="Read aloud" className="flex flex-col gap-3">
        <h2 className={heading}>Read aloud</h2>
        <SystemVoice selected={prefs.readAloudVoice} />
        <Choose
          label="Speed"
          choices={SPEED_CHOICES}
          value={String(prefs.readAloudRate)}
          onChange={(rate) => actions.rate(Number(rate))}
        />
        <Switch
          label="Skip code blocks"
          checked={prefs.skipCodeBlocks}
          onCheckedChange={(skip) => actions.skipCode(skip)}
        />
      </section>
    </div>
  );
}

/** How many models are on their way. */
const fetches = (status: VoiceStatus | undefined) =>
  status?.models.filter((model) => model.state === "downloading").length ?? 0;

/** The page with the app behind it. While a model is fetched it asks the app how far it is once a second. */
export function VoiceSettingsPanel({ project }: { project?: string }) {
  const client = useQueryClient();
  const prefs = useMediaPrefs();
  const [problem, setProblem] = useState("");
  const status = useQuery({
    queryKey: ["voice-status"],
    queryFn: voiceStatus,
    retry: false,
    refetchInterval: (query) => (fetches(query.state.data) > 0 ? 1000 : false),
  });
  const fetching = fetches(status.data);
  useEffect(() => {
    // A model that has arrived may be the one voice input waited for: the composers' microphones ask again.
    if (fetching === 0) void client.invalidateQueries({ queryKey: ["dictation-available"] });
  }, [fetching, client]);

  /** Runs a change and shows the state the app answers with, or why it was refused. */
  const apply = async (change: Promise<VoiceStatus>) => {
    try {
      client.setQueryData(["voice-status"], await change);
      setProblem("");
      void client.invalidateQueries({ queryKey: ["dictation-available"] });
    } catch (error) {
      setProblem(error instanceof Error ? error.message : String(error));
    }
  };
  const unload = () => {
    void voiceModelUnload().then(
      () => setProblem(""),
      (error: unknown) => setProblem(String(error)),
    );
  };
  const [importing, setImporting] = useState(false);
  const actions: VoiceSettingsActions = {
    importing,
    importModel: () => {
      setImporting(true);
      void voiceModelImport()
        .then(
          (next) => {
            if (!next) return;
            client.setQueryData(["voice-status"], next);
            setProblem("");
            void client.invalidateQueries({ queryKey: ["dictation-available"] });
          },
          (error: unknown) => setProblem(String(error)),
        )
        .finally(() => setImporting(false));
    },
    unload,
    runtime: (change) => {
      savePrefs(change);
      if (change.speechAcceleration || change.speechModelUnloadTimeout) unload();
    },
    rawAudio: (rawAudio) => void savePrefs({ rawAudio }),
    shortcut: (voiceShortcutMode) => void savePrefs({ voiceShortcutMode }),
    translate: (speechTranslateToEnglish) => void savePrefs({ speechTranslateToEnglish }),
    engine: (id) => {
      savePrefs({ voiceEngine: id });
      if (id !== "auto" && id !== "whisper") unload();
    },
    language: (language) => void apply(voiceSettingsSet({ language })),
    model: (action, name) => {
      if (action === "use") return void apply(voiceSettingsSet({ model: name }));
      if (action === "cancel") return void apply(voiceModelCancel(name));
      if (action === "delete") return void apply(voiceModelDelete(name));
      // A download and its resuming are one command: it goes on from the part that is there.
      void apply(voiceModelDownload(name));
    },
    rate: (rate) => readAloud().setRate(rate),
    skipCode: (skip) => void savePrefs({ skipCodeBlocks: skip }),
    privacy: (pane) => void mediaOpenPrivacy(pane).catch((error: unknown) => setProblem(String(error))),
  };

  if (status.isPending) {
    return (
      <p role="status" className="text-sm text-secondary">
        Reading voice settings…
      </p>
    );
  }
  if (!status.data) {
    return (
      <p role="alert" className="text-sm break-words text-danger">
        Voice settings could not be read: {String(status.error)}
      </p>
    );
  }
  return (
    <VoiceSettingsView
      project={project}
      status={status.data}
      microphone={
        <>
          <MicrophoneTests blocked={status.data.recorder} project={project} />
          <Cleanup apple={(prefs.voiceEngine === "auto" ? status.data.engine : prefs.voiceEngine) === "apple"} />
        </>
      }
      destination={<VoiceDestination engine={prefs.voiceEngine} engines={status.data.engines} />}
      prefs={prefs}
      problem={problem}
      privacy={/Mac/.test(navigator.userAgent)}
      actions={actions}
    />
  );
}
