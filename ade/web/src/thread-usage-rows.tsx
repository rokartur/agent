// The usage and context rows of the thread details card: a window's name and what is left of it, and a label, bar and
// value in one line. Ported from T3 Code (ThreadDetailsUsage.tsx, ThreadDetailsSection.tsx and ThreadDetailsControl.tsx
// at 146d4b69, public/licenses/t3-code-MIT.txt) as refurnish draws it (public/licenses/refurnish-MIT.txt).
import { TooltipContent, TooltipRoot, TooltipTrigger } from "@rokartur/ui/tooltip";
import { cn } from "cn";
import { useEffect, useState, type ReactNode } from "react";
import { Icon } from "./icon";
import { useLocale } from "./internationalization";
import { useDevicePreferences } from "./settings-store";
import { ROW } from "./thread-details-section";
import { DEFAULT_PREFERENCES, formatResetsIn, readPreferences, savePreferences, type Pace } from "./usage-model";
import { limitReading, upcoming, type CardLimit, type Reading, type Tone } from "./thread-usage-model";

const PACE: Record<Pace, string> = { ahead: "Ahead of pace", on: "On pace", under: "Under pace" };
const HOVER = "hover:bg-black/[0.035] focus-visible:[--focus-outline-offset:-2px] dark:hover:bg-white/[0.08]";
const valueColor = (tone: Tone) =>
  tone === "error" ? "text-danger" : tone === "warning" ? "text-warning" : "text-foreground";

/** The time to the minute, so a tick and a countdown move while the card stays open. */
function useMinute() {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 60_000);
    return () => clearInterval(timer);
  }, []);
  return now;
}

/** A block of the card between two hairlines that reach its edges. */
export function DetailsSection({ label, children }: { label: string; children: ReactNode }) {
  return (
    <section aria-label={label} className="thread-details-section">
      {children}
    </section>
  );
}

/** One account's limits, a row for each window. `account` names a source other than the agent. */
export function LimitRows({
  account,
  limits,
  openUsage,
}: {
  account?: string;
  limits: readonly CardLimit[];
  openUsage?: () => void;
}) {
  const now = useMinute();
  const { usageLimitsShowUsed: showUsed } = useDevicePreferences();
  return limits.map((limit) => {
    const reading = limitReading(limit, now, showUsed);
    return (
      reading && (
        <LimitRow
          key={limit.id}
          reading={reading}
          now={now}
          showUsed={showUsed}
          account={account}
          openUsage={openUsage}
        />
      )
    );
  });
}

function LimitRow({
  reading,
  now,
  showUsed,
  account,
  openUsage,
}: {
  reading: Reading;
  now: number;
  showUsed: boolean;
  account?: string;
  openUsage?: () => void;
}) {
  const { time, formattingLocale } = useLocale();
  const { limit, displayed, timeLeft, resetsAt, pace, tone } = reading;
  const unit = showUsed ? "used" : "left";
  const value = `${displayed}% ${unit}`;
  const details = [
    account,
    pace && timeLeft !== null && `${PACE[pace]} · ${timeLeft}% of the window left`,
    resetsAt !== null && `Resets ${formatResetsIn(resetsAt, now)} · ${upcoming(resetsAt, now, time, formattingLocale)}`,
  ].filter((detail) => !!detail);
  return (
    <TooltipRoot>
      <TooltipTrigger>
        <button
          type="button"
          aria-disabled={!openUsage}
          onClick={() => {
            if (!openUsage) return;
            savePreferences({ ...readPreferences(), metric: DEFAULT_PREFERENCES.metric });
            openUsage();
          }}
          aria-label={[`${limit.label}: ${value}`, ...details].join(". ")}
          className={cn(ROW, !openUsage && "cursor-default")}
        >
          <Icon name={limit.weekly ? "calendar" : "clock"} className="size-4 shrink-0 text-muted" />
          <span className="flex min-w-0 flex-1 items-baseline gap-1.5">
            <span className="truncate">{limit.label}</span>
            {account && <span className="truncate text-xs font-normal text-muted">{account}</span>}
          </span>
          <span className="shrink-0 font-normal text-muted tabular-nums">
            <span className={cn("font-medium", valueColor(tone))}>{displayed}%</span> {unit}
          </span>
        </button>
      </TooltipTrigger>
      <RowTooltip title={`${limit.label}: ${value}`} details={[...details, openUsage && "Open usage"]} />
    </TooltipRoot>
  );
}

export function RowTooltip({
  title,
  details,
}: {
  title: string;
  details: readonly (string | false | null | undefined)[];
}) {
  return (
    <TooltipContent side="left" className="max-w-80 border-border bg-[var(--surface-raised)] px-2 py-1 text-foreground">
      <span className="flex flex-col gap-0.5 text-muted">
        <span className="text-foreground">{title}</span>
        {details.map((detail) => detail && <span key={detail}>{detail}</span>)}
      </span>
    </TooltipContent>
  );
}

/** Rows whose labels, bars and values line up. */
export function UsageRows({ children }: { children: ReactNode }) {
  return <div className="grid grid-cols-[auto_minmax(1.5rem,1fr)_auto] gap-x-3 text-[13px]">{children}</div>;
}

const nearlyFull = (percent: number): Tone => (percent >= 90 ? "error" : percent >= 80 ? "warning" : null);

/** One label, bar and value inside `UsageRows`. Without a `tone` the bar takes the one of how full it is. */
export function UsageRow({
  icon,
  label,
  percent,
  value,
  title,
  details,
  tone = nearlyFull(percent),
}: {
  icon?: ReactNode;
  label: string;
  percent: number;
  value: string;
  title: string;
  details: readonly string[];
  tone?: Tone;
}) {
  return (
    <TooltipRoot>
      <TooltipTrigger>
        <div
          role="meter"
          tabIndex={0}
          aria-label={label}
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={percent}
          aria-valuetext={[title, ...details].join(". ")}
          className={cn(
            "col-span-3 grid h-8 cursor-default grid-cols-subgrid items-center rounded-lg px-2.5 font-normal outline-none",
            HOVER,
          )}
        >
          <span className="flex max-w-32 items-center gap-2.5 font-medium text-foreground/80">
            {icon}
            <span className="truncate">{label}</span>
          </span>
          <span className="relative h-[3px] rounded-full bg-muted/30 dark:bg-muted/20 forced-colors:outline">
            {percent > 0 && (
              <span
                className={cn(
                  "absolute inset-y-0 left-0 rounded-full forced-colors:bg-[Highlight]",
                  tone === "error" ? "bg-danger" : tone === "warning" ? "bg-warning" : "bg-muted",
                )}
                style={{ width: `max(${percent}%, 6px)` }}
              />
            )}
          </span>
          <span
            className={cn(
              "text-end font-medium whitespace-nowrap tabular-nums",
              tone ? valueColor(tone) : "text-foreground/80",
            )}
          >
            {value}
          </span>
        </div>
      </TooltipTrigger>
      <RowTooltip title={title} details={details} />
    </TooltipRoot>
  );
}
