import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { Switch } from "@rokartur/ui/switch";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useVirtualizer } from "@tanstack/react-virtual";
import { invoke } from "@tauri-apps/api/core";
import { useRef, useState } from "react";
import { useTranslation } from "./internationalization";

type Release = {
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
const search = (query: string) => call<Release[]>({ action: "search", query });
function useChange() {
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
function Install({ entry, current, onAdded }: { entry: Release; current?: Managed; onAdded: (id: string) => void }) {
  const t = useTranslation();
  const [path, setPath] = useState(current?.executable ?? "");
  const [auto, setAuto] = useState(current?.auto ?? false);
  const update = useChange();
  const executable = path.trim();
  return (
    <div className="flex flex-col gap-3 text-sm">
      <strong>
        {entry.name} · {entry.version}
      </strong>
      <p className="break-words">{entry.description}</p>
      <p className="break-all text-xs text-secondary">
        Third-party code runs with your account permissions. Review the source and license before installing.{" "}
        {entry.license || "License not listed"} · {entry.repository || "Repository not listed"}
      </p>
      {entry.verified ? (
        <p className="break-all text-xs">Download with SHA-256 verification · {entry.archive}</p>
      ) : (
        <p>No verified binary for this system. Choose your own executable.</p>
      )}
      <Input
        label="Executable override"
        value={path}
        description="Full path to your existing ACP executable. Agent never removes this file."
        onChange={(event) => setPath(event.target.value)}
      />
      {!executable && entry.verified && (
        <label className="flex items-center justify-between gap-3">
          <span>Install verified updates when refreshing provider status</span>
          <Switch aria-label="Automatic ACP updates" checked={auto} onCheckedChange={setAuto} />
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
        {update.isPending
          ? t("Saving…")
          : executable
            ? "Use this executable"
            : current
              ? "Apply version and settings"
              : "Install and add provider"}
      </Button>
    </div>
  );
}
export function AcpRegistry({ onAdded }: { onAdded: (id: string) => void }) {
  const t = useTranslation();
  const [term, setTerm] = useState("");
  const [chosen, setChosen] = useState<Release>();
  const results = useQuery({ queryKey: ["acp-registry"], queryFn: () => search(""), retry: false, staleTime: 60000 });
  const rows = (results.data ?? []).filter((entry) =>
    [entry.id, entry.description, entry.name].join(" ").toLowerCase().includes(term.trim().toLowerCase()),
  );
  const root = useRef<HTMLDivElement>(null);
  const virtual = useVirtualizer({
    count: rows.length,
    getScrollElement: () => root.current,
    estimateSize: () => 58,
    overscan: 5,
  });
  if (chosen)
    return (
      <div className="flex flex-col gap-3">
        <Button type="button" variant="ghost" onClick={() => setChosen(undefined)}>
          Back to results
        </Button>
        <Install entry={chosen} onAdded={onAdded} />
      </div>
    );
  return (
    <div className="flex flex-col gap-3">
      <Input
        label="Search registry agents"
        value={term}
        onChange={(event) => {
          setTerm(event.target.value);
          root.current?.scrollTo(0, 0);
        }}
      />
      <Problem error={results.error} />
      {results.error && (
        <Button type="button" variant="secondary" onClick={() => void results.refetch()}>
          {t("Retry")}
        </Button>
      )}
      {results.isPending && <p role="status">Loading registry…</p>}
      {results.isSuccess && !rows.length && <p role="status">No matching agents.</p>}
      <div ref={root} role="list" aria-label="Registry agents" className="max-h-72 overflow-auto">
        <div className="relative" style={{ height: virtual.getTotalSize() }}>
          {virtual.getVirtualItems().map((item) => {
            const entry = rows[item.index];
            return (
              <div
                key={entry.id}
                role="listitem"
                className="absolute inset-x-0 top-0"
                style={{ transform: "translateY(" + item.start + "px)", height: item.size }}
              >
                <button
                  type="button"
                  className="flex h-full w-full flex-col justify-center gap-1 border-b border-border/40 px-2 text-left text-sm hover:bg-foreground/5"
                  onClick={() => setChosen(entry)}
                >
                  <span className="truncate">
                    {entry.name} · {entry.version}
                  </span>
                  <span className="max-w-full truncate text-xs text-secondary">
                    {entry.verified ? "Verified download" : "Local executable required"} · {entry.description}
                  </span>
                </button>
              </div>
            );
          })}
        </div>
      </div>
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
      const entry = (await search(id)).find((r) => r.id === id);
      if (!entry) throw Error("This agent is no longer listed.");
      return entry;
    },
  });
  const remove = useChange();
  return (
    <fieldset disabled={locked || remove.isPending} className="flex flex-col gap-3 py-3 text-sm">
      <legend>
        ACP Registry · {id} · {status.data?.version}
      </legend>
      {status.data && (
        <p className="break-all">
          {status.data.executable || (status.data.auto ? "Automatic updates enabled" : "Manual updates")}
        </p>
      )}
      <Problem error={status.error || update.error || remove.error} />
      {update.data && status.data ? (
        <Install entry={update.data} current={status.data} onAdded={() => update.reset()} />
      ) : (
        <Button type="button" variant="secondary" disabled={update.isPending} onClick={() => update.mutate()}>
          Check version and executable
        </Button>
      )}
      {removing && (
        <p>Remove this provider and its managed executables? Your chat history and local executable will remain.</p>
      )}
      <div className="flex gap-2">
        <Button
          type="button"
          variant="danger"
          onClick={() => (removing ? remove.mutate({ action: "remove", id }) : setRemoving(true))}
        >
          {removing ? "Confirm uninstall" : "Uninstall"}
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
