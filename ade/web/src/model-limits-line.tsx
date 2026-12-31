import { useQuery } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import type { AccountUsage } from "./bindings";
import type { Choice } from "./composer-models";
import { useTranslation } from "./internationalization";
import { Icon } from "./icon";
import {
  accountAllowance,
  antigravityAllowance,
  asksFirst,
  limitTone,
  live,
  percentLeft,
  sessionAllowance,
  shownSpan,
  type AntigravityWindow,
  type Span,
} from "./model-limits";
import { ModelLogo } from "./model-logo";
import { sessionLimits } from "./providers-ipc";
import { useDevicePreferences } from "./settings-store";
import { Tip } from "./tooltip";
import { formatResetsIn } from "./usage-model";

/** What is left for each model: asked again each time the models open, and Antigravity only at the user's word. */
export function useModelLimits(session: string, builtIn: boolean) {
  const accounts = useQuery({
    queryKey: ["account-usage", "models"],
    queryFn: () => invoke<AccountUsage[]>("account_usage"),
    enabled: builtIn,
    retry: false,
    refetchOnMount: "always",
  });
  const told = useQuery({
    queryKey: ["session-limits", session, "models"],
    queryFn: () => sessionLimits(session),
    enabled: !builtIn,
    retry: false,
    refetchOnMount: "always",
  });
  const antigravity = useQuery({
    queryKey: ["antigravity-usage", "models"],
    queryFn: () => invoke<AntigravityWindow[]>("provider_antigravity_default_usage"),
    enabled: false,
    retry: false,
    gcTime: Infinity,
  });
  const allowance = (choice: Choice) => {
    if (!builtIn) return told.data ? sessionAllowance(told.data, choice) : null;
    if (asksFirst(choice)) return antigravity.data ? antigravityAllowance(antigravity.data, choice) : null;
    return accounts.data ? accountAllowance(accounts.data, choice) : null;
  };
  const shows = (choice: Choice) =>
    (builtIn && asksFirst(choice)) || !!shownSpan(allowance(choice)?.spans ?? [], Date.now());
  return {
    allowance,
    shows,
    check: () => void antigravity.refetch(),
    checking: antigravity.isFetching,
    error: antigravity.error,
    asks: (choice: Choice) => builtIn && asksFirst(choice),
  };
}

const TONES = { out: "text-danger", low: "text-warning", fine: "" };
const BARS = { out: "bg-danger", low: "bg-warning", fine: "bg-foreground/55" };

/** What is left of the limit a model draws on: "5h, a meter, 62% left, 2h 14m". */
export function LimitLine({ choice, limits }: { choice: Choice; limits: ReturnType<typeof useModelLimits> }) {
  const t = useTranslation();
  const showUsed = useDevicePreferences().usageLimitsShowUsed;
  const now = Date.now();
  const allowance = limits.allowance(choice);
  const span = shownSpan(allowance?.spans ?? [], now);
  if (!allowance || !span) {
    if (!limits.asks(choice)) return null;
    return (
      <Tip label={t("Antigravity's own CLI asks Google for this account's limits.")}>
        <button
          type="button"
          disabled={limits.checking}
          onClick={limits.check}
          className="-ml-1.5 flex h-6 shrink-0 items-center gap-1.5 rounded-md px-1.5 text-muted hover:bg-foreground/10 hover:text-foreground disabled:opacity-50"
        >
          <ModelLogo choice={choice} size={12} />
          {t("Check limit")}
        </button>
      </Tip>
    );
  }
  const said = (each: Span) => {
    const left = percentLeft(each);
    return showUsed ? t("{percent}% used", { percent: 100 - left }) : t("{percent}% left", { percent: left });
  };
  const resets = (each: Span) => each.resetsAt && t("resets {when}", { when: formatResetsIn(each.resetsAt, now) });
  const left = percentLeft(span);
  const tone = limitTone(left);
  const reset = resets(span);
  return (
    <Tip
      label={
        <span className="flex flex-col">
          {allowance.account && <span>{allowance.account}</span>}
          {live(allowance.spans, now).map((each, at) => (
            <span key={at}>
              {t(each.length)}: {said(each)}
              {each.resetsAt && ` · ${resets(each)}`}
            </span>
          ))}
        </span>
      }
    >
      <div
        role="group"
        aria-label={`${t(span.length)}: ${said(span)}${reset ? `, ${reset}` : ""}`}
        className="flex shrink-0 items-center gap-1.5 text-muted"
      >
        <ModelLogo choice={choice} size={12} />
        {t(span.length)}
        <span
          className={`h-[3px] w-8 shrink-0 overflow-hidden rounded-full ${left ? "bg-foreground/15" : "bg-danger/60"}`}
        >
          <span
            className={`block h-full rounded-full ${BARS[tone]}`}
            style={{ width: `${showUsed ? 100 - left : left}%` }}
          />
        </span>
        <span className={`tabular-nums ${TONES[tone]}`}>{said(span)}</span>
        {span.resetsAt && (
          <span className="flex items-center gap-[3px] tabular-nums">
            <Icon name="rotate-ccw" className="size-3" />
            {formatResetsIn(span.resetsAt, now).replace(/^in /u, "")}
          </span>
        )}
      </div>
    </Tip>
  );
}
