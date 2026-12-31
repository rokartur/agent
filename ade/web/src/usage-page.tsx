import { UsageCredits } from "./usage-credits";
import { QuotaLimits } from "./usage-quota";
// Usage: what the Agent CLI and the agents run here spent over a window, read from their own journals and logs. Cost and
// Tokens show the period; Limits shows what agents last reported about their windows. Nothing here is estimated from
// anything but a record: a request with no price counts its tokens and is shown as unpriced, never as $0.
import { AlertContent, AlertDescription, AlertIcon, AlertRoot, AlertTitle } from "@rokartur/ui/alert";
import { Button, buttonClass } from "@rokartur/ui/button";
import { Checkbox } from "@rokartur/ui/checkbox";
import {
  EmptyStateBody,
  EmptyStateDescription,
  EmptyStateIcon,
  EmptyStateRoot,
  EmptyStateTitle,
} from "@rokartur/ui/empty-state";
import { Popover, PopoverContent, PopoverTrigger } from "@rokartur/ui/popover";
import { SegmentedControlList, SegmentedControlRoot } from "@rokartur/ui/segmented-control";
import { SelectControl, SelectPopup, SelectRoot, SelectTrigger, type SelectOption } from "@rokartur/ui/select";
import { SkeletonPlaceholder } from "@rokartur/ui/skeleton";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { cn } from "cn";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { SettingsIcon } from "./settings-icons";
import { AccessButton, AccessNotice, UsageAccessDialog, UsageAccessQuestion, useUsageAccess } from "./usage-access";
import { UsageChart } from "./usage-chart";
import { ModelDialog, PricesDialog, ShareBar, tokenSegments } from "./usage-dialogs";
import { platformContext } from "./keys-context";
import { usageLimits, usageSummary } from "./usage-ipc";
import { LimitsView } from "./usage-limits";
import { ProviderMark } from "./usage-mark";
import {
  DEFAULT_PREFERENCES,
  METRICS,
  accessFailure,
  WINDOWS,
  failureText,
  formatCount,
  formatPercent,
  formatTokens,
  formatUsd,
  makeWindow,
  merge,
  modelSeries,
  providerLabel,
  providerSlot,
  readPreferences,
  readAliases,
  resolveAliases,
  saveAliases,
  type ModelAliases,
  readPrices,
  resolveShortcut,
  savePreferences,
  savePrices,
  sourceNotes,
  unansweredAgents,
  windowLabel,
  type Merged,
  type Metric,
  type PriceOverrides,
  type ProviderTotals,
  type WindowDays,
} from "./usage-model";
import { ModelTable, SessionTable, TimeTable } from "./usage-tables";
import "./usage-page.css";

type Breakdown = "model" | "time" | "session";
const FIELD =
  'input, textarea, select, [contenteditable="true"], [role="dialog"]:not(.page-modal), [role="alertdialog"], [role="listbox"], [role="menu"], [role="combobox"]';
const TICK_MS = 30_000;
const METRIC_OPTIONS = METRICS.map(({ value, label }) => ({ value, label }));
const WINDOW_OPTIONS = WINDOWS.map(({ days, label }) => ({ value: String(days), label }));

