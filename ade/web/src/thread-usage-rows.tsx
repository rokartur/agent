// The usage and context rows of the thread details card: a provider that opens to a tile for each window, and a label,
// bar and value in one line. Markup, sizes and behavior are ported from T3 Code (ThreadDetailsUsage.tsx,
// ThreadDetailsSection.tsx and ThreadDetailsControl.tsx at 146d4b69). Copyright (c) 2026 T3 Tools Inc. MIT license in
// public/licenses/t3-code-MIT.txt. The trending glyph is Lucide's (public/licenses/lucide-static.txt).
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import { TooltipContent, TooltipRoot, TooltipTrigger } from "@rokartur/ui/tooltip";
import { cn } from "cn";
import { useEffect, useState, type ReactNode } from "react";
import { GrowingBar } from "./growing-bar";
import { ToolbarGlyph } from "./icon";
import { msg, useLocale, useTranslation } from "./internationalization";
import { useDevicePreferences } from "./settings-store";
import { ProviderMark } from "./usage-mark";
import {
  DEFAULT_PREFERENCES,
  formatResetsIn,
  providerLabel,
  readPreferences,
  savePreferences,
  type Pace,
} from "./usage-model";
import { groupSummary, limitReading, upcoming, type CardLimit, type Reading, type Tone } from "./thread-usage-model";

const PACE: Record<Pace, string> = { ahead: msg("Ahead of pace"), on: msg("On pace"), under: msg("Under pace") };
const MARK_COLOR: Record<string, string> = { anthropic: "text-[#d97757]", antigravity: "text-[#5b87bf]" };
const HOVER = "hover:bg-hover focus-visible:[--focus-outline-offset:-2px]";
const valueColor = (tone: Tone) =>
  tone === "error"
    ? "text-danger"
    : tone === "warning"
      ? "text-warning [:root[data-theme=light]_&]:brightness-85"
      : "text-foreground";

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

const COLLAPSED = "ade:thread-details:collapsed-limits:";
function readCollapsed(id: string): boolean | null {
  try {
    const value = localStorage.getItem(COLLAPSED + id);
    return value === null ? null : value === "1";
  } catch {
    return null;
  }
}
function saveCollapsed(id: string, collapsed: boolean) {
  try {
    localStorage.setItem(COLLAPSED + id, collapsed ? "1" : "0");
  } catch {
    // A blocked store keeps the choice while the card stays open.
  }
}

/** One account's limits. `id` is what the open state is kept by; `account` names a source other than the agent. */
export function LimitGroup({
  id,
  provider,
  account,
  limits,
  openUsage,
}: {
  id: string;
  provider: string;
  account?: string;
  limits: readonly CardLimit[];
  openUsage?: () => void;
}) {
  const t = useTranslation();
  const now = useMinute();
  const { usageLimitsShowUsed: showUsed } = useDevicePreferences();
  const [saved, setSaved] = useState(() => readCollapsed(id));
  const readings = limits.map((limit) => limitReading(limit, now, showUsed)).filter((reading) => reading !== null);
  if (!readings.length) return null;
  const { weekly, shown, overflow } = groupSummary(readings);
  const open = !(saved ?? !!weekly);
  return (
    <Collapsible
      open={open}
      onOpenChange={(next: boolean) => {
        setSaved(!next);
        saveCollapsed(id, !next);
      }}
      className="min-w-0"
    >
      <CollapsibleTrigger
        className={cn(
          "flex h-8 w-full min-w-0 cursor-pointer items-center gap-2.5 rounded-control px-2.5 text-left text-[13px] font-medium whitespace-nowrap text-foreground/80 outline-none press",
          HOVER,
        )}
      >
        <ProviderMark provider={provider} className={cn("size-4 shrink-0", MARK_COLOR[provider])} />
        <span className="flex min-w-0 items-baseline gap-1.5">
          <span className="truncate">{providerLabel(provider)}</span>
          {weekly && !open && <span className="truncate text-xs font-normal text-muted">{t(weekly.limit.label)}</span>}
          {account && <span className="truncate text-xs font-normal text-muted">{account}</span>}
        </span>
        <span className="ms-auto flex shrink-0 items-center gap-2">
          {!open && (
            <span className={cn("flex items-center text-xs tabular-nums", weekly ? "gap-1.5" : "gap-3")}>
              {shown.map(({ limit, displayed, tone }) => (
                <span key={limit.id} className={valueColor(tone)}>
                  {!weekly && <span className="sr-only">{t(limit.label)} </span>}
                  {displayed}%
                </span>
              ))}
              {overflow > 0 && <span className="text-muted">+{overflow}</span>}
              <span className="sr-only">{showUsed ? t("Used") : t("Left")}</span>
            </span>
          )}
          <ToolbarGlyph
            name="chevron-down"
            className={cn(
              "size-4 transition-[rotate] duration-(--duration-spring) ease-spring motion-reduce:transition-none",
              !open && "-rotate-90",
            )}
          />
        </span>
      </CollapsibleTrigger>
      <CollapsiblePanel className="h-(--collapsible-panel-height) overflow-hidden transition-[height] duration-(--duration-spring) ease-spring motion-reduce:transition-none data-ending-style:h-0 data-starting-style:h-0">
        <div className="mx-px flex flex-wrap gap-x-3 gap-y-1 px-2.5 pt-0.5">
          {readings.map((reading) => (
            <LimitTile
              key={reading.limit.id}
              reading={reading}
              now={now}
              showUsed={showUsed}
              account={account}
              openUsage={openUsage}
            />
          ))}
        </div>
      </CollapsiblePanel>
    </Collapsible>
  );
}

