// The Device panel's logic apart from the window: the stream's frames, where a pointer lands on a screen, what a
// gesture or a key sends, how a host's devices are grouped, and which tools a device takes. T3 Code's wording.
import type {
  DeviceInput,
  DeviceKey,
  DeviceSession_Serialize as DeviceSession,
  DeviceState_Serialize as DeviceState,
  DeviceSummary,
  HostSummary_Serialize as HostSummary,
  Orientation,
  Permission,
  Platform,
  TextSize,
  ToolVersion_Serialize as ToolVersion,
} from "./device-bindings";
import { msg, type Translate } from "./internationalization";

/** One image of a device's screen, as `ade/host/src/devices/frame.rs` frames it. */
export type Frame = { seq: number; width: number; height: number; type: "image/png" | "image/jpeg"; bytes: Uint8Array };

const MAGIC = [0x41, 0x44, 0x46, 0x31];
const HEADER = 16;

/** A frame: `ADF1`, its sequence number, width and height as little-endian u32, then a PNG or JPEG. */
export function decodeFrame(buffer: ArrayBuffer): Frame | null {
  if (buffer.byteLength < HEADER + 2) return null;
  const view = new DataView(buffer);
  if (MAGIC.some((byte, index) => view.getUint8(index) !== byte)) return null;
  const [seq, width, height] = [4, 8, 12].map((at) => view.getUint32(at, true)) as [number, number, number];
  const bytes = new Uint8Array(buffer, HEADER);
  const type =
    bytes[0] === 0x89 && bytes[1] === 0x50 ? "image/png" : bytes[0] === 0xff && bytes[1] === 0xd8 ? "image/jpeg" : null;
  if (!type || width === 0 || height === 0) return null;
  return { seq, width, height, type, bytes };
}

export type Point = { x: number; y: number };
type Rect = { left: number; top: number; width: number; height: number };

/** Where a point of the window falls on a screen drawn in `rect`, as fractions from its top left; null off it. */
export function screenPoint(clientX: number, clientY: number, rect: Rect): Point | null {
  if (rect.width <= 0 || rect.height <= 0) return null;
  const x = (clientX - rect.left) / rect.width;
  const y = (clientY - rect.top) / rect.height;
  if (x < 0 || x > 1 || y < 0 || y > 1) return null;
  return { x, y };
}

/** A touch held this long is a long press. */
export const LONG_PRESS_MS = 500;
/** A touch that moves less than this share of the screen is a tap. */
const SLOP = 0.02;
const MAX_MS = 10_000;

/** What a touch from `start` to `end` sends: a tap, a long press or a swipe. Times in milliseconds. */
export function gesture(start: Point & { at: number }, end: Point & { at: number }): DeviceInput {
  const ms = Math.min(MAX_MS, Math.max(0, Math.round(end.at - start.at)));
  if (Math.hypot(end.x - start.x, end.y - start.y) <= SLOP)
    return ms >= LONG_PRESS_MS
      ? { type: "press", x: start.x, y: start.y, ms }
      : { type: "tap", x: start.x, y: start.y };
  return { type: "swipe", from_x: start.x, from_y: start.y, to_x: end.x, to_y: end.y, ms: Math.max(ms, 50) };
}

const KEYS: Record<string, DeviceKey> = {
  Enter: "enter",
  Backspace: "backspace",
  Delete: "delete",
  Tab: "tab",
  Escape: "escape",
  ArrowUp: "up",
  ArrowDown: "down",
  ArrowLeft: "left",
  ArrowRight: "right",
};

type KeyEvent = { key: string; metaKey: boolean; ctrlKey: boolean; altKey: boolean; shiftKey: boolean };

/** What a key pressed over a screen sends: a character as text, the others as keys. A shortcut, and Shift+Tab, which
 * leaves the screen, send nothing. */
export function keyInput(event: KeyEvent): { text: string } | { key: DeviceKey } | null {
  if (event.metaKey || event.ctrlKey) return null;
  if (event.key === "Tab" && event.shiftKey) return null;
  const key = KEYS[event.key];
  if (key) return { key };
  return [...event.key].length === 1 ? { text: event.key } : null;
}

