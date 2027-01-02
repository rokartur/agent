// Settings → About → App (T3 Code's About rows with Update track and Check for Updates): the running version with the
// one step an update waits for, the track shared with the Agent CLI and a confirmation before it changes, and the
// update of the CLI that agent serve runs, with its output, exit and a way to stop it. A button waits while its command
// runs, and the states shown are the newest Rust sent, whichever of answer and event came last.
// Adapted from T3 Code, apps/web/src/components/settings/SettingsPanels.tsx at
// 3f4e5a218213c8885d9fe10f2c4478829385e5fc. Copyright (c) 2026 T3 Tools Inc. MIT license in
// public/licenses/t3-code-MIT.txt.
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { useEffect, useState } from "react";
import { CliCommandRow } from "./desktop-cli-row";
import { useCopy } from "./diagnostics-parts";
import { DialogFooter } from "./dialog-footer";
import { OfflineCommand } from "./environment-job";
import { useTranslation, type Translate } from "./internationalization";
import { ManagedByFace, useManagedPolicy } from "./managed-policy";
import { PanelText } from "./panel-text";
import { SettingsMicroButton, SettingsRow } from "./settings-layout";
import { ChoiceRow } from "./settings-rows";
import { openUpdateEverything } from "./update-everything-dialog";
import {
  cancelCliUpdate,
  checkForUpdates,
  downloadUpdate,
  errorText,
  installUpdate,
  setUpdateChannel,
  startCliUpdate,
  useCliUpdate,
  useUpdateState,
  type Channel,
  type UpdateState,
} from "./update-ipc";
import { CHANNELS, channelLabel, cliLine, statusLine, switchNotice } from "./update-model";

