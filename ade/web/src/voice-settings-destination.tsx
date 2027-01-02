// "Transcribe with" and, when the choice is a place away from this device, who gets the recording and
// for a cloud provider its key and, at OpenRouter, the sign-in and the model. The page never holds a saved key: it
// hands a new one to the app, which keeps it in the system's keychain (ade/host/src/speech/keys.rs).
import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import { ChoiceSelect } from "./choice-select";
import { msg, useTranslation } from "./internationalization";
import {
  voiceCloud,
  voiceCloudKeyRemove,
  voiceCloudKeySet,
  voiceCloudModels,
  voiceModelUnload,
  voiceOpenrouterCancel,
  voiceOpenrouterFinish,
  voiceOpenrouterSignIn,
  voiceOpenrouterStatus,
  type CloudProviderId,
  type CloudVoice,
  type OpenRouterSignIn,
  type VoiceEngine,
  type VoiceStatus,
} from "./media-ipc";
import { DEFAULT_OPENROUTER_MODEL, savePrefs, useMediaPrefs } from "./media-prefs";
import { SecretSource } from "./secret-provider";
import { SettingsRow } from "./settings-layout";
import { engineChoices } from "./voice-settings-model";
import { IconAction } from "./voice-settings-parts";

const CLOUD: readonly string[] = ["openai", "xai", "openrouter", "elevenlabs"] satisfies CloudProviderId[];

const SIGN_IN_ENDS = {
  rejected: msg("OpenRouter didn’t accept this sign-in. Sign in again."),
  unavailable: msg("Couldn’t reach OpenRouter. Try again."),
  expired: msg("This OpenRouter sign-in expired. Sign in again."),
} as const;

export const said = (error: unknown) => (error instanceof Error ? error.message : String(error));

const isCloud = (engine: string): engine is CloudProviderId => CLOUD.includes(engine);

/** "Transcribe with", and under it what the chosen place away from this device needs. */
export function DestinationRows({ status, engine }: { status: VoiceStatus; engine: string }) {
  const t = useTranslation();
  const cloud = useQuery({ queryKey: ["voice-cloud"], queryFn: voiceCloud, retry: false, enabled: isCloud(engine) });
  const [managing, setManaging] = useState(false);
  const chosen = status.engines.find((one) => one.id === engine);
  const key = cloud.data?.providers.find((one) => one.id === engine)?.key;
  const editing = isCloud(engine) && (managing || !key || key === "none");
  return (
    <>
      <SettingsRow
        id="voice-transcription-destination"
        title={t("Transcribe with")}
        description={<Destination engine={engine} chosen={chosen} />}
        control={
          <>
            {isCloud(engine) && key && key !== "none" && (
              <IconAction icon="key-round" label={t("Manage key")} onClick={() => setManaging(!managing)} />
            )}
            <ChoiceSelect
              label={t("Transcribe with")}
              value={engine}
              options={engineChoices(status, engine, t)}
              onChange={(voiceEngine) => {
                setManaging(false);
                savePrefs({ voiceEngine });
                if (voiceEngine !== "auto" && voiceEngine !== "whisper") void voiceModelUnload().catch(() => {});
              }}
            />
          </>
        }
      />
      {editing && <DictationKey key={engine} provider={engine} />}
      {engine === "openrouter" && key && key !== "none" && <OpenRouterModel />}
    </>
  );
}

function Destination({ engine, chosen }: { engine: string; chosen?: VoiceEngine }) {
  const t = useTranslation();
  if (engine.startsWith("environment:")) {
    if (!chosen)
      return (
        <span role="alert" className="text-danger">
          {t("The environment chosen here is no longer linked. Link it again or choose where to transcribe.")}
        </span>
      );
    return t(
      "After you stop, the recording goes to {environment}, which transcribes it with its own local model and does not keep it. If {environment} does not answer, dictation ends with an error and nothing else is used instead.",
      { environment: chosen.label },
    );
  }
  if (chosen && !chosen.available && chosen.kind === "local")
    return (
      <span role="alert" className="text-danger">
        {chosen.reason?.trim() || t("Not available on this device.")}
      </span>
    );
  return t("Where your speech is turned into text.");
}

function DictationKey({ provider }: { provider: CloudProviderId }) {
  const t = useTranslation();
  return (
    <CloudKey
      provider={provider}
      about={
        provider === "openrouter"
          ? msg(
              "After you stop, {environment} sends the recording to OpenRouter. OpenRouter chooses who runs your model. Agent requests zero data retention; your OpenRouter account may allow safety retention.",
            )
          : msg(
              "After you stop, {environment} sends your recording and vocabulary hints, including project names, to {provider}.",
            )
      }
      missing={msg("There is no {company} API key yet, so dictation cannot use it.")}
      save={t("Save key")}
    />
  );
}

