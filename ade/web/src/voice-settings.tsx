// The Voice page of Settings, and where the composer's `/voice settings` leads: the engine voice input uses on this
// device, the CLI's `/voice settings` (the language and the whisper model, with its downloads) and how replies are
// read aloud. The language and the model live in ~/.agents/settings.json, so the CLI and the app share them; the
// engine and the read-aloud choices are this device's own (media-prefs.ts).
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
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import {
  mediaOpenPrivacy,
  voiceModelCancel,
  voiceModelDelete,
  voiceModelDownload,
  voiceSettingsSet,
  voiceStatus,
  type PrivacyPane,
  type VoiceStatus,
} from "./media-ipc";
import { savePrefs, useMediaPrefs, type MediaPrefs } from "./media-prefs";
import { readAloud } from "./read-aloud";
import {
  SPEED_CHOICES,
  actionLabel,
  engineChoices,
  engineLine,
  englishOnly,
  languageChoices,
  languageNote,
  meter,
  modelRows,
  modelSize,
  type Choice,
  type ModelAction,
  type ModelRow,
} from "./voice-settings-model";

/** What the page asks for; each is one press or one choice. */
export type VoiceSettingsActions = {
  engine(id: string): void;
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
  const { model } = row;
  const size = modelSize(model.bytes);
  return (
    <li aria-label={model.name} className="flex flex-col gap-1 rounded-md px-2 py-1.5 hover:bg-surface-muted">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
        <span className="min-w-44 flex-1 font-mono text-xs">{model.name}</span>
        {englishOnly(model.name) && <span className="text-xs text-secondary">English only</span>}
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
            {row.status}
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

/** The page itself, given what the app answered: every label and state is here, and nothing that asks the app. */
export function VoiceSettingsView({
  status,
  prefs,
  problem,
  privacy,
  actions,
}: {
  status: VoiceStatus;
  prefs: MediaPrefs;
  /** Why the last change was refused; empty for none. */
  problem: string;
  /** Whether this system has privacy pages to open for the microphone and for speech recognition. */
  privacy: boolean;
  actions: VoiceSettingsActions;
}) {
  const [query, setQuery] = useState("");
  /** The model whose Delete was pressed once. */
  const [confirming, setConfirming] = useState("");
  const rows = modelRows(status, query);
  const note = languageNote(status);
  const act = (action: ModelAction, name: string) => {
    // A model is hundreds of megabytes that take minutes to fetch again, so deleting takes a second press.
    if (action === "delete" && confirming !== name) return setConfirming(name);
    setConfirming("");
    actions.model(action, name);
  };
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
          label="Engine"
          description="What listens when you press the microphone or run /voice. Saved on this device."
          choices={engineChoices(status, prefs.voiceEngine)}
          value={prefs.voiceEngine}
          onChange={actions.engine}
        />
        <ul aria-label="Voice engines" className="flex flex-col gap-1 text-sm">
          {status.engines.map((engine) => (
            <li key={engine.id} data-available={engine.available}>
              <span className="font-medium">{engine.label}</span>
              <span className="text-secondary"> — {engineLine(engine)}</span>
            </li>
          ))}
        </ul>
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
      <section aria-label="Whisper" className="flex flex-col gap-3">
        <h2 className={heading}>Whisper</h2>
        <p className="text-sm text-secondary">
          The local model of /voice in Agent CLI. Its language and model are shared with the CLI; the models are kept in
          ~/.agents/models.
        </p>
        <Choose
          label="Language"
          description="The language whisper listens for."
          choices={languageChoices(status.language)}
          value={status.language}
          onChange={actions.language}
        />
        {note && (
          <p role="status" className="text-sm text-secondary">
            {note}
          </p>
        )}
        <p className="text-sm">
          Model in use: <span className="font-mono text-xs">{status.model}</span>
        </p>
        <Input
          label="Find a model"
          type="search"
          value={query}
          onChange={(event) => setQuery(event.target.value)}
          placeholder="tiny, small, medium, large, q5, en"
        />
        <ul aria-label="Whisper models" className="flex flex-col">
          {rows.map((row) => (
            <ModelLine
              key={row.model.name}
              row={row}
              confirming={confirming === row.model.name}
              onAction={(action) => act(action, row.model.name)}
            />
          ))}
        </ul>
        {rows.length === 0 && <p className="text-sm text-secondary">No matching models.</p>}
      </section>
      <section aria-label="Read aloud" className="flex flex-col gap-3">
        <h2 className={heading}>Read aloud</h2>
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
export function VoiceSettingsPanel() {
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
  const actions: VoiceSettingsActions = {
    engine: (id) => void savePrefs({ voiceEngine: id }),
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
      status={status.data}
      prefs={prefs}
      problem={problem}
      privacy={/Mac/.test(navigator.userAgent)}
      actions={actions}
    />
  );
}
