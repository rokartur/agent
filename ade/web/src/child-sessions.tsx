import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { Textarea } from "@rokartur/ui/textarea";
import { useQuery } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { useState, useEffect } from "react";
import { attentionOf, movesChildren, type Child } from "./child-model";
import { ChoiceSelect } from "./choice-select";
import { sendPrompt, cancelTurn, type ConfigOption } from "./ipc";
import { onEveryRecord } from "./live";
import { offeredProviders } from "./providers";
import { providersView } from "./providers-ipc";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { SubagentRow } from "./subagent-row";

const reviewPrompt =
  'Review the changes in this folder: the branch\'s commits since it left its base branch, the staged and unstaged edits, and the untracked files. Do not edit any file. Reply with the findings only, most severe first, each as `path:line`, severity (bug, security, simplicity, style), what is wrong and the smallest fix. No findings: reply "No findings".';

type ChildSessions = ReturnType<typeof useChildSessions>;

/** The subagents of session `id` that are sessions of their own. `data` is null in a session that cannot have any. */
export function useChildSessions(id: string) {
  const [editing, setEditing] = useState(false);
  const [busy, setBusy] = useState(false);
  const [issue, setIssue] = useState("");
  const [prompt, setPrompt] = useState("");
  const { data, refetch, error } = useQuery({
    queryKey: ["child-sessions", id],
    queryFn: () => invoke<Child[] | null>("child_sessions", { id }),
    refetchInterval: (query) => (query.state.data?.some((item) => item[2]) ? 5000 : false),
  });
  useEffect(
    () =>
      onEveryRecord((batch) => {
        if (movesChildren(batch)) void refetch();
      }),
    [refetch],
  );
  const start = async (
    options: { provider: string; model: string; worktree: boolean; mode: string },
    review: boolean,
  ) => {
    if (busy) return;
    setBusy(true);
    setIssue("");
    try {
      const next = await invoke<string>("start_child", {
        id,
        provider: options.provider || null,
        model: options.model.trim() || null,
        worktree: options.worktree,
        mode: review ? "plan" : options.mode,
        review,
      });
      setEditing(false);
      const request = review ? reviewPrompt : prompt.trim();
      setPrompt("");
      void sendPrompt(next, request)
        .catch((err: unknown) => {
          if (!review) setPrompt((draft) => draft || request);
          setIssue(String(err));
        })
        .finally(() => void refetch());
      void refetch();
    } catch (err) {
      setIssue(String(err));
    } finally {
      setBusy(false);
    }
  };
  const stop = (child: string) => void cancelTurn(child).catch((err: unknown) => setIssue(String(err)));
  return {
    data,
    issue: issue || (error ? String(error) : ""),
    editing,
    setEditing,
    busy,
    prompt,
    setPrompt,
    start,
    stop,
  };
}

/** The button that opens and closes the form. */
export function StartChild({ sessions, variant }: { sessions: ChildSessions; variant: "secondary" | "ghost" }) {
  const t = useTranslation();
  const { data, busy, editing, setEditing } = sessions;
  return (
    <Button
      size="xs"
      variant={variant}
      className="text-xs/4 font-medium"
      disabled={busy || (data?.length ?? 0) >= 8}
      aria-expanded={editing}
      onClick={() => setEditing(!editing)}
    >
      <Icon name={editing ? "close" : "plus"} className="size-3.5" />
      {editing ? t("Cancel") : t("New subagent")}
    </Button>
  );
}

export function ChildRow({
  child,
  now,
  sessions,
  open,
  openMain,
  shown,
}: {
  child: Child;
  now: number;
  sessions: ChildSessions;
  open: () => void;
  openMain: () => void;
  shown: boolean;
}) {
  const [id, title, working] = child;
  return (
    <SubagentRow
      facts={{ title, status: working ? "running" : "completed", attention: attentionOf(child) }}
      now={now}
      onClick={open}
      openMain={openMain}
      shown={shown}
      stop={working ? { disabled: false, onClick: () => sessions.stop(id) } : undefined}
    />
  );
}