function LimitTile({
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
  const t = useTranslation();
  const { time, formattingLocale } = useLocale();
  const { limit, displayed, tick, timeLeft, resetsAt, pace, ahead, tone } = reading;
  const label = t(limit.label);
  const title = showUsed
    ? t("{name}: {percent}% used", { name: label, percent: displayed })
    : t("{name}: {percent}% left", { name: label, percent: displayed });
  const details = [
    account,
    pace && timeLeft !== null && `${t(PACE[pace])} · ${t("{percent}% of the window left", { percent: timeLeft })}`,
    resetsAt !== null &&
      `${t("Resets {time}", { time: formatResetsIn(resetsAt, now, t) })} · ${upcoming(resetsAt, now, time, formattingLocale, t)}`,
  ].filter((detail) => !!detail);
  const wide = label.length > 9 || label.includes("·");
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
          aria-label={[title, ...details].join(". ")}
          className={cn(
            "relative isolate flex min-h-8 min-w-[min(7rem,100%)] grow items-center justify-between gap-1 rounded-md px-2 py-1 text-left text-xs text-foreground/80 outline-none hover:text-foreground active:bg-black/[0.06] dark:active:bg-white/[0.12]",
            HOVER,
            !openUsage && "cursor-default",
            wide ? "basis-full" : "basis-[45%]",
          )}
        >
          <span
            aria-hidden
            className="pointer-events-none absolute inset-0 -z-10 overflow-hidden rounded-[inherit] bg-foreground/[0.035] dark:bg-foreground/[0.055]"
          >
            <GrowingBar
              percent={displayed}
              className={cn(
                "absolute inset-y-0 start-0 origin-left rtl:origin-right",
                tone === "error" ? "bg-danger/15" : tone === "warning" ? "bg-warning/15" : "bg-foreground/10",
              )}
            />
            {tick !== null && (
              <span
                className="absolute inset-y-[5px] w-px bg-foreground/50"
                style={{ insetInlineStart: `clamp(3px, ${tick}%, calc(100% - 4px))` }}
              />
            )}
          </span>
          <span className="min-w-0 wrap-anywhere">{label}</span>
          <span className={cn("inline-flex shrink-0 items-center gap-0.5 font-medium tabular-nums", valueColor(tone))}>
            {ahead && <TrendingUp />}
            {displayed}%
          </span>
        </button>
      </TooltipTrigger>
      <RowTooltip title={title} details={[...details, openUsage && t("Open usage")]} />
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
    <TooltipContent side="left" className="max-w-80">
      <span className="flex flex-col gap-0.5 text-muted">
        <span className="text-foreground">{title}</span>
        {details.map((detail) => detail && <span key={detail}>{detail}</span>)}
      </span>
    </TooltipContent>
  );
}

function TrendingUp() {
  return (
    <svg
      aria-hidden
      viewBox="0 0 24 24"
      className="size-3"
      fill="none"
      stroke="currentColor"
      strokeWidth={2}
      strokeLinecap="round"
      strokeLinejoin="round"
    >
      <path d="M16 7h6v6" />
      <path d="m22 7-8.5 8.5-5-5L2 17" />
    </svg>
  );
}

/** Rows whose labels, bars and values line up. */
export function UsageRows({ children }: { children: ReactNode }) {
  return <div className="grid grid-cols-[auto_minmax(3rem,1fr)_auto] gap-x-3 text-xs">{children}</div>;
}

const nearlyFull = (percent: number): Tone => (percent >= 90 ? "error" : percent >= 80 ? "warning" : null);

/** One label, bar and value inside `UsageRows`. Without a `tone` the bar takes the one of how full it is. */
export function UsageRow({
  label,
  percent,
  mark,
  value,
  title,
  details,
  tone = nearlyFull(percent),
}: {
  label: string;
  percent: number;
  /** Percent of the bar where something happens, as compacting does to a context. */
  mark?: number;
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
            "group/row col-span-3 grid h-6 cursor-default grid-cols-subgrid items-center rounded-control px-2.5 font-normal outline-none",
            HOVER,
          )}
        >
          <span className="max-w-28 truncate text-muted group-hover/row:text-foreground">{label}</span>
          <span className="relative h-[3px] rounded-full bg-muted/30 dark:bg-muted/20 forced-colors:outline">
            {percent > 0 && (
              <GrowingBar
                percent={percent}
                className={cn(
                  "absolute inset-y-0 left-0 origin-left rounded-full forced-colors:bg-[Highlight]",
                  tone === "error" ? "bg-danger" : tone === "warning" ? "bg-warning" : "bg-muted",
                )}
                style={{ width: `max(${percent}%, 6px)` }}
              />
            )}
            {mark !== undefined && (
              <span
                aria-hidden
                className="absolute -top-[3px] h-[9px] w-px -translate-x-1/2 bg-foreground/75"
                style={{ left: `clamp(0.5px, ${mark}%, calc(100% - 0.5px))` }}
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
