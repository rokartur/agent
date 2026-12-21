import { cn } from "cn";
import { surface } from "virtual:icons";

export type DiagnosticsIconName =
  | "activity"
  | "battery"
  | "check"
  | "chevron-down"
  | "chevron-right"
  | "copy"
  | "cpu"
  | "database"
  | "folder-open"
  | "gauge"
  | "hard-drive"
  | "info"
  | "lock"
  | "memory-stick"
  | "message-square"
  | "minus"
  | "refresh-cw"
  | "triangle-alert";

export function DiagnosticsIcon({ name, className }: { name: DiagnosticsIconName; className?: string }) {
  return (
    <span
      aria-hidden
      data-diagnostics-icon={name}
      className={cn("inline-block size-4 shrink-0 bg-current", className)}
      style={{ maskImage: `url("${surface[name]}")`, maskSize: "100% 100%" }}
    />
  );
}
