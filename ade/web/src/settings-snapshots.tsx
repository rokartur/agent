import { Button } from "@rokartur/ui/button";
import { useMutation } from "@tanstack/react-query";
import { checkMacAccess, mediaOpenPrivacy } from "./media-ipc";
import { watchSnapshot } from "./snapshot-hotkey";
import { useEffect, useState } from "react";
import { SelectControl, SelectLabel, SelectPopup, SelectRoot, SelectTrigger } from "@rokartur/ui/select";
import { Switch } from "@rokartur/ui/switch";
import { msg, useTranslation } from "./internationalization";
import { SettingsSection, SettingsRow, SettingsGroup } from "./settings-layout";
import type { SettingsSectionDefinition } from "./settings-sections";
import {
  defaultSnapshotShortcut,
  snapshotModifier,
  snapshotPreferences,
  updateSnapshotPreferences,
  type SnapPreferences,
} from "./snapshot-feedback";

function MacAccess() {
  const t = useTranslation();
  const check = useMutation({ mutationFn: checkMacAccess, retry: false });
  const open = useMutation({ mutationFn: mediaOpenPrivacy, retry: false });
  const panes = [
    ["screen_recording", t("Screen Recording")],
    ["accessibility", t("Accessibility")],
    ["microphone", t("Microphone")],
    ["full_disk_access", t("Full Disk Access")],
  ] as const;
  return (
    <SettingsGroup>
      <SettingsRow
        id="snap-shot-mac-access"
        title={t("macOS permissions")}
        description={t(
          "Check access without requesting permissions. Full Disk Access is an estimate and is optional for snapshots.",
        )}
        control={
          <Button size="sm" variant="secondary" disabled={check.isPending} onClick={() => check.mutate()}>
            {t("Check access")}
          </Button>
        }
      />
      {check.data &&
        panes.map(([pane, label]) => {
          const state = check.data[pane];
          return (
            <SettingsRow
              key={pane}
              id={"snap-shot-" + pane + "-permission"}
              title={label}
              description={
                state === "granted"
                  ? t("Access granted")
                  : state === "denied"
                    ? t("Access denied. Enable Agent in Privacy & Security, then check again.")
                    : t("Status unknown. Check Privacy & Security in System Settings.")
              }
              control={
                <Button
                  size="sm"
                  variant="ghost"
                  aria-label={label}
                  disabled={open.isPending}
                  onClick={() => open.mutate(pane)}
                >
                  {t("Open System Settings")}
                </Button>
              }
            />
          );
        })}
      {(check.error || open.error) && (
        <p role="alert">{t("Open System Settings manually and select Privacy & Security.")}</p>
      )}
    </SettingsGroup>
  );
}
function pairLabel(pair: string[]) {
  return pair
    .map((code) =>
      code
        .replace("Meta", "⌘")
        .replace("Alt", "⌥")
        .replace("Control", "⌃")
        .replace("Shift", "⇧")
        .replace("Left", " ←")
        .replace("Right", " →"),
    )
    .join(" + ");
}
function SnapshotSettings() {
  const t = useTranslation();
  const [prefs, setPrefs] = useState(snapshotPreferences);
  const change = (patch: Partial<SnapPreferences>) => setPrefs(updateSnapshotPreferences(patch));
  const [recording, setRecording] = useState(false);
  const [first, setFirst] = useState("");
  const [armed, setArmed] = useState(false);
  const [failure, setFailure] = useState("");
  const configure = useMutation({
    mutationFn: async (patch: Partial<SnapPreferences>) => {
      setFailure("");
      const next = updateSnapshotPreferences(patch);
      setPrefs(next);
      await watchSnapshot(next.snapShotEnabled ? next.snapShotShortcut : []);
    },
    retry: false,
    onError: (error) => {
      change({ snapShotEnabled: false });
      setFailure(String(error));
    },
  });
  // Own the pause and resume in the same effect. Even a navigation while
  // registration is in flight must re-arm the saved pair, in that order.
  useEffect(() => {
    if (!recording) return;
    let active = true;
    let ready = false;
    setFirst("");
    setFailure("");
    void watchSnapshot([])
      .then(() => {
        if (active) {
          ready = true;
          setArmed(true);
        }
      })
      .catch((error) => {
        if (!active) return;
        setFailure(String(error));
        setRecording(false);
      });
    let held = "";
    const close = () => setRecording(false);
    const down = (event: KeyboardEvent) => {
      event.preventDefault();
      event.stopImmediatePropagation();
      if (event.key === "Escape") return close();
      if (!ready || event.repeat || !snapshotModifier(event.code)) return;
      if (held && held !== event.code) {
        change({ snapShotShortcut: [held, event.code] });
        close();
      } else {
        held = event.code;
        setFirst(held);
      }
    };
    const up = (event: KeyboardEvent) => {
      if (held === event.code) {
        held = "";
        setFirst("");
      }
    };
    window.addEventListener("keydown", down, true);
    window.addEventListener("keyup", up, true);
    window.addEventListener("blur", close);
    return () => {
      active = false;
      setArmed(false);
      window.removeEventListener("keydown", down, true);
      window.removeEventListener("keyup", up, true);
      window.removeEventListener("blur", close);
      const current = snapshotPreferences();
      if (current.snapShotEnabled)
        void watchSnapshot(current.snapShotShortcut).catch((error) => {
          change({ snapShotEnabled: false });
          setFailure(String(error));
        });
    };
  }, [recording]);
  const busy = configure.isPending;
  return (
    <SettingsSection id="snap-shot" title={t("SnapShots")}>
      <SettingsGroup>
        <SettingsRow
          id="snap-shot-enabled"
          title={t("Enable SnapShots")}
          description={t("Use a shortcut in another app to attach its front window to a local draft. Nothing is sent.")}
          control={
            <Switch
              aria-label={t("Enable SnapShots")}
              checked={prefs.snapShotEnabled}
              disabled={busy || recording}
              onCheckedChange={(snapShotEnabled) => configure.mutate({ snapShotEnabled })}
            />
          }
        />
        <SettingsRow
          id="snap-shot-shortcut"
          title={t("Snapshot shortcut")}
          description={
            recording && armed
              ? t("Hold two modifier keys together. Press Escape to cancel.")
              : t("Arrows indicate the left and right sides of the keyboard.")
          }
          control={
            <div className="flex items-center gap-2">
              <Button
                variant="secondary"
                size="sm"
                disabled={busy}
                aria-label={t("Record snapshot shortcut")}
                onClick={() => setRecording(!recording)}
              >
                {recording && armed
                  ? first
                    ? pairLabel([first]) + " + …"
                    : t("Recording shortcut…")
                  : pairLabel(prefs.snapShotShortcut)}
              </Button>
              <Button
                size="sm"
                variant="ghost"
                disabled={busy || recording}
                onClick={() => configure.mutate({ snapShotShortcut: defaultSnapshotShortcut })}
              >
                {t("Reset shortcut")}
              </Button>
            </div>
          }
        />
        {failure && <p role="alert">{failure}</p>}
        <SettingsRow
          id="snap-shot-accessibility"
          title={t("Include accessibility text")}
          description={t("Describe the captured window's elements and text in its note.")}
          control={
            <Switch
              aria-label={t("Include accessibility text")}
              checked={prefs.snapShotIncludeAccessibility}
              onCheckedChange={(snapShotIncludeAccessibility) => change({ snapShotIncludeAccessibility })}
            />
          }
        />
        <SettingsRow
          id="snap-shot-sound"
          title={t("Snapshot sound")}
          description={t("Choose the sound played when capture starts.")}
          control={
            <SelectRoot
              label={t("Snapshot sound")}
              options={[
                { value: "off", label: t("Off") },
                { value: "soft-pop", label: t("Pop") },
                { value: "camera-shutter", label: t("Click") },
              ]}
              value={prefs.snapShotPlaySound ? prefs.snapShotSound : "off"}
              onValueChange={(v) =>
                change(
                  v === "off"
                    ? { snapShotPlaySound: false }
                    : { snapShotPlaySound: true, snapShotSound: v === "camera-shutter" ? v : "soft-pop" },
                )
              }
            >
              <SelectLabel className="sr-only" />
              <SelectControl>
                <SelectTrigger />
                <SelectPopup />
              </SelectControl>
            </SelectRoot>
          }
        />
        <SettingsRow
          id="snap-shot-flash"
          title={t("Flash captured window")}
          description={t("Show a gentle cue on the captured window.")}
          control={
            <Switch
              aria-label={t("Flash captured window")}
              checked={prefs.snapShotFlash}
              onCheckedChange={(snapShotFlash) => change({ snapShotFlash })}
            />
          }
        />
        <SettingsRow
          id="snap-shot-animations"
          title={t("Animate snapshots")}
          description={t("Animate captured windows into your draft.")}
          control={
            <Switch
              aria-label={t("Animate snapshots")}
              checked={prefs.snapShotAnimations}
              onCheckedChange={(snapShotAnimations) => change({ snapShotAnimations })}
            />
          }
        />
      </SettingsGroup>
      <MacAccess />
    </SettingsSection>
  );
}
export const snapshotSection: SettingsSectionDefinition = {
  id: "snap-shot",
  title: msg("SnapShots"),
  group: "preferences",
  after: "voice",
  icon: "camera",
  scope: "device",
  render: () => <SnapshotSettings />,
  search: [
    { id: "snap-shot-enabled", title: msg("Enable SnapShots"), searchTerms: [msg("snapShotEnabled")] },
    { id: "snap-shot-shortcut", title: msg("Snapshot shortcut"), searchTerms: [msg("snapShotShortcut")] },
    {
      id: "snap-shot-mac-access",
      title: msg("macOS permissions"),
      searchTerms: [msg("Screen Recording"), msg("Accessibility"), msg("Microphone"), msg("Full Disk Access")],
    },
    {
      id: "snap-shot-accessibility",
      title: msg("Include accessibility text"),
      searchTerms: [msg("snapShotIncludeAccessibility")],
    },
    {
      id: "snap-shot-sound",
      title: msg("Snapshot sound"),
      searchTerms: [msg("snapShotPlaySound snapShotSound soft-pop camera-shutter")],
    },
    { id: "snap-shot-flash", title: msg("Flash captured window"), searchTerms: [msg("snapShotFlash")] },
    { id: "snap-shot-animations", title: msg("Animate snapshots"), searchTerms: [msg("snapShotAnimations")] },
  ],
};
