import { msg, useLocale, useTranslation } from "./internationalization";
import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { useRef, useState } from "react";
import { platformContext } from "./keys-context";
import { useDevicePreferences } from "./settings-store";
import { UsageMeter } from "./usage-meter";
import { limitDisplay } from "./usage-model";

type Hub = { url: string; ready: boolean };
type Limits = {
  notices: string[];
  accounts: {
    id: string;
    provider: string;
    label: string;
    plan?: string;
    windows: { label: string; used: number; reset?: number }[];
    reset?: { id: string; count: number; expires: number };
  }[];
};
const request = <T,>(action: string, fields: Record<string, unknown> = {}) =>
  invoke<T>("usage_hub", { request: { action, ...fields } });
function useHubs() {
  return useQuery({
    queryKey: ["usage-hubs"],
    queryFn: () => request<Hub[]>("list"),
    retry: false,
    enabled: platformContext().isDesktop,
    staleTime: 60_000,
  });
}
export function UsageHubs() {
  const t = useTranslation();
  const client = useQueryClient();
  const list = useHubs();
  const [url, setUrl] = useState<string | null>(null);
  const [editing, setEditing] = useState(false);
  const key = useRef<HTMLInputElement>(null);
  const change = useMutation({
    mutationFn: async (remove: string | null) => {
      if (remove) return request<Hub[]>("remove", { url: remove });
      const field = key.current;
      const value = field?.value;
      if (field) field.value = "";
      return request<Hub[]>("save", { url: url?.trim(), key: value });
    },
    onSuccess: (hubs) => {
      client.setQueryData(["usage-hubs"], hubs);
      client.removeQueries({ queryKey: ["usage-hub-limits"] });
      setUrl(null);
      setEditing(false);
    },
    retry: false,
  });
  return (
    <section aria-label="CLIProxyAPI" className="space-y-2 border-t pt-2">
      <div className="flex items-center justify-between gap-2">
        <h4>CLIProxyAPI</h4>
        <Button
          variant="secondary"
          size="sm"
          disabled={url !== null || change.isPending}
          onClick={() => {
            change.reset();
            setUrl("");
            setEditing(false);
          }}
        >
          {t("Add hub")}
        </Button>
      </div>
      {list.data?.map((h) => (
        <div key={h.url} className="flex flex-wrap items-center gap-2">
          <span className="flex-1 break-all">{h.url}</span>
          <Button
            size="sm"
            variant="ghost"
            disabled={change.isPending || url !== null}
            onClick={() => {
              setEditing(true);
              setUrl(h.url);
              change.reset();
            }}
          >
            {h.ready ? t("Update key") : t("Enter key")}
          </Button>
          <Button
            size="sm"
            variant="ghost"
            disabled={change.isPending || url !== null}
            aria-label={t("Remove hub {url}", { url: h.url })}
            onClick={() => change.mutate(h.url)}
          >
            {t("Remove")}
          </Button>
        </div>
      ))}
      {url !== null && (
        <form
          className="space-y-2"
          onSubmit={(event) => {
            event.preventDefault();
            if (!change.isPending) change.mutate(null);
          }}
        >
          <p className="text-xs text-secondary">
            {t(
              "This device · CLIProxyAPI supplies Codex, Claude and Grok limits. Only use a trusted hub. Agent remembers the management key until you quit.",
            )}
          </p>
          <Input
            label={t("Hub URL")}
            type="url"
            required
            autoComplete="off"
            disabled={editing || change.isPending}
            value={url}
            onChange={(event) => setUrl(event.target.value)}
          />
          <Input
            label={t("Management key")}
            ref={key}
            type="password"
            autoComplete="off"
            required
            disabled={change.isPending}
          />
          <div className="flex gap-2">
            <Button type="submit" disabled={!url.trim() || change.isPending}>
              {t("Save hub")}
            </Button>
            <Button
              type="button"
              variant="ghost"
              disabled={change.isPending}
              onClick={() => {
                setUrl(null);
                change.reset();
              }}
            >
              {t("Cancel")}
            </Button>
          </div>
        </form>
      )}
      {(change.isError || list.isError) && <p role="alert">{String(change.error ?? list.error)}</p>}
    </section>
  );
}

