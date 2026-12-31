// How replies are read aloud (Settings → Voice → Read aloud): with the system's voices, a local model or a cloud
// provider. A cloud provider reads once the page has said what goes to it and it has a key: until then the choice
// waits here and the old voice goes on, so no reading ends in a missing key.
import { Button } from "@rokartur/ui/button";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { msg, useTranslation } from "./internationalization";
import {
  readAloudChoices,
  readAloudModelCancel,
  readAloudModelDelete,
  readAloudModelDownload,
  readAloudModelImport,
  readAloudModels,
  voiceCloud,
  type ReadingModel,
  type ReadingModels,
  type SystemVoice as Voice,
} from "./media-ipc";
import { loadPrefs, savePrefs, type MediaPrefs, type ReadingChoice, type ReadingEngine } from "./media-prefs";
import { listVoices, readAloud, useReadAloudState, voiceOf } from "./read-aloud";
import { localModel } from "./read-aloud-sound";
import { CloudKey, said } from "./voice-settings-destination";
import { modelRow, type Choice, type ModelAction } from "./voice-settings-model";
import { Choose, ModelLine } from "./voice-settings-parts";

type CloudReader = "xai" | "openrouter" | "elevenlabs";

const CLOUD: Record<CloudReader, string> = { xai: "Grok TTS", openrouter: "OpenRouter", elevenlabs: "ElevenLabs" };
const isCloud = (engine: string): engine is CloudReader => engine in CLOUD;

/** What to know of a local model before fetching it. */
const NOTES: Record<string, string> = {
  "qwen3-tts-1.7b": msg("Needs a graphics processor and about 7 GB of free memory."),
  "piper-lessac": msg("Its voice was made from recordings licensed for research only."),
};

const PREVIEW = "settings-preview";

const choose = (engine: ReadingEngine, choice: ReadingChoice) => {
  readAloud().stop();
  savePrefs({ readAloudChoices: { ...loadPrefs().readAloudChoices, [engine]: choice } });
};

export function ReadAloudVoice({ prefs }: { prefs: MediaPrefs }) {
  const t = useTranslation();
  /** The cloud provider chosen and not used yet. */
  const [asked, setAsked] = useState<CloudReader | null>(null);
  const engine = prefs.readAloudEngine ?? "system";
  const shown = asked ?? engine;
  const use = (readAloudEngine: ReadingEngine) => {
    setAsked(null);
    readAloud().stop();
    savePrefs({ readAloudEngine });
  };
  return (
    <>
      <Choose
        label={t("Read with")}
        description={t("What reads replies aloud. Saved on this device.")}
        value={shown}
        onChange={(next) => {
          if (isCloud(next) && next !== engine) setAsked(next);
          else use(next as ReadingEngine);
        }}
        choices={[
          { value: "off", label: t("Off") },
          { value: "system", label: t("System voices") },
          { value: "local", label: t("Local voice") },
          ...Object.entries(CLOUD).map(([value, label]) => ({ value, label })),
        ]}
      />
      {shown === "system" && <SystemVoice selected={prefs.readAloudVoice} />}
      {shown === "local" && <LocalVoice choice={prefs.readAloudChoices?.local} />}
      {isCloud(shown) && (
        <CloudReading
          key={shown}
          provider={shown}
          active={!asked}
          choice={prefs.readAloudChoices?.[shown]}
          onUse={() => use(shown)}
        />
      )}
      {!asked && engine !== "off" && <Preview />}
      {!asked && engine !== "off" && engine !== "system" && <WordTiming />}
    </>
  );
}

/** Reads a sentence with the voice chosen. */
function Preview() {
  const t = useTranslation();
  const reader = readAloud();
  const state = useReadAloudState();
  const [played, setPlayed] = useState(false);
  const playing = state.owner === PREVIEW;
  useEffect(() => () => reader.stop(PREVIEW), [reader]);
  return (
    <div className="flex flex-col items-start gap-2">
      <Button
        size="sm"
        variant="secondary"
        onClick={() => {
          setPlayed(true);
          if (playing) reader.stop(PREVIEW);
          else reader.read(PREVIEW, t("This is the voice that reads replies to you."), { plain: true });
        }}
      >
        {playing ? t("Stop preview") : t("Play preview")}
      </Button>
      {played && state.status === "error" && (
        <p role="alert" className="text-sm break-words text-danger">
          {t(state.error)}
        </p>
      )}
    </div>
  );
}