/** The rows; `prepareRestart` saves what the window holds before an install restarts the app. */
export function UpdateSettings({ prepareRestart }: { prepareRestart: () => Promise<void> }) {
  const t = useTranslation();
  const [state, apply] = useUpdateState();
  const [cli, applyCli] = useCliUpdate();
  const policy = useManagedPolicy();
  const [pending, setPending] = useState<Channel | null>(null);
  // The CLI's start and stop wait apart from the app's own commands, so Stop always answers.
  const [working, setWorking] = useState({ app: false, cli: false });
  const [error, setError] = useState<{ part: "app" | "cli"; text: string } | null>(null);
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 30_000);
    return () => clearInterval(timer);
  }, []);
  const run = async (part: "app" | "cli", step: () => Promise<void>) => {
    if (working[part]) return;
    setError(null);
    setWorking((current) => ({ ...current, [part]: true }));
    try {
      await step();
    } catch (failure) {
      setError({ part, text: errorText(failure) });
    } finally {
      setWorking((current) => ({ ...current, [part]: false }));
    }
  };
  const problem = (part: "app" | "cli") =>
    error?.part === part ? (
      <span role="alert" className="block text-danger">
        <PanelText text={error.text} session="" />
      </span>
    ) : undefined;
  const step = versionStep(state, t);
  const cliView = cliLine(cli, t);
  const channels = policy?.channels;
  const someBlocked = !!channels && channels.length < CHANNELS.length;
  return (
    <>
      <SettingsRow
        id="app-version"
        title={
          <span className="flex min-w-0 flex-wrap items-center gap-x-2">
            {t("Version")}
            {state && <VersionCode version={state.current_version} />}
          </span>
        }
        description={
          <span aria-live="polite" data-testid="update-status">
            <PanelText text={statusLine(state, now, t)} session="" />
          </span>
        }
        status={problem("app")}
        control={
          <Button
            variant="secondary"
            size="sm"
            disabled={!step.run || working.app}
            loading={state?.status === "checking"}
            onClick={() =>
              void run("app", async () => {
                if (step.run === "install") await prepareRestart();
                if (step.run) apply(await STEPS[step.run]());
              })
            }
          >
            {step.label}
          </Button>
        }
      />
      <ChoiceRow
        id="update-track"
        title={t("Update track")}
        description={t(CHANNELS.find((entry) => entry.value === state?.channel)?.description ?? "")}
        status={someBlocked ? <ManagedByFace policy={policy} /> : undefined}
        value={state?.channel ?? "latest"}
        options={CHANNELS.map(({ value, label }) => ({
          value,
          label: t(label),
          disabled: channels && !channels.includes(value),
        }))}
        disabled={!state || working.app || (channels && !channels.some((channel) => channel !== state.channel))}
        width="w-40"
        onChange={(channel) => channel !== state?.channel && setPending(channel)}
      />
      {/* The row draws itself once the command's state is read, and not where there is nothing to say. */}
      <CliCommandRow />
      <SettingsRow
        id="agent-cli-update"
        title={t("Agent CLI")}
        description={
          <span aria-live="polite" data-testid="cli-update-status">
            <PanelText text={cliView.text} session="" />
          </span>
        }
        status={problem("cli")}
        control={
          <Button
            variant="secondary"
            size="sm"
            disabled={working.cli}
            onClick={() =>
              void run("cli", async () => applyCli(await (cliView.running ? cancelCliUpdate() : startCliUpdate())))
            }
          >
            {cliView.running ? t("Stop") : t("Update CLI")}
          </Button>
        }
      >
        {cli && cli.status !== "idle" && (
          <div className="flex flex-col gap-2">
            {!cliView.running && <OfflineCommand message={cliView.text} />}
            {cli.output.length > 0 && (
              <pre
                aria-label={t("agent update output")}
                className="max-h-40 overflow-y-auto rounded-control bg-surface-muted p-2 text-xs whitespace-pre-wrap"
              >
                {cli.output.join("\n")}
              </pre>
            )}
          </div>
        )}
      </SettingsRow>
      <SettingsRow
        id="update-everything"
        title={t("Update everything")}
        description={t("This app, the Agent CLI, provider CLIs and agent on your other computers.")}
        control={
          <Button variant="secondary" size="sm" onClick={openUpdateEverything}>
            {t("Update everything…")}
          </Button>
        }
      />
      <Dialog open={pending !== null} onOpenChange={(open) => !open && setPending(null)}>
        <DialogPopup>
          <DialogHeader
            title={pending ? t("Switch to {track}?", { track: t(channelLabel(pending)) }) : ""}
            description={state && pending ? switchNotice(state, pending, t) : ""}
          />
          <DialogBody>
            <DialogFooter>
              <Button variant="secondary" onClick={() => setPending(null)}>
                {t("Cancel")}
              </Button>
              <Button
                disabled={working.app}
                onClick={() => {
                  setPending(null);
                  if (pending) void run("app", async () => apply(await setUpdateChannel(pending)));
                }}
              >
                {t("Switch")}
              </Button>
            </DialogFooter>
          </DialogBody>
        </DialogPopup>
      </Dialog>
    </>
  );
}

function VersionCode({ version }: { version: string }) {
  const t = useTranslation();
  const { copied, failed, copy } = useCopy();
  return (
    <span className="inline-flex items-center gap-1">
      <code className="font-mono text-[0.6875rem] text-muted select-text">{version}</code>
      <SettingsMicroButton
        icon={copied ? "check" : "copy"}
        label={copied ? t("Copied") : failed ? t("Could not copy version") : t("Copy version")}
        onClick={() => copy(version)}
      />
    </span>
  );
}

const STEPS = { check: checkForUpdates, download: downloadUpdate, install: installUpdate };

/** The button beside the version: the one step the update waits for, or what the app is doing, with nothing to run. */
function versionStep(state: UpdateState | null, t: Translate): { label: string; run?: keyof typeof STEPS } {
  switch (state?.status) {
    case undefined:
    case "disabled":
    case "verifying":
    case "installing":
      return { label: t("Check for Updates") };
    case "checking":
      return { label: t("Checking…") };
    case "downloading":
      return { label: t("Downloading…") };
    case "available":
      return { label: t("Download"), run: "download" };
    case "downloaded":
      return { label: t("Install"), run: "install" };
    default:
      return { label: t("Check for Updates"), run: "check" };
  }
}
