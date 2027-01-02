// What the capture dialogs show and return, apart from the dialogs themselves: the list of sources, the notices, and
// the bridge to the window commands the app had before `media_sources` (plans/ade-t3-evidence/media.md, CP-01…CP-07).
import { msg } from "./internationalization";
import type { CaptureSource, MediaClip, MediaPermissions, MediaSources, PrivacyPane } from "./media-ipc";

export type SourceOption = { key: string; group: "Windows" | "Devices"; label: string; source: CaptureSource };

export const sourceKey = (source: CaptureSource) => `${source.kind}:${source.id}`;

/** The sources as a flat list for a picker: windows first, then devices. */
export function sourceOptions(sources: MediaSources, show: "all" | "windows" | "devices"): SourceOption[] {
  const windows = sources.windows.map((window): SourceOption => {
    const source: CaptureSource = { kind: "window", id: window.id };
    return { key: sourceKey(source), group: "Windows", label: window.label, source };
  });
  const devices = sources.devices.map((device): SourceOption => {
    const source: CaptureSource =
      device.kind === "simulator" ? { kind: "simulator", id: device.id } : { kind: "android", id: device.id };
    return { key: sourceKey(source), group: "Devices", label: `${device.name} — ${device.detail}`, source };
  });
  return [...(show === "devices" ? [] : windows), ...(show === "windows" ? [] : devices)];
}

/** The window list of `snapshot_windows`, the command the app had first, as sources. */
export function windowsFromLegacy(windows: [number, string][]): MediaSources {
  return {
    windows: windows.map(([id, label]) => ({ id, app: label, title: "", label })),
    devices: [],
    notes: [],
  };
}

/** Whether a command failed because this build of the app does not have it (or does not allow it) yet. */
export function missingCommand(error: unknown) {
  const text = error instanceof Error ? error.message : String(error);
  return /\b(media|dictation|voice)_[a-z_]+\b.*\bnot (found|allowed)\b|\bCommand (media|dictation|voice)_[a-z_]+ not\b/.test(
    text,
  );
}

/** What to tell the user when a window snapshot came back without its picture. */
export function noteOnlyNotice(files: { name: string }[]) {
  const pictured = files.some((file) => /\.(png|jpe?g)$/i.test(file.name));
  return files.length && !pictured
    ? msg("Attached the window note only. Check Screen Recording permission in System Settings, Privacy & Security.")
    : "";
}

export function clipFile(clip: MediaClip, bytes: ArrayBuffer) {
  return new File([bytes], clip.name, { type: clip.mime });
}

/** The permission to ask for first, with the sentence that explains it; null when nothing is known to be denied. */
export function permissionHint(permissions: MediaPermissions): { pane: PrivacyPane; text: string } | null {
  if (permissions.screen_recording === "denied") {
    return {
      pane: "screen_recording",
      text: msg("Allow Screen Recording for Agent to capture pictures and recordings of windows."),
    };
  }
  if (permissions.accessibility === "denied") {
    return {
      pane: "accessibility",
      text: msg("Allow Accessibility for Agent to include the text of a window in its snapshot."),
    };
  }
  return null;
}
