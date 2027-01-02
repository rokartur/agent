// How replies are read aloud (Settings → Voice → Read aloud): with the system's voices, a local model or a cloud
// provider. A cloud provider reads once the page has said what goes to it and it has a key: until then the choice
// waits here and the old voice goes on, so no reading ends in a missing key.
import { Button } from "@rokartur/ui/button";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { ChoiceSelect } from "./choice-select";
import { Icon } from "./icon";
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
import { loadPrefs, savePrefs, useMediaPrefs, type ReadingChoice, type ReadingEngine } from "./media-prefs";
import { listVoices, readAloud, useReadAloudState, voiceOf } from "./read-aloud";
import { localModel } from "./read-aloud-sound";
import { SettingsGroup, SettingsRow, SettingsSection } from "./settings-layout";
import { ChoiceRow, SwitchRow } from "./settings-rows";
import { CloudKey, said } from "./voice-settings-destination";
import { modelRow, SPEED_CHOICES, type Choice, type ModelAction } from "./voice-settings-model";
import { IconAction, ModelActions, ModelLine } from "./voice-settings-parts";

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

export function ReadAloudSettings() {
  const t = useTranslation();
  const prefs = useMediaPrefs();
  /** The cloud provider chosen and not used yet. */
  const [asked, setAsked] = useState<CloudReader | null>(null);
  const [managing, setManaging] = useState(false);
  const cloud = useQuery({ queryKey: ["voice-cloud"], queryFn: voiceCloud, retry: false });
  const engine = prefs.readAloudEngine ?? "system";
  const shown = asked ?? engine;
  const keyOf = (id: string) => cloud.data?.providers.find((one) => one.id === id)?.key;
  const key = keyOf(shown);
  const hasKey = !!key && key !== "none";
  const use = (readAloudEngine: ReadingEngine) => {
    setAsked(null);
    setManaging(false);
    readAloud().stop();
    savePrefs({ readAloudEngine });
  };
  const reads = !asked && engine !== "off";
  return (
    <SettingsSection id="read-aloud" title={t("Read aloud")}>
      <SettingsGroup>
        <SettingsRow
          id="read-aloud-provider"
          title={t("Speech provider")}
          description={t(
            "Read completed replies with the play button beside Copy. Hosted providers receive the response text; a local voice runs on this device.",
          )}
          control={
            <>
              {isCloud(shown) && hasKey && (
                <IconAction
                  icon="key-round"
                  label={t("Manage read-aloud key")}
                  onClick={() => setManaging(!managing)}
                />
              )}
              <ChoiceSelect
                label={t("Speech provider")}
                value={shown}
                onChange={(next) => {
                  setManaging(false);
                  if (isCloud(next) && next !== engine) setAsked(next);
                  else use(next as ReadingEngine);
                }}
                options={[
                  { value: "off", label: t("Off") },
                  { value: "system", label: t("System voices") },
                  { value: "local", label: t("Local voice") },
                  ...Object.entries(CLOUD).map(([value, label]) => ({ value, label })),
                ]}
              />
            </>
          }
        />
        {isCloud(shown) && (asked || managing || !hasKey) && (
          <ReadingKey key={shown} provider={shown} active={!asked} onUse={() => use(shown)} />
        )}
        {shown === "system" && <SystemVoice selected={prefs.readAloudVoice} />}
        {shown === "local" && <LocalVoice choice={prefs.readAloudChoices?.local} />}
        {isCloud(shown) && !asked && hasKey && (
          <CloudVoices
            key={shown}
            provider={shown}
            asks={shown !== "openrouter" && key === "reference"}
            choice={prefs.readAloudChoices?.[shown]}
          />
        )}
        {reads && engine !== "system" && <WordTiming />}
        {reads && (
          <>
            <ChoiceRow
              title={t("Speed")}
              description={t("Playback speed.")}
              value={String(prefs.readAloudRate)}
              options={SPEED_CHOICES}
              onChange={(rate) => readAloud().setRate(Number(rate))}
            />
            <SwitchRow
              title={t("Skip code blocks")}
              description={t("Read the prose and inline identifiers without narrating fenced code blocks.")}
              checked={prefs.skipCodeBlocks}
              onChange={(skipCodeBlocks) => savePrefs({ skipCodeBlocks })}
            />
            <Preview />
          </>
        )}
      </SettingsGroup>
    </SettingsSection>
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
    <SettingsRow
      title={t("Preview")}
      description={
        played && state.status === "error" ? (
          <span role="alert">{t(state.error)}</span>
        ) : (
          t("Play a short sample using the selected speech provider.")
        )
      }
      control={
        <Button
          size="sm"
          variant="secondary"
          onClick={() => {
            setPlayed(true);
            if (playing) reader.stop(PREVIEW);
            else reader.read(PREVIEW, t("This is the voice that reads replies to you."), { plain: true });
          }}
        >
          <Icon name={playing ? "square" : "play"} className="size-4" />
          {playing ? t("Stop preview") : t("Play preview")}
        </Button>
      }
    />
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
    <ChoiceRow
      title={t("System voice")}
      description={
        missing
          ? t("This voice is no longer available. Choose another voice to read aloud.")
          : t("Word timing is estimated when the voice does not report word boundaries.")
      }
      value={selected ? "local:" + (known?.id ?? selected) : "auto"}
      onChange={(v) => savePrefs({ readAloudVoice: v === "auto" ? undefined : v.slice(6) })}
      options={[
        { value: "auto", label: t("System default") },
        ...(missing ? [{ value: "local:" + selected, label: t("Voice unavailable"), disabled: true }] : []),
        ...voices.map((v) => ({ value: "local:" + v.id, label: v.name + " (" + v.language + ")" })),
      ]}
    />
  );
}

