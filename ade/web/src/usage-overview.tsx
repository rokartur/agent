// Cost and Tokens, after T3 Code's UsagePage.tsx (MIT): the total with a row per provider, the chart, the totals, the
// split and the breakdown. A request without a price counts its tokens and is said to be unpriced, never $0.
import { Button } from "@rokartur/ui/button";
import {
  EmptyStateBody,
  EmptyStateDescription,
  EmptyStateIcon,
  EmptyStateRoot,
  EmptyStateTitle,
} from "@rokartur/ui/empty-state";
import { Popover, PopoverContent, PopoverTrigger } from "@rokartur/ui/popover";
import { SegmentedControlList, SegmentedControlRoot } from "@rokartur/ui/segmented-control";
import { cn } from "cn";
import { useState } from "react";
import { Icon } from "./icon";
import { useLocale, useTranslation } from "./internationalization";
import { UsageChart } from "./usage-chart";
import { ProviderMark } from "./usage-mark";
import {
  byCost,
  byTokens,
  formatCount,
  formatPercent,
  formatTokens,
  formatUsd,
  providerLabel,
  type Merged,
  type ProviderTotals,
  type UsageWindow,
} from "./usage-model";
import { ShareBar, tokenSegments } from "./usage-share-bar";
import { ModelTable, SessionTable, TimeTable } from "./usage-tables";

type Shown = "cost" | "tokens";
type Breakdown = "model" | "time" | "session";

type Props = {
  merged: Merged;
  shown: Shown;
  span: UsageWindow;
  colors: ReadonlyMap<string, string>;
  /** Another period is being read and these are the figures of the one before. */
  kept: boolean;
  now: number;
  notes: readonly string[];
  selectModel: (key: string) => void;
  setPrices: () => void;
  openSession: (id: string) => void;
};

const TITLES = {
  hour: { cost: "Hourly cost", tokens: "Hourly processed tokens" },
  day: { cost: "Daily cost", tokens: "Daily processed tokens" },
} as const;

export function UsageOverview(props: Props) {
  const { merged, shown, span, colors, kept, notes, setPrices } = props;
  const { translate: t, formattingLocale } = useLocale();
  const providers = merged.providers.map(({ provider }) => provider);
  const amount = (row: ProviderTotals) => (shown === "cost" ? row.costUsd : row.totalTokens);
  const title = t(TITLES[span.resolution][shown]);
  return (
    <div
      aria-busy={kept}
      className={cn(
        "flex flex-col gap-6 transition-opacity duration-(--duration-standard)",
        kept && "opacity-40 delay-150",
      )}
    >
      <section className="grid gap-6 lg:grid-cols-[minmax(0,18rem)_minmax(0,1fr)]">
        <div className="flex min-w-0 flex-col gap-5">
          <Headline merged={merged} shown={shown} setPrices={setPrices} />
          {merged.providers
            .toSorted((a, b) => amount(b) - amount(a))
            .map((row) => (
              <ProviderRow key={row.provider} row={row} shown={shown} color={colors.get(row.provider)!} />
            ))}
        </div>
        <div className="flex min-w-0 flex-col gap-3">
          <h2 className="text-sm font-medium">{title}</h2>
          <UsageChart
            periods={merged.periods}
            providers={providers}
            colors={colors}
            metric={shown}
            window={span}
            title={title}
          />
        </div>
      </section>
      <Totals merged={merged} />
      <section className="grid gap-x-12 gap-y-8 lg:grid-cols-2">
        {shown === "tokens" ? (
          <ShareBar
            title={t("Tokens by type")}
            segments={tokenSegments(merged.totals.tokens, t)}
            format={(value) => formatTokens(value, formattingLocale)}
          />
        ) : (
          <ShareBar
            title={t("Cost by provider")}
            segments={merged.providers.map((row) => ({
              label: providerLabel(row.provider),
              value: row.costUsd,
              color: colors.get(row.provider)!,
            }))}
            format={(value) => formatUsd(value, formattingLocale)}
          />
        )}
      </section>
      <BreakdownSection {...props} providers={providers} />
      <Notes notes={notes} />
    </div>
  );
}