/** A cloud provider's one key, which dictation and reading aloud share: what goes to the provider, whether there is a
 * key, and its form. */
export function CloudKey({
  provider,
  about,
  missing,
  needed,
  save,
  onKey,
  children,
}: {
  provider: CloudProviderId;
  /** Messages with a place for `provider` or `company`. */
  about: string;
  missing: string;
  /** Without a key, what is set to use the provider does nothing. */
  needed?: boolean;
  save: string;
  /** A key was just given. */
  onKey?: () => void;
  /** Shown once there is a key. */
  children?: ReactNode;
}) {
  const t = useTranslation();
  const client = useQueryClient();
  const cloud = useQuery({ queryKey: ["voice-cloud"], queryFn: voiceCloud, retry: false });
  const [draft, setDraft] = useState("");
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState("");
  const refresh = () => {
    void client.invalidateQueries({ queryKey: ["voice-status"] });
    void client.invalidateQueries({ queryKey: ["dictation-available"] });
    void client.invalidateQueries({ queryKey: ["read-aloud-choices"] });
  };
  if (cloud.isPending)
    return (
      <p role="status" className="settings-block text-xs text-muted">
        {t("Checking for an API key…")}
      </p>
    );
  const known = cloud.data?.providers.find((one) => one.id === provider);
  if (!cloud.data || !known)
    return (
      <div className="settings-block flex flex-col items-start gap-2">
        <p role="alert" className="text-xs break-words text-danger">
          {said(cloud.error)}
        </p>
        <Button size="sm" variant="secondary" onClick={() => void cloud.refetch()}>
          {t("Retry loading API key")}
        </Button>
      </div>
    );
  const { company, key } = known;
  const routed = provider === "openrouter";
  const change = async (asked: Promise<CloudVoice>, then?: () => void) => {
    setBusy(true);
    try {
      client.setQueryData(["voice-cloud"], await asked);
      setDraft("");
      setProblem("");
      refresh();
      then?.();
    } catch (error) {
      setProblem(said(error));
    } finally {
      setBusy(false);
    }
  };
  const locked = cloud.data.locked;
  const stopped = busy || !!locked;
  return (
    <div data-voice-destination={provider} data-key={key} className="settings-block flex flex-col gap-3">
      <p className="text-xs leading-normal text-muted">
        {t(about, { environment: "Agent", provider: company, company })}
      </p>
      <p
        role={needed && key === "none" ? "alert" : "status"}
        className={needed && key === "none" ? "text-xs text-danger" : "text-xs"}
      >
        {key === "saved"
          ? t("The {company} API key is saved in the system keychain.", { company })
          : key === "reference"
            ? t("The {company} API key is read from your keychain or 1Password reference.", { company })
            : t(missing, { company })}
      </p>
      {locked && <p className="text-xs text-muted">{locked}</p>}
      {routed && !locked && (
        <SignIn
          onSignedIn={() => {
            setProblem("");
            void client.invalidateQueries({ queryKey: ["voice-cloud"] });
            refresh();
            onKey?.();
          }}
        />
      )}
      <form
        className="flex flex-col gap-2"
        onSubmit={(event) => {
          event.preventDefault();
          if (draft.trim() && !stopped) void change(voiceCloudKeySet(provider, draft.trim()), onKey);
        }}
      >
        <Input
          label={t("{company} API key", { company })}
          type="password"
          autoComplete="off"
          spellCheck={false}
          maxLength={4096}
          placeholder={t("Enter API key")}
          value={draft}
          disabled={stopped}
          onChange={(event) => setDraft(event.currentTarget.value)}
        />
        <SecretSource value={draft} set={setDraft} disabled={stopped} />
        <p className="text-xs text-muted">
          {t("Kept in the system keychain, never in settings.json. A keychain: or op:// reference works too.")}
        </p>
        <div className="flex flex-wrap gap-2">
          <Button type="submit" size="sm" variant="secondary" disabled={stopped || !draft.trim()}>
            {save}
          </Button>
          {key !== "none" && (
            <Button
              size="sm"
              variant="ghost"
              disabled={stopped}
              onClick={() => void change(voiceCloudKeyRemove(provider))}
            >
              {t("Remove key")}
            </Button>
          )}
        </div>
      </form>
      {problem && (
        <p role="alert" className="text-xs break-words text-danger">
          {problem}
        </p>
      )}
      {key !== "none" && children}
    </div>
  );
}

