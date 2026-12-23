// What stands under "Transcribe with" when the choice is a place away from this device: who gets the recording, and
// for a cloud provider its key and, at OpenRouter, the sign-in and the model. The page never holds a saved key: it
// hands a new one to the app, which keeps it in the system's keychain (ade/tauri/src/speech/keys.rs).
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
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import { msg, useTranslation } from "./internationalization";
import {
  voiceCloud,
  voiceCloudKeyRemove,
  voiceCloudKeySet,
  voiceCloudModels,
  voiceOpenrouterCancel,
  voiceOpenrouterFinish,
  voiceOpenrouterSignIn,
  voiceOpenrouterStatus,
  type CloudProviderId,
  type CloudVoice,
  type OpenRouterSignIn,
  type VoiceEngine,
} from "./media-ipc";
import { DEFAULT_OPENROUTER_MODEL, savePrefs, useMediaPrefs } from "./media-prefs";
import { SecretSource } from "./secret-provider";

const CLOUD: readonly string[] = ["openai", "xai", "openrouter", "elevenlabs"] satisfies CloudProviderId[];

const SIGN_IN_ENDS = {
  rejected: msg("OpenRouter didn’t accept this sign-in. Sign in again."),
  unavailable: msg("Couldn’t reach OpenRouter. Try again."),
  expired: msg("This OpenRouter sign-in expired. Sign in again."),
} as const;

export const said = (error: unknown) => (error instanceof Error ? error.message : String(error));

export function VoiceDestination({ engine, engines }: { engine: string; engines: VoiceEngine[] }) {
  const t = useTranslation();
  const chosen = engines.find((one) => one.id === engine);
  if (CLOUD.includes(engine)) return <Cloud key={engine} provider={engine as CloudProviderId} />;
  if (!engine.startsWith("environment:")) return null;
  if (!chosen)
    return (
      <p role="alert" className="text-sm text-danger">
        {t("The environment chosen here is no longer linked. Link it again or choose where to transcribe.")}
      </p>
    );
  return (
    <p data-voice-destination={engine} className="text-sm text-secondary">
      {t(
        "After you stop, the recording goes to {environment}, which transcribes it with its own local model and does not keep it. If {environment} does not answer, dictation ends with an error and nothing else is used instead.",
        { environment: chosen.label },
      )}
    </p>
  );
}

function Cloud({ provider }: { provider: CloudProviderId }) {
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
    >
      {provider === "openrouter" && <OpenRouterModel />}
    </CloudKey>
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
  if (cloud.isPending) return <p role="status">{t("Checking for an API key…")}</p>;
  const known = cloud.data?.providers.find((one) => one.id === provider);
  if (!cloud.data || !known)
    return (
      <div className="flex flex-col items-start gap-2">
        <p role="alert" className="text-sm break-words text-danger">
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
    <div data-voice-destination={provider} data-key={key} className="flex flex-col gap-3">
      <p className="text-sm text-secondary">{t(about, { environment: "Agent", provider: company, company })}</p>
      <p
        role={needed && key === "none" ? "alert" : "status"}
        className={needed && key === "none" ? "text-sm text-danger" : "text-sm"}
      >
        {key === "saved"
          ? t("The {company} API key is saved in the system keychain.", { company })
          : key === "reference"
            ? t("The {company} API key is read from your keychain or 1Password reference.", { company })
            : t(missing, { company })}
      </p>
      {locked && <p className="text-sm text-secondary">{locked}</p>}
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
        <p className="text-xs text-secondary">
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
        <p role="alert" className="text-sm break-words text-danger">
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
  if (models.isPending) return <p role="status">{t("Loading transcription models…")}</p>;
  if (!models.data)
    return (
      <div className="flex flex-col items-start gap-2">
        <p role="alert" className="text-sm break-words text-danger">
          {said(models.error)}
        </p>
        <Button size="sm" variant="secondary" onClick={() => void models.refetch()}>
          {t("Retry loading models")}
        </Button>
      </div>
    );
  const delisted = !models.data.some((one) => one.id === model);
  return (
    <>
      <SelectRoot
        label={t("OpenRouter model")}
        description={t("The OpenRouter model that transcribes your dictation.")}
        options={[
          ...(delisted ? [{ value: model, label: model, disabled: true }] : []),
          ...models.data.map((one) => ({ value: one.id, label: one.name })),
        ]}
        value={model}
        onValueChange={(voiceOpenRouterModel) => void savePrefs({ voiceOpenRouterModel })}
      >
        <SelectLabel />
        <SelectControl>
          <SelectTrigger />
          <SelectPopup />
        </SelectControl>
        <SelectDescription />
      </SelectRoot>
      {delisted && (
        <p role="alert" className="text-sm text-danger">
          {t("OpenRouter no longer lists {model}. Dictation stays off until you choose another model.", { model })}
        </p>
      )}
    </>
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
        <p role="status" className="text-sm text-secondary">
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
        <p role="alert" className="text-sm break-words text-danger">
          {problem}
        </p>
      )}
      <p className="text-xs text-secondary">{t("or paste an API key")}</p>
    </div>
  );
}
