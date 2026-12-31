import { SecretSource } from "./secret-provider";
import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { useMutation } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useState } from "react";
import { useTranslation } from "./internationalization";
import type { TerminalCommand } from "./providers";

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
  const methods = useMutation({ mutationFn: () => call<Method[]>({ action: "discover" }) });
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
  const valid =
    chosen?.kind !== "env_var" ||
    (!locked &&
      chosen.vars.length > 0 &&
      chosen.vars.every((name) => {
        const value = credentials[name]?.trim();
        return value ? /^(keychain:.+|op:\/\/.+)$/.test(value) : chosen.configured.includes(name);
      }));
  return (
    <section aria-label="ACP sign-in" className="flex flex-col gap-3 border-t py-3 text-sm">
      <Button
        size="sm"
        variant="secondary"
        disabled={methods.isPending || login.isPending}
        onClick={() => {
          setChosen(undefined);
          setCredentials({});
          login.reset();
          methods.mutate();
        }}
      >
        Find sign-in methods
      </Button>
      {methods.data?.length === 0 && (
        <p>No ACP sign-in methods were advertised. Check the agent’s setup instructions.</p>
      )}
      {methods.data?.map((method) => (
        <Button
          key={method.id}
          size="sm"
          variant="secondary"
          disabled={login.isPending}
          aria-pressed={chosen === method}
          onClick={() => {
            setChosen(method);
            setCredentials({});
            login.reset();
          }}
        >
          {method.name || method.id} ·{" "}
          {method.kind === "terminal" ? t("Terminal") : method.kind === "env_var" ? "API key" : t("Browser")}
        </Button>
      ))}
      {chosen && !login.isPending && (
        <>
          <p>Signing in stops local sessions using this command. Their history stays available.</p>
          {chosen.kind === "env_var" && (
            <>
              {!chosen.vars.length && <p>This method needs settings in the agent’s own application.</p>}
              {chosen.vars.map((name) => (
                <div key={name}>
                  <Input
                    label={name + " reference"}
                    disabled={locked}
                    autoComplete="off"
                    placeholder="keychain:service or op://vault/item/field"
                    description={
                      chosen.configured.includes(name)
                        ? "Configured. Leave blank to remove the reference."
                        : "Enter a reference only. Keep the key in Keychain or 1Password."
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
            </>
          )}
          <Button size="sm" variant="primary" disabled={!valid} onClick={() => login.mutate(chosen)}>
            {chosen.kind === "env_var" ? "Save key references" : "Continue sign-in"}
          </Button>
        </>
      )}
      {login.isPending && !pending && <p role="status">Waiting for the ACP agent…</p>}
      {pending && (
        <div className="flex flex-col gap-2">
          <p className="break-all">
            {t("Open")} {pending.origin} in your browser to sign in?
          </p>
          <div className="flex gap-2">
            <Button size="sm" variant="primary" disabled={answer.isPending} onClick={() => answer.mutate(true)}>
              Open browser
            </Button>
            <Button size="sm" variant="secondary" disabled={answer.isPending} onClick={() => answer.mutate(false)}>
              {t("Decline")}
            </Button>
          </div>
        </div>
      )}
      {error && (
        <p role="alert" className="text-danger">
          {String(error)}
        </p>
      )}
      {login.isSuccess && !login.data && <p role="status">Request complete. Check the refreshed provider status.</p>}
    </section>
  );
}
