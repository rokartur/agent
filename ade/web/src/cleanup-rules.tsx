import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { useState } from "react";
import { ChoiceSelect } from "./choice-select";
import { useTranslation } from "./internationalization";
import { ManagedBy } from "./managed-policy";

type Rules = {
  worktreeAfterDays: number | null;
  worktreeSettledAfterDays: number | null;
  worktreeOnMerge: boolean;
  worktreeOnDelete: boolean;
  worktreeUnchanged: boolean;
  worktreeKeepWhen: string;
};
type Preference = { mode: "off" } | { mode: "custom"; rules: Rules } | null;
type Scope = "environment" | "project";
type Configuration = { environment: Preference; project: Preference; effective: Preference; locked: boolean };
const defaults: Rules = {
  worktreeAfterDays: null,
  worktreeSettledAfterDays: null,
  worktreeOnMerge: false,
  worktreeOnDelete: false,
  worktreeUnchanged: false,
  worktreeKeepWhen: "uncommitted-changes",
};
const command = (project: string, scope?: Scope, settings?: Preference) =>
  invoke<Configuration>("worktree_cleanup_rules", { project, scope, settings });
export function useCleanupRules(project: string) {
  return useQuery({ queryKey: ["cleanup-rules", project], queryFn: () => command(project) });
}

export function CleanupRules({ project }: { project: string }) {
  const t = useTranslation();
  const config = useCleanupRules(project);
  const [scope, setScope] = useState<Scope>("project");
  const data = config.data;
  if (config.error) return <p role="alert">{String(config.error)}</p>;
  if (!data) return null;
  return (
    <details>
      <summary className="cursor-pointer text-sm">Worktree cleanup rules</summary>
      <div className="flex flex-col gap-2 py-2 text-sm">
        <label>
          {t("Scope")}{" "}
          <ChoiceSelect
            label="Cleanup scope"
            value={scope}
            options={[
              { value: "project", label: "Project" },
              { value: "environment", label: t("Environment") },
            ]}
            onChange={setScope}
          />
        </label>
        <Editor key={JSON.stringify([project, scope, data])} project={project} scope={scope} data={data} />
      </div>
    </details>
  );
}
function Editor({ project, scope, data }: { project: string; scope: Scope; data: Configuration }) {
  const t = useTranslation();
  const saved = data[scope];
  const [mode, setMode] = useState(saved?.mode ?? "inherit");
  const [rules, setRules] = useState<Rules>(
    saved?.mode === "custom"
      ? saved.rules
      : scope === "project" && data.environment?.mode === "custom"
        ? data.environment.rules
        : defaults,
  );
  const client = useQueryClient();
  const save = useMutation({
    mutationFn: () =>
      command(project, scope, mode === "custom" ? { mode: "custom", rules } : mode === "off" ? { mode: "off" } : null),
    onSuccess: (value) => client.setQueryData(["cleanup-rules", project], value),
  });
  const patch = (change: Partial<Rules>) => {
    save.reset();
    setRules((current) => ({ ...current, ...change }));
  };
  const days = (field: "worktreeAfterDays" | "worktreeSettledAfterDays", label: string, min: number) => (
    <label className="flex items-center justify-between gap-2">
      {label}
      <Input
        label={label}
        type="number"
        className="w-24"
        min={min}
        max={3650}
        placeholder={t("Off")}
        value={rules[field] ?? ""}
        onChange={(e) => patch({ [field]: e.target.value === "" ? null : Number(e.target.value) })}
      />
    </label>
  );
  const toggle = (field: "worktreeOnMerge" | "worktreeOnDelete" | "worktreeUnchanged", label: string) => (
    <label className="flex gap-2">
      <input type="checkbox" checked={rules[field]} onChange={(event) => patch({ [field]: event.target.checked })} />
      {label}
    </label>
  );
  return (
    <form
      onSubmit={(event) => {
        event.preventDefault();
        save.mutate();
      }}
    >
      <fieldset className="flex flex-col gap-2" disabled={data.locked || save.isPending}>
        <label>
          Cleanup{" "}
          <ChoiceSelect
            label="Cleanup mode"
            value={mode}
            options={[
              { value: "inherit", label: scope === "environment" ? "Use defaults" : "Inherit" },
              { value: "off", label: t("Off") },
              { value: "custom", label: t("Custom") },
            ]}
            onChange={(next) => {
              save.reset();
              setMode(next);
            }}
          />
        </label>
        {mode === "custom" && (
          <>
            {days("worktreeAfterDays", "Inactive days", 1)}
            {days("worktreeSettledAfterDays", "Days after settling", 0)}
            {toggle("worktreeOnMerge", "All linked pull requests merged")}
            {toggle("worktreeOnDelete", "Last linked thread deleted")}
            {toggle("worktreeUnchanged", "No commits since creation")}
            <label>
              Keep when{" "}
              <ChoiceSelect
                label="Keep when"
                value={rules.worktreeKeepWhen}
                options={[
                  { value: "any-local-files", label: "Any local files" },
                  { value: "uncommitted-changes", label: "Uncommitted changes" },
                  { value: "tracked-changes", label: "Tracked changes" },
                ]}
                onChange={(worktreeKeepWhen) => patch({ worktreeKeepWhen })}
              />
            </label>
          </>
        )}
        <p className="text-xs text-secondary">
          Rules select candidates for review. Active or shared checkouts are always kept. Final deletion also checks for
          ignored files and local changes.
        </p>
        {data.locked ? (
          <ManagedBy />
        ) : (
          <Button type="submit" size="sm" variant="secondary">
            Save cleanup rules
          </Button>
        )}
        {save.error && <p role="alert">{String(save.error)}</p>}
        {save.isSuccess && <p role="status">{t("Saved")}</p>}
      </fieldset>
    </form>
  );
}
