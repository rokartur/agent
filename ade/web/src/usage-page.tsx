// Usage: what the Agent CLI and the agents run here spent over a window, read from their own journals and logs. Cost and
// Tokens show the period; Limits shows what agents last reported about their windows. Nothing here is estimated from
// anything but a record: a request with no price counts its tokens and is shown as unpriced, never as $0.
import { AlertContent, AlertDescription, AlertIcon, AlertRoot, AlertTitle } from "@rokartur/ui/alert";
import { Button } from "@rokartur/ui/button";
import {
  EmptyStateBody,
  EmptyStateDescription,
  EmptyStateIcon,
  EmptyStateRoot,
  EmptyStateTitle,
} from "@rokartur/ui/empty-state";
import { keepPreviousData, useQuery, useQueryClient } from "@tanstack/react-query";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { UsageLimits } from "./bindings";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { platformContext } from "./keys-context";
import { AccessNotice, UsageAccessDialog, UsageAccessQuestion, useUsageAccess } from "./usage-access";
import { UsageCredits } from "./usage-credits";
import { ModelDialog, PricesDialog } from "./usage-dialogs";
import { UsageHeader } from "./usage-header";
import { usageLimits, usageSummary } from "./usage-ipc";
import { LimitsView } from "./usage-limits";
import {
  accessFailure,
  failureText,
  makeWindow,
  merge,
  modelSeries,
  providerColors,
  readAliases,
  readPreferences,
  readPrices,
  resolveAliases,
  resolveShortcut,
  saveAliases,
  savePreferences,
  savePrices,
  sourceNotes,
  unansweredAgents,
  type ModelAliases,
  type Preferences,
  type PriceOverrides,
} from "./usage-model";
import { UsageEmpty, UsageOverview } from "./usage-overview";
import { QuotaLimits } from "./usage-quota";
import { LimitsSkeleton, UsageSkeleton } from "./usage-skeleton";

const FIELD =
  'input, textarea, select, [contenteditable="true"], [role="dialog"]:not(.page-modal), [role="alertdialog"], [role="listbox"], [role="menu"], [role="combobox"]';
const TICK_MS = 30_000;

