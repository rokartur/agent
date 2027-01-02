// The Account row of an agent whose own CLI signs in inside this window, such as Claude Code or Copilot. The welcome
// page runs the same sign-ins (`ade/host/src/onboarding/auth.rs`).
import { Button } from "@rokartur/ui/button";
import { useMutation, useQuery } from "@tanstack/react-query";
import { useEffect, useEffectEvent, useRef, useState } from "react";
import { CLAUDE_METHODS, COPILOT_METHODS, type SignInMethod } from "./agent-accounts-model";
import { useTranslation } from "./internationalization";
import {
  cancelSignIn,
  onboardingError,
  openSignInPage,
  signInState,
  startSignIn,
  submitSignIn,
  type AuthFlow,
  type AuthInput,
} from "./onboarding-ipc";
import { signInRunning } from "./onboarding-model";
import type { Auth, ProviderEntry } from "./providers";
import {
  AccountRow,
  DeviceCode,
  ManageAccount,
  PlainFileChoice,
  RunningSignIn,
  SignedInAs,
  SignInForm,
  StartSignIn,
} from "./sign-in-row";

const METHODS: Record<string, readonly SignInMethod[] | undefined> = {
  claudeAgent: CLAUDE_METHODS,
  copilot: COPILOT_METHODS,
};

export function CliSignIn({
  entry,
  account,
  auth,
  disabled,
  onKey,
  onSignedIn,
  onSignOut,
  onTerminal,
}: {
  entry: ProviderEntry;
  account: string;
  auth: Auth | undefined;
  disabled: boolean;
  /** Signs Codex in with the key its variables name, instead of asking for one. */
  onKey?: () => void;
  onSignedIn: () => void;
  onSignOut: () => void;
  /** The way left where the window cannot run the CLI, as for an account on Windows. */
  onTerminal: () => void;
}) {
  const t = useTranslation();
  const [failure, fail] = useState("");
  const [started, setStarted] = useState<AuthFlow>();
  const running = useRef<string>(undefined);
  const closed = useRef(false);
  const polled = useQuery({
    queryKey: ["sign-in", started?.id],
    queryFn: () => signInState(started!.id),
    enabled: !!started,
    refetchInterval: ({ state }) => (signInRunning(state.data ?? started) ? 400 : false),
    // The user is in the browser while it runs.
    refetchIntervalInBackground: true,
  });
  const flow = polled.data ?? started;
  const start = useMutation({
    mutationFn: (method?: string) => startSignIn(entry.id, method ?? null, account),
    onMutate: () => fail(""),
    onSuccess: (next) => {
      if (closed.current) return void cancelSignIn(next.id);
      running.current = next.id;
      setStarted(next);
    },
  });
  const submit = useMutation({
    mutationFn: (input: AuthInput) => submitSignIn(flow!.id, input),
    onSuccess: () => void polled.refetch(),
  });
  useEffect(() => {
    closed.current = false;
    return () => {
      closed.current = true;
      if (running.current) void cancelSignIn(running.current);
    };
  }, []);
  const signedIn = useEffectEvent(onSignedIn);
  const succeeded = flow?.phase === "succeeded";
  useEffect(() => {
    if (succeeded) signedIn();
  }, [succeeded]);

  const active = start.isPending || signInRunning(flow);
  const page = flow?.interaction?.kind === "browser" ? flow.interaction : undefined;
  const fields = flow?.interaction?.kind === "credentials" ? flow.interaction.fields : undefined;
  const asksToSave = flow?.interaction?.kind === "plain_file";
  const methods = METHODS[entry.id] ?? [];
  const useKey = entry.id === "codex" ? (onKey ?? (() => start.mutate("apiKey"))) : undefined;
  const has = !active && auth?.state === "signed_in";
  const error =
    failure ||
    [start.error, submit.error].filter(Boolean).map(onboardingError)[0] ||
    (flow?.phase === "failed" && !active ? flow.message : "");

  const status = () => {
    if (active && asksToSave && !submit.isPending) return t("Save your sign-in");
    if (active && !submit.isPending && flow?.phase === "waiting")
      return fields ? t("Enter your credentials below.") : t("Waiting for you to finish in your browser…");
    if (active) return flow?.phase === "verifying" ? t("Checking your account…") : t("Starting sign-in…");
    if (has) return auth.email ? <SignedInAs email={auth.email} /> : t("Signed in.");
    if (!entry.enabled) return t("Turn on {name} to sign in.", { name: entry.name });
    if (entry.path === null) return t("Install {name} to sign in.", { name: entry.name });
    if (useKey) return t("Sign in, or use an API key.");
    return auth?.state === "signed_out"
      ? t("Sign in to use it here.")
      : t("Agent can't tell whether you're signed in.");
  };

  return (
    <AccountRow
      busy={active && !fields && !asksToSave}
      status={status()}
      error={error}
      control={
        active ? (
          flow && (
            <RunningSignIn
              key={flow.id}
              url={page?.url}
              open={() => openSignInPage(flow.id)}
              cancel={() => void cancelSignIn(flow.id).then(() => polled.refetch())}
              fail={fail}
            />
          )
        ) : has ? (
          <ManageAccount
            methods={methods}
            disabled={disabled}
            onSwitch={start.mutate}
            onKey={useKey}
            onSignOut={onSignOut}
          />
        ) : (
          <>
            {useKey && (
              <Button size="sm" variant="secondary" disabled={disabled} onClick={useKey}>
                {t("Use API key")}
              </Button>
            )}
            {start.error && (
              <Button size="sm" variant="secondary" disabled={disabled} onClick={onTerminal}>
                {t("Use a terminal")}
              </Button>
            )}
            <StartSignIn
              label={error ? t("Retry sign-in") : t("Sign in")}
              methods={methods}
              disabled={disabled}
              onStart={start.mutate}
            />
          </>
        )
      }
    >
      {active && page?.user_code && <DeviceCode code={page.user_code} />}
      {active && asksToSave && (
        <PlainFileChoice
          name={entry.name}
          disabled={submit.isPending}
          onChoose={(allow) => submit.mutate({ kind: "plain_file", allow })}
        />
      )}
      {active && page?.accepts_code && (
        <SignInForm
          key={flow!.id}
          fields={[{ name: "code", label: t("Paste the code"), secret: true }]}
          action={t("Continue")}
          loading={submit.isPending || flow!.phase === "verifying"}
          onSend={([code]) => submit.mutate({ kind: "code", code: code!.value })}
        />
      )}
      {active && fields && (
        <SignInForm
          key={flow!.id}
          fields={fields}
          action={t("Connect")}
          primary
          loading={submit.isPending || flow!.phase === "verifying"}
          onSend={(values) => submit.mutate({ kind: "credentials", values })}
        />
      )}
    </AccountRow>
  );
}
