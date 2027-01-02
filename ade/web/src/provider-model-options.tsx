import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { Textarea } from "@rokartur/ui/textarea";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "./internationalization";
import { providerModels, providerModelsKey, saveProviderModels, type ProviderModels } from "./provider-models-ipc";

type Props = { id: string; locked: boolean };
export function ProviderModelOptions({ id, locked }: Props) {
  const t = useTranslation();
  const [open, show] = useState(false);
  const query = useQuery({
    queryKey: providerModelsKey(id),
    queryFn: () => providerModels(id),
    enabled: open,
    retry: false,
  });
  return (
    <details onToggle={(event) => show(event.currentTarget.open)}>
      <summary className="cursor-pointer text-sm font-medium">{t("Model preferences")}</summary>
      {query.isLoading && <p role="status">{t("Reading model preferences…")}</p>}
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
function Form({ id, locked, data }: Props & { data: ProviderModels }) {
  const t = useTranslation();
  const client = useQueryClient();
  const [primary, setPrimary] = useState(data.defaultModel);
  const [backup, setBackup] = useState(data.fallbackModel);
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
          throw new Error(t("Use one model ID = display name per line. Each model can have one name."));
        names[value] = name;
      }
      const models = {
        defaultModel: primary.trim(),
        fallbackModel: backup.trim(),
        customModels: data.customModels,
        names,
      };
      const result = await saveProviderModels(id, models);
      client.setQueryData(providerModelsKey(id), result);
      setPrimary(result.defaultModel);
      setBackup(result.fallbackModel);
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
          label={t("Default model ID")}
          description={t(
            "New threads ask the agent to confirm this model before sending. Leave blank for the agent default.",
          )}
          value={primary}
          onChange={(e) => setPrimary(e.target.value)}
        />
        <Input
          label={t("Fallback model ID")}
          description={t(
            "When a limit is reached, follow the account failover setting to ask first or switch automatically.",
          )}
          value={backup}
          onChange={(e) => setBackup(e.target.value)}
        />
        <Textarea
          label={t("Model display names")}
          rows={3}
          description={t(
            "Use model ID = display name for built-in or custom models. The agent receives the original ID.",
          )}
          value={labels}
          spellCheck={false}
          onChange={(e) => setLabels(e.target.value)}
        />
        {error && (
          <p role="alert" className="text-sm text-danger">
            {error}
          </p>
        )}
        {saved && (
          <p role="status" className="text-sm">
            {t("Model preferences saved.")}
          </p>
        )}
        <Button type="submit" variant="secondary" size="sm" className="self-start">
          {t("Save model preferences")}
        </Button>
      </fieldset>
    </form>
  );
}
