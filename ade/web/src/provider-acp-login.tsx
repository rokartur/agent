import { SecretSource } from "./secret-provider";
import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { useMutation, useQuery } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useState } from "react";
import { Icon } from "./icon";
import { msg, useTranslation } from "./internationalization";
import type { TerminalCommand } from "./providers";
import { SettingsGroup } from "./settings-layout";
import { AccountRow, StartSignIn } from "./sign-in-row";

type Method = {
  id: string;
  name: string | null;
  kind: "agent" | "env_var" | "terminal";
  vars: string[];
  configured: string[];
};
type Consent = { provider: string; origin: string; token: string };
export function AcpLogin({
  id,
  locked,
  onTerminal,
  onRefresh,
}: {
  id: string;
  locked: boolean;
  onTerminal: (command: TerminalCommand) => void;
  onRefresh: () => Promise<void>;
}) {
  const t = useTranslation();
  const [chosen, setChosen] = useState<Method>();
  const [credentials, setCredentials] = useState<Record<string, string>>({});
  const [pending, setPending] = useState<Consent>();
  const call = <T,>(request: Record<string, unknown>) => invoke<T>("provider_acp_login", { id, request });
  // Asks the agent what it offers, as the status check does; it signs nothing in and stops no thread.
  const methods = useQuery({
    queryKey: ["acp-sign-in", id],
    queryFn: () => call<Method[]>({ action: "discover" }),
    retry: false,
    staleTime: 5 * 60_000,
  });
  const login = useMutation({
    mutationFn: async (method: Method) => {
      const stop = await listen<Consent>("acp-login-consent", (event) => {
        if (event.payload.provider === id) setPending(event.payload);
      });
      try {
        return await call<TerminalCommand | null>({
          action: "start",
          confirmed: true,
          method: method.id,
          kind: method.kind,
          credentials,
        });
      } finally {
        stop();
        setPending(undefined);
      }
    },
    onSuccess: async (command) => {
      setCredentials({});
      setChosen(undefined);
      if (command) onTerminal(command);
      else await onRefresh();
    },
  });
  const answer = useMutation({
    mutationFn: async (accept: boolean) => {
      if (!pending) return;
      await call({ action: "answer", token: pending.token, accept });
      setPending(undefined);
    },
  });
  const error = methods.error || login.error || answer.error;
  const choices = methods.data?.map((method) => ({
    id: method.id,
    name: method.name || method.id,
    description:
      method.kind === "terminal" ? msg("Terminal") : method.kind === "env_var" ? msg("API key") : msg("Browser"),
  }));
  const valid =
    !!chosen &&
    !locked &&
    chosen.vars.length > 0 &&
    chosen.vars.every((name) => {
      const value = credentials[name]?.trim();
      return value ? /^(keychain:.+|op:\/\/.+)$/.test(value) : chosen.configured.includes(name);
    });
  const start = (picked?: string) => {
    const method = methods.data?.find((known) => known.id === picked);
    if (!method) return;
    login.reset();
    setCredentials({});
    if (method.kind === "env_var") setChosen(method);
    else login.mutate(method);
  };
  const status = () => {
    if (pending) return t("{origin} opens in your browser to sign in.", { origin: pending.origin });
    if (login.isPending) return t("Starting sign-in…");
    if (chosen) return t("Enter your credentials below.");
    if (methods.isPending) return t("Checking how to sign in…");
    if (login.isSuccess && !login.data) return t("Signed in.");
    if (methods.data?.length === 0) return t("If this agent needs an account, sign in outside Agent.");
    return t("Signing in stops local threads that run this agent. Their history is kept.");
  };
  return (
    <SettingsGroup>
      <AccountRow
        busy={methods.isPending || (login.isPending && !pending)}
        status={status()}
        error={error ? String(error) : ""}
        control={
          pending ? (
            <>
              <Button size="sm" disabled={answer.isPending} onClick={() => answer.mutate(true)}>
                {t("Open sign-in page")}
                <Icon name="external-link" className="size-3.5" />
              </Button>
              <Button size="sm" variant="ghost" disabled={answer.isPending} onClick={() => answer.mutate(false)}>
                {t("Cancel")}
              </Button>
            </>
          ) : login.isPending ? undefined : chosen ? (
            <Button size="sm" variant="ghost" onClick={() => setChosen(undefined)}>
              {t("Cancel")}
            </Button>
          ) : methods.error ? (
            <Button size="sm" variant="secondary" loading={methods.isFetching} onClick={() => void methods.refetch()}>
              {t("Retry")}
            </Button>
          ) : choices?.length ? (
            <StartSignIn label={login.error ? t("Retry sign-in") : t("Sign in")} methods={choices} onStart={start} />
          ) : undefined
        }
      >
        {chosen && !login.isPending && (
          <form
            className="grid gap-2 py-2"
            autoComplete="off"
            onSubmit={(event) => {
              event.preventDefault();
              if (valid) login.mutate(chosen);
            }}
          >
            {!chosen.vars.length && <p>{t("This method needs settings in the agent’s own application.")}</p>}
            {chosen.vars.map((name) => (
              <div key={name}>
                <Input
                  label={t("{name} reference", { name })}
                  disabled={locked}
                  autoComplete="off"
                  placeholder={t("keychain:service or op://vault/item/field")}
                  description={
                    chosen.configured.includes(name)
                      ? t("Configured. Leave blank to remove the reference.")
                      : t("Enter a reference only. Keep the key in Keychain or 1Password.")
                  }
                  value={credentials[name] ?? ""}
                  onChange={(event) => setCredentials({ ...credentials, [name]: event.target.value })}
                />
                <SecretSource
                  value={credentials[name] ?? ""}
                  set={(value) => setCredentials({ ...credentials, [name]: value })}
                  disabled={locked}
                  onlyReferences
                />
              </div>
            ))}
            <Button type="submit" size="sm" className="w-fit" disabled={!valid}>
              {t("Connect")}
            </Button>
          </form>
        )}
      </AccountRow>
    </SettingsGroup>
  );
}
