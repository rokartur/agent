// The Voice page of Settings, and where the composer's `/voice settings` leads: the engine voice input uses on this
// device, the CLI's `/voice settings` (the language and the local model, with its downloads) and how replies are read
// aloud. The language and a whisper model live in ~/.agents/settings.json, so the CLI and the app share them; a model
// the CLI cannot run is the app's own setting, and the engine and the read-aloud choices are this device's own
// (media-prefs.ts). The rows, their text and order are T3 Code's,
// apps/web/src/components/settings/VoiceSettingsPanel.tsx at 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { Textarea } from "@rokartur/ui/textarea";
import { matchesKeyboardEvent } from "@tanstack/react-hotkeys";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useState, type KeyboardEvent } from "react";
import { ChoiceSelect } from "./choice-select";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import {
  mediaOpenPrivacy,
  voiceCleanupModels,
  voiceModelCancel,
  voiceModelDelete,
  voiceModelDownload,
  voiceModelImport,
  voiceModelUnload,
  voiceSettingsSet,
  voiceSilenceModel,
  voiceStatus,
  type VoiceModel,
  type VoiceStatus,
} from "./media-ipc";
import { DEFAULT_PREFS, savePrefs, unloadTimes, useMediaPrefs, type MediaPrefs } from "./media-prefs";
import { MicrophoneOrderRow, MicrophoneTestRow } from "./microphone-tests";
import { AdvancedSettings, SettingsGroup, SettingsRow, SettingsSection } from "./settings-layout";
import { ChoiceRow, SwitchRow } from "./settings-rows";
import { SpeechDictionary } from "./settings-speech-dictionary";
import { useControls, useTextGenerators } from "./text-generators";
import { DestinationRows } from "./voice-settings-destination";
import {
  filterChoices,
  languageChoices,
  languageNote,
  modelRows,
  modelSize,
  percent,
  type ModelAction,
  type ModelSort,
} from "./voice-settings-model";
import { AdvancedGroup, IconAction, ModelLine } from "./voice-settings-parts";
import { ReadAloudSettings } from "./voice-settings-reading";

const ADVANCED = [
  "voice-input",
  "voice-microphones",
  "microphone-test",
  "dictation-shortcut-mode",
  "voice-look",
  "speech-translate-to-english",
  "speech-silence-filtering",
  "remove-filler-words",
  "voice-streaming",
  "voice-acceleration",
  "voice-unload",
  "speech-models",
  "speech-project-dictionary",
  "speech-cleanup",
];

const unload = () => void voiceModelUnload().catch(() => {});

/** Runs a change of the app's own voice settings and shows the state it answers with, or why it was refused. */
type Change = (change: Promise<VoiceStatus | null>) => Promise<void>;

export function VoiceSettingsPanel({ project }: { project?: string }) {
  const t = useTranslation();
  const client = useQueryClient();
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
  const apply: Change = async (change) => {
    try {
      const next = await change;
      if (next) client.setQueryData(["voice-status"], next);
      setProblem("");
      void client.invalidateQueries({ queryKey: ["dictation-available"] });
    } catch (error) {
      setProblem(error instanceof Error ? error.message : String(error));
    }
  };
  return (
    <>
      {problem && (
        <p role="alert" className="settings-alert text-sm break-words">
          {problem}
        </p>
      )}
      <SettingsSection id="voice-transcription" title={t("Transcription")}>
        {status.data ? (
          <Transcription project={project} status={status.data} apply={apply} />
        ) : (
          <SettingsGroup>
            <p role={status.isPending ? "status" : "alert"} className="settings-block text-sm text-muted">
              {status.isPending
                ? t("Reading voice settings…")
                : t("Voice settings could not be read: {reason}", { reason: String(status.error) })}
            </p>
          </SettingsGroup>
        )}
      </SettingsSection>
      <ReadAloudSettings />
    </>
  );
}

/** How many models are on their way. */
const fetches = (status: VoiceStatus | undefined) =>
  status?.models.filter((model) => model.state === "downloading").length ?? 0;