/** The figures of a period nothing was spent in, or of one where every provider is hidden. */
export function UsageEmpty({
  filtered,
  notes,
  showAll,
}: {
  filtered: boolean;
  notes: readonly string[];
  showAll: () => void;
}) {
  const t = useTranslation();
  return (
    <div className="flex flex-col gap-4">
      <EmptyStateRoot>
        <EmptyStateIcon>
          <Icon name="chart-pie" />
        </EmptyStateIcon>
        <EmptyStateBody>
          <EmptyStateTitle>
            {filtered ? t("Every provider is hidden") : t("No activity in this window.")}
          </EmptyStateTitle>
          <EmptyStateDescription>
            {filtered
              ? t("Show a provider to see its usage again.")
              : t("Requests from Agent and from threads run here appear once an agent replies.")}
          </EmptyStateDescription>
          {filtered && (
            <Button variant="secondary" size="sm" onClick={showAll}>
              {t("Show all providers")}
            </Button>
          )}
        </EmptyStateBody>
      </EmptyStateRoot>
      <Notes notes={notes} />
    </div>
  );
}

function Notes({ notes }: { notes: readonly string[] }) {
  const t = useTranslation();
  if (notes.length === 0) return null;
  return (
    <ul className="flex flex-col gap-1 text-xs text-muted" aria-label={t("About these figures")}>
      {notes.map((note) => (
        <li key={note}>{note}</li>
      ))}
    </ul>
  );
}

function useSessionCount() {
  const { translate: t, formattingLocale } = useLocale();
  return (total: number, exact = true) =>
    t(total === 1 && exact ? "{count} session" : "{count} sessions", {
      count: formatCount(total, formattingLocale) + (exact ? "" : "+"),
    });
}

/** A cost some requests are missing from is the least it can be; one all of them are missing from is unknown. */
function useCost() {
  const { translate: t, formattingLocale } = useLocale();
  return ({ costUsd, unpricedRecords, records }: Pick<ProviderTotals, "costUsd" | "unpricedRecords" | "records">) => {
    if (unpricedRecords > 0 && unpricedRecords === records) return t("Unpriced");
    return `${unpricedRecords > 0 ? "≥ " : ""}${formatUsd(costUsd, formattingLocale)}`;
  };
}

function Headline({ merged, shown, setPrices }: { merged: Merged; shown: Shown; setPrices: () => void }) {
  const { translate: t, formattingLocale } = useLocale();
  const sessions = useSessionCount();
  const cost = useCost();
  const { totals } = merged;
  return (
    <div className="flex flex-col gap-1">
      <p className="text-4xl font-semibold tabular-nums">
        {shown === "cost" ? cost(totals) : formatTokens(totals.totalTokens, formattingLocale)}
      </p>
      <p className="inline-flex items-center gap-1 text-xs text-muted">
        <span>
          {sessions(merged.sessionsTotal, merged.sessionsExact)}
          {shown === "cost" && ` · ${t("API estimate")}`}
        </span>
        {shown === "cost" && totals.unpricedRecords > 0 && (
          <Popover openOnHover>
            <PopoverTrigger
              aria-label={t("Unpriced usage details")}
              className="inline-flex items-center rounded-sm hover:text-foreground"
            >
              <Icon name="info" className="size-3" />
            </PopoverTrigger>
            <PopoverContent side="top" className="flex max-w-64 flex-col items-start gap-2 text-xs">
              {t("API estimate excludes {share} unpriced records.", {
                share: formatPercent(totals.unpricedRecords / totals.records, formattingLocale),
              })}
              <Button variant="secondary" size="sm" onClick={setPrices}>
                {t("Set price")}
              </Button>
            </PopoverContent>
          </Popover>
        )}
      </p>
    </div>
  );
}

