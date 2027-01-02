import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { SelectControl, SelectPopup, SelectRoot, SelectTrigger } from "@rokartur/ui/select";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { useState } from "react";
import { msg, useLocale, useTranslation } from "./internationalization";
import { CliSignIn } from "./cli-sign-in";
import type { Auth, AuthAction, ProviderEntry } from "./providers";
import { SecretSource } from "./secret-provider";
import { SettingsGroup } from "./settings-layout";

type UsageWindow = { family: string; kind: string; used: number; reset: string | null };
type Profile = { globalMcp: boolean; method: string; project: string; location: string; key: string };
type Props = {
  entry: ProviderEntry;
  account: string;
  auth: Auth | undefined;
  locked: boolean;
  onSignedIn: () => void;
  onAuth: (action: AuthAction) => void;
  /** The connection was written: the open thread reads the accounts again. */
  onSaved?: () => void;
};
const methods = [
  { value: "oauth-personal", label: "Google" },
  { value: "oauth-business", label: "Gemini Enterprise" },
  { value: "gemini-api-key", label: msg("Gemini API key") },
  { value: "agent-platform", label: "Vertex AI" },
];
export function AntigravityAuth({ entry, account, auth, locked, onSignedIn, onAuth, onSaved }: Props) {
  const t = useTranslation();
  const { enabled } = entry;
  const installed = entry.path !== null;
  const client = useQueryClient();
  const queryKey = ["antigravity-auth", account];
  const read = (value?: Profile) => invoke<Profile>("provider_antigravity_auth", { account, value });
  const profile = useQuery({ queryKey, queryFn: () => read() });
  const [draft, setDraft] = useState<Profile>();
  const save = useMutation({
    mutationFn: (value: Profile) => read(value),
    onSuccess: (value) => {
      client.setQueryData(queryKey, value);
      setDraft(undefined);
      onSaved?.();
      void client.invalidateQueries({ queryKey: ["provider-status", "antigravity", account] });
    },
  });
  if (profile.error) return <p role="alert">{String(profile.error)}</p>;
  const form = draft ?? profile.data;
  if (!form) return null;
  const edit = (change: Partial<Profile>) => {
    save.reset();
    setDraft({ ...form, ...change });
  };
  const enterprise = form.method === "oauth-business";
  const vertex = form.method === "agent-platform";
  const google = enterprise || form.method === "oauth-personal";
  return (
    <section className="space-y-3 border-t py-3" aria-label={t("Antigravity connection")}>
      {google && (
        <SettingsGroup>
          <CliSignIn
            entry={entry}
            account={account}
            auth={auth}
            disabled={!!draft || !installed || !enabled}
            onSignedIn={onSignedIn}
            onSignOut={() => onAuth("logout")}
            onTerminal={() => onAuth("login")}
          />
        </SettingsGroup>
      )}
      <h3 className="text-sm font-medium">
        {t("Connection")} · {account || t("Default")}
      </h3>
      <fieldset disabled={locked || !enabled || save.isPending} className="flex flex-col gap-3">
        <SelectRoot
          label={t("Sign-in method")}
          options={methods.map(({ value, label }) => ({ value, label: t(label) }))}
          value={form.method}
          onValueChange={(method) => edit({ method, project: "", location: "", key: "" })}
        >
          <SelectControl>
            <SelectTrigger className="w-auto gap-1 px-2" aria-label={t("Antigravity sign-in method")} />
            <SelectPopup />
          </SelectControl>
        </SelectRoot>
        {(enterprise || vertex) && (
          <>
            <Input
              label={t("GCP project")}
              value={form.project}
              onChange={(event) => edit({ project: event.target.value })}
            />
            <Input
              label={t("GCP location")}
              value={form.location}
              onChange={(event) => edit({ location: event.target.value })}
            />
          </>
        )}
        {!google && (
          <>
            <Input
              label={t("API key reference")}
              value={form.key}
              placeholder="keychain:gemini-work"
              autoComplete="off"
              spellCheck={false}
              onChange={(event) => edit({ key: event.target.value.trim() })}
            />
            <SecretSource value={form.key} set={(key) => edit({ key })} onlyReferences />
            <p className="text-xs text-muted">
              {vertex && `${t("For Application Default Credentials, give a project and location and no key.")} `}
              {t(
                "Give {keychain} or {vault}, never the key itself. An empty field uses {variable} from Environment. Keys are read when a thread starts.",
                {
                  keychain: "keychain:<service>",
                  vault: "op://<vault>/<item>/<field>",
                  variable: vertex ? "GOOGLE_API_KEY" : "GEMINI_API_KEY",
                },
              )}
            </p>
          </>
        )}
        <label className="flex items-start gap-2 text-sm">
          <input
            type="checkbox"
            checked={form.globalMcp}
            onChange={(event) => edit({ globalMcp: event.target.checked })}
          />
          {t("Use global Gemini MCP servers in trusted projects")}
        </label>
        <p className="text-xs text-muted">
          {t(
            "Enabled servers from ~/.gemini/config/mcp_config.json may run local commands. Private threads and model checks skip them.",
          )}
        </p>
        <Button
          size="sm"
          variant="secondary"
          className="self-start"
          loading={save.isPending}
          disabled={!draft}
          onClick={() => save.mutate(form)}
        >
          {t("Save connection")}
        </Button>
      </fieldset>
      {save.error && (
        <p role="alert" className="text-sm text-danger">
          {String(save.error)}
        </p>
      )}
      {save.isSuccess && (
        <p role="status" className="text-xs text-secondary">
          {t("Connection saved for new threads.")}
        </p>
      )}
      {google && !draft && installed && enabled && <AntigravityLimits key={account} account={account} />}
    </section>
  );
}

function AntigravityLimits({ account }: { account: string }) {
  const t = useTranslation();
  const { formattingLocale } = useLocale();
  const limits = useMutation({
    mutationFn: () => invoke<UsageWindow[]>("provider_antigravity_usage", { account, confirmed: true }),
  });
  return (
    <section aria-label={t("Antigravity limits")} className="space-y-2">
      <p className="text-xs text-muted">
        {t("Check this account’s limits with agy usage. The CLI will contact Google.")}
      </p>
      <Button size="sm" variant="ghost" loading={limits.isPending} onClick={() => limits.mutate()}>
        {t("Check Antigravity limits")}
      </Button>
      {limits.error && (
        <p role="alert" className="text-xs text-danger">
          {String(limits.error)}
        </p>
      )}
      {limits.data?.map(({ family, kind, used, reset }, i) => (
        <div className="flex items-center gap-2 text-xs" key={i}>
          <span>
            {family} · {kind}
          </span>
          <div
            role="meter"
            aria-label={family + " " + kind}
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={used}
            className="h-2 w-20 overflow-hidden rounded-full bg-foreground/10"
          >
            <div className="h-full rounded-full bg-success" style={{ width: `${used}%` }} />
          </div>
          <span>{t("{percent}% used", { percent: Math.round(used) })}</span>
          {reset && Number.isFinite(Date.parse(reset)) && (
            <time dateTime={reset}>
              {t("Resets {time}", { time: new Date(reset).toLocaleString(formattingLocale) })}
            </time>
          )}
        </div>
      ))}
    </section>
  );
}