export function UsagePage({ close, openSession }: { close: () => void; openSession: (id: string) => void }) {
  const t = useTranslation();
  const client = useQueryClient();
  const root = useRef<HTMLElement>(null);
  const [preferences, setPreferences] = useState(() => readPreferences());
  const [prices, setPrices] = useState<PriceOverrides>(() => readPrices());
  const [aliases, setAliases] = useState(() => readAliases());
  const targets = useMemo(() => resolveAliases(aliases), [aliases]);
  const [clock, setClock] = useState(() => Date.now());
  const [view, setView] = useState<Breakdown>("model");
  const [model, setModel] = useState<string | null>(null);
  const [pricing, setPricing] = useState<{ initial?: string } | null>(null);
  const [filtering, setFiltering] = useState(false);
  const [managing, setManaging] = useState(false);
  const { query: accessQuery, save: saveAccess, access } = useUsageAccess();
  const { metric, windowDays } = preferences;
  // Nothing is read before the question is answered. An answer that cannot be read leaves the agents off in Rust too,
  // so the page goes on with what needs no consent.
  const asking = access && !access.locked ? unansweredAgents(access) : [];
  const ready = accessQuery.isError || (access !== undefined && asking.length === 0);
  const hidden = useMemo(() => new Set(preferences.hiddenProviders), [preferences.hiddenProviders]);

  const update = useCallback((change: Partial<typeof DEFAULT_PREFERENCES>) => {
    setPreferences((current) => {
      const next = { ...current, ...change };
      savePreferences(next);
      return next;
    });
  }, []);

  useEffect(() => {
    root.current?.focus({ preventScroll: true });
    const timer = window.setInterval(() => setClock(Date.now()), TICK_MS);
    return () => window.clearInterval(timer);
  }, []);

  // The edges move only when an hour or a local day ends, so a tick leaves the query alone until they do.
  const minute = Math.floor(clock / 60_000);
  const span = useMemo(() => makeWindow(windowDays, minute * 60_000), [windowDays, minute]);
  const periods = span.edges.length - 1;
  const summary = useQuery({
    queryKey: ["usage", span.timeZone, windowDays, span.edges[0], span.edges[periods], targets, prices],
    queryFn: () => usageSummary(span.edges, targets, prices),
    enabled: metric !== "limits" && ready,
    staleTime: 30_000,
    refetchInterval: 60_000,
    refetchOnWindowFocus: true,
  });
  const limits = useQuery({
    queryKey: ["usage-limits"],
    queryFn: usageLimits,
    enabled: metric === "limits" && ready,
    staleTime: 15_000,
    refetchInterval: 60_000,
    refetchOnWindowFocus: true,
  });
  const active = metric === "limits" ? limits : summary;
  const busy = active.isFetching;

  const everything = useMemo(
    () => (summary.data ? merge(summary.data, periods, new Set(), prices) : null),
    [summary.data, periods, prices],
  );
  const merged = useMemo(
    () => (summary.data ? merge(summary.data, periods, hidden, prices) : null),
    [summary.data, periods, hidden, prices],
  );
  const allProviders = useMemo(() => (everything?.providers ?? []).map((p) => p.provider), [everything]);

  const refresh = useCallback(() => {
    if (busy) return;
    setClock(Date.now());
    if (metric === "limits") void client.invalidateQueries({ queryKey: ["quota-read"] });
    // The answers too: another window may have changed them.
    void client.invalidateQueries({ queryKey: ["usage-access"] });
    void client.invalidateQueries({ queryKey: [metric === "limits" ? "usage-limits" : "usage"] });
  }, [busy, client, metric]);
  const dialog = model !== null || pricing !== null || managing;

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      const target = event.target instanceof Element ? event.target : null;
      const inField = dialog || filtering || !!target?.closest(FIELD);
      const shortcut = resolveShortcut(
        {
          key: event.key,
          code: event.code,
          mac: platformContext().isMac,
          metaKey: event.metaKey,
          ctrlKey: event.ctrlKey,
          altKey: event.altKey,
          shiftKey: event.shiftKey,
          isComposing: event.isComposing,
          repeat: event.repeat,
          defaultPrevented: event.defaultPrevented,
          inField,
        },
        windowDays,
        metric,
      );
      if (!shortcut) return;
      event.preventDefault();
      if (shortcut.kind === "metric") update({ metric: shortcut.metric });
      else if (shortcut.kind === "window") update({ windowDays: shortcut.days });
      else if (shortcut.kind === "refresh") refresh();
      else close();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [close, dialog, filtering, metric, refresh, update, windowDays]);

  const toggleProvider = (provider: string, shown: boolean) => {
    const next = new Set(hidden);
    if (shown) next.delete(provider);
    else next.add(provider);
    update({ hiddenProviders: [...next].sort() });
  };
  const savePrice = (next: PriceOverrides, mapping: ModelAliases) => {
    saveAliases(mapping);
    setAliases(mapping);
    savePrices(next);
    setPrices(next);
    setPricing(null);
  };
  const chosen = model && merged ? merged.models.find((m) => m.key === model) : undefined;
  const chosenPeriods = useMemo(
    () =>
      chosen && summary.data
        ? modelSeries(summary.data, chosen.key, periods, prices).map((point, index) => ({
            index,
            ...point,
            byProvider: new Map([[chosen.provider, point]]),
          }))
        : [],
    [chosen, summary.data, periods, prices],
  );

  return (
    <section
      ref={root}
      role="region"
      aria-label={t("Usage")}
      tabIndex={-1}
      className="usage-page @container flex min-h-0 flex-1 flex-col bg-background text-foreground outline-none"
    >
      <header className="flex min-h-12 shrink-0 items-start gap-2 border-b border-border py-[5px] pr-2 pl-5">
        <div className="flex min-h-[37px] min-w-0 flex-1 flex-wrap items-center gap-x-3 gap-y-2">
          <div className="min-w-30 flex-1">
            <h1 className="truncate text-sm font-medium">{t("Usage")}</h1>
            <p className="truncate text-xs text-secondary">
              {metric === "limits" ? "Limits agents reported" : windowLabel(span)}
            </p>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            {metric !== "limits" && everything && everything.providers.length > 0 ? (
              <ProviderFilter
                providers={everything.providers}
                all={allProviders}
                hidden={hidden}
                open={filtering}
                onOpenChange={setFiltering}
                onToggle={toggleProvider}
                onReset={() => update({ hiddenProviders: [] })}
                metric={metric}
              />
            ) : null}
            {metric !== "limits" ? (
              <>
                <div className="hidden @lg:block" title="Press [ or ] to change the period">
                  <SegmentedControlRoot
                    label="Period"
                    options={WINDOW_OPTIONS}
                    value={String(windowDays)}
                    onValueChange={(value) => update({ windowDays: Number(value) as WindowDays })}
                  >
                    <SegmentedControlList />
                  </SegmentedControlRoot>
                </div>
                <div className="@lg:hidden">
                  <Pick
                    label="Period"
                    options={WINDOW_OPTIONS}
                    value={String(windowDays)}
                    onChange={(value) => update({ windowDays: Number(value) as WindowDays })}
                  />
                </div>
              </>
            ) : null}
            <div className="hidden @lg:block" title="Press 1, 2 or 3 to change the view">
              <SegmentedControlRoot
                label="Show"
                options={METRIC_OPTIONS}
                value={metric}
                onValueChange={(value) => update({ metric: value as Metric })}
              >
                <SegmentedControlList />
              </SegmentedControlRoot>
            </div>
            <div className="@lg:hidden">
              <Pick
                label="Show"
                options={METRIC_OPTIONS}
                value={metric}
                onChange={(value) => update({ metric: value as Metric })}
              />
            </div>
            {metric !== "limits" && merged ? (
              <Button variant="ghost" size="sm" onClick={() => setPricing({})}>
                Model prices
              </Button>
            ) : null}
            {access ? <AccessButton onClick={() => setManaging(true)} /> : null}
            <Button
              variant="secondary"
              size="sm"
              loading={busy}
              onClick={refresh}
              aria-label={t("Refresh")}
              title="Refresh (R)"
            >
              <span className="flex items-center gap-1.5">
                <Icon name="refresh-cw" />
                <span className="hidden @2xl:inline">{t("Refresh")}</span>
              </span>
            </Button>
          </div>
        </div>
        <div className="flex h-[37px] shrink-0 items-center">
          <Button variant="ghost" size="sm" onClick={close} title={t("Done (Esc)")}>
            <span className="flex items-center gap-1.5">
              <SettingsIcon name="x" className="size-4" />
              {t("Done")}
            </span>
          </Button>
        </div>
      </header>

      <div className="usage-scroll min-h-0 flex-1 overflow-y-auto">
        <div className="mx-auto flex w-full max-w-5xl flex-col gap-6 px-4 py-5 @2xl:px-8">
          {accessQuery.isError ? (
            <Failure text={`Usage access could not be read. ${accessFailure(accessQuery.error)}`} onRetry={refresh} />
          ) : null}
          {access?.notice && asking.length === 0 ? <AccessNotice text={access.notice} /> : null}
          {accessQuery.isPending ? (
            <SkeletonPlaceholder lines={4} label="Loading usage access" />
          ) : asking.length > 0 ? (
            <UsageAccessQuestion
              agents={asking}
              notice={access?.notice}
              saving={saveAccess.isPending}
              error={saveAccess.error}
              onAnswer={(choices) => saveAccess.mutate(choices)}
            />
          ) : metric === "limits" ? (
            <>
              <QuotaLimits />
              <UsageCredits />
              {limits.data ? (
                <>
                  {limits.isError ? (
                    <Failure text={failureText(limits.error, "limits")} onRetry={refresh} kept />
                  ) : null}
                  <LimitsView limits={limits.data} now={clock} openSession={openSession} />
                </>
              ) : limits.isError ? (
                <Unreadable text={failureText(limits.error, "limits")} onRetry={refresh} />
              ) : (
                <SkeletonPlaceholder lines={6} label="Loading limits" />
              )}
            </>
          ) : summary.data && merged && everything ? (
            <>
              {summary.isError ? <Failure text={failureText(summary.error, "usage")} onRetry={refresh} kept /> : null}
              <Overview
                merged={merged}
                hiddenCount={hidden.size}
                empty={everything.totals.records === 0}
                notes={sourceNotes(summary.data)}
                metric={metric}
                view={view}
                onView={setView}
                span={span}
                providers={allProviders}
                now={clock}
                onSelectModel={setModel}
                onSetPrices={() => setPricing({})}
                onShowAll={() => update({ hiddenProviders: [] })}
                openSession={openSession}
              />
            </>
          ) : summary.isError ? (
            <Unreadable text={failureText(summary.error, "usage")} onRetry={refresh} />
          ) : (
            <SkeletonPlaceholder lines={8} label="Loading usage" />
          )}
        </div>
      </div>

      {managing ? <UsageAccessDialog onClose={() => setManaging(false)} /> : null}
      {chosen && merged && summary.data ? (
        <ModelDialog
          model={chosen}
          periods={chosenPeriods}
          providers={allProviders}
          metric={metric === "tokens" ? "tokens" : "cost"}
          window={span}
          onSetPrice={() => {
            setModel(null);
            setPricing({ initial: chosen.model });
          }}
          onClose={() => setModel(null)}
        />
      ) : null}
      {pricing && merged ? (
        <PricesDialog
          models={everything?.models ?? merged.models}
          aliases={aliases}
          prices={prices}
          initial={pricing.initial}
          onSave={savePrice}
          onClose={() => setPricing(null)}
        />
      ) : null}
    </section>
  );
}