/** Ctrl+V and Shift+Insert, which paste over a screen on every system. WebKit on macOS raises no paste for them. */
export function pasteChord(event: KeyEvent) {
  if (event.metaKey || event.altKey) return false;
  return event.ctrlKey ? !event.shiftKey && event.key.toLowerCase() === "v" : event.shiftKey && event.key === "Insert";
}

/** The most characters the app types at a time. */
export const MAX_TEXT = 2000;

/** Pasted text as the device types it, as in T3 Code: line breaks as `\n`, tabs kept, other control characters
 * dropped, in pieces of at most `MAX_TEXT` characters. */
export function pastedText(raw: string): string[] {
  const control = (char: string) => {
    const code = char.codePointAt(0)!;
    return (code < 0x20 && char !== "\n" && char !== "\t") || (code >= 0x7f && code <= 0x9f);
  };
  const chars = [...raw.replace(/\r\n?/g, "\n")].filter((char) => !control(char));
  const pieces: string[] = [];
  for (let start = 0; start < chars.length; start += MAX_TEXT)
    pieces.push(chars.slice(start, start + MAX_TEXT).join(""));
  return pieces;
}

export type Section = { title: string; devices: DeviceSummary[] };

/** A host's devices as T3 Code groups them. */
export function sections(devices: DeviceSummary[]): Section[] {
  return [
    {
      title: msg("iOS Simulators"),
      devices: devices.filter((device) => device.platform === "ios" && !device.physical),
    },
    {
      title: msg("Android Emulators"),
      devices: devices.filter((device) => device.platform === "android" && !device.physical),
    },
    {
      title: msg("Android Devices"),
      devices: devices.filter((device) => device.platform === "android" && device.physical),
    },
  ].filter((section) => section.devices.length > 0);
}

/** `thread`'s open devices, the first opened first. */
export function threadSessions(state: DeviceState, thread: string): DeviceSession[] {
  return state.sessions.filter((session) => session.thread === thread).sort((a, b) => a.opened_at - b.opened_at);
}

export function sessionDevice(state: DeviceState, session: DeviceSession): DeviceSummary | undefined {
  return state.devices.find((device) => device.host === session.host && device.id === session.device);
}

export function booting(state: DeviceState, device: DeviceSummary) {
  return state.booting.some((entry) => entry.device.host === device.host && entry.device.id === device.id);
}

export function platformName(platform: Platform) {
  return platform === "ios" ? "iOS" : "Android";
}

/** What a host is doing, in a word or two. */
export function hostStatus(host: HostSummary, t: Translate) {
  switch (host.status) {
    case "disabled":
      return t("Off");
    case "idle":
      return t("Not listed yet");
    case "starting":
      return t("Finding devices…");
    case "ready":
      return t("Ready");
    case "failed":
      return t("Can't connect");
  }
}

/** T3 Code's warning for a list a tool answered with an error. */
export function incompleteNote(host: HostSummary, t: Translate) {
  const [one, other] = host.incomplete.map(platformName);
  if (!one) return null;
  if (!other) return t("{platform} list on {host} may be incomplete.", { platform: one, host: host.label });
  return t("{one} and {other} lists on {host} may be incomplete.", { one, other, host: host.label });
}

export function screenLabel(device: DeviceSummary, t: Translate) {
  if (device.platform === "ios") return t("iOS Simulator screen");
  return device.physical ? t("Android device screen") : t("Android Emulator screen");
}

export const TEXT_SIZES: { value: TextSize; label: string }[] = [
  { value: "small", label: msg("Small") },
  { value: "default", label: msg("Default") },
  { value: "large", label: msg("Large") },
  { value: "extra_large", label: msg("Extra large") },
];

export const ORIENTATIONS: { value: Orientation; label: string }[] = [
  { value: "portrait", label: msg("Portrait") },
  { value: "landscape_left", label: msg("Landscape left") },
  { value: "portrait_upside_down", label: msg("Upside down") },
  { value: "landscape_right", label: msg("Landscape right") },
];

/** The next orientation a quarter turn on. */
export function rotated(orientation: Orientation | null | undefined): Orientation {
  const order = ORIENTATIONS.map((entry) => entry.value);
  return order[(order.indexOf(orientation ?? "portrait") + 1) % order.length]!;
}

