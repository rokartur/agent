import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { Textarea } from "@rokartur/ui/textarea";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { useState } from "react";

type Preferences = {
  defaultModel: string;
  fallbackModel: string;
  customModels: string[];
  names: Record<string, string>;
};
type Props = { id: string; locked: boolean };
const key = (id: string) => ["provider-models", id];
export function ProviderModelOptions({ id, locked }: Props) {
  const [open, show] = useState(false);
  const query = useQuery({
    queryKey: key(id),
    queryFn: () => invoke<Preferences>("provider_agent_defaults", { id, models: true }),
    enabled: open,
    retry: false,
  });
  return (
    <details onToggle={(event) => show(event.currentTarget.open)}>
      <summary className="cursor-pointer text-sm font-medium">Model preferences</summary>
      {query.isLoading && <p role="status">Reading model preferences…</p>}
      {query.error && <p role="alert">{String(query.error)}</p>}
      {query.data && <Form id={id} locked={locked} data={query.data} />}
    </details>
  );
}
function aliases(names: Record<string, string>) {
  return Object.entries(names)
    .map(([id, name]) => id + " = " + name)
    .join("\n");
}
function Form({ id, locked, data }: Props & { data: Preferences }) {
  const client = useQueryClient();
  const [primary, setPrimary] = useState(data.defaultModel);
  const [backup, setBackup] = useState(data.fallbackModel);
  const [custom, setCustom] = useState(data.customModels.join("\n"));
  const [labels, setLabels] = useState(aliases(data.names));
  const [pending, working] = useState(false);
  const [error, warn] = useState("");
  const [saved, report] = useState(false);
  function reset() {
    warn("");
    report(false);
  }
  async function save() {
    if (locked || pending) return;
    working(true);
    reset();
    try {
      const names: Record<string, string> = Object.create(null);
      for (const row of labels
        .split("\n")
        .map((line) => line.trim())
        .filter(Boolean)) {
        const split = row.indexOf("=");
        const value = row.slice(0, split).trim(),
          name = row.slice(split + 1).trim();
        if (split < 1 || !value || !name || Object.hasOwn(names, value))
          throw new Error("Use one model ID = display name per line. Each model can have one name.");
        names[value] = name;
      }
      const models = {
        defaultModel: primary.trim(),
        fallbackModel: backup.trim(),
        customModels: custom
          .split("\n")
          .map((line) => line.trim())
          .filter(Boolean),
        names,
      };
      const result = await invoke<Preferences>("provider_save_agent_defaults", { id, value: { models } });
      client.setQueryData(key(id), result);
      setPrimary(result.defaultModel);
      setBackup(result.fallbackModel);
      setCustom(result.customModels.join("\n"));
      setLabels(aliases(result.names));
      report(true);
    } catch (cause) {
      warn(String(cause));
    } finally {
      working(false);
    }
  }
  return (
    <form
      onSubmit={(event) => {
        event.preventDefault();
        void save();
      }}
      onChange={reset}
    >
      <fieldset className="flex flex-col gap-3 py-3" disabled={locked || pending}>
        <Input
          label="Default model ID"
          description="New sessions ask the agent to confirm this model before sending. Leave blank for the agent default."
          value={primary}
          onChange={(e) => setPrimary(e.target.value)}
        />
        <Input
          label="Fallback model ID"
          description="When a limit is reached, follow the account failover setting to ask first or switch automatically."
          value={backup}
          onChange={(e) => setBackup(e.target.value)}
        />
        <Textarea
          label="Custom model IDs"
          rows={3}
          description="One supported model ID per line. The agent must accept the requested model."
          value={custom}
          spellCheck={false}
          onChange={(e) => setCustom(e.target.value)}
        />
        <Textarea
          label="Model display names"
          rows={3}
          description="Use model ID = display name for built-in or custom models. The agent receives the original ID."
          value={labels}
          spellCheck={false}
          onChange={(e) => setLabels(e.target.value)}
        />
        {error && (
          <p role="alert" className="text-sm text-destructive">
            {error}
          </p>
        )}
        {saved && (
          <p role="status" className="text-sm">
            Model preferences saved.
          </p>
        )}
        <Button type="submit" variant="secondary" size="sm" className="self-start">
          Save model preferences
        </Button>
      </fieldset>
    </form>
  );
}
