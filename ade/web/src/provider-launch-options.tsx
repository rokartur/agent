import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { SelectControl, SelectPopup, SelectRoot, SelectTrigger } from "@rokartur/ui/select";
import { Textarea } from "@rokartur/ui/textarea";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { useState } from "react";
import { useTranslation } from "./internationalization";
import { projects } from "./ipc";
import { VIEWS_KEY } from "./sidebar-prefs";

type Defaults = { command: string[]; args: string[]; mode: string; accent: string };
type LocalDefaults = { local: true; label: string; args: string[]; accent: string; projects: Record<string, boolean> };
type Props = { project?: string; id: string; locked: boolean };
const key = (id: string) => ["provider-launch-options", id];
export function ProviderLaunchOptions(props: Props) {
  const { id } = props;
  const query = useQuery({
    queryKey: key(id),
    queryFn: () => invoke<Defaults | LocalDefaults | null>("provider_agent_defaults", { id }),
    retry: false,
  });
  if (query.error) return <p role="alert">{String(query.error)}</p>;
  if (!query.data) return null;
  if ("local" in query.data) return <LocalForm {...props} defaults={query.data} />;
  return <Form {...props} defaults={query.data} />;
}

function Form({ id, locked, defaults }: Props & { defaults: Defaults }) {
  const t = useTranslation();
  const client = useQueryClient();
  const [command, setCommand] = useState(defaults.command.join("\n"));
  const [args, setArgs] = useState(defaults.args.join("\n"));
  const [mode, setMode] = useState(defaults.mode);
  const [accent, setAccent] = useState(defaults.accent);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState("");
  const [saved, setSaved] = useState(false);
  function resetStatus() {
    setSaved(false);
    setError("");
  }
  async function save() {
    if (locked || pending) return;
    setPending(true);
    resetStatus();
    try {
      const value = {
        command: command.split("\n").filter(Boolean),
        args: args.split("\n").filter(Boolean),
        mode,
        accent,
      };
      const result = await invoke<Defaults>("provider_save_agent_defaults", { id, value });
      client.setQueryData(key(id), result);
      for (const queryKey of [["providers"], ["provider-status", id], VIEWS_KEY])
        void client.invalidateQueries({ queryKey });
      setSaved(true);
    } catch (cause) {
      setError(String(cause));
    } finally {
      setPending(false);
    }
  }
  return (
    <details>
      <summary className="cursor-pointer text-sm font-medium">{t("Launch settings")}</summary>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          void save();
        }}
        onChange={resetStatus}
      >
        <fieldset className="flex flex-col gap-3 py-3" disabled={pending || locked}>
          <Textarea
            label={t("Command")}
            description={t(
              "Program to run, as a name or a full path, then one argument per line. Leave empty to use the built-in command.",
            )}
            rows={2}
            value={command}
            spellCheck={false}
            onChange={(event) => setCommand(event.target.value)}
          />
          <Textarea
            label={t("Launch arguments")}
            description={t("One argument per line, before account arguments. Keep credentials in the environment.")}
            rows={2}
            value={args}
            spellCheck={false}
            onChange={(event) => setArgs(event.target.value)}
          />
          <SelectRoot
            label={t("Starting mode")}
            options={[
              { value: "inherit", label: t("Agent default") },
              { value: "ask", label: t("Ask") },
              { value: "default", label: t("Default") },
              { value: "plan", label: t("Plan") },
              { value: "code", label: t("Code") },
              { value: "acceptEdits", label: t("Accept edits") },
              { value: "accept-edits", label: `${t("Accept edits")} (accept-edits)` },
              { value: "auto", label: t("Auto") },
            ]}
            value={mode || "inherit"}
            onValueChange={(value) => {
              resetStatus();
              setMode(value === "inherit" ? "" : value);
            }}
          >
            <SelectControl>
              <SelectTrigger aria-label={t("Starting mode")} className="w-auto gap-1 px-2" />
              <SelectPopup />
            </SelectControl>
          </SelectRoot>
          <p className="text-xs text-muted">
            {t("New local threads must support the chosen mode before sending the first message.")}
          </p>
          <Input
            label={t("Accent color")}
            placeholder="#9463bd"
            value={accent}
            onChange={(event) => setAccent(event.target.value)}
          />
          {error && (
            <p role="alert" className="text-sm text-danger">
              {error}
            </p>
          )}
          {saved && <p role="status">{t("Launch settings saved.")}</p>}
          <Button type="submit" size="sm" className="self-start">
            {t("Save launch settings")}
          </Button>
        </fieldset>
      </form>
    </details>
  );
}