function Pick({
  label,
  options,
  value,
  onChange,
}: {
  label: string;
  options: SelectOption[];
  value: string;
  onChange: (value: string) => void;
}) {
  return (
    <SelectRoot label={label} options={options} value={value} onValueChange={onChange}>
      <SelectControl>
        <SelectTrigger aria-label={label} className="w-auto gap-1 px-2" />
        <SelectPopup />
      </SelectControl>
    </SelectRoot>
  );
}

function ProviderFilter({
  providers,
  all,
  hidden,
  open,
  onOpenChange,
  onToggle,
  onReset,
  metric,
}: {
  providers: readonly ProviderTotals[];
  all: readonly string[];
  hidden: ReadonlySet<string>;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onToggle: (provider: string, shown: boolean) => void;
  onReset: () => void;
  metric: Metric;
}) {
  const t = useTranslation();
  const count = all.filter((provider) => !hidden.has(provider)).length;
  return (
    <Popover open={open} onOpenChange={onOpenChange}>
      <PopoverTrigger
        aria-label={`Providers, ${count} of ${all.length} shown`}
        title={t("Choose the providers shown")}
        className={cn(buttonClass({ variant: "secondary", size: "sm" }), "flex items-center gap-1.5")}
      >
        <Icon name="funnel" />
        <span className="hidden @2xl:inline">
          {count === all.length ? t("Providers") : `${count} of ${all.length}`}
        </span>
      </PopoverTrigger>
      <PopoverContent>
        <div className="flex flex-col gap-2.5">
          <p className="text-xs text-secondary">Providers shown in totals, charts and tables</p>
          {all.map((provider) => {
            const row = providers.find((p) => p.provider === provider);
            return (
              <Checkbox
                key={provider}
                checked={!hidden.has(provider)}
                onCheckedChange={(checked) => onToggle(provider, checked)}
                label={providerLabel(provider)}
                description={
                  row
                    ? metric === "tokens"
                      ? `${formatTokens(row.totalTokens)} tokens`
                      : formatUsd(row.costUsd)
                    : undefined
                }
              />
            );
          })}
          {hidden.size > 0 ? (
            <Button variant="ghost" size="sm" onClick={onReset}>
              Show all
            </Button>
          ) : null}
        </div>
      </PopoverContent>
    </Popover>
  );
}