export function UsagePage({ close, openSession }: { close: () => void; openSession: (id: string) => void }) {
  const t = useTranslation();
  const client = useQueryClient();
  const root = useRef<HTMLElement>(null);
  const [preferences, setPreferences] = useState(() => readPreferences());
  const [prices, setPrices] = useState<PriceOverrides>(() => readPrices());
  const [aliases, setAliases] = useState(() => readAliases());
  const targets = useMemo(() => resolveAliases(aliases), [aliases]);
  const [clock, setClock] = useState(() => Date.now());
  const [model, setModel] = useState<string | null>(null);
  const [pricing, setPricing] = useState<{ initial?: string } | null>(null);
  const [managing, setManaging] = useState(false);
  const { query: accessQuery, save: saveAccess, access } = useUsageAccess();
  const { metric, windowDays } = preferences;
  // Nothing is read before the question is answered. An answer that cannot be read leaves the agents off in Rust too,
  // so the page goes on with what needs no consent.
  const asking = access && !access.locked ? unansweredAgents(access) : [];
  const ready = accessQuery.isError || (access !== undefined && asking.length === 0);
  const hidden = useMemo(() => new Set(preferences.hiddenProviders), [preferences.hiddenProviders]);

  const update = useCallback((change: Partial<Preferences>) => {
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
  const usage = useQuery({
    queryKey: ["usage", span.timeZone, windowDays, span.edges[0], span.edges.at(-1), targets, prices],
    // The span goes along: the figures of the last period stay on screen, under their own dates, until the next ones come.
    queryFn: async () => ({ span, summary: await usageSummary(span.edges, targets, prices) }),
    enabled: metric !== "limits" && ready,
    placeholderData: keepPreviousData,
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
  const busy = (metric === "limits" ? limits : usage).isFetching;

  const read = usage.data;
  const everything = useMemo(
    () => read && merge(read.summary, read.span.edges.length - 1, new Set(), prices),
    [read, prices],
  );
  const merged = useMemo(
    () => read && merge(read.summary, read.span.edges.length - 1, hidden, prices),
    [read, hidden, prices],
  );
  const allProviders = useMemo(() => (everything?.providers ?? []).map((row) => row.provider), [everything]);
  const colors = useMemo(() => providerColors(allProviders), [allProviders]);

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
          inField: dialog || !!target?.closest(FIELD),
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
  }, [close, dialog, metric, refresh, update, windowDays]);

  const savePrice = (next: PriceOverrides, mapping: ModelAliases) => {
    saveAliases(mapping);
    setAliases(mapping);
    savePrices(next);
    setPrices(next);
    setPricing(null);
  };
  const chosen = model && merged ? merged.models.find((each) => each.key === model) : undefined;
  const chosenPeriods = useMemo(
    () =>
      chosen && read
        ? modelSeries(read.summary, chosen.key, read.span.edges.length - 1, prices).map((point, index) => ({
            index,
            ...point,
            byProvider: new Map([[chosen.provider, point]]),
          }))
        : [],
    [chosen, read, prices],
  );

  const body = () => {
    if (accessQuery.isPending) {
      const label = t("Loading usage access");
      return metric === "limits" ? <LimitsSkeleton label={label} /> : <UsageSkeleton label={label} />;
    }
    if (asking.length > 0) {
      return (
        <UsageAccessQuestion
          agents={asking}
          notice={access?.notice}
          saving={saveAccess.isPending}
          error={saveAccess.error}
          onAnswer={(choices) => saveAccess.mutate(choices)}
        />
      );
    }
    if (metric === "limits") {
      if (limits.data) {
        return (
          <>
            {limits.isError && <Failure text={failureText(limits.error, "limits")} onRetry={refresh} kept />}
            <LimitsView limits={shownLimits(limits.data, hidden)} now={clock} openSession={openSession}>
              <QuotaLimits />
              <UsageCredits />
            </LimitsView>
          </>
        );
      }
      if (limits.isError) return <Unreadable text={failureText(limits.error, "limits")} onRetry={refresh} />;
      return <LimitsSkeleton label={t("Loading limits")} />;
    }
    if (read && merged && everything) {
      const notes = sourceNotes(read.summary);
      const unused = everything.totals.records === 0;
      return (
        <>
          {usage.isError && <Failure text={failureText(usage.error, "usage")} onRetry={refresh} kept />}
          {unused || merged.providers.length === 0 ? (
            <UsageEmpty
              filtered={!unused && hidden.size > 0}
              notes={notes}
              showAll={() => update({ hiddenProviders: [] })}
            />
          ) : (
            <UsageOverview
              merged={merged}
              shown={metric}
              span={read.span}
              colors={colors}
              kept={usage.isPlaceholderData}
              now={clock}
              notes={notes}
              selectModel={setModel}
              setPrices={() => setPricing({})}
              openSession={openSession}
            />
          )}
        </>
      );
    }
    if (usage.isError) return <Unreadable text={failureText(usage.error, "usage")} onRetry={refresh} />;
    return <UsageSkeleton label={t("Loading usage")} />;
  };

  return (
    <section
      ref={root}
      role="region"
      aria-label={t("Usage")}
      tabIndex={-1}
      className="flex min-h-0 min-w-0 flex-1 flex-col bg-background text-foreground outline-none"
    >
      <UsageHeader
        preferences={preferences}
        update={update}
        providers={metric === "limits" ? limitProviders(limits.data) : allProviders}
        span={read?.span ?? span}
        busy={busy}
        refresh={refresh}
        close={close}
        openPrices={merged && (() => setPricing({}))}
        openAccess={access && (() => setManaging(true))}
      />
      <div className="min-h-0 flex-1 overflow-y-auto">
        <div className="mx-auto flex w-full max-w-5xl flex-col gap-6 px-5 pt-6 pb-12 sm:px-6">
          {accessQuery.isError && (
            <Failure
              text={t("Usage access could not be read. {reason}", { reason: accessFailure(accessQuery.error) })}
              onRetry={refresh}
            />
          )}
          {access?.notice && asking.length === 0 && <AccessNotice text={access.notice} />}
          {body()}
        </div>
      </div>

      {managing && <UsageAccessDialog onClose={() => setManaging(false)} />}
      {chosen && read && (
        <ModelDialog
          model={chosen}
          periods={chosenPeriods}
          colors={colors}
          metric={metric === "tokens" ? "tokens" : "cost"}
          window={read.span}
          onSetPrice={() => {
            setModel(null);
            setPricing({ initial: chosen.model });
          }}
          onClose={() => setModel(null)}
        />
      )}
      {pricing && everything && (
        <PricesDialog
          models={everything.models}
          aliases={aliases}
          prices={prices}
          initial={pricing.initial}
          onSave={savePrice}
          onClose={() => setPricing(null)}
        />
      )}
    </section>
  );
}

const limitProviders = (limits: UsageLimits | undefined) => [
  ...new Set(
    [...(limits?.groups ?? []), ...(limits?.accounts ?? []), ...(limits?.local ?? [])].map((row) => row.provider),
  ),
];

function shownLimits(limits: UsageLimits, hidden: ReadonlySet<string>): UsageLimits {
  const shown = (row: { provider: string }) => !hidden.has(row.provider);
  return {
    ...limits,
    groups: limits.groups.filter(shown),
    accounts: limits.accounts.filter(shown),
    local: limits.local.filter(shown),
  };
}

function Failure({ text, onRetry, kept }: { text: string; onRetry: () => void; kept?: boolean }) {
  const t = useTranslation();
  return (
    <AlertRoot tone="warning" role="alert">
      <AlertIcon />
      <AlertContent>
        <AlertTitle>{kept ? t("Showing the last read") : t("Could not read")}</AlertTitle>
        <AlertDescription>
          {kept ? `${text} ${t("The figures below are from the last successful read.")}` : text}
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
        <EmptyStateTitle>{t("Usage could not be read")}</EmptyStateTitle>
        <EmptyStateDescription>{text}</EmptyStateDescription>
        <Button variant="secondary" size="sm" onClick={onRetry}>
          {t("Retry")}
        </Button>
      </EmptyStateBody>
    </EmptyStateRoot>
  );
}
