import { cn } from "cn";
import { GrowingBar } from "./growing-bar";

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
      <GrowingBar
        percent={percent}
        className={cn(
          "block h-full origin-left rounded-full rtl:origin-right",
          used >= 90 ? "bg-danger" : used >= 70 ? "bg-warning" : "bg-accent",
        )}
      />
    </div>
  );
}