/** The OpenRouter model that transcribes, of those it runs with zero data retention. */
function OpenRouterModel() {
  const t = useTranslation();
  const model = useMediaPrefs().voiceOpenRouterModel ?? DEFAULT_OPENROUTER_MODEL;
  const models = useQuery({
    queryKey: ["voice-cloud-models"],
    queryFn: voiceCloudModels,
    retry: false,
    staleTime: 10 * 60_000,
  });
  const delisted = models.data && !models.data.some((one) => one.id === model);
  const problem = models.error
    ? said(models.error)
    : delisted &&
      t("OpenRouter no longer lists {model}. Dictation stays off until you choose another model.", { model });
  const known = models.data?.map((one) => ({ value: one.id, label: one.name })) ?? [];
  return (
    <SettingsRow
      title={t("Model")}
      description={t("The OpenRouter model that transcribes your dictation.")}
      status={problem && <span role="alert">{problem}</span>}
      control={
        models.error ? (
          <Button size="sm" variant="secondary" onClick={() => void models.refetch()}>
            {t("Retry loading models")}
          </Button>
        ) : (
          <ChoiceSelect
            label={t("OpenRouter model")}
            disabled={models.isPending}
            value={model}
            options={models.data && !delisted ? known : [{ value: model, label: model, disabled: true }, ...known]}
            onChange={(voiceOpenRouterModel) => savePrefs({ voiceOpenRouterModel })}
          />
        )
      }
    />
  );
}

/** Signs in on OpenRouter's page, which makes a key for this app. It comes back by itself; a browser that cannot reach
 * this computer shows a code to paste instead. */
function SignIn({ onSignedIn }: { onSignedIn: () => void }) {
  const t = useTranslation();
  const codeId = useId();
  const [open, setOpen] = useState<OpenRouterSignIn | null>(null);
  const [busy, setBusy] = useState(false);
  const [code, setCode] = useState("");
  const [problem, setProblem] = useState("");
  /** The sign-in whose end was shown: the code's answer and the look at it may both bring one. */
  const over = useRef("");
  const start = async (paste: boolean) => {
    setBusy(true);
    setProblem("");
    setCode("");
    try {
      setOpen(await voiceOpenrouterSignIn(paste));
    } catch (error) {
      setOpen(null);
      setProblem(said(error));
    } finally {
      setBusy(false);
    }
  };
  /** Takes how the sign-in `id` stands; true once it is over. */
  const settle = async (id: string) => {
    const [status, reason] = await voiceOpenrouterStatus(id);
    if (status === "pending") return false;
    if (over.current === id) return true;
    over.current = id;
    setOpen(null);
    if (status === "signed-in") onSignedIn();
    // A key that OpenRouter gave and the keychain refused has a reason of its own.
    else setProblem(status === "unavailable" && reason ? t(reason) : t(SIGN_IN_ENDS[status]));
    return true;
  };
  const id = open?.id;
  useEffect(() => {
    if (!id) return;
    let left = false;
    let timer: ReturnType<typeof setTimeout>;
    const look = () =>
      void settle(id).then(
        (over) => {
          if (!over && !left) timer = setTimeout(look, 1000);
        },
        (error: unknown) => setProblem(said(error)),
      );
    timer = setTimeout(look, 1000);
    return () => {
      left = true;
      clearTimeout(timer);
      void voiceOpenrouterCancel(id).catch(() => {});
    };
    // oxlint-disable-next-line react-hooks/exhaustive-deps -- the sign-in alone decides: its callbacks change with every render.
  }, [id]);
  return (
    <div className="flex flex-col items-start gap-2">
      <div className="flex flex-wrap items-center gap-2">
        <Button size="sm" variant="secondary" disabled={busy} onClick={() => void start(false)}>
          {open ? t("Sign in again") : t("Sign in with OpenRouter")}
        </Button>
        {open && !open.paste_code && (
          <Button size="sm" variant="ghost" disabled={busy} onClick={() => void start(true)}>
            {t("Use a code instead")}
          </Button>
        )}
      </div>
      {open && !open.paste_code && (
        <p role="status" className="text-xs text-muted">
          {t("Finish signing in on OpenRouter, then come back here.")}
        </p>
      )}
      {open?.paste_code && (
        <form
          className="flex flex-wrap items-end gap-2"
          onSubmit={(event) => {
            event.preventDefault();
            if (!code.trim() || busy) return;
            setBusy(true);
            // Either way the sign-in is over, and its status says how it ended.
            void voiceOpenrouterFinish(open.id, code.trim())
              .catch(() => {})
              .then(() => settle(open.id))
              .catch((error: unknown) => setProblem(said(error)))
              .finally(() => setBusy(false));
          }}
        >
          <Input
            id={codeId}
            label={t("Code from OpenRouter")}
            autoComplete="off"
            spellCheck={false}
            maxLength={4096}
            value={code}
            disabled={busy}
            onChange={(event) => setCode(event.currentTarget.value)}
          />
          <Button type="submit" size="sm" variant="secondary" disabled={busy || !code.trim()}>
            {t("Finish")}
          </Button>
        </form>
      )}
      {problem && (
        <p role="alert" className="text-xs break-words text-danger">
          {problem}
        </p>
      )}
      <p className="text-xs text-muted">{t("or paste an API key")}</p>
    </div>
  );
}
