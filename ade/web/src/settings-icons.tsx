import { cn } from "cn";
import { surface } from "virtual:icons";

export type SettingsIconName =
  | "activity"
  | "alarm-clock"
  | "app-window"
  | "archive"
  | "arrow-left"
  | "bell"
  | "blocks"
  | "book-open"
  | "bot"
  | "cable"
  | "calendar-clock"
  | "camera"
  | "check"
  | "chevron-down"
  | "chevron-right"
  | "circle-alert"
  | "external-link"
  | "eye-off"
  | "flask-conical"
  | "folder-tree"
  | "git-branch"
  | "globe"
  | "info"
  | "key-round"
  | "keyboard"
  | "layers"
  | "link-2"
  | "message-square-text"
  | "messages-square"
  | "mic"
  | "monitor-smartphone"
  | "palette"
  | "panels-top-left"
  | "plug"
  | "rotate-ccw"
  | "scale"
  | "search"
  | "server"
  | "settings-2"
  | "shield-check"
  | "smartphone"
  | "square-terminal"
  | "stethoscope"
  | "undo-2"
  | "users"
  | "variable"
  | "wrench"
  | "x";

export function SettingsIcon({ name, className }: { name: SettingsIconName; className?: string }) {
  return (
    <span
      aria-hidden
      data-settings-icon={name}
      className={cn("inline-block size-4 shrink-0 bg-current", className)}
      style={{ maskImage: `url("${surface[name]}")`, maskSize: "100% 100%" }}
    />
  );
}