function SystemVoice({ selected }: { selected?: string }) {
  const t = useTranslation();
  const [listed, setListed] = useState<Voice[]>();
  useEffect(() => {
    const synth = window.speechSynthesis;
    const refresh = () => void listVoices().then(setListed);
    synth?.addEventListener?.("voiceschanged", refresh);
    // A voice is added in the system's settings: the list is read again on the way back.
    window.addEventListener("focus", refresh);
    refresh();
    return () => {
      synth?.removeEventListener?.("voiceschanged", refresh);
      window.removeEventListener("focus", refresh);
    };
  }, []);
  const voices = listed ?? [];
  const known = voiceOf(voices, selected);
  const missing = listed && selected && !known;
  return (
    <Choose
      label={t("System voice")}
      description={
        missing
          ? t("This voice is no longer available. Choose another voice to read aloud.")
          : t("Word timing is estimated when the voice does not report word boundaries.")
      }
      value={selected ? "local:" + (known?.id ?? selected) : "auto"}
      onChange={(v) => savePrefs({ readAloudVoice: v === "auto" ? undefined : v.slice(6) })}
      choices={[
        { value: "auto", label: t("System default") },
        ...(missing ? [{ value: "local:" + selected, label: t("Voice unavailable"), disabled: true }] : []),
        ...voices.map((v) => ({ value: "local:" + v.id, label: v.name + " (" + v.language + ")" })),
      ]}
    />
  );
}

function CloudReading({
  provider,
  active,
  choice,
  onUse,
}: {
  provider: CloudReader;
  /** It reads now; false while the user looks at what it takes. */
  active: boolean;
  choice?: ReadingChoice;
  onUse: () => void;
}) {
  const t = useTranslation();
  const cloud = useQuery({ queryKey: ["voice-cloud"], queryFn: voiceCloud, retry: false });
  const key = cloud.data?.providers.find((one) => one.id === provider)?.key;
  return (
    <div data-read-aloud={provider} data-active={active} className="flex flex-col gap-3">
      <CloudKey
        provider={provider}
        about={
          provider === "openrouter"
            ? msg(
                "The text of each reply you read aloud goes to OpenRouter, which passes it to the company that runs the model and bills your account. Dictation shares this key.",
              )
            : msg(
                "The text of each reply you read aloud goes to {company}, which bills your API key for it. Dictation shares this key.",
              )
        }
        missing={msg("There is no {company} API key yet, so it cannot read aloud.")}
        needed={active}
        save={active ? t("Save key") : t("Save and use {name}", { name: CLOUD[provider] })}
        onKey={active ? undefined : onUse}
      >
        {active ? (
          <CloudVoices provider={provider} asks={provider !== "openrouter" && key === "reference"} choice={choice} />
        ) : (
          <div>
            <Button size="sm" onClick={onUse}>
              {t("Use {name}", { name: CLOUD[provider] })}
            </Button>
          </div>
        )}
      </CloudKey>
    </div>
  );
}

/** The choices of a list, with the one saved when the list has it no more. */
const kept = (choices: Choice[], value: string) =>
  choices.some((choice) => choice.value === value) ? choices : [{ value, label: value, disabled: true }, ...choices];

