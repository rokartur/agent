// The limits part of Settings → Providers → Agent: which account a new thread starts on, the percent it is left at, and
// what is used of each one.
import "./agent-account-limits.css";
import { SegmentedControlList, SegmentedControlRoot } from "@rokartur/ui/segmented-control";
import { cn } from "cn";
import { useState } from "react";
import type { AccountUsage_Serialize as AccountUsage, CliSessionLimits } from "./bindings";
import { msg, useTranslation } from "./internationalization";
import { SettingsGroup, SettingsRow } from "./settings-layout";
import { Field, type Save } from "./settings-session-limits";
import { formatAgo, formatResetsIn } from "./usage-model";

const START_ON: Record<string, { label: string; description: string }> = {
  order: {
    label: msg("Account order"),
    description: msg("The default account, or the first one below its limit."),
  },
  "soonest-reset": {
    label: msg("Soonest reset"),
    description: msg("The subscription whose week resets first, so nothing left of it is lost."),
  },
  "least-used": {
    label: msg("Least used"),
    description: msg("The subscription with the most room left."),
  },
};
const WINDOWS: Record<string, string> = { "5h": msg("5 h"), week: msg("Week"), month: msg("Month") };

/** The percent `name` is left at, and whether it is its own; 0 when switching is off. */
export function switchPercent(limits: CliSessionLimits, provider: string, name: string) {
  const shared = Number(limits.switch_at_percent);
  const own = shared > 0 ? limits.switch_at[provider]?.[name] : undefined;
  return { percent: own ?? shared, own: own !== undefined };
}

export const peakUsed = (usage: AccountUsage | undefined) =>
  Math.max(0, ...(usage?.windows ?? []).map((window) => window.used ?? 0));

export function AccountRules({ limits, disabled, save }: { limits: CliSessionLimits; disabled: boolean; save: Save }) {
  const t = useTranslation();
  return (
    <SettingsGroup id="agent-account-rules">
      <SettingsRow title={t("New threads start on")} description={t(START_ON[limits.start_on]!.description)}>
        <fieldset disabled={disabled} className="pb-2">
          <SegmentedControlRoot
            label={t("New threads start on")}
            options={Object.entries(START_ON).map(([value, { label }]) => ({ value, label: t(label) }))}
            value={limits.start_on}
            onValueChange={(value) => void save("start_on", value)}
          >
            <SegmentedControlList />
          </SegmentedControlRoot>
        </fieldset>
      </SettingsRow>
      <Field
        key={limits.switch_at_percent}
        field="switch_at_percent"
        name={t("Switch accounts at (%)")}
        description={t(
          "For every account without a line of its own. The fuller window counts. Enter 0 to never switch.",
        )}
        kind="percent"
        value={limits.switch_at_percent}
        disabled={disabled}
        save={save}
      />
    </SettingsGroup>
  );
}

export function AccountLimits({
  name,
  usage,
  percent,
  own,
  now,
  locked,
  onPercent,
}: {
  name: string;
  usage: AccountUsage;
  percent: number;
  own: boolean;
  now: number;
  locked: boolean;
  onPercent: (percent: number) => Promise<boolean>;
}) {
  const t = useTranslation();
  // The line follows the pointer or the arrow keys, and saves once let go.
  const [draft, setDraft] = useState<number>();
  const at = draft ?? percent;
  const commit = async () => {
    if (draft === undefined) return;
    if (draft !== percent) await onPercent(draft);
    setDraft((next) => (next === draft ? undefined : next));
  };
  return (
    <div className="account-limits text-xs text-secondary">
      {usage.windows.map((window) => {
        const used = Math.round(window.used ?? 0);
        const title = t(WINDOWS[window.window] ?? window.window);
        return (
          <div key={window.window} className="account-limit">
            <span>{title}</span>
            <div
              role="progressbar"
              aria-label={`${name} ${title}`}
              aria-valuemin={0}
              aria-valuemax={100}
              aria-valuenow={Math.min(used, 100)}
              className="h-1.5 overflow-hidden rounded-full bg-surface-muted"
            >
              <div
                className={cn(
                  "h-full rounded-full",
                  used >= 100 ? "bg-danger" : at > 0 && (window.used ?? 0) >= at ? "bg-warning" : "bg-accent",
                )}
                style={{ width: `${Math.min(used, 100)}%` }}
              />
            </div>
            <span className="text-right tabular-nums">
              <span className="font-medium text-foreground">{used}%</span>
              {window.resets_at !== null && ` · ${formatResetsIn(window.resets_at, now)}`}
            </span>
          </div>
        );
      })}
      {percent > 0 && (
        <div className="account-threshold" data-shared={own || draft !== undefined ? undefined : ""}>
          <output aria-hidden className="tabular-nums" style={{ left: `${at}%` }}>
            {at}%
          </output>
          <input
            type="range"
            min={0}
            max={100}
            value={at}
            disabled={locked}
            aria-label={t("Switch from {account} at", { account: name })}
            aria-valuetext={t("{percent}% used", { percent: String(at) })}
            title={t("Drag to set when a thread leaves this account")}
            onChange={(event) => setDraft(Math.max(1, Number(event.target.value)))}
            onPointerUp={() => void commit()}
            onKeyUp={() => void commit()}
            onBlur={() => void commit()}
          />
        </div>
      )}
    </div>
  );
}

/** What an account without bars says instead, and what went wrong with the last read. */
export function usageNote(usage: AccountUsage, key: boolean, now: number, t: ReturnType<typeof useTranslation>) {
  if (key) {
    return usage.spent === null
      ? t("No spending recorded")
      : t("{amount} in 30 days", { amount: `$${usage.spent.toFixed(2)}` });
  }
  const read = usage.read_at === null ? "" : t("read {time}", { time: formatAgo(usage.read_at, now) });
  if (usage.error) return [read, usage.error].filter(Boolean).join(" · ");
  return usage.windows.length > 0 ? read : t("No limits reported");
}
