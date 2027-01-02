// T3 Code's pooled limits: per provider one card for each window, its bar cut into a segment per account. The segments
// share one popover, which says what an agent reported and when.
import { Badge } from "@rokartur/ui/badge";
import { Button } from "@rokartur/ui/button";
import { Popover, PopoverContent, PopoverTrigger } from "@rokartur/ui/popover";
import { createPopoverController } from "@ui-sdk/react/popover";
import { cn } from "cn";
import { useState, type CSSProperties, type ReactNode } from "react";
import type { UsageLimitGroup } from "./bindings";
import { GrowingBar } from "./growing-bar";
import { Icon } from "./icon";
import { msg, useLocale, useTranslation } from "./internationalization";
import { useDevicePreferences } from "./settings-store";
import { upcoming } from "./thread-usage-model";
import { Tip } from "./tooltip";
import { ProviderMark } from "./usage-mark";
import {
  REPORT_STALE_MS,
  formatAgo,
  formatResetsIn,
  limitDisplay,
  providerColors,
  providerLabel,
  windowTitle,
  type LimitPool,
  type LimitPoolWindow,
  type LimitSegment,
  type Pace,
} from "./usage-model";

const PACE = {
  ahead: { label: msg("Ahead of pace: spending faster than the window elapses"), icon: "trending-up" },
  on: { label: msg("On pace with the window"), icon: "gauge" },
  under: { label: msg("Under pace: headroom left for the rest of the window"), icon: "trending-down" },
} as const;

type SharedPopover = ReturnType<typeof createPopoverController<string>>;
type OpenSession = (id: string) => void;

const accountName = (group: UsageLimitGroup) => group.account || providerLabel(group.provider);
/** An even pace, as the share of the bar it has reached. */
const evenPace = (elapsed: number, showUsed: boolean) => Math.round((showUsed ? elapsed : 1 - elapsed) * 100);

export function LimitPools({
  pools,
  now,
  openSession,
}: {
  pools: readonly LimitPool[];
  now: number;
  openSession: OpenSession;
}) {
  const [popover] = useState(() => createPopoverController<string>());
  const colors = providerColors(pools.map((pool) => pool.provider));
  const segments = new Map(
    pools.flatMap((pool) => pool.windows.flatMap((window) => window.segments)).map((each) => [each.key, each]),
  );
  return (
    <>
      {pools.map((pool) => (
        <section key={pool.provider} aria-label={providerLabel(pool.provider)} className="flex flex-col gap-3">
          <PoolHeading pool={pool} now={now} />
          {pool.windows.map((window) => (
            <WindowCard
              key={window.window}
              pool={window}
              accounts={pool.accounts.length}
              color={window.outdated ? "var(--text-muted)" : colors.get(pool.provider)!}
              now={now}
              popover={popover}
            />
          ))}
          {pool.accounts
            .filter((group) => group.windows.every((window) => window.used === null))
            .map((group) => (
              <div key={group.session + group.account} className="rounded-control border border-border/60 p-4 text-xs">
                <Account group={group} now={now} openSession={openSession}>
                  <StateOnly />
                </Account>
              </div>
            ))}
        </section>
      ))}
      <Popover controller={popover} openOnHover>
        <PopoverContent side="top" align="center" className="text-xs">
          {({ payload }) => {
            const segment = segments.get(String(payload));
            return segment && <SegmentDetails segment={segment} now={now} openSession={openSession} />;
          }}
        </PopoverContent>
      </Popover>
    </>
  );
}

function StateOnly() {
  const t = useTranslation();
  return <p className="text-muted">{t("The agent named no window, only its state.")}</p>;
}

function PoolHeading({ pool, now }: { pool: LimitPool; now: number }) {
  const t = useTranslation();
  const newest = Math.max(...pool.accounts.map((group) => group.observed_at));
  return (
    <div className="flex items-center gap-2">
      <h2 className="flex items-center gap-2 text-sm font-medium">
        <ProviderMark provider={pool.provider} className="size-4" />
        {providerLabel(pool.provider)}
      </h2>
      {pool.accounts.some((group) => group.reached) && <Badge tone="danger">{t("Limit reached")}</Badge>}
      <span className={cn("ms-auto text-xs", now - newest > REPORT_STALE_MS ? "text-warning" : "text-muted")}>
        {t("Reported {time}", { time: formatAgo(newest, now, t) })}
      </span>
    </div>
  );
}

type CardProps = { pool: LimitPoolWindow; accounts: number; color: string; now: number; popover: SharedPopover };

