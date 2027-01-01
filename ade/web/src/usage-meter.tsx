import { cn } from "cn";

/** A bar `percent` full, colored by how much of the limit is used. */
export function UsageMeter({ name, percent, used }: { name: string; percent: number; used: number }) {
  return (
    <div
      role="meter"
      aria-label={name}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={percent}
      className="usage-meter h-2 overflow-hidden rounded-full bg-control-track"
    >
      <div
        className={cn("h-full rounded-full", used >= 90 ? "bg-danger-fill" : used >= 70 ? "bg-warning" : "bg-accent")}
        style={{ width: `${percent}%` }}
      />
    </div>
  );
}