function Failure({ text, onRetry, kept }: { text: string; onRetry: () => void; kept?: boolean }) {
  const t = useTranslation();
  return (
    <AlertRoot tone="warning" role="alert">
      <AlertIcon />
      <AlertContent>
        <AlertTitle>{kept ? "Showing the last read" : "Could not read"}</AlertTitle>
        <AlertDescription>
          {kept ? `${text} The figures below are from the last successful read.` : text}
        </AlertDescription>
      </AlertContent>
      <Button variant="secondary" size="sm" onClick={onRetry}>
        {t("Retry")}
      </Button>
    </AlertRoot>
  );
}

function Unreadable({ text, onRetry }: { text: string; onRetry: () => void }) {
  const t = useTranslation();
  return (
    <EmptyStateRoot>
      <EmptyStateIcon>
        <Icon name="triangle-alert" />
      </EmptyStateIcon>
      <EmptyStateBody>
        <EmptyStateTitle>Usage could not be read</EmptyStateTitle>
        <EmptyStateDescription>{text}</EmptyStateDescription>
        <Button variant="secondary" size="sm" onClick={onRetry}>
          {t("Retry")}
        </Button>
      </EmptyStateBody>
    </EmptyStateRoot>
  );
}

function Overview({
  merged,
  hiddenCount,
  empty,
  notes,
  metric,
  view,
  onView,
  span,
  providers,
  now,
  onSelectModel,
  onSetPrices,
  onShowAll,
  openSession,
}: {
  merged: Merged;
  hiddenCount: number;
  empty: boolean;
  notes: string[];
  metric: Metric;
  view: Breakdown;
  onView: (view: Breakdown) => void;
  span: ReturnType<typeof makeWindow>;
  providers: readonly string[];
  now: number;
  onSelectModel: (key: string) => void;
  onSetPrices: () => void;
  onShowAll: () => void;
  openSession: (id: string) => void;
}) {
  const t = useTranslation();
  const shown: "cost" | "tokens" = metric === "tokens" ? "tokens" : "cost";
  const { totals } = merged;
  const noteList =
    notes.length > 0 ? (
      <ul className="flex flex-col gap-1 text-xs text-secondary" aria-label="About these figures">
        {notes.map((note) => (
          <li key={note} className="flex gap-1.5">
            <Icon name="info" className="mt-0.5" />
            <span>{note}</span>
          </li>
        ))}
      </ul>
    ) : null;

  if (empty || merged.providers.length === 0) {
    const filtered = !empty && hiddenCount > 0;
    return (
      <div className="flex flex-col gap-4">
        <EmptyStateRoot>
          <EmptyStateIcon>
            <Icon name="chart-pie" />
          </EmptyStateIcon>
          <EmptyStateBody>
            <EmptyStateTitle>{filtered ? "Every provider is hidden" : "No usage in this period"}</EmptyStateTitle>
            <EmptyStateDescription>
              {filtered
                ? "Show a provider to see its usage again."
                : "Requests from Agent and from sessions run here appear once an agent replies."}
            </EmptyStateDescription>
            {filtered ? (
              <Button variant="secondary" size="sm" onClick={onShowAll}>
                Show all providers
              </Button>
            ) : null}
          </EmptyStateBody>
        </EmptyStateRoot>
        {noteList}
      </div>
    );
  }

  const cost = totals.unpricedRecords > 0 && totals.unpricedRecords === totals.records;
  const big =
    shown === "cost"
      ? cost
        ? "Unpriced"
        : `${totals.unpricedRecords > 0 ? "≥ " : ""}${formatUsd(totals.costUsd)}`
      : formatTokens(totals.totalTokens);
  const capped = merged.sessionsTotal > merged.sessions.length;

  return (
    <div className="flex flex-col gap-8">
      <div className="grid gap-6 @3xl:grid-cols-[18rem_minmax(0,1fr)]">
        <div className="flex min-w-0 flex-col gap-4">
          <div className="flex flex-col gap-1">
            <p className="text-xs text-secondary">{shown === "cost" ? "Cost, API estimate" : "Tokens"}</p>
            <p
              className="text-3xl font-semibold tracking-tight tabular-nums"
              aria-label={`${shown === "cost" ? t("Cost") : "Tokens"} ${big}`}
            >
              {big}
            </p>
            <p className="text-xs text-secondary">
              {formatCount(merged.sessionsTotal)}
              {merged.sessionsExact ? "" : "+"} {merged.sessionsTotal === 1 ? t("session") : "sessions"} ·{" "}
              {formatCount(totals.records)} requests
            </p>
          </div>
          {totals.unpricedRecords > 0 ? (
            <div className="flex flex-col items-start gap-1.5 rounded-md border border-border bg-surface-muted/40 p-2.5 text-xs text-secondary">
              <p>
                {formatTokens(totals.unpricedTokens)} tokens ({formatPercent(merged.unpricedShare)}) have no price, so
                their cost is unknown, not zero.
              </p>
              <Button variant="ghost" size="sm" onClick={onSetPrices}>
                Set a price
              </Button>
            </div>
          ) : null}
          <ul className="flex flex-col gap-2.5" aria-label={`${shown === "cost" ? t("Cost") : "Tokens"} by provider`}>
            {merged.providers.map((provider) => (
              <ProviderRow
                key={provider.provider}
                row={provider}
                shown={shown}
                slot={providerSlot(provider.provider, providers)}
              />
            ))}
          </ul>
        </div>
        <UsageChart
          periods={merged.periods}
          providers={providers}
          metric={shown}
          window={span}
          title={`${shown === "cost" ? t("Cost") : "Tokens"} per ${span.resolution}`}
        />
      </div>

      <dl
        className="grid grid-cols-2 gap-x-6 gap-y-4 border-y border-border py-4 @xl:grid-cols-3 @3xl:grid-cols-5"
        aria-label="Totals"
      >
        <Total label="Input" value={formatTokens(totals.tokens.uncached_input)} />
        <Total label="Cached input" value={formatTokens(totals.tokens.cached_input)} />
        <Total label="Cache writes" value={formatTokens(totals.tokens.cache_creation)} />
        <Total label="Output" value={formatTokens(totals.tokens.output)} />
        <Total
          label="Cache savings"
          value={totals.savingsUsd === null ? "Unavailable" : formatUsd(totals.savingsUsd)}
        />
      </dl>

      {shown === "tokens" ? (
        <ShareBar title="Tokens by type" segments={tokenSegments(totals.tokens)} />
      ) : (
        <ShareBar
          title="Share of priced spending"
          money
          segments={merged.providers
            .filter((provider) => provider.costUsd > 0)
            .map((provider) => ({
              id: provider.provider,
              label: providerLabel(provider.provider),
              value: provider.costUsd,
              color: `var(--usage-c${providerSlot(provider.provider, providers)})`,
            }))}
        />
      )}

      <section aria-labelledby="usage-breakdown" className="flex flex-col gap-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <h2 id="usage-breakdown" className="text-sm font-medium">
            Breakdown
          </h2>
          <SegmentedControlRoot
            label="Break down by"
            options={[
              { value: "model", label: t("Model") },
              { value: "time", label: span.resolution === "hour" ? "Hour" : "Day" },
              { value: "session", label: t("Session") },
            ]}
            value={view}
            onValueChange={(value) => onView(value as Breakdown)}
          >
            <SegmentedControlList />
          </SegmentedControlRoot>
        </div>
        {view === "model" ? (
          <ModelTable models={byMetric(merged, shown)} metric={shown} providers={providers} select={onSelectModel} />
        ) : view === "time" ? (
          <TimeTable periods={merged.periods} providers={providers} window={span} />
        ) : (
          <>
            <SessionTable rows={merged.sessions} openSession={openSession} now={now} />
            {capped || !merged.sessionsExact ? (
              <p className="text-xs text-secondary">
                Showing {formatCount(merged.sessions.length)} of{" "}
                {merged.sessionsExact
                  ? formatCount(merged.sessionsTotal)
                  : `at least ${formatCount(merged.sessionsTotal)}`}{" "}
                sessions, the largest first.
              </p>
            ) : null}
          </>
        )}
      </section>
      {noteList}
    </div>
  );
}