function Transcription({ project, status, apply }: { project?: string; status: VoiceStatus; apply: Change }) {
  const t = useTranslation();
  const prefs = useMediaPrefs();
  const engine = prefs.voiceEngine === "auto" ? status.engine : prefs.voiceEngine;
  const apple = engine === "apple";
  const model = status.models.find((one) => one.name === status.model);
  const note = model && engine === "whisper" && languageNote(model, status.language);
  return (
    <SettingsGroup>
      <DestinationRows status={status} engine={prefs.voiceEngine} />
      {engine === "whisper" && model && <ModelSummary model={model} apply={apply} />}
      <ChoiceRow
        id="speech-language"
        title={t("Language")}
        description={
          model?.languages.length
            ? t("The language the model listens for.")
            : t(
                "The language whisper listens for. Automatic detection takes about 0.2 s longer and can misread a clip of a second or two.",
              )
        }
        status={note && t(...note)}
        value={status.language}
        options={languageChoices(status.language, model).map((one) => ({ ...one, label: t(one.label) }))}
        onChange={(language) => void apply(voiceSettingsSet({ language }))}
      />
      <SpeechDictionary />
      <CleanupRow />
      <SwitchRow
        id="voice-raw-audio"
        title={t("Raw audio")}
        description={t("Attach a recording instead of transcribing it when the model supports audio.")}
        status={status.recorder}
        checked={prefs.rawAudio}
        onChange={(rawAudio) => savePrefs({ rawAudio })}
      />
      <AdvancedSettings targetIds={ADVANCED}>
        <AdvancedGroup id="voice-input" title={t("Microphone")}>
          <MicrophoneOrderRow />
          <MicrophoneTestRow project={project} blocked={status.recorder} />
          <ShortcutRow />
          <ChoiceRow
            id="voice-look"
            title={t("Recording effect")}
            description={t("What your voice is drawn with in the message field.")}
            value={prefs.voiceLook}
            options={[
              { value: "characters", label: t("Characters") },
              { value: "dots", label: t("Dots") },
            ]}
            onChange={(voiceLook) => savePrefs({ voiceLook })}
            reset={
              prefs.voiceLook !== DEFAULT_PREFS.voiceLook && {
                label: t("Reset recording effect to default"),
                run: () => savePrefs({ voiceLook: DEFAULT_PREFS.voiceLook }),
              }
            }
          />
          {/Mac/.test(navigator.userAgent) && <PrivacyRow />}
        </AdvancedGroup>
        <AdvancedGroup title={t("Recognition")}>
          <Recognition prefs={prefs} apple={apple} model={model} />
        </AdvancedGroup>
        <AdvancedGroup title={t("Models")}>
          <UnloadRow />
          <ModelBrowser status={status} apply={apply} />
        </AdvancedGroup>
        {project && (
          <AdvancedGroup title={t("Dictionary")}>
            <SpeechDictionary key={project} project={project} />
          </AdvancedGroup>
        )}
        {prefs.speechPostProcessingModelSelection && (
          <AdvancedGroup id="speech-cleanup" title={t("Cleanup")}>
            <Cleanup prefs={prefs} />
          </AdvancedGroup>
        )}
      </AdvancedSettings>
    </SettingsGroup>
  );
}

/** One line on the model in use, so the list under Advanced is only for choosing another. */
function ModelSummary({ model, apply }: { model: VoiceModel; apply: Change }) {
  const t = useTranslation();
  const state = {
    installed: t("Ready"),
    downloading: t("{percent}% downloaded", { percent: percent(model) }),
    partial: t("Paused at {percent}%", { percent: percent(model) }),
    missing: t("Not downloaded"),
  }[model.state];
  const fetchable = model.state === "partial" || (model.state === "missing" && model.known);
  return (
    <SettingsRow
      title={t("Model")}
      description={
        <span aria-live="polite">{[model.name, modelSize(model.bytes), state].filter(Boolean).join(" · ")}</span>
      }
      control={
        fetchable && (
          <Button size="sm" variant="secondary" onClick={() => void apply(voiceModelDownload(model.name))}>
            <Icon name="download" className="size-4" />
            {t("Download")}
          </Button>
        )
      }
    />
  );
}