/** The model and voice of a cloud provider, as it lists them. */
function CloudVoices({
  provider,
  asks,
  choice = {},
}: {
  provider: CloudReader;
  /** Its key is the user's own item, which may take a prompt to open: listing waits for a press. */
  asks: boolean;
  choice?: ReadingChoice;
}) {
  const t = useTranslation();
  const [wanted, setWanted] = useState(false);
  const listed = useQuery({
    queryKey: ["read-aloud-choices", provider],
    queryFn: () => readAloudChoices(provider),
    enabled: !asks || wanted,
    retry: false,
    staleTime: 10 * 60_000,
  });
  if (asks && !wanted)
    return (
      <div>
        <Button size="sm" variant="secondary" onClick={() => setWanted(true)}>
          {t("Choose a voice")}
        </Button>
      </div>
    );
  if (listed.isPending) return <p role="status">{t("Loading voices…")}</p>;
  if (!listed.data)
    return (
      <div className="flex flex-col items-start gap-2">
        <p role="alert" className="text-sm break-words text-danger">
          {said(listed.error)}
        </p>
        <Button size="sm" variant="secondary" onClick={() => void listed.refetch()}>
          {t("Retry loading voices")}
        </Button>
      </div>
    );
  const { models, voices } = listed.data;
  const model = choice.model ?? models[0]?.id;
  const own = models.find((one) => one.id === model)?.voices ?? [];
  const spoken = own.length > 0 ? own.map((id) => ({ id, name: id })) : voices;
  const voice = choice.voice ?? spoken[0]?.id;
  const gone = [
    model && !models.some((one) => one.id === model) && model,
    voice && spoken.length > 0 && !spoken.some((one) => one.id === voice) && voice,
  ].find(Boolean);
  return (
    <>
      {model && (
        <Choose
          label={t("Voice model")}
          value={model}
          onChange={(next) => choose(provider, own.length > 0 ? { model: next } : { ...choice, model: next })}
          choices={kept(
            models.map((one) => ({ value: one.id, label: one.name })),
            model,
          )}
        />
      )}
      {voice && spoken.length > 0 && (
        <Choose
          label={t("Voice")}
          value={voice}
          onChange={(next) => choose(provider, { ...choice, voice: next })}
          choices={kept(
            spoken.map((one) => ({ value: one.id, label: one.name })),
            voice,
          )}
        />
      )}
      {gone && (
        <p role="alert" className="text-sm text-danger">
          {t("{company} no longer lists {name}. Choose another to read aloud.", {
            company: CLOUD[provider],
            name: gone,
          })}
        </p>
      )}
    </>
  );
}

const fetching = (models: ReadingModels | undefined) =>
  !!models && [...models.models, models.word_timing].some((model) => model.state === "downloading");

/** The row the models of dictation have. */
const row = (model: ReadingModel, chosen: ReadingModel | undefined) =>
  modelRow({ ...model, speed: 0, accuracy: 0, known: true, detects: true, translates: false }, chosen?.name ?? "");

/** The models on this device, and a change to them with why it failed. */
function useReadingModels() {
  const client = useQueryClient();
  const [problem, setProblem] = useState("");
  const listed = useQuery({
    queryKey: ["read-aloud-models"],
    queryFn: readAloudModels,
    retry: false,
    refetchInterval: (query) => (fetching(query.state.data) ? 1000 : false),
  });
  // A reading that finds the engine damaged removes it, and the models then need a download.
  const failed = useReadAloudState().status === "error";
  useEffect(() => {
    if (failed) void client.invalidateQueries({ queryKey: ["read-aloud-models"] });
  }, [failed, client]);
  const apply = async (change: Promise<ReadingModels>) => {
    try {
      client.setQueryData(["read-aloud-models"], await change);
      setProblem("");
    } catch (error) {
      setProblem(said(error));
    }
  };
  return { listed, problem, apply, setProblem };
}

/** The model that finds the word that sounds, for a voice whose sound the app has; the system's voices give none. */
function WordTiming() {
  const t = useTranslation();
  const { listed, problem, apply } = useReadingModels();
  const [confirming, setConfirming] = useState(false);
  if (!listed.data || listed.data.unavailable) return null;
  const model = { ...listed.data.word_timing, name: t("Word timing") };
  const { actions, ...rest } = row(model, undefined);
  const act = (action: ModelAction) => {
    if (action === "delete" && !confirming) return setConfirming(true);
    setConfirming(false);
    const change = { cancel: readAloudModelCancel, delete: readAloudModelDelete }[action as "cancel" | "delete"];
    void apply((change ?? readAloudModelDownload)(model.id));
  };
  return (
    <ul data-word-timing aria-label={t("Word timing")} onBlur={() => setConfirming(false)}>
      <ModelLine
        row={{ ...rest, actions: actions.filter((action) => action !== "use") }}
        note={t(
          "Marks each word as it is heard and starts right at the word you pick. Without it the marked word is an estimate, as it always is for words outside the Latin alphabet. It runs on this device and is for non-commercial use only.",
        )}
        confirming={confirming}
        onAction={act}
      />
      {problem && (
        <li role="alert" className="px-2 text-sm break-words text-danger">
          {problem}
        </li>
      )}
    </ul>
  );
}

