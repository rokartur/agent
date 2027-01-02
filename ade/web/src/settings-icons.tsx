import { cn } from "cn";
import { surface } from "virtual:icons";

export type SettingsIconName =
  | "activity"
  | "app-window"
  | "archive"
  | "book-open"
  | "bot"
  | "calendar-clock"
  | "camera"
  | "check"
  | "chevron-down"
  | "chevron-right"
  | "circle-alert"
  | "copy"
  | "external-link"
  | "file-diff"
  | "flask-conical"
  | "folder-tree"
  | "git-branch"
  | "globe"
  | "info"
  | "key-round"
  | "keyboard"
  | "layers"
  | "message-square-text"
  | "messages-square"
  | "mic"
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
  | "triangle-alert"
  | "undo-2"
  | "users"
  | "variable"
  | "wrench"
  | "x";

export function SettingsIcon({ name, className }: { name: SettingsIconName; className?: string }) {
  return (
    <span
      aria-hidden
      data-glyph=""
      data-settings-icon={name}
      className={cn("inline-block size-4 shrink-0 bg-current", className)}
      style={{ maskImage: `url("${surface[name]}")`, maskSize: "100% 100%" }}
    />
  );
}
