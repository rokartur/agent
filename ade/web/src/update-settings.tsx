// Settings → About (T3 Code's About section with Update track and Check for Updates): the running version, the
// channel shared with the Agent CLI and a confirmation before it changes, the check, and the update of the CLI that
// agent serve runs, with its output, exit and a way to stop it. A button waits while its command runs, and the states
// shown are the newest Rust sent, whichever of answer and event came last.
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { SelectControl, SelectPopup, SelectRoot, SelectTrigger } from "@rokartur/ui/select";
import { useEffect, useState } from "react";
import type { ManagedPolicy } from "./ipc";
import { ManagedByFace, useManagedPolicy } from "./managed-policy";
import { PanelText } from "./panel-text";
import {
  cancelCliUpdate,
  checkForUpdates,
  errorText,
  setUpdateChannel,
  startCliUpdate,
  useCliUpdate,
  useUpdateState,
  type Channel,
  type CliUpdate,
  type UpdateState,
} from "./update-ipc";
import { OfflineCommand } from "./environment-job";
import { useTranslation } from "./internationalization";
import { openUpdateEverything } from "./update-everything-dialog";
import { CHANNELS, channelLabel, cliLine, statusLine, switchNotice } from "./update-model";

/** Which of the section's commands run, the app's check or channel switch and the CLI's start or stop: their buttons
 * wait, and the other part's stay free, so Stop always answers. */
export type Working = { app: boolean; cli: boolean };

const IDLE: Working = { app: false, cli: false };

export function UpdateSettings() {
  const [state, apply] = useUpdateState();
  const policy = useManagedPolicy();
  const [cli, applyCli] = useCliUpdate();
  const [pending, setPending] = useState<Channel | null>(null);
  const [working, setWorking] = useState<Working>(IDLE);
  const [error, setError] = useState<string | null>(null);
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 30_000);
    return () => clearInterval(timer);
  }, []);
  const run = async (part: keyof Working, step: () => Promise<void>) => {
    if (working[part]) return;
    setError(null);
    setWorking((current) => ({ ...current, [part]: true }));
    try {
      await step();
    } catch (failure) {
      setError(errorText(failure));
    } finally {
      setWorking((current) => ({ ...current, [part]: false }));
    }
  };
  return (
    <UpdateSettingsFace
      state={state}
      policy={policy}
      cli={cli}
      now={now}
      pending={pending}
      working={working}
      error={error}
      onCheck={() => void run("app", async () => apply(await checkForUpdates()))}
      onPickChannel={(channel) => !working.app && state && channel !== state.channel && setPending(channel)}
      onConfirmChannel={() =>
        void run("app", async () => {
          const channel = pending;
          setPending(null);
          if (channel) apply(await setUpdateChannel(channel));
        })
      }
      onCancelChannel={() => setPending(null)}
      onCli={() =>
        void run("cli", async () =>
          applyCli(cli?.status === "running" ? await cancelCliUpdate() : await startCliUpdate()),
        )
      }
    />
  );
}

