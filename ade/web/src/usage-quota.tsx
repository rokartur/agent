import { UsageHubs, UsageHubLimits } from "./usage-hub";
import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { useRef, useState } from "react";
import type { QuotaAccount_Serialize as QuotaAccount, QuotaSource } from "./bindings";
import { useLocale, useTranslation } from "./internationalization";
import { platformContext } from "./keys-context";
import { useDevicePreferences } from "./settings-store";
import { UsageMeter } from "./usage-meter";
import { limitDisplay } from "./usage-model";
import type { CardLimit } from "./thread-usage-model";
import { LimitGroup } from "./thread-usage-rows";

function useSources() {
  return useQuery({
    queryKey: ["quota-sources"],
    queryFn: () => invoke<QuotaSource[]>("quota_sources"),
    enabled: platformContext().isDesktop,
    staleTime: 60_000,
    retry: false,
  });
}

export function UsageProviders() {
  const t = useTranslation();
  const sources = useSources();
  const client = useQueryClient();
  const token = useRef<HTMLInputElement>(null);
  const [url, setUrl] = useState<string | null>(null);
  const [error, setError] = useState("");
  const change = useMutation({
    mutationFn: async (remove: string | null) => {
      const field = token.current;
      const bearer = !remove && field?.value ? field.value : null;
      if (field) field.value = "";
      return invoke<QuotaSource[]>("quota_change", { remove, url: remove ? null : url?.trim(), bearer });
    },
    onSuccess: (next) => {
      client.removeQueries({ queryKey: ["quota-read"], type: "inactive" });
      client.setQueryData(["quota-sources"], next);
      void client.invalidateQueries({ queryKey: ["quota-read"] });
      setUrl(null);
      setError("");
    },
    onError: (reason) => setError(String(reason)),
  });
  if (!platformContext().isDesktop) return null;
  return (
    <section id="usage-providers" aria-label={t("Usage providers")} className="space-y-2 px-3 text-sm sm:px-4">
      <div className="flex items-center justify-between gap-2">
        <h3 className="font-medium">{t("Usage providers")}</h3>
        <Button
          variant="secondary"
          size="sm"
          onClick={() => {
            setUrl("");
            setError("");
          }}
          disabled={change.isPending || url !== null}
        >
          {t("Add HTTP source")}
        </Button>
      </div>
      {sources.data?.map((source) => (
        <div key={source.id} className="flex items-center gap-2">
          <span className="min-w-0 flex-1 truncate" title={source.endpoint}>
            {source.endpoint}
          </span>
          {source.authenticated && (
            <Button
              variant="ghost"
              size="sm"
              disabled={change.isPending}
              onClick={() => {
                setUrl(source.endpoint);
                setError("");
              }}
            >
              {t("Update token")}
            </Button>
          )}
          <Button
            variant="ghost"
            size="sm"
            disabled={change.isPending}
            aria-label={t("Remove {name}", { name: source.endpoint })}
            onClick={() => change.mutate(source.id)}
          >
            {t("Remove")}
          </Button>
        </div>
      ))}
      {url !== null && (
        <form
          className="grid gap-2 rounded-panel border border-border p-3"
          onSubmit={(event) => {
            event.preventDefault();
            if (!change.isPending) change.mutate(null);
          }}
        >
          <Input
            label={t("Quota endpoint")}
            type="url"
            required
            value={url}
            placeholder="https://example.com/quota"
            onChange={(event) => setUrl(event.target.value)}
          />
          <Input label={t("Bearer token (optional)")} ref={token} type="password" autoComplete="off" maxLength={4096} />
          <p className="text-xs text-secondary">
            {t(
              "Only enter an endpoint you trust. Opening limits requests its quota. Tokens stay in memory until you quit. Saving the same URL replaces its token.",
            )}
          </p>
          <div className="flex justify-end gap-2">
            <Button
              type="button"
              variant="ghost"
              disabled={change.isPending}
              onClick={() => {
                setUrl(null);
                setError("");
              }}
            >
              {t("Cancel")}
            </Button>
            <Button type="submit" disabled={change.isPending || !url.trim()}>
              {t("Save source")}
            </Button>
          </div>
        </form>
      )}
      <UsageHubs />
      {(error || sources.isError) && <p role="alert">{error || t("Could not read usage providers.")}</p>}
    </section>
  );
}

type ThreadQuota = { instance?: string; provider?: string; openUsage?: () => void };

const LENGTH: Record<string, string> = { session: "5h", weekly: "7d" };
function quotaLimit(row: QuotaAccount["windows"][number]): CardLimit {
  const reset = row.resetsAt ? Date.parse(row.resetsAt) / 1000 : 0;
  return {
    id: row.id,
    label: row.label,
    weekly: row.kind === "weekly",
    scoped: false,
    window: { window: LENGTH[row.kind] ?? "", used: row.usedPercent, resets_at: reset > 0 ? reset : 0 },
  };
}

/** Every source on the usage page; with an `instance`, only that account's rows, as the thread details card draws them. */
export function QuotaLimits({ instance, provider, openUsage }: ThreadQuota) {
  const sources = useSources();
  return (
    <>
      {!instance && <UsageHubLimits />}
      {sources.data?.map((source) => (
        <SourceLimits key={source.id} source={source} instance={instance} provider={provider} openUsage={openUsage} />
      ))}
    </>
  );
}

function SourceLimits({ source, instance, provider, openUsage }: ThreadQuota & { source: QuotaSource }) {
  const t = useTranslation();
  const { usageLimitsShowUsed } = useDevicePreferences();
  const { formattingLocale } = useLocale();
  const query = useQuery({
    queryKey: ["quota-read", source.id],
    queryFn: () => invoke<QuotaAccount[]>("quota_read", { id: source.id }),
    retry: false,
    staleTime: 60_000,
  });
  if (query.isError)
    return instance ? null : (
      <p role="status" className="break-all text-xs text-secondary">
        {source.endpoint} · {String(query.error)}
      </p>
    );
  if (query.isPending)
    return instance ? null : (
      <p role="status" className="text-xs text-secondary">
        {t("Reading quota…")}
      </p>
    );
  if (instance)
    return query.data
      .filter((account) => account.providerInstanceId === instance)
      .map((account) => (
        <LimitGroup
          key={account.id}
          id={`${source.id}:${account.id}`}
          provider={provider ?? instance}
          account={account.label}
          limits={account.windows.map(quotaLimit)}
          openUsage={openUsage}
        />
      ));
  return (
    <>
      {query.data.map((account) => (
        <section key={account.id} aria-label={account.label} className="space-y-1 break-words px-2 py-1 text-xs">
          <strong>{account.label}</strong>
          <p className="truncate text-secondary">
            {source.endpoint} {account.providerInstanceId}
          </p>
          {account.windows.map((row) => {
            const display = limitDisplay(row.usedPercent ?? 0, usageLimitsShowUsed);
            const reset = row.resetsAt ? Date.parse(row.resetsAt) : NaN;
            return (
              <div key={row.id} className="space-y-1">
                <div className="flex flex-wrap justify-between gap-1">
                  <span>{row.label}</span>
                  <span>{display.label}</span>
                </div>
                <UsageMeter name={row.label} percent={display.width} used={row.usedPercent ?? 0} />
                {Number.isFinite(reset) && (
                  <time dateTime={row.resetsAt ?? undefined}>
                    {t("Resets {time}", { time: new Date(reset).toLocaleString(formattingLocale) })}
                  </time>
                )}
              </div>
            );
          })}
        </section>
      ))}
    </>
  );
}