export function ChildForm({ sessions, config }: { sessions: ChildSessions; config: ConfigOption[] }) {
  const t = useTranslation();
  const [provider, setProvider] = useState("");
  const [model, setModel] = useState("");
  const [worktree, setWorktree] = useState(false);
  const [mode, setMode] = useState("plan");
  const choices = config.find((option) => option.category === "model")?.choices ?? [];
  const parentMode = config.find((option) => option.category === "mode")?.current;
  const providers = useQuery({ queryKey: ["child-providers"], queryFn: providersView });
  const { busy, prompt, setPrompt } = sessions;
  const start = (review: boolean) => void sessions.start({ provider, model, worktree, mode }, review);
  const offered = offeredProviders(providers.data).flatMap((entry) => {
    // A subagent runs a process of its own: Agent over ACP, not a second view of its session server.
    const runs = entry.run === "agent_serve" ? providers.data?.providers.find((other) => other.id === "agent") : entry;
    return runs?.enabled && runs.path && runs.run !== "terminal" ? [{ value: runs.id, label: entry.name }] : [];
  });
  return (
    <section
      aria-label={t("Child threads")}
      className="m-0.5 mb-1.5 flex flex-col gap-2 rounded-control border border-border-subtle p-2"
    >
      <Pick
        label={t("Provider")}
        value={provider}
        options={[{ value: "", label: t("Same provider") }, ...offered]}
        onChange={(value) => {
          setProvider(value);
          setModel("");
        }}
      />
      {!provider && choices.length ? (
        <Pick
          label={t("Subagent model")}
          value={model}
          options={[
            { value: "", label: t("Provider default") },
            ...choices.map((choice) => ({ value: choice.value, label: choice.name })),
          ]}
          onChange={setModel}
        />
      ) : (
        <Input
          label={t("Subagent model")}
          value={model}
          placeholder={t("Provider default")}
          onChange={(event) => setModel(event.target.value)}
        />
      )}
      <label className="flex items-center gap-2">
        <input type="checkbox" checked={worktree} onChange={(e) => setWorktree(e.target.checked)} />
        {t("Create a worktree")}
      </label>
      {worktree && <p>{t("The new worktree skips setup scripts and shared files.")}</p>}
      <Pick
        label={t("Permissions")}
        value={mode}
        options={[
          { value: "plan", label: t("Plan") },
          { value: "ask", label: t("Ask"), disabled: parentMode === "plan" },
        ]}
        onChange={setMode}
      />
      {!parentMode && <p>{t("Confirm permissions in the parent conversation first.")}</p>}
      <Textarea
        label={t("Subagent task")}
        hideLabel
        className="min-h-24"
        value={prompt}
        onChange={(event) => setPrompt(event.target.value)}
        placeholder={t("Subagent task")}
      />
      <Button
        size="sm"
        disabled={busy || !parentMode || !prompt.trim() || (parentMode === "plan" && mode === "ask")}
        onClick={() => start(false)}
      >
        {t("Start subagent")}
      </Button>
      <Button
        size="sm"
        variant="secondary"
        disabled={busy || !parentMode || worktree || !!prompt.trim()}
        onClick={() => start(true)}
      >
        {t("Review changes in plan mode")}
      </Button>
    </section>
  );
}

function Pick({
  label,
  value,
  options,
  onChange,
}: {
  label: string;
  value: string;
  options: { value: string; label: string; disabled?: boolean }[];
  onChange: (value: string) => void;
}) {
  return (
    <div className="grid gap-1.5">
      <span aria-hidden className="text-sm font-medium">
        {label}
      </span>
      <ChoiceSelect label={label} value={value} options={options} onChange={onChange} className="w-full" />
    </div>
  );
}
