import { Button } from "@rokartur/ui/button";
import { SelectControl, SelectPopup, SelectRoot, SelectTrigger } from "@rokartur/ui/select";
import { Switch } from "@rokartur/ui/switch";
import { useMutation, useQuery, useQueryClient, type QueryClient } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { useState } from "react";
import { PanelText } from "./panel-text";
import { ManagedBy } from "./managed-policy";
import { useBackgroundRepeat } from "./background-probe";
import { useTranslation } from "./internationalization";

interface Options {
  checks: boolean;
  automatic: boolean;
  seconds: number;
  locked: boolean;
}
interface Release {
  id: string;
  package: string;
  current: string;
  latest?: string;
  updated?: boolean;
  error?: string;
}
const preferences = ["provider-maintenance"];
const releases = ["provider-releases"];
const request = <T,>(action: string, fields: Record<string, unknown> = {}) =>
  invoke<T>("provider_maintenance", { request: { action, ...fields } });
export function useProviderMaintenance() {
  return useQuery({ queryKey: preferences, queryFn: () => request<Options>("read"), retry: false, staleTime: 60_000 });
}
function refresh(client: QueryClient, rows: Release[]) {
  client.setQueryData(releases, rows);
  if (!rows.some((row) => row.updated)) return;
  void client.invalidateQueries({ queryKey: ["providers"] });
  void client.invalidateQueries({ queryKey: ["provider-status"] });
}
export function useProviderUpdates() {
  const { data } = useProviderMaintenance();
  const client = useQueryClient();
  useBackgroundRepeat(
    "health_check",
    async () => {
      const rows = await request<Release[]>("auto");
      if (rows.length) refresh(client, rows);
    },
    !!data?.automatic,
    () => !client.isMutating({ mutationKey: preferences }),
    Math.max(3600, data?.seconds ?? 0),
  );
}
const intervals = [
  { value: "0", label: "Use background profile" },
  { value: "60", label: "1 minute" },
  { value: "300", label: "5 minutes" },
  { value: "900", label: "15 minutes" },
  { value: "3600", label: "1 hour" },
];
export function ProviderMaintenance({ compact = false }: { compact?: boolean }) {
  const t = useTranslation();
  const client = useQueryClient();
  const { data, error } = useProviderMaintenance();
  const { data: rows } = useQuery<Release[]>({
    queryKey: releases,
    enabled: false,
    queryFn: () => request<Release[]>("check"),
  });
  const [confirm, setConfirm] = useState<"auto" | Release[]>();
  const save = useMutation({
    mutationKey: preferences,
    mutationFn: (args: Partial<Options> & { confirmed?: boolean }) => request<Options>("save", { ...data, ...args }),
    onSuccess: (result) => {
      setConfirm(undefined);
      client.setQueryData(preferences, result);
      if (!result.checks) void client.resetQueries({ queryKey: releases });
      void client.invalidateQueries({ queryKey: ["provider-status"] });
    },
  });
  const run = useMutation({
    mutationKey: preferences,
    mutationFn: (chosen: Release[] | undefined) =>
      chosen
        ? request<Release[]>("update", {
            confirmed: true,
            versions: Object.fromEntries(chosen.map((r) => [r.id, r.latest])),
          })
        : request<Release[]>("check"),
    onSuccess: (result, chosen) =>
      refresh(client, chosen ? [...(rows ?? []).filter((r) => !chosen.some((c) => c.id === r.id)), ...result] : result),
    onSettled: () => setConfirm(undefined),
  });
  if (error) return <p role="alert">{String(error)}</p>;
  if (!data) return null;
  const busy = save.isPending || run.isPending;
  const disabled = data.locked || busy;
  const available = rows?.filter((r) => r.latest && !r.updated && !r.error) ?? [];
  const problem = save.error ?? run.error;
  const controls = (
    <>
      <div className="flex items-center justify-between gap-2">
        <span>Provider update checks</span>
        <Switch
          aria-label="Provider update checks"
          checked={data.checks}
          disabled={disabled}
          onCheckedChange={(checks) => save.mutate({ checks })}
        />
      </div>
      <p className="text-xs text-secondary">
        Turning checks off also stops model catalog refreshes and automatic CLI updates.
      </p>
      {data.locked && <ManagedBy />}
      {problem && (
        <p role="alert">
          <PanelText text={String(problem)} session="" />
        </p>
      )}
    </>
  );
  if (compact)
    return (
      <section id="provider-update-checks" className="my-3 space-y-2 text-sm">
        {controls}
      </section>
    );
  return (
    <details className="mx-3 space-y-2 text-sm sm:mx-4">
      <summary className="cursor-pointer font-medium">Provider maintenance</summary>
      {controls}
      <div className="flex flex-wrap items-center justify-between gap-2">
        <span>Health refresh interval</span>
        <SelectRoot
          label="Health refresh interval"
          options={intervals}
          value={String(data.seconds)}
          onValueChange={(v) => {
            if (!disabled) save.mutate({ seconds: Number(v) });
          }}
        >
          <SelectControl>
            <SelectTrigger disabled={disabled} aria-label="Health refresh interval" className="w-auto" />
            <SelectPopup />
          </SelectControl>
        </SelectRoot>
      </div>
      <p className="text-xs text-secondary">The background profile can pause checks or require a longer interval.</p>
      <div className="flex items-center justify-between gap-2">
        <span>Automatically update provider CLIs</span>
        <Switch
          aria-label="Automatically update provider CLIs"
          checked={data.automatic}
          disabled={disabled || !data.checks}
          onCheckedChange={(automatic) => (automatic ? setConfirm("auto") : save.mutate({ automatic: false }))}
        />
      </div>
      <p className="text-xs text-secondary">
        Only recognized global npm installs on this device are eligible. Other package managers, custom binaries and
        remote hosts need separate updates.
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
              Check for CLI updates
            </Button>
            {available.length > 0 && (
              <Button
                size="sm"
                variant="secondary"
                disabled={disabled || !!confirm}
                onClick={() => setConfirm(available)}
              >
                Update all
              </Button>
            )}
          </div>
          {run.isPending && <p role="status">Checking provider installations…</p>}
          {rows?.length === 0 && <p role="status">No eligible updates found.</p>}
          {rows?.map((row) => (
            <div key={row.id} className="flex flex-wrap items-center gap-2">
              <span>
                {row.package} {row.current}
                {row.latest && " → " + row.latest}
              </span>
              {row.error ? (
                <span role="alert">{row.error}</span>
              ) : row.updated ? (
                <span role="status">Updated</span>
              ) : (
                <Button
                  size="sm"
                  variant="secondary"
                  disabled={disabled || !!confirm}
                  onClick={() => setConfirm([row])}
                >
                  Update now
                </Button>
              )}
            </div>
          ))}
          {confirm && (
            <div className="space-y-2 rounded-panel border p-3" role="group" aria-label="Confirm provider updates">
              <p>
                {confirm === "auto"
                  ? "Install global npm updates automatically after 24 hours, only while agents are idle? Failed updates retry once a day later."
                  : "Install these global npm updates? " + confirm.map((r) => r.package + "@" + r.latest).join(", ")}
              </p>
              <p>Packages may run installation scripts with your account’s permissions.</p>
              <div className="flex gap-2">
                <Button
                  size="sm"
                  disabled={disabled}
                  onClick={() =>
                    confirm === "auto" ? save.mutate({ automatic: true, confirmed: true }) : run.mutate(confirm)
                  }
                >
                  Confirm updates
                </Button>
                <Button size="sm" variant="ghost" disabled={busy} onClick={() => setConfirm(undefined)}>
                  {t("Cancel")}
                </Button>
              </div>
            </div>
          )}
        </>
      )}
    </details>
  );
}
