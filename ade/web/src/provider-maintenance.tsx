import { Button } from "@rokartur/ui/button";
import { SelectControl, SelectPopup, SelectRoot, SelectTrigger } from "@rokartur/ui/select";
import { Switch } from "@rokartur/ui/switch";
import { useMutation, useQuery, useQueryClient, type QueryClient } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { useState } from "react";
import { isOffered, skipWith, type AgentCli } from "./agent-clis";
import { AgentCliList } from "./agent-clis-list";
import { PanelText } from "./panel-text";
import { ManagedBy } from "./managed-policy";
import { useBackgroundRepeat } from "./background-probe";
import { msg, useTranslation } from "./internationalization";
import { useLinkedHosts } from "./linked-hosts-ipc";
import { SwitchRow } from "./settings-rows";

interface Options {
  checks: boolean;
  automatic: boolean;
  seconds: number;
  /** The agents whose CLIs are not updated automatically. */
  skip: string[];
  locked: boolean;
  /** How far a link to another computer goes there; missing for this one. */
  may?: "all" | "some" | "none";
}
const preferences = ["provider-maintenance"];
const releases = ["provider-releases"];
/** What is kept about this computer, or about the linked one `host`. */
const keyOf = (key: string[], host: string) => (host ? [...key, host] : key);
const request = <T,>(action: string, fields: Record<string, unknown> = {}, host = "") =>
  invoke<T>("provider_maintenance", { request: { action, ...fields, ...(host && { host }) } });
export function useProviderMaintenance(host = "") {
  return useQuery({
    queryKey: keyOf(preferences, host),
    queryFn: () => request<Options>("read", {}, host),
    retry: false,
    staleTime: 60_000,
  });
}
function refresh(client: QueryClient, rows: AgentCli[], host = "") {
  client.setQueryData(keyOf(releases, host), rows);
  if (host || !rows.some((row) => row.updated)) return;
  void client.invalidateQueries({ queryKey: ["providers"] });
  void client.invalidateQueries({ queryKey: ["provider-status"] });
}
export function useProviderUpdates() {
  const { data } = useProviderMaintenance();
  const client = useQueryClient();
  useBackgroundRepeat(
    "health_check",
    async () => {
      const rows = await request<AgentCli[]>("auto");
      if (rows.length) refresh(client, rows);
    },
    !!data?.automatic,
    () => !client.isMutating({ mutationKey: preferences, exact: true }),
    Math.max(3600, data?.seconds ?? 0),
  );
}
const intervals = [
  { value: "0", label: msg("Use background profile") },
  { value: "60", label: msg("1 minute") },
  { value: "300", label: msg("5 minutes") },
  { value: "900", label: msg("15 minutes") },
  { value: "3600", label: msg("1 hour") },
];
/** The checks' switch as a row of Settings, Maintenance. */
export function ProviderUpdateChecksRow() {
  const t = useTranslation();
  const client = useQueryClient();
  const { data, error } = useProviderMaintenance();
  const save = useMutation({
    mutationKey: preferences,
    mutationFn: (checks: boolean) => request<Options>("save", { ...data, checks }),
    onSuccess: (result) => {
      client.setQueryData(preferences, result);
      if (!result.checks) void client.resetQueries({ queryKey: releases });
      void client.invalidateQueries({ queryKey: ["provider-status"] });
    },
  });
  const problem = save.error ?? error;
  return (
    <SwitchRow
      id="provider-update-checks"
      title={t("Provider update checks")}
      description={t(
        "Check installed provider CLIs for newer available versions and fetch model catalog updates. When off, new models may not appear.",
      )}
      status={problem ? <span role="alert">{String(problem)}</span> : undefined}
      managed={data?.locked}
      disabled={!data || data.locked || save.isPending}
      checked={data?.checks ?? true}
      onChange={(checks) => save.mutate(checks)}
    />
  );
}