export function UpdateSettingsFace({
  state,
  policy = null,
  cli,
  now,
  pending,
  working = IDLE,
  error,
  onCheck,
  onPickChannel,
  onConfirmChannel,
  onCancelChannel,
  onCli,
}: {
  state: UpdateState | null;
  policy?: ManagedPolicy | null;
  cli: CliUpdate | null;
  now: number;
  pending: Channel | null;
  working?: Working;
  error: string | null;
  onCheck: () => void;
  onPickChannel: (channel: Channel) => void;
  onConfirmChannel: () => void;
  onCancelChannel: () => void;
  onCli: () => void;
}) {
  const disabled = !state || state.status === "disabled";
  const busy =
    state?.status === "checking" ||
    state?.status === "downloading" ||
    state?.status === "verifying" ||
    state?.status === "installing";
  const cliView = cliLine(cli);
  const channels = policy?.channels;
  const t = useTranslation();
  return (
    <section aria-label={t("About")} className="flex flex-col gap-4">
      <div className="flex flex-col gap-0.5">
        <h2 className="text-sm font-medium">{t("Version")}</h2>
        <p className="text-sm text-secondary">
          {t("Agent")} {state?.current_version ?? ""}
        </p>
      </div>
      <div className="flex items-start justify-between gap-4">
        <div className="flex flex-col gap-0.5">
          <h2 id="update-channel-label" className="text-sm font-medium">
            {t("Update channel")}
          </h2>
          <p className="text-sm text-secondary">
            {CHANNELS.find((entry) => entry.value === state?.channel)?.description ?? ""}
          </p>
          {policy && policy.channels.length < CHANNELS.length && (
            <p className="text-sm">
              <ManagedByFace policy={policy} />
            </p>
          )}
        </div>
        <SelectRoot
          label={t("Update channel")}
          options={CHANNELS.map(({ value, label }) => ({
            value,
            label,
            disabled: channels && !channels.includes(value),
          }))}
          value={state?.channel ?? "latest"}
          onValueChange={(value) => onPickChannel(value as Channel)}
        >
          <SelectControl disabled={channels && !channels.some((channel) => channel !== state?.channel)}>
            <SelectTrigger aria-labelledby="update-channel-label" />
            <SelectPopup />
          </SelectControl>
        </SelectRoot>
      </div>
      <div className="flex items-start justify-between gap-4">
        <div className="flex flex-col gap-0.5">
          <h2 className="text-sm font-medium">{t("Updates")}</h2>
          <p aria-live="polite" data-testid="update-status" className="text-sm text-secondary">
            <PanelText text={statusLine(state, now)} session="" />
          </p>
        </div>
        <Button
          variant="secondary"
          size="sm"
          onClick={onCheck}
          disabled={disabled || busy || working.app}
          loading={state?.status === "checking"}
        >
          Check for updates
        </Button>
      </div>
      <div className="flex flex-col gap-2">
        <div className="flex items-start justify-between gap-4">
          <div className="flex flex-col gap-0.5">
            <h2 className="text-sm font-medium">Agent CLI</h2>
            <p aria-live="polite" data-testid="cli-update-status" className="text-sm text-secondary">
              <PanelText text={cliView.text} session="" />
            </p>
          </div>
          <Button variant={cliView.running ? "ghost" : "secondary"} size="sm" disabled={working.cli} onClick={onCli}>
            {cliView.running ? t("Stop") : "Update CLI"}
          </Button>
        </div>
        {!cliView.running && <OfflineCommand message={cliView.text} />}
        {cli && cli.output.length > 0 && (
          <pre
            aria-label="agent update output"
            className="max-h-40 overflow-y-auto rounded-control bg-surface-muted p-2 text-xs whitespace-pre-wrap"
          >
            {cli.output.join("\n")}
          </pre>
        )}
      </div>
      <div className="flex items-start justify-between gap-4">
        <div className="flex flex-col gap-0.5">
          <h2 className="text-sm font-medium">{t("Update everything")}</h2>
          <p className="text-sm text-secondary">
            {t("This app, the Agent CLI, provider CLIs and agent on your other computers.")}
          </p>
        </div>
        <Button variant="secondary" size="sm" onClick={openUpdateEverything}>
          {t("Update everything…")}
        </Button>
      </div>
      {error && (
        <p role="alert" className="text-sm text-danger">
          <PanelText text={error} session="" />
        </p>
      )}
      <Dialog open={pending !== null} onOpenChange={(open) => !open && onCancelChannel()}>
        <DialogPopup>
          <DialogHeader
            title={pending ? `Switch to ${channelLabel(pending)}?` : ""}
            description={state && pending ? switchNotice(state, pending) : ""}
          />
          <DialogBody>
            <div className="flex justify-end gap-2">
              <Button variant="ghost" onClick={onCancelChannel}>
                {t("Cancel")}
              </Button>
              <Button disabled={working.app} onClick={onConfirmChannel}>
                Switch
              </Button>
            </div>
          </DialogBody>
        </DialogPopup>
      </Dialog>
    </section>
  );
}