function WindowCard(props: CardProps) {
  const t = useTranslation();
  const { usageLimitsShowUsed: showUsed } = useDevicePreferences();
  const { pool, accounts, now } = props;
  return (
    <div className="grid items-center gap-x-6 gap-y-3 rounded-control border border-border/60 p-4 md:grid-cols-[11rem_minmax(0,1fr)]">
      <div className="flex flex-col gap-1">
        <span className="text-sm font-medium">{windowTitle(pool.window, t)}</span>
        <span className="flex items-baseline gap-2">
          <span className={cn("text-3xl font-semibold tabular-nums", pool.outdated && "text-muted line-through")}>
            {limitDisplay(pool.used, showUsed).percent}%
          </span>
          <span className="inline-flex items-center gap-2 text-sm text-muted">
            {showUsed ? t("used") : t("left")}
            {pool.pace && <PaceIcon pace={pool.pace} />}
          </span>
        </span>
        {pool.refill && accounts > 1 && (
          <span className="text-xs text-muted tabular-nums">
            <span className="font-medium text-foreground">↻ +{pool.refill.percent}%</span>{" "}
            {formatResetsIn(pool.refill.at, now, t)}
          </span>
        )}
      </div>
      <PoolBar {...props} />
    </div>
  );
}

function PaceIcon({ pace }: { pace: Pace }) {
  const label = useTranslation()(PACE[pace].label);
  return (
    <Tip label={label}>
      <span role="img" aria-label={label} className="inline-flex">
        <Icon name={PACE[pace].icon} className="size-3.5" />
      </span>
    </Tip>
  );
}

function PoolBar({ pool, accounts, color, now, popover }: CardProps) {
  return (
    <div className="@container/pool min-w-0">
      <div className="grid gap-1" style={{ gridTemplateColumns: `repeat(${accounts}, minmax(0, 1fr))` }}>
        {pool.segments.map((segment) => (
          <Segment key={segment.key} segment={segment} named={accounts > 1} color={color} now={now} popover={popover} />
        ))}
        {pool.segments.map((segment) => (
          <LegendRow key={segment.key} segment={segment} color={color} now={now} popover={popover} />
        ))}
      </div>
    </div>
  );
}

type SegmentProps = { segment: LimitSegment; color: string; now: number; popover: SharedPopover };

function Segment({ segment, named, color, now, popover }: SegmentProps & { named: boolean }) {
  const t = useTranslation();
  const { usageLimitsShowUsed: showUsed } = useDevicePreferences();
  const { group, state, column } = segment;
  const { percent } = limitDisplay(state.used, showUsed);
  const even = state.elapsed === null ? null : evenPace(state.elapsed, showUsed);
  const refill = refillIn(segment, now);
  const label = [
    t(showUsed ? "{name}: {percent}% used" : "{name}: {percent}% left", { name: accountName(group), percent }),
    state.kind === "live" && t("Resets {time}", { time: formatResetsIn(state.resetsAt!, now, t) }),
    state.elapsed !== null && t("{timeLeft}% of the window left", { timeLeft: evenPace(state.elapsed, false) }),
    state.kind === "reset" && t(OUTDATED),
  ].filter(Boolean);
  return (
    <PopoverTrigger
      controller={popover}
      payload={segment.key}
      aria-label={label.join(", ")}
      style={{ gridColumn: column, gridRow: 1 }}
      className="relative h-5 min-w-0 rounded-md bg-surface-muted text-start data-open:ring-1 data-open:ring-border data-open:ring-inset @2xl/pool:h-8"
    >
      <span aria-hidden className="absolute inset-0 overflow-hidden rounded-md">
        <GrowingBar
          percent={percent}
          className="absolute inset-y-0 left-0 origin-left rounded-md opacity-35"
          style={{ background: color }}
        />
        {segment.restores > 0 && (
          <GrowingBar
            percent={state.used}
            className={cn("absolute inset-y-0 opacity-20", showUsed ? "origin-left" : "origin-right")}
            style={{ ...hatch(color), [showUsed ? "left" : "right"]: 0 }}
          />
        )}
        {even !== null && <PaceMark at={even} full={!named} />}
      </span>
      <span
        aria-hidden
        className="absolute inset-0 flex items-center justify-center text-[10px] leading-none font-semibold text-foreground/80 tabular-nums @2xl/pool:hidden"
      >
        {column}
      </span>
      <span
        aria-hidden
        className="relative hidden h-full min-w-0 items-center gap-1.5 overflow-hidden px-2 text-xs @2xl/pool:flex"
      >
        {named && <span className="min-w-0 truncate font-medium">{accountName(group)}</span>}
        {named && <span className="shrink-0 font-semibold tabular-nums">{percent}%</span>}
        {refill && (
          <span
            className={cn(
              "truncate rounded-sm bg-background/85 px-1.5 py-0.5 text-[11px] leading-3.5 tabular-nums",
              // Over the half the pace mark is not in.
              !named && even !== null && even > 50 ? "me-auto" : "ms-auto",
            )}
          >
            {refill}
          </span>
        )}
      </span>
    </PopoverTrigger>
  );
}

const OUTDATED = msg("This window reset after the report, so its percent is out of date.");

const refillIn = ({ state }: LimitSegment, now: number) =>
  state.kind === "live" ? `↻ ${formatResetsIn(state.resetsAt!, now).replace("in ", "")}` : "";

/** A 45 degree gradient repeats every 5√2 px and draws some stripes thinner. A tile of whole pixels does not. */
const hatch = (color: string): CSSProperties => ({
  backgroundImage: `repeating-linear-gradient(135deg, transparent 0 1px, ${color} 1px 2px, transparent 2px 50%)`,
  backgroundSize: "7px 7px",
});