/** Permissions as T3 Code offers them. iOS Simulators take notifications only from the app's own prompt. */
export function permissions(platform: Platform): { value: Permission; label: string }[] {
  if (platform === "android")
    return [
      { value: "camera", label: msg("Camera") },
      { value: "microphone", label: msg("Microphone") },
      { value: "photos", label: msg("Photos") },
      { value: "contacts", label: msg("Contacts") },
      { value: "calendar", label: msg("Calendar") },
      { value: "location", label: msg("Location") },
      { value: "notifications", label: msg("Notifications") },
      { value: "motion", label: msg("Physical activity") },
    ];
  return [
    { value: "camera", label: msg("Camera") },
    { value: "microphone", label: msg("Microphone") },
    { value: "photos", label: msg("Photos") },
    { value: "contacts", label: msg("Contacts") },
    { value: "calendar", label: msg("Calendar") },
    { value: "reminders", label: msg("Reminders") },
    { value: "location", label: msg("Location") },
    { value: "motion", label: msg("Motion") },
    { value: "media_library", label: msg("Media library") },
    { value: "faceid", label: "Face ID" },
  ];
}

export const LOCATION_PRESETS = [
  { label: msg("San Francisco"), latitude: 37.7749, longitude: -122.4194 },
  { label: msg("New York"), latitude: 40.7128, longitude: -74.006 },
  { label: msg("London"), latitude: 51.5074, longitude: -0.1278 },
  { label: msg("Stockholm"), latitude: 59.3293, longitude: 18.0686 },
  { label: msg("Tokyo"), latitude: 35.6762, longitude: 139.6503 },
] as const;

/** Latitude and longitude typed into the Location fields, when both are numbers on the globe. */
export function parseLocation(latitude: string, longitude: string): { latitude: number; longitude: number } | null {
  if (latitude.trim() === "" || longitude.trim() === "") return null;
  const parsed = { latitude: Number(latitude), longitude: Number(longitude) };
  if (!Number.isFinite(parsed.latitude) || !Number.isFinite(parsed.longitude)) return null;
  if (Math.abs(parsed.latitude) > 90 || Math.abs(parsed.longitude) > 180) return null;
  return parsed;
}

/** An app's bundle id or package name, as the device tools take it. */
export function validAppId(id: string) {
  return /^[A-Za-z0-9][A-Za-z0-9._-]{0,254}$/.test(id) && !id.includes("..");
}

/** A link a device opens: a web address or an app's own scheme. */
export function validUrl(url: string) {
  const match = /^([A-Za-z][A-Za-z0-9+.-]*):(.+)$/.exec(url.trim());
  return !!match && !/\s/.test(url.trim()) && !["javascript", "file", "data"].includes(match[1]!.toLowerCase());
}

/** A new SSH source as typed: what is wrong, or null. Rust checks it again. */
export function sshDraftError(draft: { label: string; target: string; port: string; identity: string }) {
  if (draft.label.trim() === "" || draft.label.trim().length > 64)
    return msg("Give the host a name of 1 to 64 characters.");
  const target = draft.target.trim();
  if (target === "" || target.length > 255 || target.startsWith("-") || /[\s'"`$;&|<>()\\*?!]/.test(target))
    return msg("Enter an SSH alias or user@host, without spaces or shell characters.");
  if (draft.port.trim() !== "") {
    const port = Number(draft.port);
    if (!Number.isInteger(port) || port < 1 || port > 65535) return msg("The port is a number from 1 to 65535.");
  }
  const identity = draft.identity.trim();
  if (identity !== "" && !(identity.startsWith("/") || identity.startsWith("~/")))
    return msg("The key file is a full path, or one that starts with ~/.");
  return null;
}

/** The versions of one host's tools, in the order "Check versions" shows them. */
export function versionRows(versions: ToolVersion[], host: string) {
  const names: Record<string, string> = {
    xcode: "Xcode",
    adb: "adb",
    emulator: "Android Emulator",
    axe: "AXe",
    idb: "idb",
  };
  return versions
    .filter((version) => version.host === host)
    .map((version) => ({ ...version, name: names[version.tool] ?? version.tool }));
}