function ShortcutRow() {
  const t = useTranslation();
  const { voiceShortcutMode } = useMediaPrefs();
  return (
    <ChoiceRow
      id="dictation-shortcut-mode"
      title={t("Dictation shortcut")}
      description={
        {
          auto: t("Tap to toggle, hold to talk."),
          hold: t("Record while held."),
          toggle: t("Tap to start, tap to stop."),
        }[voiceShortcutMode]
      }
      value={voiceShortcutMode}
      options={[
        { value: "auto", label: t("Auto") },
        { value: "hold", label: t("Hold") },
        { value: "toggle", label: t("Toggle") },
      ]}
      onChange={(mode) => savePrefs({ voiceShortcutMode: mode })}
    />
  );
}

function PrivacyRow() {
  const t = useTranslation();
  const [problem, setProblem] = useState("");
  const open = (pane: "microphone" | "speech_recognition") =>
    void mediaOpenPrivacy(pane).then(
      () => setProblem(""),
      (error: unknown) => setProblem(String(error)),
    );
  return (
    <SettingsRow
      title={t("System permissions")}
      description={t("macOS decides whether Agent may hear the microphone and use speech recognition.")}
      status={problem && <span role="alert">{problem}</span>}
      control={
        <>
          <Button size="sm" variant="secondary" onClick={() => open("microphone")}>
            {t("Microphone")}
          </Button>
          <Button size="sm" variant="secondary" onClick={() => open("speech_recognition")}>
            {t("Speech recognition")}
          </Button>
        </>
      }
    />
  );
}

function Recognition({ prefs, apple, model }: { prefs: MediaPrefs; apple: boolean; model?: VoiceModel }) {
  const t = useTranslation();
  const detector = useQuery({
    queryKey: ["voice-silence-model"],
    queryFn: () => voiceSilenceModel(false),
    retry: false,
    enabled: !apple,
  });
  const [installing, setInstalling] = useState(false);
  const [problem, setProblem] = useState("");
  const install = async () => {
    setInstalling(true);
    setProblem("");
    try {
      await voiceSilenceModel(true);
      await detector.refetch();
    } catch (error) {
      setProblem(String(error));
    } finally {
      setInstalling(false);
    }
  };
  const missing = !apple && !detector.data;
  return (
    <>
      <SwitchRow
        id="speech-translate-to-english"
        title={t("Translate to English")}
        description={
          model?.translates
            ? t("Speak any language and get English text.")
            : t("Translation requires a multilingual Whisper model other than Turbo, or a Canary model.")
        }
        disabled={!model?.translates}
        checked={!!model?.translates && prefs.speechTranslateToEnglish}
        onChange={(speechTranslateToEnglish) => savePrefs({ speechTranslateToEnglish })}
      />
      {missing ? (
        <SettingsRow
          id="speech-silence-filtering"
          title={t("Silence filtering")}
          description={t("Skip silence and background noise before transcribing.")}
          status={problem && <span role="alert">{problem}</span>}
          control={
            <Button
              size="sm"
              variant="secondary"
              disabled={installing || detector.isFetching}
              onClick={() => void install()}
            >
              {installing ? t("Installing…") : t("Install Silero VAD (885 KB)")}
            </Button>
          }
        />
      ) : (
        <SwitchRow
          id="speech-silence-filtering"
          title={t("Silence filtering")}
          description={
            apple
              ? t("Apple Speech handles silence itself.")
              : t("Skip silence and background noise before transcribing.")
          }
          disabled={apple}
          checked={!apple && prefs.speechSilenceFiltering !== false}
          onChange={(speechSilenceFiltering) => {
            savePrefs({ speechSilenceFiltering });
            unload();
          }}
        />
      )}
      <SwitchRow
        id="remove-filler-words"
        title={t("Remove filler words")}
        description={apple ? t("Not available with Apple Speech.") : t("Drop “um” and “uh” from transcripts.")}
        disabled={apple}
        checked={!apple && prefs.speechRemoveFillerWords !== false}
        onChange={(speechRemoveFillerWords) => savePrefs({ speechRemoveFillerWords })}
      />
      <SwitchRow
        id="voice-streaming"
        title={t("Streaming transcription")}
        description={t(
          "Transcribe while recording. Either way, the draft updates after you stop. Turn off to transcribe after stopping, which may help when transcription falls behind.",
        )}
        checked={prefs.speechStreaming}
        onChange={(speechStreaming) => savePrefs({ speechStreaming })}
      />
      <ChoiceRow
        id="voice-acceleration"
        title={t("Hardware")}
        description={t("Auto uses this computer’s GPU when it has one. If it fails, the model runs once more on CPU.")}
        value={prefs.speechAcceleration}
        options={[
          { value: "auto", label: t("Auto") },
          { value: "cpu", label: t("CPU") },
          { value: "gpu:default", label: t("GPU") },
        ]}
        onChange={(speechAcceleration) => {
          savePrefs({ speechAcceleration });
          unload();
        }}
      />
    </>
  );
}

