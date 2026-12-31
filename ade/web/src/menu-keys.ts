import { codeOf, type CommandId, type Stroke } from "./keys";

/** The commands the app's menu carries out, with the action each one is there. */
export const MENU_COMMANDS = {
  "desktop::Reload": "reload",
  "desktop::ForceReload": "force-reload",
  "desktop::ToggleDevTools": "toggle-dev-tools",
  "desktop::ZoomReset": "zoom-reset",
  "desktop::ZoomIn": "zoom-in",
  "desktop::ZoomOut": "zoom-out",
  "desktop::ToggleFullScreen": "toggle-full-screen",
  "desktop::PasteAsText": "paste-as-text",
  "desktop::CustomFrontend": "custom-frontend",
} as const;

/** Those and the ones the page carries out itself. */
const SHOWN = {
  ...MENU_COMMANDS,
  "desktop::RestoreFrontend": "restore-frontend",
  "ade::OpenSettings": "settings",
  "ade::Quit": "quit",
} as const;

/** A stroke as the menu's accelerators spell it, such as `Ctrl+Shift+KeyR`; null for a key no layout position has. */
export function accelerator(stroke: Stroke) {
  const code = codeOf(stroke.key);
  if (!code) return null;
  const held = [stroke.ctrl && "Ctrl", stroke.alt && "Alt", stroke.shift && "Shift", stroke.meta && "Cmd"];
  return [...held, code].filter(Boolean).join("+");
}

/** The key each item of the menu shows, by its action; null for none. */
export function menuKeyTable(keys: ReadonlyMap<CommandId, Stroke | null>) {
  const table: Record<string, string | null> = {};
  for (const [id, action] of Object.entries(SHOWN)) {
    const stroke = keys.get(id as CommandId);
    table[action] = stroke ? accelerator(stroke) : null;
  }
  return table;
}