/** The models that read on this device, with their downloads. */
function LocalVoice({ choice }: { choice?: ReadingChoice }) {
  const t = useTranslation();
  const client = useQueryClient();
  const { listed, problem, apply, setProblem } = useReadingModels();
  const [importing, setImporting] = useState(false);
  /** The model whose Delete was pressed once. */
  const [confirming, setConfirming] = useState("");
  if (listed.isPending) return <p role="status">{t("Looking for local voices…")}</p>;
  if (!listed.data || listed.data.unavailable)
    return (
      <p role="alert" className="text-sm break-words text-danger">
        {listed.data?.unavailable ?? said(listed.error)}
      </p>
    );
  const { models } = listed.data;
  const chosen = models.find((model) => model.id === localModel(choice));
  const here = chosen?.state === "installed";
  const voice = chosen?.voices.find((one) => one.id === choice?.voice) ?? chosen?.voices[0];
  const act = (action: ModelAction, { id }: ReadingModel) => {
    if (action === "delete" && confirming !== id) return setConfirming(id);
    setConfirming("");
    if (action === "use") return choose("local", { model: id });
    if (action === "cancel") return void apply(readAloudModelCancel(id));
    if (action === "delete") return void apply(readAloudModelDelete(id));
    // The first voice fetched is the one to read with.
    if (!here && chosen?.state !== "downloading" && chosen?.id !== id) choose("local", { model: id });
    void apply(readAloudModelDownload(id));
  };
  const importModel = () => {
    setImporting(true);
    void readAloudModelImport()
      .then(
        (taken) => {
          if (!taken) return;
          client.setQueryData(["read-aloud-models"], taken[1]);
          setProblem("");
          choose("local", { model: taken[0] });
        },
        (error: unknown) => setProblem(said(error)),
      )
      .finally(() => setImporting(false));
  };
  return (
    <div data-read-aloud="local" className="flex flex-col gap-3">
      <p className="text-sm text-secondary">
        {t("Replies are read on this device and nothing is sent anywhere. Voices are kept in ~/.agents/models/voices.")}
      </p>
      {!here && (
        <p
          role={chosen?.state === "downloading" ? "status" : "alert"}
          className={chosen?.state === "downloading" ? "text-sm" : "text-sm text-danger"}
        >
          {chosen?.state === "downloading"
            ? t("{name} reads aloud once it is downloaded.", { name: chosen.name })
            : t("There is no local voice yet. Download one below to read aloud with it.")}
        </p>
      )}
      {here && chosen.voices.length > 1 && voice && (
        <Choose
          label={t("Voice")}
          value={voice.id}
          onChange={(next) => choose("local", { model: chosen.id, voice: next })}
          choices={chosen.voices.map((one) => ({ value: one.id, label: one.name }))}
        />
      )}
      <div>
        <Button size="sm" variant="secondary" disabled={importing} onClick={importModel}>
          {importing ? t("Checking model…") : t("Use existing")}
        </Button>
      </div>
      <p className="text-xs text-secondary">
        {t(
          "Select the file of a model in the list (.gguf); what else it needs is downloaded. Downloads check the Hugging Face cache first.",
        )}
      </p>
      {problem && (
        <p role="alert" className="text-sm break-words text-danger">
          {problem}
        </p>
      )}
      <ul aria-label={t("Local voices")} className="flex flex-col" onBlur={() => setConfirming("")}>
        {models.map((model) => (
          <ModelLine
            key={model.id}
            row={row(model, chosen)}
            note={NOTES[model.id] && t(NOTES[model.id]!)}
            confirming={confirming === model.id}
            onAction={(action) => act(action, model)}
          />
        ))}
      </ul>
    </div>
  );
}