function LocalForm({ id, locked, project, defaults }: Props & { defaults: LocalDefaults }) {
  const t = useTranslation();
  const client = useQueryClient();
  const options = useQuery({ queryKey: ["projects"], queryFn: projects });
  const [picked, select] = useState(project);
  const cwd = options.data?.find((row) => row.path === picked)?.path ?? options.data?.[0]?.path;
  const [overrides, setOverrides] = useState<Record<string, string>>({});
  const current = cwd ? (overrides[cwd] ?? String(defaults.projects[cwd] ?? "inherit")) : "inherit";
  const [label, setLabel] = useState(defaults.label);
  const [accent, setAccent] = useState(defaults.accent);
  const [args, setArgs] = useState(defaults.args.join("\n"));
  const [error, warn] = useState("");
  const [pending, working] = useState(false);
  const [saved, report] = useState(false);
  function changed() {
    warn("");
    report(false);
  }
  async function save() {
    if (pending || locked) return;
    changed();
    working(true);
    try {
      const value = {
        label,
        accent,
        args: args.split("\n").filter(Boolean),
        project: cwd ?? null,
        enabled: current === "inherit" ? null : current === "true",
      };
      const result = await invoke<LocalDefaults>("provider_save_agent_defaults", { id, value });
      client.setQueryData(key(id), result);
      setLabel(result.label);
      setOverrides({});
      for (const queryKey of [["providers"], ["provider-status", id], VIEWS_KEY])
        void client.invalidateQueries({ queryKey });
      report(true);
    } catch (cause) {
      warn(String(cause));
    } finally {
      working(false);
    }
  }
  return (
    <details>
      <summary className="cursor-pointer text-sm font-medium">{t("Local agent settings")}</summary>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          void save();
        }}
        onChange={changed}
      >
        <fieldset className="flex flex-col gap-3 py-3" disabled={pending || locked}>
          <Input
            label={t("Display name")}
            description={t("Shown in the model picker and in threads.")}
            placeholder={id.slice("custom:".length)}
            maxLength={64}
            value={label}
            onChange={(e) => setLabel(e.target.value)}
          />
          <Input
            label={t("Accent color")}
            placeholder="#9463bd"
            value={accent}
            onChange={(e) => setAccent(e.target.value)}
          />
          <Textarea
            label={t("Launch arguments")}
            description={t("One literal argument per line. Changes apply when the next process starts.")}
            value={args}
            rows={2}
            spellCheck={false}
            onChange={(e) => setArgs(e.target.value)}
          />
          {options.error && <p role="alert">{String(options.error)}</p>}
          {cwd && (
            <>
              <SelectRoot
                label={t("Override project")}
                value={cwd}
                options={options.data?.map((row) => ({ value: row.path, label: row.name + " · " + row.path })) ?? []}
                onValueChange={(value) => {
                  changed();
                  select(value);
                }}
              >
                <SelectControl>
                  <SelectTrigger
                    disabled={Object.keys(overrides).length > 0}
                    aria-label={t("Override project")}
                    className="max-w-full truncate"
                  />
                  <SelectPopup />
                </SelectControl>
              </SelectRoot>
              <SelectRoot
                label={t("Project availability")}
                value={current}
                options={[
                  { value: "inherit", label: t("Use global setting") },
                  { value: "true", label: t("Enabled here") },
                  { value: "false", label: t("Disabled here") },
                ]}
                onValueChange={(value) => {
                  changed();
                  setOverrides({ [cwd]: value });
                }}
              >
                <SelectControl>
                  <SelectTrigger aria-label={t("Project availability")} className="w-auto gap-1 px-2" />
                  <SelectPopup />
                </SelectControl>
              </SelectRoot>
            </>
          )}
          {error && (
            <p role="alert" className="text-sm text-danger">
              {error}
            </p>
          )}
          {saved && (
            <p role="status" className="text-sm">
              {t("Local settings saved.")}
            </p>
          )}
          <Button type="submit" size="sm" variant="secondary" className="self-start">
            {t("Save local settings")}
          </Button>
        </fieldset>
      </form>
    </details>
  );
}
