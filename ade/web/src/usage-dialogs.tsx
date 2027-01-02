// One model's details, and the prices the user sets for models no source priced. A price set here lives in this
// window's local storage and counts only for requests that had none: it never rewrites what a provider billed.
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogDescription, DialogHeader, DialogPopup, DialogTitle } from "@rokartur/ui/dialog";
import { Input } from "@rokartur/ui/input";
import { SelectControl, SelectPopup, SelectRoot, SelectTrigger } from "@rokartur/ui/select";
import { useState } from "react";
import { DialogFooter } from "./dialog-footer";
import { msg, useLocale, useTranslation } from "./internationalization";
import { UsageChart } from "./usage-chart";
import { ProviderMark } from "./usage-mark";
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
import { ShareBar, tokenSegments } from "./usage-share-bar";

export function ModelDialog({
  model,
  periods,
  colors,
  metric,
  window,
  onSetPrice,
  onClose,
}: {
  model: ModelTotals;
  periods: readonly Period[];
  colors: ReadonlyMap<string, string>;
  metric: "cost" | "tokens";
  window: UsageWindow;
  onSetPrice: () => void;
  onClose: () => void;
}) {
  const { translate: t, formattingLocale } = useLocale();
  const usd = (value: number) => formatUsd(value, formattingLocale);
  const percent = (share: number) => formatPercent(share, formattingLocale);
  const stats = [
    {
      label: t("Cost"),
      value: model.costUnknown ? t("Unpriced") : `${model.costPartial ? "≥ " : ""}${usd(model.costUsd)}`,
    },
    { label: t("Tokens"), value: formatTokens(model.totalTokens, formattingLocale) },
    model.costPerMillion !== null && { label: t("Per 1M tokens"), value: usd(model.costPerMillion) },
    model.cacheHitRate !== null && { label: t("Cache hit"), value: percent(model.cacheHitRate) },
  ].filter((stat) => stat !== false);
  const about = [
    providerLabel(model.provider),
    model.costShare !== null && t("{share} of cost", { share: percent(model.costShare) }),
    t("{share} of tokens", { share: percent(model.tokenShare) }),
    t("Requests: {count}", { count: formatCount(model.records, formattingLocale) }),
    model.savingsUsd !== null && t("Cache savings: {cost}", { cost: usd(model.savingsUsd) }),
  ].filter(Boolean);
  // An unpriced cost is unknown, not zero, so its trend shows tokens.
  const shown = model.costUnknown ? "tokens" : metric;
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogPopup className="w-[min(96vw,48rem)]">
        <DialogHeader>
          <div className="flex items-center gap-2">
            <ProviderMark provider={model.provider} className="size-5" />
            <DialogTitle>{model.model}</DialogTitle>
          </div>
          <DialogDescription>{about.join(" · ")}</DialogDescription>
        </DialogHeader>
        <DialogBody>
          <div className="flex flex-col gap-8">
            <dl className="grid grid-cols-2 gap-x-6 gap-y-4 sm:grid-cols-4">
              {stats.map(({ label, value }) => (
                <div key={label} className="flex min-w-0 flex-col gap-0.5">
                  <dt className="text-xs text-muted">{label}</dt>
                  <dd className="text-2xl font-semibold tabular-nums">{value}</dd>
                </div>
              ))}
            </dl>
            <UsageChart
              periods={periods}
              providers={[model.provider]}
              colors={colors}
              metric={shown}
              window={window}
              title={`${model.model}, ${shown === "cost" ? t("Cost") : t("Tokens")}`}
            />
            <ShareBar
              title={t("Tokens by type")}
              segments={tokenSegments(model.tokens, t)}
              format={(value) => formatTokens(value, formattingLocale)}
            />
          </div>
          {(model.unpricedRecords > 0 || model.customRecords > 0) && (
            <DialogFooter className="justify-between">
              <span className="min-w-0 flex-1 text-xs text-muted">
                {model.unpricedRecords > 0
                  ? t("{tokens} tokens have no known price", {
                      tokens: formatTokens(model.unpricedTokens, formattingLocale),
                    })
                  : t("Requests at a price you set: {count}", {
                      count: formatCount(model.customRecords, formattingLocale),
                    })}
              </span>
              <Button size="sm" onClick={onSetPrice}>
                {model.customRecords > 0 ? t("Change price") : t("Set price")}
              </Button>
            </DialogFooter>
          )}
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

const FIELDS = [
  { key: "input", label: msg("Input") },
  { key: "output", label: msg("Output") },
  { key: "cacheRead", label: msg("Cache read") },
  { key: "cacheWrite", label: msg("Cache write") },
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
        setError(t("Choose a different model. A mapping cannot lead back to itself."));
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
        t("{field} needs a price in dollars per million tokens, such as 3 or 0.25. Nothing was saved.", {
          field: t(FIELDS[at].label),
        }),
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
      <DialogPopup size="lg">
        <DialogHeader
          title={t("Model prices")}
          description={t(
            "Dollars per million tokens, for requests no provider billed and no catalog priced. Kept on this device.",
          )}
        />
        <DialogBody>
          {names.length === 0 ? (
            <p className="text-sm text-secondary">
              {t("Every model in this period has a cost, so there is nothing to price.")}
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
                  label: alias(name)
                    ? `${name} → ${alias(name)}`
                    : ratesFor(name)
                      ? t("{name} (custom)", { name })
                      : name,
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
                label={t("Map to")}
                placeholder={t("Target model ID")}
                autoComplete="off"
                value={target}
                onChange={(event) => {
                  setTarget(event.target.value);
                  setError("");
                }}
              />
              <p className="text-xs text-secondary">
                {t(
                  "Map this ID to another model to combine usage and use its price. Leave blank to set rates for unpriced requests.",
                )}
              </p>
              <div className="grid grid-cols-2 gap-3">
                {FIELDS.map(({ key, label }) => (
                  <Input
                    key={key}
                    label={t(label)}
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
              <DialogFooter>
                {ratesFor(model) || alias(model) ? (
                  <Button type="button" variant="ghost" onClick={remove}>
                    {alias(model) ? t("Remove mapping") : t("Remove price")}
                  </Button>
                ) : null}
                <Button type="submit">{target.trim() ? t("Save mapping") : t("Save price")}</Button>
              </DialogFooter>
            </form>
          )}
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}
