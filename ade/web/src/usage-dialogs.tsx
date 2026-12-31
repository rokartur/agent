// One model's details, and the prices the user sets for models no source priced. A price set here lives in this
// window's local storage and counts only for requests that had none: it never rewrites what a provider billed.
import { Badge } from "@rokartur/ui/badge";
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { Input } from "@rokartur/ui/input";
import { SelectControl, SelectPopup, SelectRoot, SelectTrigger } from "@rokartur/ui/select";
import {
  SplitBarHeader,
  SplitBarLabels,
  SplitBarLegend,
  SplitBarRoot,
  SplitBarTrack,
  useSplitBar,
  type SplitSegment,
} from "@rokartur/ui/split-bar";
import { useState } from "react";
import type { UsageTokens } from "./bindings";
import { useTranslation } from "./internationalization";
import { UsageChart } from "./usage-chart";
import {
  formatCount,
  formatPercent,
  formatTokens,
  formatUsd,
  parseRate,
  resolveAliases,
  type ModelAliases,
  providerLabel,
  type ModelTotals,
  type Period,
  type PriceOverrides,
  type PriceRates,
  type UsageWindow,
} from "./usage-model";

const ink = (percent: number) => `color-mix(in oklab, var(--foreground) ${percent}%, var(--background))`;

export function tokenSegments(tokens: UsageTokens): SplitSegment[] {
  return [
    { id: "input", label: "Input", value: tokens.uncached_input, color: ink(60) },
    { id: "cache-read", label: "Cache read", value: tokens.cached_input, color: ink(30) },
    { id: "cache-write", label: "Cache write", value: tokens.cache_creation, color: ink(72) },
    { id: "output", label: "Output", value: tokens.output, color: ink(100) },
  ];
}

export function ShareBar({
  title,
  segments,
  money,
  locale,
}: {
  title: string;
  segments: readonly SplitSegment[];
  money?: boolean;
  locale?: string;
}) {
  return (
    <SplitBarRoot
      title={title}
      segments={segments}
      locale={locale}
      format={
        money
          ? { style: "currency", currency: "USD", maximumFractionDigits: 2 }
          : { notation: "compact", maximumFractionDigits: 1 }
      }
    >
      <SplitBarHeader />
      <SplitBarTrack />
      <SplitBarLabels />
      <SplitBarLegend renderItem={(segment) => <ShareToggle segment={segment} />} />
    </SplitBarRoot>
  );
}

// Render the same percentage visually and in the name, including during
// changes. Animated number reels contain intermediate digits for every column.
function ShareToggle({ segment }: { segment: SplitSegment }) {
  const t = useTranslation();
  const { state, actions } = useSplitBar();
  const on = !state.hiddenIds.includes(segment.id);
  return (
    <Button
      size="sm"
      variant="ghost"
      aria-pressed={on}
      onClick={() => actions.toggleSegment(segment)}
      onPointerEnter={(event) => {
        if (on && event.pointerType === "mouse") actions.setActiveId(segment.id);
      }}
      onPointerLeave={() => actions.setActiveId(null)}
      className="gap-2 aria-pressed:bg-transparent hover:aria-pressed:bg-surface-muted"
    >
      <span
        className="inline-flex items-center gap-2 text-secondary"
        ref={(node) => {
          if (!node) return;
          state.legendLabels.current.set(segment.id, node);
          return () => {
            state.legendLabels.current.delete(segment.id);
          };
        }}
      >
        <span
          aria-hidden
          className="size-3 rounded-sm border border-border-strong"
          style={{ background: on ? segment.color : undefined }}
        />
        <span className={on ? "" : "line-through"}>{segment.label}</span>
      </span>
      <span className="tabular-nums">{on ? state.percent.format(actions.shareOf(segment)) : t("Off")}</span>
    </Button>
  );
}

function Stat({ label, value }: { label: string; value: string }) {
  return (
    <div className="flex min-w-0 flex-col gap-0.5">
      <dt className="text-xs text-secondary">{label}</dt>
      <dd className="truncate text-sm font-medium text-foreground tabular-nums">{value}</dd>
    </div>
  );
}