/** Where an even pace is by now. Its middle stays clear when the bar carries a name. */
function PaceMark({ at, full }: { at: number; full: boolean }) {
  const end = "flex h-1 justify-center bg-background @2xl/pool:h-1.5";
  return (
    <span
      className="absolute inset-y-0 flex w-1.5 -translate-x-1/2 flex-col justify-between"
      style={{ left: `clamp(3px, ${at}%, calc(100% - 3px))` }}
    >
      <span
        className={cn(end, "rounded-b-[2px] pb-px", full && "@2xl/pool:h-full @2xl/pool:rounded-none @2xl/pool:py-0.5")}
      >
        <span className="w-0.5 rounded-full bg-foreground" />
      </span>
      <span className={cn(end, "rounded-t-[2px] pt-px", full && "@2xl/pool:hidden")}>
        <span className="w-0.5 rounded-full bg-foreground" />
      </span>
    </span>
  );
}

/** Under a narrow bar: the account behind each number. */
function LegendRow({ segment, color, now, popover }: SegmentProps) {
  const { usageLimitsShowUsed: showUsed } = useDevicePreferences();
  return (
    <PopoverTrigger
      controller={popover}
      payload={segment.key}
      style={{ gridColumn: "1 / -1", gridRow: segment.column + 1 }}
      className="flex h-7 min-w-0 items-center gap-1.5 rounded-md px-1.5 text-xs hover:bg-surface-muted @2xl/pool:hidden"
    >
      <span className="relative inline-flex size-4 shrink-0 items-center justify-center text-[10px] leading-none font-semibold tabular-nums">
        <span aria-hidden className="absolute inset-0 rounded-sm opacity-35" style={{ background: color }} />
        <span className="relative">{segment.column}</span>
      </span>
      <span className="min-w-0 truncate font-medium">{accountName(segment.group)}</span>
      <span className="shrink-0 font-semibold tabular-nums">{limitDisplay(segment.state.used, showUsed).percent}%</span>
      <span className="ms-auto shrink-0 text-[11px] text-muted tabular-nums">{refillIn(segment, now)}</span>
    </PopoverTrigger>
  );
}

function SegmentDetails({
  segment,
  now,
  openSession,
}: {
  segment: LimitSegment;
  now: number;
  openSession: OpenSession;
}) {
  const { translate: t, time, formattingLocale } = useLocale();
  const { usageLimitsShowUsed: showUsed } = useDevicePreferences();
  const { group, state, restores } = segment;
  return (
    <div className="w-72 max-w-[calc(100vw-3rem)]">
      <Account group={group} now={now} openSession={openSession}>
        <dl className="flex flex-col gap-1 border-t border-border/60 pt-2.5">
          <Fact label={showUsed ? t("Used") : t("Left")}>{limitDisplay(state.used, showUsed).percent}%</Fact>
          {state.kind === "live" && (
            <Fact label={t("Resets")}>
              {upcoming(state.resetsAt!, now, time, formattingLocale)} · {formatResetsIn(state.resetsAt!, now, t)}
            </Fact>
          )}
          {state.elapsed !== null && (
            <Fact label={t("Even pace")}>
              {t(showUsed ? "{percent}% used by now" : "{percent}% left by now", {
                percent: evenPace(state.elapsed, showUsed),
              })}
            </Fact>
          )}
          {restores > 0 && <Fact label={t("Restores")}>{t("+{percent}% of pool", { percent: restores })}</Fact>}
        </dl>
        {state.kind !== "live" && (
          <p className="text-muted">{t(state.kind === "reset" ? OUTDATED : "The agent gave no reset time.")}</p>
        )}
      </Account>
    </div>
  );
}

function Account({
  group,
  now,
  openSession,
  children,
}: {
  group: UsageLimitGroup;
  now: number;
  openSession: OpenSession;
  children: ReactNode;
}) {
  const t = useTranslation();
  return (
    <div className="flex flex-col gap-2.5">
      <div className="flex min-w-0 items-center gap-2 text-sm font-medium">
        <ProviderMark provider={group.provider} className="size-4" />
        <span className="truncate">{accountName(group)}</span>
        {group.reached && <Badge tone="danger">{t("Limit reached")}</Badge>}
      </div>
      <dl className="flex flex-col gap-1 border-t border-border/60 pt-2.5">
        <Fact label={t("Reported")}>{formatAgo(group.observed_at, now, t)}</Fact>
        {group.title && <Fact label={t("Via")}>{group.title}</Fact>}
        {group.credits && <Fact label={t("Credits")}>{group.credits}</Fact>}
      </dl>
      {children}
      {group.session && (
        <Button size="sm" variant="secondary" className="self-start" onClick={() => openSession(group.session)}>
          {t("Open thread")}
        </Button>
      )}
    </div>
  );
}

function Fact({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="grid grid-cols-[4.5rem_minmax(0,1fr)] gap-x-3">
      <dt className="text-muted">{label}</dt>
      <dd className="min-w-0 wrap-break-word tabular-nums">{children}</dd>
    </div>
  );
}
