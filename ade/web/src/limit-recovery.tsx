import { useQuery, useMutation, useQueryClient } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { notify } from "./add-project-toasts";
import { SettingsGroup, SettingsSection } from "./settings-layout";
import { SwitchRow } from "./settings-rows";
import { useTranslation } from "./internationalization";
import { InlineAction } from "./thread-now";

type Preferences = { snoozeLimitedThreads: boolean; autoResumeLimitedThreads: boolean; locked: boolean };
const prefKey = ["limit-recovery-preferences"];
export function LimitRecoverySettings() {
  const t = useTranslation();
  const client = useQueryClient();
  const prefs = useQuery({
    queryKey: prefKey,
    queryFn: () => invoke<Preferences>("limit_recovery_preferences"),
    retry: false,
  });
  const save = useMutation({
    mutationFn: ({ key, value }: { key: keyof Omit<Preferences, "locked">; value: boolean }) =>
      invoke<Preferences>("limit_recovery_preferences", { key, value }),
    onSuccess: (data) => {
      client.setQueryData(prefKey, data);
      void client.invalidateQueries({ queryKey: ["limit-recovery"] });
    },
  });
  if (prefs.error) return <p role="alert">{String(prefs.error)}</p>;
  if (!prefs.data) return null;
  const row = { managed: prefs.data.locked, disabled: prefs.data.locked || save.isPending };
  return (
    <SettingsSection id="usage-limits" title={t("Usage limits")}>
      <SettingsGroup>
        <SwitchRow
          {...row}
          id="auto-resume-limited-threads"
          title={t("Resume after usage limits")}
          description={t(
            "Automatically resume threads when their usage limits reset. You can cancel auto-resume in each thread.",
          )}
          checked={prefs.data.autoResumeLimitedThreads}
          onChange={(value) => save.mutate({ key: "autoResumeLimitedThreads", value })}
        />
        <SwitchRow
          {...row}
          id="snooze-limited-threads"
          title={t("Snooze until limits reset")}
          description={t(
            "Snooze threads until their usage limits reset. Enable auto-resume to continue the agent after the reset.",
          )}
          checked={prefs.data.snoozeLimitedThreads}
          onChange={(value) => save.mutate({ key: "snoozeLimitedThreads", value })}
        />
      </SettingsGroup>
      {save.error && <p role="alert">{String(save.error)}</p>}
    </SettingsSection>
  );
}

type Status = { due: number; canSnooze: boolean; reason: string | null };

/** Whether the thread `id` can go on after the limit of record `seq`, and when it will. */
export const useLimitStatus = (id: string, seq: number | undefined, enabled: boolean) =>
  useQuery({
    queryKey: ["limit-recovery", id, seq],
    queryFn: () => invoke<Status>("session_limit_recovery", { id, seq, action: "status" }),
    enabled: enabled && seq !== undefined,
    retry: false,
  }).data;

/** What can be done about the limit, as words in its banner. */
export function LimitRecovery({ id, seq, status }: { id: string; seq: number; status: Status }) {
  const t = useTranslation();
  const client = useQueryClient();
  const act = useMutation({
    mutationFn: (action: "resume" | "cancel" | "snooze" | "schedule") =>
      invoke("session_limit_recovery", { id, seq, action }),
    onSettled: () => {
      for (const queryKey of [
        ["limit-recovery", id],
        ["session-limits", id],
        ["sidebar-views"],
        ["sidebar"],
        ["sessions"],
      ])
        void client.invalidateQueries({ queryKey });
    },
    onError: (error) => notify({ type: "error", title: t("Could not change auto-resume"), description: String(error) }),
  });
  const { due, reason, canSnooze } = status;
  const actions: [action: "resume" | "cancel" | "snooze" | "schedule", label: string][] = [];
  if (due > 0) actions.push(["cancel", "Cancel auto-resume"]);
  else if (!reason) actions.push(["schedule", canSnooze ? "Resume at reset" : "Retry in 2 minutes"]);
  if (!reason) actions.push(["resume", "Resume now"]);
  if (canSnooze) actions.push(["snooze", "Snooze until reset"]);
  if (!actions.length) return null;
  return (
    <span className="flex flex-wrap items-center gap-x-3 gap-y-1 px-1">
      {actions.map(([action, label]) => (
        <InlineAction key={action} disabled={act.isPending} onClick={() => act.mutate(action)}>
          {act.isPending && act.variables === action ? t("Saving...") : t(label)}
        </InlineAction>
      ))}
    </span>
  );
}