export function ProviderMaintenance() {
  const t = useTranslation();
  const view = useLinkedHosts({ poll: false }).data;
  const links = view?.enabled ? view.links : [];
  const [chosen, setChosen] = useState("");
  // A computer that was unlinked meanwhile is no longer asked.
  const host = links.some((link) => link.id === chosen) ? chosen : "";
  const computers = [{ value: "", label: t("This device") }, ...links.map(({ id, label }) => ({ value: id, label }))];
  return (
    <details className="mx-3 space-y-2 text-sm sm:mx-4">
      <summary className="cursor-pointer font-medium">{t("Provider maintenance")}</summary>
      {links.length > 0 && (
        <div className="flex flex-wrap items-center justify-between gap-2">
          <span>{t("Computer")}</span>
          <SelectRoot label={t("Computer")} options={computers} value={host} onValueChange={setChosen}>
            <SelectControl>
              <SelectTrigger aria-label={t("Computer")} className="w-auto gap-1 px-2" />
              <SelectPopup />
            </SelectControl>
          </SelectRoot>
        </div>
      )}
      <Maintenance key={host} host={host} />
    </details>
  );
}

/** The CLIs of this computer, or of the linked one `host`, and that computer's own choice of their updates. */
function Maintenance({ host }: { host: string }) {
  const t = useTranslation();
  const client = useQueryClient();
  const preferencesKey = keyOf(preferences, host);
  const releasesKey = keyOf(releases, host);
  const { data, error } = useProviderMaintenance(host);
  // What the last check left; a check or an update replaces it here.
  const { data: rows } = useQuery<AgentCli[]>({
    queryKey: releasesKey,
    enabled: !!data?.checks,
    staleTime: Infinity,
    retry: false,
    queryFn: async () => (await request<{ rows: AgentCli[] }>("rows", {}, host)).rows,
  });
  const [confirm, setConfirm] = useState<"auto" | AgentCli[]>();
  const save = useMutation({
    mutationKey: preferencesKey,
    mutationFn: (args: Partial<Options> & { confirmed?: boolean }) =>
      request<Options>("save", { ...data, ...args }, host),
    onSuccess: (result) => {
      setConfirm(undefined);
      client.setQueryData(preferencesKey, { ...result, may: data?.may });
      if (!result.checks) client.setQueryData(releasesKey, []);
      else if (!data?.checks) void client.resetQueries({ queryKey: releasesKey, exact: true });
      if (!host) void client.invalidateQueries({ queryKey: ["provider-status"] });
    },
  });
  const run = useMutation({
    mutationKey: preferencesKey,
    mutationFn: (chosen: AgentCli[] | undefined) =>
      chosen
        ? request<AgentCli[]>(
            "update",
            { confirmed: true, versions: Object.fromEntries(chosen.map((r) => [r.id, r.latest])) },
            host,
          )
        : request<AgentCli[]>("check", {}, host),
    onSuccess: (result, chosen) =>
      refresh(
        client,
        chosen ? (rows ?? []).map((row) => result.find((each) => each.id === row.id) ?? row) : result,
        host,
      ),
    onSettled: () => setConfirm(undefined),
  });
  if (error) return <p role="alert">{String(error)}</p>;
  if (!data) return null;
  const busy = save.isPending || run.isPending;
  const disabled = data.locked || data.may === "none" || busy;
  // Over a link, what starts installers there takes full access.
  const limited = data.may === "some";
  const available = rows?.filter(isOffered) ?? [];
  const problem = save.error ?? run.error;
  return (
    <>
      <div className="flex items-center justify-between gap-2">
        <span>{t("Provider update checks")}</span>
        <Switch
          aria-label={t("Provider update checks")}
          checked={data.checks}
          disabled={disabled || (limited && data.automatic)}
          onCheckedChange={(checks) => save.mutate({ checks })}
        />
      </div>
      <p className="text-xs text-secondary">
        {t("Turning checks off also stops model catalog refreshes and automatic CLI updates.")}
      </p>
      {data.locked && <ManagedBy />}
      {data.may === "none" && <p className="text-xs">{t("This link reads only, so it changes no settings.")}</p>}
      {limited && (
        <p className="text-xs">
          {t("Only a link with full access may update that computer's agents or turn automatic updates on.")}
        </p>
      )}
      {problem && (
        <p role="alert">
          <PanelText text={String(problem)} session="" />
        </p>
      )}
      {!host && (
        <>
          <div className="flex flex-wrap items-center justify-between gap-2">
            <span>{t("Health refresh interval")}</span>
            <SelectRoot
              label={t("Health refresh interval")}
              options={intervals.map(({ value, label }) => ({ value, label: t(label) }))}
              value={String(data.seconds)}
              onValueChange={(v) => {
                if (!disabled) save.mutate({ seconds: Number(v) });
              }}
            >
              <SelectControl>
                <SelectTrigger
                  disabled={disabled}
                  aria-label={t("Health refresh interval")}
                  className="w-auto gap-1 px-2"
                />
                <SelectPopup />
              </SelectControl>
            </SelectRoot>
          </div>
          <p className="text-xs text-secondary">
            {t("The background profile can pause checks or require a longer interval.")}
          </p>
        </>
      )}
      <div className="flex items-center justify-between gap-2">
        <span>{t("Automatically update provider CLIs")}</span>
        <Switch
          aria-label={t("Automatically update provider CLIs")}
          checked={data.automatic}
          disabled={disabled || !data.checks || (limited && !data.automatic)}
          onCheckedChange={(automatic) => (automatic ? setConfirm("auto") : save.mutate({ automatic: false }))}
        />
      </div>
      <p className="text-xs text-secondary">
        {t(
          "CLIs installed with npm, bun, pnpm, Yarn, Volta, Homebrew, winget or their own installer are updated here. For any other, the list names the command.",
        )}
      </p>
      {data.checks && (
        <>
          <div className="flex flex-wrap gap-2">
            <Button
              variant="secondary"
              size="sm"
              disabled={disabled || !!confirm}
              onClick={() => run.mutate(undefined)}
            >
              {t("Check for CLI updates")}
            </Button>
            {available.length > 0 && (
              <Button size="sm" disabled={disabled || limited || !!confirm} onClick={() => setConfirm(available)}>
                {t("Update all")}
              </Button>
            )}
          </div>
          {run.isPending && (
            <p role="status">{run.variables ? t("Updating…") : t("Checking provider installations…")}</p>
          )}
          {run.isSuccess && !run.variables && available.length === 0 && (
            <p role="status">{t("No eligible updates found.")}</p>
          )}
          {!!rows?.length && (
            <AgentCliList
              rows={rows}
              automatic={data.automatic}
              skip={data.skip}
              disabled={disabled || limited || !!confirm}
              onUpdate={(row) => setConfirm([row])}
              onAutomatic={(id, on) => save.mutate({ skip: skipWith(data.skip, id, on) })}
            />
          )}
          {confirm && (
            <div className="space-y-2 rounded-panel border p-3" role="group" aria-label={t("Confirm provider updates")}>
              <p>
                {confirm === "auto"
                  ? t(
                      "Install updates of these CLIs automatically after 24 hours, only while agents are idle? Failed updates retry once a day later.",
                    )
                  : `${t("Install these updates?")} ${confirm.map((r) => `${r.name || r.package} ${r.latest}`).join(", ")}`}
              </p>
              <p>{t("Packages may run installation scripts with your account’s permissions.")}</p>
              <div className="flex gap-2">
                <Button
                  size="sm"
                  disabled={disabled}
                  onClick={() =>
                    confirm === "auto" ? save.mutate({ automatic: true, confirmed: true }) : run.mutate(confirm)
                  }
                >
                  {t("Confirm updates")}
                </Button>
                <Button size="sm" variant="ghost" disabled={busy} onClick={() => setConfirm(undefined)}>
                  {t("Cancel")}
                </Button>
              </div>
            </div>
          )}
        </>
      )}
    </>
  );
}