function ProviderRow({ row, shown, color }: { row: ProviderTotals; shown: Shown; color: string }) {
  const { translate: t, formattingLocale } = useLocale();
  const sessions = useSessionCount();
  const cost = useCost();
  const tokens = formatTokens(row.totalTokens, formattingLocale);
  return (
    <div className="flex flex-col gap-1">
      <dl className="flex items-baseline justify-between gap-4">
        <dt className="flex min-w-0 items-center gap-2 text-sm">
          <span aria-hidden className="size-2 shrink-0 rounded-full" style={{ background: color }} />
          <ProviderMark provider={row.provider} className="size-4" />
          <span className="flex min-w-0 items-baseline gap-1.5">
            <span className="truncate">{providerLabel(row.provider)}</span>
            <span className="shrink-0 text-[11px] whitespace-nowrap text-muted tabular-nums">
              {sessions(row.sessions)}
            </span>
          </span>
        </dt>
        <dd className="shrink-0 text-sm font-medium tabular-nums">{shown === "cost" ? cost(row) : tokens}</dd>
      </dl>
      <p className="text-xs text-muted">
        {shown === "cost"
          ? t("{share} of cost · {tokens} tokens", { share: formatPercent(row.costShare, formattingLocale), tokens })
          : t("{share} of tokens · {cost}", {
              share: formatPercent(row.tokenShare, formattingLocale),
              cost: cost(row),
            })}
      </p>
    </div>
  );
}

function Totals({ merged: { totals } }: { merged: Merged }) {
  const { translate: t, formattingLocale } = useLocale();
  const { uncached_input, cached_input, output } = totals.tokens;
  const figures = [
    { label: t("Processed tokens"), value: formatTokens(totals.totalTokens, formattingLocale) },
    { label: t("Cached input"), value: formatTokens(cached_input, formattingLocale) },
    { label: t("Uncached input"), value: formatTokens(uncached_input, formattingLocale) },
    { label: t("Output"), value: formatTokens(output, formattingLocale) },
    {
      label: t("Cache savings"),
      value: totals.savingsUsd === null ? t("Unavailable") : formatUsd(totals.savingsUsd, formattingLocale),
    },
  ];
  return (
    <section className="flex flex-col gap-2">
      <h2 className="text-sm font-medium">{t("Totals")}</h2>
      <dl className="grid grid-cols-2 gap-x-6 gap-y-4 py-1 md:grid-cols-5">
        {figures.map(({ label, value }) => (
          <div key={label} className="flex min-w-0 flex-col gap-0.5">
            <dt className="text-xs text-muted">{label}</dt>
            <dd className="text-base font-medium tabular-nums">{value}</dd>
          </div>
        ))}
      </dl>
    </section>
  );
}

function BreakdownSection({
  merged,
  shown,
  span,
  colors,
  providers,
  now,
  selectModel,
  openSession,
}: Props & { providers: readonly string[] }) {
  const t = useTranslation();
  const [view, setView] = useState<Breakdown>("model");
  return (
    <section aria-labelledby="usage-breakdown" className="flex flex-col gap-3">
      <div className="flex items-center justify-between gap-3">
        <h2 id="usage-breakdown" className="text-sm font-medium">
          {t("Breakdown")}
        </h2>
        <SegmentedControlRoot
          label={t("Usage breakdown")}
          options={[
            { value: "model", label: t("Model") },
            { value: "time", label: span.resolution === "hour" ? t("Hour") : t("Day") },
            { value: "session", label: t("Session") },
          ]}
          value={view}
          onValueChange={(value) => setView(value as Breakdown)}
        >
          <SegmentedControlList />
        </SegmentedControlRoot>
      </div>
      {view === "model" && (
        <ModelTable
          models={shown === "tokens" ? byTokens(merged.models) : byCost(merged.models)}
          metric={shown}
          colors={colors}
          select={selectModel}
        />
      )}
      {view === "time" && <TimeTable periods={merged.periods} providers={providers} window={span} />}
      {view === "session" && (
        <>
          <SessionTable rows={merged.sessions} openSession={openSession} now={now} />
          <CappedSessions merged={merged} />
        </>
      )}
    </section>
  );
}

function CappedSessions({ merged }: { merged: Merged }) {
  const { translate: t, formattingLocale } = useLocale();
  const { sessions, sessionsTotal, sessionsExact } = merged;
  if (sessionsExact && sessionsTotal <= sessions.length) return null;
  return (
    <p className="text-xs text-muted">
      {t("The {count} largest of {total} sessions.", {
        count: formatCount(sessions.length, formattingLocale),
        total: formatCount(sessionsTotal, formattingLocale) + (sessionsExact ? "" : "+"),
      })}
    </p>
  );
}