export function ModelDialog({
  model,
  periods,
  providers,
  metric,
  window,
  locale,
  onSetPrice,
  onClose,
}: {
  model: ModelTotals;
  periods: readonly Period[];
  providers: readonly string[];
  metric: "cost" | "tokens";
  window: UsageWindow;
  locale?: string;
  onSetPrice: () => void;
  onClose: () => void;
}) {
  const t = useTranslation();
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogPopup className="w-[min(96vw,44rem)]">
        <DialogHeader
          title={model.model}
          description={`${providerLabel(model.provider)} · ${formatCount(model.records, locale)} requests`}
        />
        <DialogBody>
          <div className="flex flex-col gap-5">
            <dl className="grid grid-cols-2 gap-x-6 gap-y-3 sm:grid-cols-3">
              <Stat
                label={t("Cost")}
                value={
                  model.costUnknown ? "Unpriced" : `${model.costPartial ? "≥ " : ""}${formatUsd(model.costUsd, locale)}`
                }
              />
              <Stat label="Tokens" value={formatTokens(model.totalTokens, locale)} />
              <Stat label="Share of tokens" value={formatPercent(model.tokenShare, locale)} />
              <Stat
                label="Cache hit rate"
                value={model.cacheHitRate === null ? "None" : formatPercent(model.cacheHitRate, locale)}
              />
              <Stat
                label="Per million tokens"
                value={model.costPerMillion === null ? "Unknown" : formatUsd(model.costPerMillion, locale)}
              />
              <Stat
                label="Cache savings"
                value={model.savingsUsd === null ? "Unavailable" : formatUsd(model.savingsUsd, locale)}
              />
            </dl>
            {model.unpricedRecords > 0 ? (
              <p className="text-sm text-secondary" role="note">
                {`${formatCount(model.unpricedRecords, locale)} requests have no billed cost and no catalog price, so their cost is unknown, not zero.`}
              </p>
            ) : null}
            {model.customRecords > 0 ? (
              <Badge tone="info">{`Custom price on ${formatCount(model.customRecords, locale)} requests`}</Badge>
            ) : null}
            <ShareBar title="Tokens by type" segments={tokenSegments(model.tokens)} locale={locale} />
            <UsageChart
              periods={periods}
              providers={providers}
              metric={metric}
              window={window}
              title={`${model.model} by ${window.resolution}`}
              locale={locale}
            />
            {model.unpricedRecords > 0 || model.customRecords > 0 ? (
              <div>
                <Button size="sm" variant="secondary" onClick={onSetPrice}>
                  {model.customRecords > 0 ? "Change custom price" : "Set a price"}
                </Button>
              </div>
            ) : null}
          </div>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

const FIELDS = [
  { key: "input", label: "Input" },
  { key: "output", label: "Output" },
  { key: "cacheRead", label: "Cache read" },
  { key: "cacheWrite", label: "Cache write" },
] as const;

type Draft = Record<(typeof FIELDS)[number]["key"], string>;
const blank: Draft = { input: "", output: "", cacheRead: "", cacheWrite: "" };
const draftOf = (rates: PriceRates | undefined): Draft =>
  rates
    ? {
        input: String(rates.input),
        output: String(rates.output),
        cacheRead: String(rates.cacheRead),
        cacheWrite: String(rates.cacheWrite),
      }
    : blank;

/** The unpriced models of the window, and the prices set so far. */
export function PricesDialog({
  models,
  prices,
  aliases,
  initial,
  onSave,
  onClose,
}: {
  models: readonly ModelTotals[];
  prices: PriceOverrides;
  aliases: ModelAliases;
  initial?: string;
  onSave: (prices: PriceOverrides, aliases: ModelAliases) => void;
  onClose: () => void;
}) {
  const t = useTranslation();
  const names = [
    ...new Set([
      ...models.filter((m) => m.unpricedRecords > 0 || m.customRecords > 0).map((m) => m.model),
      ...Object.keys(prices),
      ...Object.keys(aliases),
      ...models.map((m) => m.model),
    ]),
  ];
  const [model, setModel] = useState(initial && names.includes(initial) ? initial : (names[0] ?? ""));
  const alias = (id: string) => (Object.hasOwn(aliases, id) ? aliases[id] : "");
  const ratesFor = (id: string) => (Object.hasOwn(prices, id) ? prices[id] : undefined);
  const [target, setTarget] = useState(() => alias(model));
  const [draft, setDraft] = useState<Draft>(() => draftOf(ratesFor(model)));
  const [error, setError] = useState("");
  const pick = (next: string) => {
    setModel(next);
    setTarget(alias(next));
    setDraft(draftOf(ratesFor(next)));
    setError("");
  };
  const save = () => {
    const { [model]: _old, ...others } = aliases;
    const destination = target.trim();
    if (destination) {
      const next = { ...others, [model]: destination };
      if (!Object.hasOwn(resolveAliases(next), model)) {
        setError("Choose a different model. A mapping cannot lead back to itself.");
        return;
      }
      const { [model]: _price, ...rest } = prices;
      onSave(rest, next);
      return;
    }
    const rates = FIELDS.map(({ key }) => parseRate(draft[key]));
    const at = rates.findIndex((rate) => rate === null);
    if (at !== -1) {
      setError(
        `${FIELDS[at].label} needs a price in dollars per million tokens, such as 3 or 0.25. Nothing was saved.`,
      );
      return;
    }
    const [input, output, cacheRead, cacheWrite] = rates as number[];
    onSave({ ...prices, [model]: { input, output, cacheRead, cacheWrite } }, others);
    setError("");
  };
  const remove = () => {
    const { [model]: _gone, ...rest } = prices;
    const { [model]: _alias, ...others } = aliases;
    onSave(rest, others);
    setDraft(blank);
  };
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogPopup className="w-[min(96vw,34rem)]">
        <DialogHeader
          title="Model prices"
          description="Dollars per million tokens, for requests no provider billed and no catalog priced. Kept on this device."
        />
        <DialogBody>
          {names.length === 0 ? (
            <p className="text-sm text-secondary">
              Every model in this period has a cost, so there is nothing to price.
            </p>
          ) : (
            <form
              className="flex flex-col gap-4"
              onSubmit={(event) => {
                event.preventDefault();
                save();
              }}
            >
              <SelectRoot
                label={t("Model")}
                options={names.map((name) => ({
                  value: name,
                  label: alias(name) ? `${name} → ${alias(name)}` : ratesFor(name) ? `${name} (custom)` : name,
                }))}
                value={model}
                onValueChange={pick}
              >
                <SelectControl>
                  <SelectTrigger aria-label={t("Model")} />
                  <SelectPopup />
                </SelectControl>
              </SelectRoot>
              <Input
                label="Map to"
                placeholder="Target model ID"
                autoComplete="off"
                value={target}
                onChange={(event) => {
                  setTarget(event.target.value);
                  setError("");
                }}
              />
              <p className="text-xs text-secondary">
                Map this ID to another model to combine usage and use its price. Leave blank to set rates for unpriced
                requests.
              </p>
              <div className="grid grid-cols-2 gap-3">
                {FIELDS.map(({ key, label }) => (
                  <Input
                    key={key}
                    label={label}
                    disabled={!!target.trim()}
                    inputMode="decimal"
                    autoComplete="off"
                    value={draft[key]}
                    placeholder="0.00"
                    onChange={(event) => setDraft({ ...draft, [key]: event.target.value })}
                  />
                ))}
              </div>
              <p role="alert" className="min-h-5 text-sm text-danger">
                {error}
              </p>
              <div className="flex justify-end gap-2">
                {ratesFor(model) || alias(model) ? (
                  <Button type="button" variant="ghost" onClick={remove}>
                    {alias(model) ? "Remove mapping" : "Remove price"}
                  </Button>
                ) : null}
                <Button type="submit">{target.trim() ? "Save mapping" : "Save price"}</Button>
              </div>
            </form>
          )}
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}