function UnloadRow() {
  const t = useTranslation();
  const { speechModelUnloadTimeout } = useMediaPrefs();
  const [problem, setProblem] = useState("");
  const labels = [
    t("Immediately"),
    t("2 minutes"),
    t("5 minutes"),
    t("10 minutes"),
    t("15 minutes"),
    t("1 hour"),
    t("Never"),
  ];
  return (
    <SettingsRow
      id="voice-unload"
      title={t("Unload model")}
      description={t("Release the model’s memory after it sits idle. It loads again the next time you transcribe.")}
      status={problem && <span role="alert">{problem}</span>}
      control={
        <>
          <Button
            size="sm"
            variant="secondary"
            onClick={() =>
              void voiceModelUnload().then(
                () => setProblem(""),
                (error: unknown) => setProblem(String(error)),
              )
            }
          >
            {t("Unload now")}
          </Button>
          <ChoiceSelect
            label={t("Unload model")}
            value={speechModelUnloadTimeout}
            options={unloadTimes.map((value, index) => ({ value, label: labels[index]! }))}
            onChange={(timeout) => {
              savePrefs({ speechModelUnloadTimeout: timeout });
              unload();
            }}
          />
        </>
      }
    />
  );
}

/** The local models of the CLI's `/voice settings`. In the list ↑ and ↓ move, Enter uses or downloads and Ctrl+D
 * pressed twice deletes or cancels, as there. */
