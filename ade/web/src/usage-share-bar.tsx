// T3 Code's UsageShareBar.tsx (MIT): how a total splits, as a bar and a legend with every figure.
import { cn } from "cn";
import { useState } from "react";
import type { UsageTokens } from "./bindings";
import { useLocale, type Translate } from "./internationalization";
import { Tip } from "./tooltip";
import { formatPercent } from "./usage-model";

type ShareSegment = { label: string; value: number; color: string };

const ink = (percent: number) => `color-mix(in oklab, var(--foreground) ${percent}%, var(--background))`;

export const tokenSegments = (tokens: UsageTokens, t: Translate): ShareSegment[] => [
  { label: t("Input"), value: tokens.uncached_input, color: ink(60) },
  { label: t("Cache read"), value: tokens.cached_input, color: ink(30) },
  { label: t("Cache write"), value: tokens.cache_creation, color: ink(72) },
  { label: t("Output"), value: tokens.output, color: ink(100) },
];

export function ShareBar({
  title,
  segments,
  format,
}: {
  title: string;
  segments: readonly ShareSegment[];
  format: (value: number) => string;
}) {
  const { formattingLocale } = useLocale();
  const [pointed, setPointed] = useState<string>();
  const visible = segments.filter((segment) => segment.value > 0);
  const total = visible.reduce((sum, segment) => sum + segment.value, 0);
  if (total <= 0) return null;
  const share = (segment: ShareSegment) => formatPercent(segment.value / total, formattingLocale);
  // The part and its entry in the legend stand out together.
  const pointing = ({ label }: ShareSegment) => ({
    onPointerEnter: () => setPointed(label),
    onPointerLeave: () => setPointed(undefined),
  });
  const dims = ({ label }: ShareSegment) =>
    cn("transition-opacity duration-(--duration-fast) ease-standard", pointed && pointed !== label && "opacity-45");
  return (
    <div className="flex min-w-0 flex-col gap-2.5">
      <h3 className="text-sm font-medium">{title}</h3>
      <div aria-hidden className="flex h-2 gap-0.5">
        {visible.map((segment) => (
          <Tip key={segment.label} label={`${segment.label} · ${format(segment.value)} · ${share(segment)}`}>
            <div
              {...pointing(segment)}
              className={cn("h-full min-w-1 rounded-[2px] first:rounded-l-full last:rounded-r-full", dims(segment))}
              // Shares under 1 in all leave a part of the bar empty: they grow by their percent.
              style={{ flex: `${(segment.value / total) * 100} 1 0`, background: segment.color }}
            />
          </Tip>
        ))}
      </div>
      <ul aria-label={title} className="flex flex-wrap gap-x-4 gap-y-1 text-xs">
        {visible.map((segment) => (
          <li key={segment.label} {...pointing(segment)} className={cn("flex items-center gap-1.5", dims(segment))}>
            <span aria-hidden className="size-2 rounded-[2px]" style={{ background: segment.color }} />
            <span className={cn("text-muted", pointed === segment.label && "underline underline-offset-2")}>
              {segment.label}
            </span>
            <span className="tabular-nums">{format(segment.value)}</span>
            <span className="sr-only">, {share(segment)}</span>
          </li>
        ))}
      </ul>
    </div>
  );
}
