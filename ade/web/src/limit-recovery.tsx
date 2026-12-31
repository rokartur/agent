import { Button } from "@rokartur/ui/button";
import { Switch } from "@rokartur/ui/switch";
import { useQuery, useMutation, useQueryClient } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { SettingsGroup, SettingsSection, SettingsRow } from "./settings-layout";
import { useTranslation } from "./internationalization";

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
  const disabled = prefs.data.locked || save.isPending;
  return (
    <SettingsSection
      title={t("Usage limits")}
      description={t("Applies to local sessions on this device. Scheduled retries end when the app quits.")}
    >
      <SettingsGroup>
        <SettingsRow
          id="snooze-limited-threads"
          managed={prefs.data.locked}
          title={t("Snooze until limits reset")}
          description={t("Move limited threads to Snoozed when the agent reports a reset time.")}
          control={
            <Switch
              aria-label={t("Snooze until limits reset")}
              checked={prefs.data.snoozeLimitedThreads}
              disabled={disabled}
              onCheckedChange={(on) => save.mutate({ key: "snoozeLimitedThreads", value: !!on })}
            />
          }
        />
        <SettingsRow
          id="auto-resume-limited-threads"
          managed={prefs.data.locked}
          title={t("Resume after usage limits")}
          description={t(
            "Retry a failed message only if the previous attempt made no changes. Without a reset time, wait 2, 5 and 15 minutes between attempts, then stop.",
          )}
          control={
            <Switch
              aria-label={t("Resume after usage limits")}
              checked={prefs.data.autoResumeLimitedThreads}
              disabled={disabled}
              onCheckedChange={(on) => save.mutate({ key: "autoResumeLimitedThreads", value: !!on })}
            />
          }
        />
      </SettingsGroup>
      {save.error && <p role="alert">{String(save.error)}</p>}
    </SettingsSection>
  );
}

type Status = { due: number; attempt: number; canSnooze: boolean; reason: string | null };
export function LimitRecovery({ id, seq, running }: { id: string; seq: number; running: boolean }) {
  const t = useTranslation();
  const client = useQueryClient();
  const status = useQuery({
    queryKey: ["limit-recovery", id, seq],
    queryFn: () => invoke<Status>("session_limit_recovery", { id, seq, action: "status" }),
    enabled: !running,
    retry: false,
  });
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
  });
  if (running || !status.data) return null;
  const { due, attempt, reason, canSnooze } = status.data;
  return (
    <div className="mt-2 flex flex-col gap-2">
      {due > 0 ? (
        <p role="status">
          {t("Retry")} {attempt} of 3 scheduled for {new Date(due).toLocaleString()}. Keep the app open.
        </p>
      ) : (
        reason && <p>{reason}</p>
      )}
      <div className="flex flex-wrap gap-2">
        {!reason && (
          <Button size="sm" disabled={act.isPending} onClick={() => act.mutate("resume")}>
            {t("Resume")}
          </Button>
        )}
        {due > 0 ? (
          <Button size="sm" variant="secondary" disabled={act.isPending} onClick={() => act.mutate("cancel")}>
            Cancel auto-resume
          </Button>
        ) : (
          !reason && (
            <Button size="sm" variant="secondary" disabled={act.isPending} onClick={() => act.mutate("schedule")}>
              {canSnooze ? "Resume at reset" : "Retry in 2 minutes"}
            </Button>
          )
        )}
        {canSnooze && (
          <Button size="sm" variant="secondary" disabled={act.isPending} onClick={() => act.mutate("snooze")}>
            Snooze until reset
          </Button>
        )}
      </div>
      {act.error && <p role="alert">{String(act.error)}</p>}
    </div>
  );
}
