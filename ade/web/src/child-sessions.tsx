import { Button } from "@rokartur/ui/button";
import { useQuery } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { useState, useEffect } from "react";
import { sendPrompt, cancelTurn, type ConfigOption } from "./ipc";
import { onEveryRecord } from "./live";
import { offeredProviders } from "./providers";
import { providersView } from "./providers-ipc";
import { useTranslation } from "./internationalization";

const reviewPrompt =
  'Review the changes in this folder: the branch\'s commits since it left its base branch, the staged and unstaged edits, and the untracked files. Do not edit any file. Reply with the findings only, most severe first, each as `path:line`, severity (bug, security, simplicity, style), what is wrong and the smallest fix. No findings: reply "No findings".';
type Child = [id: string, title: string, working: boolean];

export function ChildSessions({
  id,
  config,
  openSession,
}: {
  id: string;
  config: ConfigOption[];
  openSession: (id: string) => void;
}) {
  const t = useTranslation();
  const [editing, setEditing] = useState(false);
  const [prompt, setPrompt] = useState("");
  const [provider, setProvider] = useState("");
  const [model, setModel] = useState("");
  const [worktree, setWorktree] = useState(false);
  const choices = config.find((option) => option.category === "model")?.choices ?? [];
  const parentMode = config.find((option) => option.category === "mode")?.current;
  const [mode, setMode] = useState("plan");
  const [busy, setBusy] = useState(false);
  const [issue, setIssue] = useState("");
  const { data, refetch, error } = useQuery({
    queryKey: ["child-sessions", id],
    queryFn: () => invoke<Child[] | null>("child_sessions", { id }),
    refetchInterval: (query) => (query.state.data?.some((item) => item[2]) ? 5000 : false),
  });
  const providers = useQuery({ queryKey: ["child-providers"], queryFn: providersView, enabled: editing });
  useEffect(
    () =>
      onEveryRecord((batch) => {
        if (batch.some((r) => r.event.type === "turn_start" || r.event.type === "turn_end")) void refetch();
      }),
    [refetch],
  );
  async function start(review: boolean) {
    if (busy) return;
    setBusy(true);
    setIssue("");
    try {
      const next = await invoke<string>("start_child", {
        id,
        provider: provider || null,
        model: model.trim() || null,
        worktree,
        mode: review ? "plan" : mode,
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
  }
  if (error) return <p role="alert">{String(error)}</p>;
  if (!data) return null;
  return (
    <section className="flex flex-col gap-2" aria-label={t("Child sessions")}>
      {data.map(([child, title, working]) => (
        <div key={child} className="flex items-center gap-2">
          <button
            className="min-w-0 flex-1 truncate text-start hover:underline"
            type="button"
            onClick={() => openSession(child)}
          >
            {title}
          </button>
          {working && (
            <Button size="sm" onClick={() => void cancelTurn(child).catch((err: unknown) => setIssue(String(err)))}>
              {t("Stop")}
            </Button>
          )}
        </div>
      ))}
      <Button
        size="sm"
        disabled={busy || data.length >= 8}
        aria-expanded={editing}
        onClick={() => setEditing(!editing)}
      >
        {editing ? t("Cancel") : t("New subagent")}
      </Button>
      {editing && (
        <div className="flex flex-col gap-2 rounded-lg border border-border-subtle p-2 text-sm">
          <label>
            {t("Provider")}
            <select
              className="block w-full bg-surface"
              value={provider}
              onChange={(event) => {
                setProvider(event.target.value);
                setModel("");
              }}
            >
              <option value="">{t("Same provider")}</option>
              {offeredProviders(providers.data)
                // A subagent runs a process of its own: Agent over ACP, not a second view of its session server.
                .map((p) => ({
                  name: p.name,
                  runs: p.run === "agent_serve" ? providers.data?.providers.find((other) => other.id === "agent") : p,
                }))
                .map(
                  ({ name, runs }) =>
                    runs?.enabled &&
                    runs.path &&
                    runs.run !== "terminal" && (
                      <option key={runs.id} value={runs.id}>
                        {name}
                      </option>
                    ),
                )}
            </select>
          </label>
          <label>
            {t("Subagent model")}
            {!provider && choices.length ? (
              <select className="block w-full bg-surface" value={model} onChange={(e) => setModel(e.target.value)}>
                <option value="">{t("Provider default")}</option>
                {choices.map((choice) => (
                  <option key={choice.value} value={choice.value}>
                    {choice.name}
                  </option>
                ))}
              </select>
            ) : (
              <input
                className="block w-full bg-surface"
                value={model}
                placeholder={t("Provider default")}
                onChange={(e) => setModel(e.target.value)}
              />
            )}
          </label>
          <label className="flex items-center gap-2">
            <input type="checkbox" checked={worktree} onChange={(e) => setWorktree(e.target.checked)} />
            {t("Create a worktree")}
          </label>
          {worktree && <p>{t("The new worktree skips setup scripts and shared files.")}</p>}
          <label>
            {t("Permissions")}
            <select className="block w-full bg-surface" value={mode} onChange={(event) => setMode(event.target.value)}>
              <option value="plan">{t("Plan")}</option>
              <option value="ask" disabled={parentMode === "plan"}>
                {t("Ask")}
              </option>
            </select>
          </label>
          {!parentMode && <p>{t("Confirm permissions in the parent conversation first.")}</p>}
          <textarea
            className="min-h-24 rounded-md border border-border p-2"
            value={prompt}
            onChange={(event) => setPrompt(event.target.value)}
            aria-label={t("Subagent task")}
            placeholder={t("Subagent task")}
          />
          <Button
            size="sm"
            disabled={busy || !parentMode || !prompt.trim() || (parentMode === "plan" && mode === "ask")}
            onClick={() => void start(false)}
          >
            {t("Start subagent")}
          </Button>
          <Button
            size="sm"
            disabled={busy || !parentMode || worktree || !!prompt.trim()}
            onClick={() => void start(true)}
          >
            {t("Review changes in plan mode")}
          </Button>
        </div>
      )}
      {issue && <p role="alert">{issue}</p>}
    </section>
  );
}