function ReadingKey({
  provider,
  active,
  onUse,
}: {
  provider: CloudReader;
  /** It reads now; false while the user looks at what it takes. */
  active: boolean;
  onUse: () => void;
}) {
  const t = useTranslation();
  return (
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
      {!active && (
        <Button size="sm" className="self-start" onClick={onUse}>
          {t("Use {name}", { name: CLOUD[provider] })}
        </Button>
      )}
    </CloudKey>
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
  if (!listed.data)
    return (
      <SettingsRow
        title={t("Voice")}
        description={t("The model and the voice, as {company} lists them.", { company: CLOUD[provider] })}
        status={listed.error && <span role="alert">{said(listed.error)}</span>}
        control={
          asks && !wanted ? (
            <Button size="sm" variant="secondary" onClick={() => setWanted(true)}>
              {t("Choose a voice")}
            </Button>
          ) : listed.isFetching ? (
            <span role="status" className="text-xs text-muted">
              {t("Loading voices…")}
            </span>
          ) : (
            <Button size="sm" variant="secondary" onClick={() => void listed.refetch()}>
              {t("Retry loading voices")}
            </Button>
          )
        }
      />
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
  const problem =
    gone &&
    t("{company} no longer lists {name}. Choose another to read aloud.", { company: CLOUD[provider], name: gone });
  return (
    <>
      {model && (
        <ChoiceRow
          title={t("Model")}
          description={t("The {company} model that reads replies aloud.", { company: CLOUD[provider] })}
          status={problem && <span role="alert">{problem}</span>}
          value={model}
          onChange={(next) => choose(provider, own.length > 0 ? { model: next } : { ...choice, model: next })}
          options={kept(
            models.map((one) => ({ value: one.id, label: one.name })),
            model,
          )}
        />
      )}
      {voice && spoken.length > 0 && (
        <ChoiceRow
          title={t("Voice")}
          status={!model && problem && <span role="alert">{problem}</span>}
          value={voice}
          onChange={(next) => choose(provider, { ...choice, voice: next })}
          options={kept(
            spoken.map((one) => ({ value: one.id, label: one.name })),
            voice,
          )}
        />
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
  const model = listed.data.word_timing;
  const { actions, status } = row(model, undefined);
  const act = (action: ModelAction) => {
    if (action === "delete" && !confirming) return setConfirming(true);
    setConfirming(false);
    const change = { cancel: readAloudModelCancel, delete: readAloudModelDelete }[action as "cancel" | "delete"];
    void apply((change ?? readAloudModelDownload)(model.id));
  };
  return (
    <SettingsRow
      title={t("Word timing")}
      description={t(
        "Follows each spoken word exactly and starts reading right at the word you pick. Without it, the highlight is estimated, as it always is outside the Latin alphabet. The model runs on this device and is for non-commercial use only.",
      )}
      status={problem || model.problem ? <span role="alert">{problem || model.problem}</span> : status && t(...status)}
      control={
        <ModelActions
          name={t("Word timing")}
          actions={actions.filter((action) => action !== "use")}
          confirming={confirming}
          onAction={act}
        />
      }
    />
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
  if (!listed.data || listed.data.unavailable)
    return (
      <SettingsRow
        title={t("Models")}
        description={
          listed.isPending ? (
            t("Looking for local voices…")
          ) : (
            <span role="alert">{listed.data?.unavailable ?? said(listed.error)}</span>
          )
        }
      />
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
    <>
      {here && chosen.voices.length > 1 && voice && (
        <ChoiceRow
          title={t("Voice")}
          value={voice.id}
          onChange={(next) => choose("local", { model: chosen.id, voice: next })}
          options={chosen.voices.map((one) => ({ value: one.id, label: one.name }))}
        />
      )}
      <SettingsRow
        title={t("Models")}
        description={t(
          "Downloaded once to this device, which reads replies without the text leaving it. Voices are kept in ~/.agents/models/voices.",
        )}
        status={
          problem ? (
            <span role="alert">{problem}</span>
          ) : (
            !here &&
            (chosen?.state === "downloading"
              ? t("{name} reads aloud once it is downloaded.", { name: chosen.name })
              : t("There is no local voice yet. Download one below to read aloud with it."))
          )
        }
      >
        <ul aria-label={t("Local voices")} className="voice-list voice-models" onBlur={() => setConfirming("")}>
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
        <div className="mt-2 flex items-center justify-between gap-3">
          <p className="text-xs leading-normal text-muted">
            {t(
              "Already downloaded elsewhere? Select the file of a model in the list (.gguf); what else it needs is downloaded. Downloads check the Hugging Face cache first.",
            )}
          </p>
          <Button size="sm" variant="secondary" className="shrink-0" disabled={importing} onClick={importModel}>
            {importing ? t("Checking model…") : t("Use existing")}
          </Button>
        </div>
      </SettingsRow>
    </>
  );
}