const byMetric = (merged: Merged, shown: "cost" | "tokens") =>
  merged.models.toSorted((a, b) =>
    shown === "tokens" ? b.totalTokens - a.totalTokens : b.costUsd - a.costUsd || b.totalTokens - a.totalTokens,
  );

function ProviderRow({ row, shown, slot }: { row: ProviderTotals; shown: "cost" | "tokens"; slot: number }) {
  const share = shown === "cost" ? row.costShare : row.tokenShare;
  const unpriced = shown === "cost" && row.unpricedRecords > 0 && row.unpricedRecords === row.records;
  return (
    <li className="flex flex-col gap-1">
      <div className="flex items-center gap-2 text-sm">
        <ProviderMark provider={row.provider} />
        <span className="min-w-0 flex-1 truncate">{providerLabel(row.provider)}</span>
        <span className="shrink-0 tabular-nums">
          {shown === "tokens"
            ? formatTokens(row.totalTokens)
            : unpriced
              ? "Unpriced"
              : `${row.unpricedRecords > 0 ? "≥ " : ""}${formatUsd(row.costUsd)}`}
        </span>
      </div>
      <div className="flex items-center gap-2">
        <div className="usage-meter h-1.5 flex-1 overflow-hidden rounded-full bg-surface-muted" aria-hidden>
          <div
            className="h-full rounded-full"
            style={{ width: `${Math.max(share > 0 ? 2 : 0, share * 100)}%`, background: `var(--usage-c${slot})` }}
          />
        </div>
        <span className="w-10 shrink-0 text-right text-xs text-secondary tabular-nums">
          {unpriced ? "" : formatPercent(share)}
        </span>
      </div>
    </li>
  );
}

function Total({ label, value }: { label: string; value: string }) {
  return (
    <div className={cn("flex min-w-0 flex-col gap-0.5")}>
      <dt className="text-xs text-secondary">{label}</dt>
      <dd className="truncate text-sm font-medium tabular-nums">{value}</dd>
    </div>
  );
}
