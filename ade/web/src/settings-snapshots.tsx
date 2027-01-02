// Settings → SnapShots, on a Mac: the capture of another app's front window into a draft. The other rows show while it
// is on. Adapted from T3 Code, apps/web/src/components/settings/SnapShotSettings.tsx and settingsSearch.ts at
// 3f4e5a218213c8885d9fe10f2c4478829385e5fc. Copyright (c) 2026 T3 Tools Inc. MIT license in
// public/licenses/t3-code-MIT.txt.
import { Button } from "@rokartur/ui/button";
import { useMutation, useQuery } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { msg, useTranslation } from "./internationalization";
import { checkMacAccess, mediaOpenPrivacy } from "./media-ipc";
import { AdvancedSettings, SettingResetButton, SettingsGroup, SettingsRow, SettingsSection } from "./settings-layout";
import { ChoiceRow, SwitchRow } from "./settings-rows";
import type { SettingsSectionDefinition } from "./settings-sections";
import {
  defaultSnapshotShortcut,
  snapshotModifier,
  snapshotPreferences,
  updateSnapshotPreferences,
  type SnapPreferences,
} from "./snapshot-feedback";
import { watchSnapshot } from "./snapshot-hotkey";

/** What macOS lets the capture do. The fold is open while something a capture needs is refused. */
function MacAccess({ needsText }: { needsText: boolean }) {
  const t = useTranslation();
  const access = useQuery({ queryKey: ["mac-access"], queryFn: checkMacAccess, retry: false, gcTime: 0 });
  const open = useMutation({ mutationFn: mediaOpenPrivacy, retry: false });
  const panes = [
    ["screen_recording", t("Screen Recording")],
    ["accessibility", t("Accessibility")],
    ["microphone", t("Microphone")],
    ["full_disk_access", t("Full Disk Access")],
  ] as const;
  const refused = access.data?.screen_recording === "denied" || (needsText && access.data?.accessibility === "denied");
  return (
    <AdvancedSettings key={String(refused)} startsOpen={refused} targetIds={["snap-shot-mac-access"]}>
      <SettingsRow
        id="snap-shot-mac-access"
        title={t("macOS permissions")}
        description={t(
          "Check access without requesting permissions. Full Disk Access is an estimate and is optional for snapshots.",
        )}
        status={
          access.error || open.error ? (
            <span role="alert">{t("Open System Settings manually and select Privacy & Security.")}</span>
          ) : undefined
        }
        control={
          <Button size="sm" variant="secondary" disabled={access.isFetching} onClick={() => void access.refetch()}>
            {t("Check access")}
          </Button>
        }
      />
      {access.data &&
        panes.map(([pane, label]) => {
          const state = access.data[pane];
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
                  aria-label={t("Open System Settings: {pane}", { pane: label })}
                  disabled={open.isPending}
                  onClick={() => open.mutate(pane)}
                >
                  {t("Open System Settings")}
                </Button>
              }
            />
          );
        })}
    </AdvancedSettings>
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
  const listening = recording && armed;
  return (
    <SettingsSection id="snap-shot" title={t("SnapShots")}>
      <SettingsGroup>
        <SwitchRow
          id="snap-shot-enabled"
          title={t("SnapShots")}
          description={t("Capture a window and attach it to your current draft.")}
          status={failure ? <span role="alert">{failure}</span> : undefined}
          checked={prefs.snapShotEnabled}
          disabled={busy || recording}
          onChange={(snapShotEnabled) => configure.mutate({ snapShotEnabled })}
        />
        {prefs.snapShotEnabled && (
          <>
            <SwitchRow
              id="snap-shot-accessibility"
              title={t("Include app text")}
              description={t("Include text and controls when the app makes them available.")}
              checked={prefs.snapShotIncludeAccessibility}
              onChange={(snapShotIncludeAccessibility) => change({ snapShotIncludeAccessibility })}
            />
            <SettingsRow
              id="snap-shot-shortcut"
              title={t("Capture shortcut")}
              description={
                listening
                  ? t("Hold two modifier keys together. Press Escape to cancel.")
                  : t("Capture the window you're using without switching apps.")
              }
              reset={
                prefs.snapShotShortcut.join() !== defaultSnapshotShortcut.join() && !busy && !recording ? (
                  <SettingResetButton
                    label={t("Reset shortcut")}
                    onReset={() => configure.mutate({ snapShotShortcut: defaultSnapshotShortcut })}
                  />
                ) : undefined
              }
              control={
                <div className="flex items-center gap-2">
                  <span className="text-sm text-secondary" role={listening ? "status" : undefined}>
                    {listening
                      ? first
                        ? pairLabel([first]) + " + …"
                        : t("Recording shortcut…")
                      : pairLabel(prefs.snapShotShortcut)}
                  </span>
                  <Button variant="secondary" size="sm" disabled={busy} onClick={() => setRecording(!recording)}>
                    {listening ? t("Cancel") : t("Change shortcut")}
                  </Button>
                </div>
              }
            />
            <ChoiceRow
              id="snap-shot-sound"
              title={t("Capture sound")}
              description={t("Choose the sound played when capture starts.")}
              value={prefs.snapShotPlaySound ? prefs.snapShotSound : "off"}
              options={[
                { value: "off", label: t("Off") },
                { value: "soft-pop", label: t("Pop") },
                { value: "camera-shutter", label: t("Click") },
              ]}
              onChange={(sound) =>
                change(
                  sound === "off" ? { snapShotPlaySound: false } : { snapShotPlaySound: true, snapShotSound: sound },
                )
              }
            />
            <SwitchRow
              id="snap-shot-flash"
              title={t("Capture flash")}
              description={t("Show a gentle cue on the captured window.")}
              checked={prefs.snapShotFlash}
              onChange={(snapShotFlash) => change({ snapShotFlash })}
            />
            <SwitchRow
              id="snap-shot-animations"
              title={t("Capture animations")}
              description={t("Animate captured windows into your draft.")}
              checked={prefs.snapShotAnimations}
              onChange={(snapShotAnimations) => change({ snapShotAnimations })}
            />
            <MacAccess needsText={prefs.snapShotIncludeAccessibility} />
          </>
        )}
      </SettingsGroup>
    </SettingsSection>
  );
}

// The rows after the first are not on the page while SnapShots is off, so the search lands on its switch.
const ENABLED = "snap-shot-enabled";

export const snapshotSection: SettingsSectionDefinition = {
  id: "snap-shot",
  title: msg("SnapShots"),
  group: "preferences",
  after: "voice",
  icon: "camera",
  scope: "device",
  render: () => <SnapshotSettings />,
  search: [
    { id: ENABLED, title: msg("SnapShots"), searchTerms: [msg("window capture screenshot")] },
    {
      id: "snap-shot-accessibility",
      targetId: ENABLED,
      title: msg("Include app text"),
      searchTerms: [msg("capture accessibility data text UI structure elements privacy omit agent context")],
    },
    { id: "snap-shot-shortcut", targetId: ENABLED, title: msg("Capture shortcut") },
    { id: "snap-shot-sound", targetId: ENABLED, title: msg("Capture sound") },
    { id: "snap-shot-flash", targetId: ENABLED, title: msg("Capture flash") },
    { id: "snap-shot-animations", targetId: ENABLED, title: msg("Capture animations") },
    {
      id: "snap-shot-mac-access",
      targetId: ENABLED,
      title: msg("macOS permissions"),
      searchTerms: [msg("Screen Recording"), msg("Accessibility"), msg("Microphone"), msg("Full Disk Access")],
    },
  ],
};
