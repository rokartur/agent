import { Button } from "@rokartur/ui/button";
import { useTranslation } from "./internationalization";
import { invoke } from "@tauri-apps/api/core";
import { createContext, useState } from "react";
import type { ConfigOption } from "./ipc";
import { sentSecrets } from "./unsent-secrets";

type Picks = { id: string; current: string; values: string[] };
export function toggleParallel(current: string, selected: readonly string[], value: string) {
  const values = selected.length ? selected : [current];
  return values.includes(value) ? values.filter((item) => item !== value) : [...values, value];
}

export function useParallelModels(
  id: string,
  config: readonly ConfigOption[],
  enabled: boolean,
  select: (option: ConfigOption, value: string) => void,
  notice: (message: string) => void,
) {
  const t = useTranslation();
  const [picked, setPicked] = useState<Picks | null>(null);
  const [running, setRunning] = useState(false);
  const option = config.find((item) => item.category === "model");
  const values = option && picked?.id === id && picked.current === option.current ? picked.values : [];
  const clear = () => setPicked(null);
  const toggle = (choice: ConfigOption, value: string) => {
    if (!enabled || running) return;
    const next = toggleParallel(choice.current, values, value);
    if (next.length > 1) setPicked({ id, current: choice.current, values: next });
    else {
      clear();
      const last = next[0];
      if (last && last !== choice.current) select(choice, last);
    }
  };
  const submit = async (text: string, attachments: string[]) => {
    if (!enabled || !option || running) throw new Error(t("Choose multiple models in a new local Git thread."));
    if (values.some((value) => !option.choices.some((item) => item.value === value)))
      throw new Error(t("A selected model is no longer available. Review the model list."));
    if (!text.trim() && !attachments.length) throw new Error(t("Write a message before starting worktrees."));
    setRunning(true);
    try {
      const results = await Promise.allSettled(
        values.map((value) => invoke<string>("send_to_model", { id, option, value, text, attachments })),
      );
      const errors = results.flatMap((result, index) =>
        result.status === "rejected" ? [values[index] + ": " + String(result.reason)] : [],
      );
      if (errors.length !== values.length) sentSecrets(text);
      if (errors.length) {
        if (errors.length !== values.length) clear();
        throw new Error(t("Check the new threads before retrying.") + " " + errors.join(" · "));
      }
      clear();
      notice(t("Sent to {count} models in separate worktrees.", { count: values.length }));
    } finally {
      setRunning(false);
    }
  };
  return { values, enabled, running, toggle, clear, submit, option };
}
export type Parallel = ReturnType<typeof useParallelModels>;
export const ParallelContext = createContext<Parallel | null>(null);
export function ParallelSummary({ selection }: { selection: Parallel }) {
  const t = useTranslation();
  const { values, option, running, clear } = selection;
  if (!values.length || !option) return null;
  const labels = values.map((value) => option.choices.find((item) => item.value === value)?.name || value);
  return (
    <div data-parallel-models="" className="flex items-center gap-2 px-3 py-1 text-xs text-secondary">
      <span role="status" className="min-w-0 flex-1 truncate" title={labels.join(", ")}>
        {running ? t("Running") : t("Separate worktrees")} · {labels.join(", ")}
      </span>
      <Button type="button" variant="ghost" size="xs" disabled={running} onClick={clear}>
        {t("Clear selection")}
      </Button>
    </div>
  );
}