function ModelBrowser({ status, apply }: { status: VoiceStatus; apply: Change }) {
  const t = useTranslation();
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState("auto");
  const [sort, setSort] = useState<ModelSort>("recommended");
  const [importing, setImporting] = useState(false);
  /** The model whose Delete or Ctrl+D was pressed once. */
  const [confirmation, setConfirmation] = useState<{ name: string; action: ModelAction } | null>(null);
  const [notice, setNotice] = useState("");
  const rows = modelRows(status, query, filter, sort);
  const act = (action: ModelAction, name: string) => {
    // A model is hundreds of megabytes that take minutes to fetch again, so deleting takes a second press.
    if (action === "delete" && (confirmation?.name !== name || confirmation.action !== action)) {
      setConfirmation({ name, action });
      return;
    }
    setConfirmation(null);
    if (action === "use") void apply(voiceSettingsSet({ model: name }));
    else if (action === "cancel") void apply(voiceModelCancel(name));
    else if (action === "delete") void apply(voiceModelDelete(name));
    // A download and its resuming are one command: it goes on from the part that is there.
    else void apply(voiceModelDownload(name));
  };
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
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
    if ((event.key === "ArrowDown" || event.key === "ArrowUp") && !target.closest("button")) {
      event.preventDefault();
      const next = Math.min(rows.length - 1, Math.max(0, index + (event.key === "ArrowDown" ? 1 : -1)));
      (list?.children[next] as HTMLElement | undefined)?.focus();
    } else if (remove) {
      event.preventDefault();
      event.stopPropagation();
      const { name } = row.model;
      if (row.inUse) {
        setConfirmation(null);
        setNotice(t("In use: pick another model first."));
        return;
      }
      const action = row.actions.find((one) => one === "cancel" || one === "delete");
      if (!action) return setConfirmation(null);
      if (confirmation?.name === name && confirmation.action === action) return act(action, name);
      setConfirmation({ name, action });
      setNotice(
        action === "cancel"
          ? t("Press Ctrl+D again to cancel the download of {name}.", { name })
          : t("Press Ctrl+D again to delete {name}.", { name }),
      );
    } else if (event.key === "Enter" && !target.closest("button")) {
      event.preventDefault();
      const primary = row.actions.find((one) => one === "use" || one === "download" || one === "resume");
      if (primary && !event.repeat) act(primary, row.model.name);
    }
  };
  const importModel = async () => {
    setImporting(true);
    await apply(voiceModelImport());
    setImporting(false);
  };
  return (
    <SettingsRow
      id="speech-models"
      title={t("Models")}
      description={t(
        "The language and a Whisper model are shared with /voice in Agent CLI. A Parakeet, Canary or Moonshine model is used by this app only. Models are kept in ~/.agents/models.",
      )}
    >
      <div
        onBlur={() => {
          setConfirmation(null);
          setNotice("");
        }}
        onKeyDown={onKeyDown}
      >
        <div className="flex flex-wrap items-center gap-2">
          <div className="min-w-40 flex-1">
            <Input
              label={t("Search transcription models")}
              hideLabel
              type="search"
              value={query}
              placeholder={t("Search transcription models")}
              onChange={(event) => {
                setConfirmation(null);
                setNotice("");
                setQuery(event.target.value);
              }}
            />
          </div>
          <ChoiceSelect
            label={t("Filter by language")}
            value={filter}
            options={[
              { value: "auto", label: t("All languages") },
              ...filterChoices(status.models).map((one) => ({ ...one, label: t(one.label) })),
            ]}
            onChange={setFilter}
          />
          <ChoiceSelect
            label={t("Sort models")}
            value={sort}
            options={[
              { value: "recommended", label: t("Recommended") },
              { value: "size", label: t("Smallest") },
              { value: "accuracy", label: t("Most accurate") },
              { value: "speed", label: t("Fastest") },
            ]}
            onChange={setSort}
          />
        </div>
        {notice && (
          <p role="status" className="mt-2 text-xs text-muted">
            {notice}
          </p>
        )}
        <ul aria-label={t("Transcription models")} data-voice-models="" className="voice-list voice-models">
          {rows.map((row) => (
            <ModelLine
              key={row.model.name}
              row={row}
              confirming={confirmation?.name === row.model.name && confirmation.action === "delete"}
              onAction={(action) => act(action, row.model.name)}
            />
          ))}
        </ul>
        {rows.length === 0 && <p className="py-3 text-sm text-muted">{t("No models match.")}</p>}
      </div>
      <div className="mt-2 flex items-center justify-between gap-3">
        <p className="text-xs leading-normal text-muted">
          {t(
            "Already downloaded elsewhere? Select a file of a model in the list: Whisper as GGML (.bin), or Parakeet, Canary or Moonshine as GGUF (.gguf). Downloads check Handy and Hugging Face caches first.",
          )}
        </p>
        <Button
          size="sm"
          variant="secondary"
          className="shrink-0"
          disabled={importing}
          onClick={() => void importModel()}
        >
          {importing ? t("Checking model…") : t("Use existing")}
        </Button>
      </div>
    </SettingsRow>
  );
}

const TEXT_GENERATOR = "ade:text-generator";

/** The models of the local Ollama, asked for only when the user turns cleanup on or looks for one. */
const useCleanupModels = () =>
  useQuery({ queryKey: ["voice-cleanup-models"], queryFn: voiceCleanupModels, enabled: false, retry: false });

