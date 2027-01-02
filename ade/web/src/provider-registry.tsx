import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { Switch } from "@rokartur/ui/switch";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { useState } from "react";
import { useTranslation } from "./internationalization";

export type Release = {
  id: string;
  name: string;
  version: string;
  description: string;
  repository: string;
  license: string;
  verified: boolean;
  archive: string | null;
};
type Managed = { id: string; version: string; executable: string; auto: boolean };
const call = <T,>(request: Record<string, unknown>) => invoke<T>("provider_acp_registry", { request });
export const searchRegistry = (query: string) => call<Release[]>({ action: "search", query });
export function useRegistryChange() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (request: Record<string, unknown>) => call<string | null>({ ...request, confirmed: true }),
    onSuccess: async () => {
      await Promise.all(
        ["providers", "provider-status", "acp-installation"].map((key) =>
          client.invalidateQueries({ queryKey: [key] }),
        ),
      );
    },
  });
}
function Problem({ error }: { error: unknown }) {
  return error ? (
    <p className="text-sm text-danger" role="alert">
      {String(error)}
    </p>
  ) : null;
}
function Install({ entry, current, onAdded }: { entry: Release; current: Managed; onAdded: (id: string) => void }) {
  const t = useTranslation();
  const [path, setPath] = useState(current.executable);
  const [auto, setAuto] = useState(current.auto);
  const update = useRegistryChange();
  const executable = path.trim();
  return (
    <div className="flex flex-col gap-3 text-sm">
      <strong>
        {entry.name} · {entry.version}
      </strong>
      <p className="break-words">{entry.description}</p>
      <p className="break-all text-xs text-secondary">
        {t("Third-party code runs with your account permissions. Review the source and license before installing.")}{" "}
        {entry.license || t("License not listed")} · {entry.repository || t("Repository not listed")}
      </p>
      {entry.verified ? (
        <p className="break-all text-xs">
          {t("Download with SHA-256 verification")} · {entry.archive}
        </p>
      ) : (
        <p>{t("No verified binary for this system. Choose your own executable.")}</p>
      )}
      <Input
        label={t("Executable override")}
        value={path}
        description={t("Full path to your existing ACP executable. Agent never removes this file.")}
        onChange={(event) => setPath(event.target.value)}
      />
      {!executable && entry.verified && (
        <label className="flex items-center justify-between gap-3">
          <span>{t("Install verified updates when refreshing provider status")}</span>
          <Switch aria-label={t("Automatic ACP updates")} checked={auto} onCheckedChange={setAuto} />
        </label>
      )}
      <Problem error={update.error} />
      <Button
        type="button"
        variant="primary"
        disabled={update.isPending || (!entry.verified && !executable)}
        onClick={() =>
          update.mutate(
            { action: "install", id: entry.id, version: entry.version, auto, executable },
            {
              onSuccess: (key) => {
                if (key) onAdded(key);
              },
            },
          )
        }
      >
        {update.isPending ? t("Saving…") : executable ? t("Use this executable") : t("Apply version and settings")}
      </Button>
    </div>
  );
}
export function RegistryInstallation({ id, locked }: { id: string; locked: boolean }) {
  const t = useTranslation();
  const [removing, setRemoving] = useState(false);
  const status = useQuery({
    queryKey: ["acp-installation", id],
    queryFn: () => call<Managed>({ action: "status", id }),
  });
  const update = useMutation({
    mutationFn: async () => {
      const entry = (await searchRegistry(id)).find((r) => r.id === id);
      if (!entry) throw Error(t("This agent is no longer listed."));
      return entry;
    },
  });
  const remove = useRegistryChange();
  return (
    <fieldset disabled={locked || remove.isPending} className="flex flex-col gap-3 py-3 text-sm">
      <legend>
        ACP Registry · {id} · {status.data?.version}
      </legend>
      {status.data && (
        <p className="break-all">
          {status.data.executable || (status.data.auto ? t("Automatic updates enabled") : t("Manual updates"))}
        </p>
      )}
      <Problem error={status.error || update.error || remove.error} />
      {update.data && status.data ? (
        <Install entry={update.data} current={status.data} onAdded={() => update.reset()} />
      ) : (
        <Button type="button" variant="secondary" disabled={update.isPending} onClick={() => update.mutate()}>
          {t("Check version and executable")}
        </Button>
      )}
      {removing && (
        <p>
          {t("Remove this provider and its managed executables? Your chat history and local executable will remain.")}
        </p>
      )}
      <div className="flex gap-2">
        <Button
          type="button"
          variant="danger"
          onClick={() => (removing ? remove.mutate({ action: "remove", id }) : setRemoving(true))}
        >
          {removing ? t("Confirm uninstall") : t("Uninstall")}
        </Button>
        {removing && (
          <Button type="button" variant="ghost" onClick={() => setRemoving(false)}>
            {t("Cancel")}
          </Button>
        )}
      </div>
    </fieldset>
  );
}
