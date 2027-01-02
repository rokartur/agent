import { cn } from "cn";
import "./diff-body.css";
import { useTranslation } from "./internationalization";

const STEPS = [
  [1_000_000_000, "b"],
  [1_000_000, "m"],
  [1_000, "k"],
] as const;

/** 999, 1.2k, 34k, 5m: the count of lines as short as T3 Code writes it. */
export function shortCount(count: number) {
  for (const [size, unit] of STEPS) {
    const value = count / size;
    if (value >= 1) return `${value < 10 ? Math.round(value * 10) / 10 : Math.round(value)}${unit}`;
  }
  return String(count);
}

/** `+1.2k -34`; in `columns` the numbers of one file stand under those of the file above. */
export function DiffStat({
  added,
  removed,
  columns,
  className,
}: {
  added: number;
  removed: number;
  columns?: boolean;
  className?: string;
}) {
  const t = useTranslation();
  return (
    <span
      role="img"
      aria-label={t("{added} additions, {removed} deletions", { added, removed })}
      className={cn(
        "flex-none font-mono text-[11px] leading-4 tabular-nums",
        columns ? "grid grid-cols-[minmax(4ch,auto)_minmax(4ch,auto)] gap-2 text-right" : "inline-flex gap-1",
        className,
      )}
    >
      <span className="text-(--diff-add-text)">+{shortCount(added)}</span>
      <span className="text-(--diff-remove-text)">-{shortCount(removed)}</span>
    </span>
  );
}
