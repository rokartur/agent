// The screens of the paired device, kept in the address's hash, so the browser's back and a reload keep the place
// and the static page stays one file. The desktop's TanStack router registers its own route tree as the app's type;
// this small router keeps the device's routes typed without a second registration.
import { useSyncExternalStore } from "react";

export type SettingsPage =
  | "connection"
  | "keyboard"
  | "voice"
  | "appearance"
  | "storage"
  | "widgets"
  | "diagnostics"
  | "about";
export const SETTINGS_PAGES: SettingsPage[] = [
  "connection",
  "keyboard",
  "voice",
  "appearance",
  "storage",
  "widgets",
  "diagnostics",
  "about",
];

export type Kind = "pull_requests" | "issues";

export type Screen =
  | { name: "home" }
  | { name: "session"; id: string }
  | { name: "changes"; id: string }
  | { name: "terminal"; id: string }
  | { name: "prs"; project: string | null }
  | { name: "pr"; session: string; kind: Kind; number: number; project: string | null }
  | { name: "usage" }
  | { name: "settings"; page: SettingsPage | null };

const decode = (part: string | undefined) => {
  try {
    return part === undefined ? "" : decodeURIComponent(part);
  } catch {
    return "";
  }
};

export function parseHash(hash: string): Screen {
  const path = hash.replace(/^#\/?/, "").split("?")[0] ?? "";
  const parts = path.split("/").filter(Boolean);
  const [first, second, third, fourth, fifth] = parts;
  switch (first) {
    case "session":
      if (!second) break;
      return { name: third === "terminal" || third === "changes" ? third : "session", id: decode(second) };
    case "prs": {
      if (!second) return { name: "prs", project: null };
      if (second === "project") return { name: "prs", project: decode(third) || null };
      const number = Number(fourth);
      if ((third === "pull_requests" || third === "issues") && Number.isSafeInteger(number) && number > 0) {
        return { name: "pr", session: decode(second), kind: third, number, project: decode(fifth) || null };
      }
      return { name: "prs", project: null };
    }
    case "usage":
      return { name: "usage" };
    case "settings": {
      const page = SETTINGS_PAGES.find((each) => each === second) ?? null;
      return { name: "settings", page };
    }
  }
  return { name: "home" };
}

export function hashOf(screen: Screen): string {
  const part = encodeURIComponent;
  switch (screen.name) {
    case "home":
      return "#/";
    case "session":
      return `#/session/${part(screen.id)}`;
    case "changes":
    case "terminal":
      return `#/session/${part(screen.id)}/${screen.name}`;
    case "prs":
      return screen.project ? `#/prs/project/${part(screen.project)}` : "#/prs";
    case "pr":
      return `#/prs/${part(screen.session)}/${screen.kind}/${screen.number}${screen.project ? `/${part(screen.project)}` : ""}`;
    case "usage":
      return "#/usage";
    case "settings":
      return screen.page ? `#/settings/${screen.page}` : "#/settings";
  }
}

/** The screen above `screen`, where Back and Cmd+[ go when the history has nothing of this app. */
export function parentOf(screen: Screen): Screen | null {
  switch (screen.name) {
    case "home":
      return null;
    case "changes":
    case "terminal":
      return { name: "session", id: screen.id };
    case "pr":
      return { name: "prs", project: screen.project };
    case "settings":
      return screen.page ? { name: "settings", page: null } : { name: "home" };
    default:
      return { name: "home" };
  }
}

let depth = 0;

export function go(screen: Screen, replace = false) {
  const hash = hashOf(screen);
  if (location.hash === hash) return;
  if (replace) history.replaceState(history.state, "", hash);
  else {
    depth++;
    history.pushState({ ...(history.state as object | null), mobileDepth: depth }, "", hash);
  }
  window.dispatchEvent(new HashChangeEvent("hashchange"));
}

/** Back within the app: the browser's history while it holds this app's screens, else the parent screen. */
export function back(screen: Screen) {
  const state = history.state as { mobileDepth?: number } | null;
  if (state?.mobileDepth && state.mobileDepth > 0) {
    history.back();
    return;
  }
  const parent = parentOf(screen);
  if (parent) go(parent, true);
}

function subscribe(watcher: () => void) {
  window.addEventListener("hashchange", watcher);
  window.addEventListener("popstate", watcher);
  return () => {
    window.removeEventListener("hashchange", watcher);
    window.removeEventListener("popstate", watcher);
  };
}

let lastHash = "";
let lastScreen: Screen = { name: "home" };

function snapshot() {
  if (location.hash !== lastHash) {
    lastHash = location.hash;
    lastScreen = parseHash(lastHash);
  }
  return lastScreen;
}

export function useScreen(): Screen {
  return useSyncExternalStore(subscribe, snapshot, () => lastScreen);
}