function CleanupRow() {
  const t = useTranslation();
  const { speechPostProcessingModelSelection: model } = useMediaPrefs();
  const generators = useTextGenerators().data;
  const local = useCleanupModels();
  const [problem, setProblem] = useState("");
  const turn = async (on: boolean) => {
    setProblem("");
    if (!on) return savePrefs({ speechPostProcessingModelSelection: "" });
    if (generators?.voice || generators?.default)
      return savePrefs({ speechPostProcessingModelSelection: TEXT_GENERATOR });
    const { data, error } = await local.refetch();
    const first = data?.[0];
    if (first) savePrefs({ speechPostProcessingModelSelection: first });
    else
      setProblem(
        error
          ? String(error)
          : t("There is no cleanup model yet: add a text generator in Providers or a model in Ollama."),
      );
  };
  return (
    <SwitchRow
      id="speech-post-processing"
      title={t("Clean up transcripts")}
      description={t("Off by default. Sends the transcript, never audio, to the cleanup model.")}
      status={problem && <span role="alert">{problem}</span>}
      disabled={local.isFetching}
      checked={!!model}
      onChange={(on) => void turn(on)}
    />
  );
}

function Cleanup({ prefs }: { prefs: MediaPrefs }) {
  const t = useTranslation();
  const generators = useTextGenerators().data;
  const { run, busy, error } = useControls();
  const local = useCleanupModels();
  const model = prefs.speechPostProcessingModelSelection ?? "";
  const custom = prefs.speechPostProcessingPrompt !== undefined;
  const generator = (id: string) => `generator:${id}`;
  const locals = [...new Set([...(local.data ?? []), ...(model === TEXT_GENERATOR ? [] : [model])])];
  const pick = (value: string) => {
    if (!value.startsWith("generator:")) return savePrefs({ speechPostProcessingModelSelection: value });
    savePrefs({ speechPostProcessingModelSelection: TEXT_GENERATOR });
    void run("choose", { task: "voice", id: value.slice("generator:".length) });
  };
  return (
    <>
      <ChoiceRow
        title={t("Instructions")}
        description={
          custom
            ? t("Your own instructions for cleanup.")
            : t("Correct punctuation and spelling without changing meaning.")
        }
        value={custom ? "custom" : "default"}
        options={[
          { value: "default", label: t("Built-in") },
          { value: "custom", label: t("Custom") },
        ]}
        onChange={(mode) =>
          savePrefs({
            speechPostProcessingPrompt:
              mode === "custom" ? "Correct punctuation and spelling without changing meaning." : undefined,
          })
        }
      >
        {custom && (
          <Textarea
            label={t("Custom cleanup instructions")}
            hideLabel
            maxLength={2048}
            value={prefs.speechPostProcessingPrompt}
            onChange={(event) => savePrefs({ speechPostProcessingPrompt: event.currentTarget.value })}
          />
        )}
      </ChoiceRow>
      <SettingsRow
        title={t("Cleanup model")}
        description={t("A text generator from Providers, or an Ollama model that edits transcripts on this device.")}
        status={
          error || local.error ? (
            <span role="alert">{error || String(local.error)}</span>
          ) : (
            local.data?.length === 0 && t("No local GGUF models found.")
          )
        }
        control={
          <>
            <IconAction
              icon="refresh-cw"
              label={t("Find local Ollama models")}
              disabled={local.isFetching}
              onClick={() => void local.refetch()}
            />
            <ChoiceSelect
              label={t("Cleanup model")}
              disabled={busy || generators?.locked}
              value={model === TEXT_GENERATOR ? generator(generators?.voice ?? "") : model}
              options={[
                ...(generators?.default || model === TEXT_GENERATOR
                  ? [{ value: generator(""), label: t("Text generation model") }]
                  : []),
                ...(generators?.items ?? [])
                  .filter((one) => one.enabled)
                  .map((one) => ({ value: generator(one.id), label: `${one.kind} · ${one.model}` })),
                ...locals.map((value) => ({ value, label: value })),
              ]}
              onChange={pick}
            />
          </>
        }
      />
      <SettingsRow
        title={t("Correction cue")}
        description={t("The phrase you say to fix a mistake, like “scratch that”.")}
        control={
          <div className="w-40">
            <Input
              key={prefs.speechCorrectionWord}
              label={t("Correction cue")}
              hideLabel
              maxLength={64}
              placeholder={t("sorry")}
              defaultValue={prefs.speechCorrectionWord ?? ""}
              onBlur={(event) => {
                const next = event.target.value.trim();
                if (next !== (prefs.speechCorrectionWord ?? "")) savePrefs({ speechCorrectionWord: next });
              }}
            />
          </div>
        }
      />
    </>
  );
}