export function ResetAction({ label, run }: { label: string; run: () => Promise<string> }) {
  const t = useTranslation();
  const [confirm, setConfirm] = useState(false);
  const action = useMutation({ mutationFn: run, retry: false, onSettled: () => setConfirm(false) });
  return (
    <div className="space-y-1">
      {confirm ? (
        <div className="flex flex-wrap items-center gap-1">
          <p>{t("Spend one reset credit for {label}? This cannot be undone.", { label })}</p>
          <Button size="sm" disabled={action.isPending} onClick={() => action.mutate()}>
            {t("Confirm reset")}
          </Button>
          <Button size="sm" variant="ghost" disabled={action.isPending} onClick={() => setConfirm(false)}>
            {t("Cancel")}
          </Button>
        </div>
      ) : (
        <Button
          size="sm"
          variant="secondary"
          disabled={action.isPending}
          onClick={() => {
            action.reset();
            setConfirm(true);
          }}
        >
          {t("Use reset")}
        </Button>
      )}
      {action.isError && <p role="alert">{String(action.error)}</p>}
      {action.data && <p role="status">{action.data}</p>}
    </div>
  );
}
const RESET_OUTCOMES: Record<string, string> = {
  reset: msg("Limits reset."),
  nothing_to_reset: msg("No limits need resetting."),
  already_redeemed: msg("Credit already used."),
  no_credit: msg("No available credit."),
};
function HubLimits({ url }: Hub) {
  const t = useTranslation();
  const { formattingLocale } = useLocale();
  const { usageLimitsShowUsed } = useDevicePreferences();
  const [message, setMessage] = useState("");
  const limits = useQuery({
    queryKey: ["usage-hub-limits", url],
    queryFn: () => request<Limits>("read", { url }),
    retry: false,
    staleTime: 60_000,
    refetchOnWindowFocus: false,
  });
  return (
    <section aria-label={"CLIProxyAPI " + url} className="space-y-2 py-2 text-sm not-first:border-t">
      <div className="flex items-center justify-between gap-2">
        <h3 className="break-all font-medium">CLIProxyAPI · {url}</h3>
        <Button size="sm" variant="ghost" disabled={limits.isFetching} onClick={() => void limits.refetch()}>
          {t("Refresh hub")}
        </Button>
      </div>
      {message && <p role="status">{message}</p>}
      {limits.isError && <p role="alert">{String(limits.error)}</p>}
      {limits.isPending && <p role="status">{t("Reading hub limits…")}</p>}
      {limits.data?.notices.map((notice, i) => (
        <p key={i} role="alert">
          {notice}
        </p>
      ))}
      {limits.data?.accounts.length === 0 && !limits.data.notices.length && <p>{t("No active accounts.")}</p>}
      {limits.data?.accounts.map((a) => (
        <details key={a.id} className="space-y-2">
          <summary className="cursor-pointer">
            {a.provider} · {a.label}
            {a.plan ? " · " + a.plan : ""}
          </summary>
          {a.windows.map((w, index) => {
            const display = limitDisplay(w.used, usageLimitsShowUsed);
            return (
              <div key={index}>
                <div className="flex justify-between gap-2">
                  <span>{w.label}</span>
                  <span>{display.label}</span>
                </div>
                <UsageMeter name={w.label} percent={display.width} used={w.used} />
                {w.reset && <p>{t("Resets {time}", { time: new Date(w.reset).toLocaleString(formattingLocale) })}</p>}
              </div>
            );
          })}
          {!a.windows.length && <p>{t("No current windows.")}</p>}
          {a.reset && (
            <>
              <p>
                {t("Reset credits · {count} · Next expires {time}", {
                  count: a.reset.count,
                  time: new Date(a.reset.expires).toLocaleString(formattingLocale),
                })}
              </p>
              <ResetAction
                key={a.reset.id}
                label={a.provider + " " + a.label}
                run={async () => {
                  const result = await request<{ outcome: string; warning: boolean }>("reset", {
                    url,
                    account: a.id,
                    credit: a.reset?.id,
                    confirmed: true,
                  });
                  const notice = t(RESET_OUTCOMES[result.outcome] ?? msg("Refresh hub limits."));
                  setMessage(result.warning ? `${notice} ${t("The hub cooldown could not be cleared.")}` : notice);
                  await limits.refetch();
                  return "";
                }}
              />
            </>
          )}
        </details>
      ))}
    </section>
  );
}
export function UsageHubLimits() {
  const list = useHubs();
  return (
    <>
      {list.data?.map((h) => (
        <HubLimits key={h.url} {...h} />
      ))}
    </>
  );
}
