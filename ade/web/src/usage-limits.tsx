// The Limits view: what an agent last reported about its windows, and what the Agent CLI's accounts spent lately. The
// percent of a subscription window is shown only where an agent reported it, with when; the CLI keeps none on disk.
import { Badge } from "@rokartur/ui/badge";
import { Button } from "@rokartur/ui/button";
import {
  EmptyStateBody,
  EmptyStateDescription,
  EmptyStateIcon,
  EmptyStateRoot,
  EmptyStateTitle,
} from "@rokartur/ui/empty-state";
import { cn } from "cn";
import { ChatGptSharedUsage } from "./chatgpt-plan";
import { Icon } from "./icon";
import type { UsageAccountRow, UsageLimitGroup, UsageLimits, UsageLocalRow } from "./bindings";
import { useTranslation } from "./internationalization";
import { useDevicePreferences } from "./settings-store";
import { ProviderMark } from "./usage-mark";
import {
  REPORT_STALE_MS,
  formatAgo,
  formatCount,
  formatResetsIn,
  formatTokens,
  limitDisplay,
  limitNotes,
  pooledLimits,
  providerLabel,
  windowState,
  windowTitle,
  type Pace,
} from "./usage-model";

const PACE: Record<Pace, string> = {
  ahead: "Ahead of pace: using the window faster than it passes",
  on: "On pace with the window",
  under: "Under pace: room left for the rest of the window",
};

export function LimitsView({
  limits,
  now,
  openSession,
}: {
  limits: UsageLimits;
  now: number;
  openSession: (id: string) => void;
}) {
  const notes = limitNotes(limits);
  const { usageLimitsShowUsed } = useDevicePreferences();
  const noteList =
    notes.length > 0 ? (
      <ul className="flex flex-col gap-1 text-xs text-secondary" aria-label="About these limits">
        {notes.map((note) => (
          <li key={note} className="flex gap-1.5">
            <Icon name="info" className="mt-0.5" />
            <span>{note}</span>
          </li>
        ))}
      </ul>
    ) : null;
  if (limits.groups.length === 0 && limits.accounts.length === 0 && limits.local.length === 0) {
    return (
      <div className="flex flex-col gap-4">
        {limits.chatgpt && <ChatGptSharedUsage />}
        <EmptyStateRoot>
          <EmptyStateIcon>
            <Icon name="chart-pie" />
          </EmptyStateIcon>
          <EmptyStateBody>
            <EmptyStateTitle>No local limits reported yet</EmptyStateTitle>
            <EmptyStateDescription>
              Codex and Claude Code report their limits while a session runs here, and Codex also writes them to its own
              history when that is allowed. The Agent CLI reads its own from the provider when you run /usage and does
              not store them.
            </EmptyStateDescription>
          </EmptyStateBody>
        </EmptyStateRoot>
        {noteList}
      </div>
    );
  }
  return (
    <div className="flex flex-col gap-8">
      <section aria-labelledby="usage-reported" className="flex flex-col gap-3">
        <h2 id="usage-reported" className="text-sm font-medium text-foreground">
          Reported by agents
        </h2>
        {limits.chatgpt && <ChatGptSharedUsage />}
        {pooledLimits(limits.groups, now).map((pool) => {
          const label = `${providerLabel(pool.provider)} · ${windowTitle(pool.window)} · ${pool.accounts} accounts`;
          const display = limitDisplay(pool.used, usageLimitsShowUsed);
          return (
            <div key={label} className="flex flex-col gap-1.5">
              <div className="flex justify-between gap-3 text-sm font-medium">
                <span>{label}</span>
                <span className="shrink-0 tabular-nums">{display.label}</span>
              </div>
              <div
                role="progressbar"
                aria-label={label}
                aria-valuenow={display.percent}
                aria-valuetext={display.label}
                className="usage-meter h-2 overflow-hidden rounded-full bg-control-track"
              >
                <div
                  className={cn(
                    "h-full rounded-full",
                    pool.used >= 90 ? "bg-danger-fill" : pool.used >= 70 ? "bg-warning" : "bg-accent",
                  )}
                  style={{ width: `${display.width}%` }}
                />
              </div>
            </div>
          );
        })}
        {limits.groups.length === 0 ? (
          <p className="text-sm text-secondary">
            No agent has reported a limit in the last 7 days. Codex and Claude Code do while a session runs.
          </p>
        ) : (
          <div className="grid gap-4 md:grid-cols-2">
            {limits.groups.map((group) => (
              <Group
                key={JSON.stringify([group.provider, group.session])}
                group={group}
                now={now}
                openSession={openSession}
              />
            ))}
          </div>
        )}
      </section>
      {limits.local.length > 0 ? <LocalUse rows={limits.local} now={now} /> : null}
      <Accounts accounts={limits.accounts} now={now} />
      {noteList}
    </div>
  );
}

function Group({
  group,
  now,
  openSession,
}: {
  group: UsageLimitGroup;
  now: number;
  openSession: (id: string) => void;
}) {
  const t = useTranslation();
  const { usageLimitsShowUsed } = useDevicePreferences();
  const stale = now - group.observed_at > REPORT_STALE_MS;
  return (
    <article
      aria-label={[`${providerLabel(group.provider)} limits`, group.account].filter(Boolean).join(" ")}
      className="flex min-w-0 flex-col gap-3 rounded-surface border border-border bg-surface p-4 shadow-resting"
    >
      <header className="flex flex-wrap items-center gap-x-2 gap-y-1">
        <h3 className="min-w-0 truncate text-sm font-medium text-foreground">{providerLabel(group.provider)}</h3>
        {group.account ? <span className="text-sm text-secondary">{group.account}</span> : null}
        {group.reached ? <Badge tone="danger">Limit reached</Badge> : null}
        <Badge tone={stale ? "warning" : "neutral"}>{`Reported ${formatAgo(group.observed_at, now)}`}</Badge>
      </header>
      {group.windows.length === 0 ? (
        <p className="text-sm text-secondary">The agent named no window, only its state.</p>
      ) : (
        <ul className="flex flex-col gap-3">
          {group.windows.map((window) => {
            const state = windowState(window, now);
            const used = Math.round(state.used);
            const display = limitDisplay(state.used, usageLimitsShowUsed);
            const outdated = state.kind === "reset";
            return (
              <li key={window.window} className="flex flex-col gap-1.5">
                <div className="flex items-baseline justify-between gap-3 text-sm">
                  <span className="min-w-0 truncate text-secondary">{windowTitle(window.window)}</span>
                  <span
                    className={cn(
                      "shrink-0 font-medium tabular-nums",
                      outdated ? "text-muted line-through" : "text-foreground",
                    )}
                  >
                    {display.label}
                  </span>
                </div>
                <div
                  role="progressbar"
                  aria-label={`${providerLabel(group.provider)} ${windowTitle(window.window)}`}
                  aria-valuemin={0}
                  aria-valuemax={100}
                  aria-valuenow={display.percent}
                  aria-valuetext={`${display.label}${outdated ? ", reset since this report" : ""}`}
                  className="usage-meter relative h-2 overflow-hidden rounded-full bg-control-track"
                >
                  <span
                    className={cn(
                      "absolute inset-y-0 left-0 rounded-full",
                      outdated ? "bg-muted" : used >= 90 ? "bg-danger-fill" : used >= 70 ? "bg-warning" : "bg-accent",
                    )}
                    style={{ width: `${display.width}%` }}
                  />
                  {state.elapsed !== null ? (
                    <span
                      aria-hidden
                      className="absolute inset-y-0 w-0.5 bg-foreground/70"
                      style={{ left: `${(usageLimitsShowUsed ? state.elapsed : 1 - state.elapsed) * 100}%` }}
                    />
                  ) : null}
                </div>
                <p className="flex flex-wrap justify-between gap-x-3 text-xs text-secondary">
                  <span>
                    {state.kind === "reset"
                      ? "This window reset after the report, so its percent is out of date."
                      : state.kind === "unknown"
                        ? "The agent gave no reset time."
                        : `Resets ${formatResetsIn(state.resetsAt!, now)}`}
                  </span>
                  {state.pace ? <span>{PACE[state.pace]}</span> : null}
                </p>
              </li>
            );
          })}
        </ul>
      )}
      {group.credits ? <p className="text-xs text-secondary">Credits: {group.credits}</p> : null}
      {!group.session && group.title ? <p className="truncate text-xs text-secondary">{group.title}</p> : null}
      {group.session ? (
        <footer>
          <Button size="sm" variant="ghost" className="-ml-2.5" onClick={() => openSession(group.session)}>
            {t("Open {name}", { name: group.title || "session" })}
          </Button>
        </footer>
      ) : null}
    </article>
  );
}

function LocalUse({ rows, now }: { rows: UsageLocalRow[]; now: number }) {
  const t = useTranslation();
  return (
    <section aria-labelledby="usage-local" className="flex flex-col gap-3">
      <h2 id="usage-local" className="text-sm font-medium text-foreground">
        Used on this computer
      </h2>
      <p className="text-sm text-secondary">
        What agents run on their own spent here in the last 5 hours and 7 days, from their own history. This is
        spending, not what is left of a plan.
      </p>
      <div
        role="region"
        aria-label="Spending by agent run on its own"
        tabIndex={0}
        className="overflow-x-auto focus-visible:[--focus-outline-offset:-2px]"
      >
        <table className="w-full text-sm whitespace-nowrap">
          <thead>
            <tr className="border-b border-border text-xs text-secondary">
              <th scope="col" className="py-2 pl-2 text-left font-normal">
                {t("Agent")}
              </th>
              <th scope="col" className="py-2 pl-4 text-right font-normal">
                Requests 5 h
              </th>
              <th scope="col" className="py-2 pl-4 text-right font-normal">
                Requests 7 d
              </th>
              <th scope="col" className="py-2 pl-4 text-right font-normal">
                Tokens 5 h
              </th>
              <th scope="col" className="py-2 pl-4 text-right font-normal">
                Tokens 7 d
              </th>
              <th scope="col" className="py-2 pr-2 pl-4 text-right font-normal">
                Last used
              </th>
            </tr>
          </thead>
          <tbody>
            {rows.map((row) => (
              <tr key={row.provider} className="border-b border-border/50 hover:bg-hover">
                <td className="py-2 pl-2 text-foreground">
                  <span className="flex items-center gap-2">
                    <ProviderMark provider={row.provider} className="size-4" />
                    {providerLabel(row.provider)}
                  </span>
                </td>
                <td className="py-2 pl-4 text-right tabular-nums">{formatCount(row.requests_5h)}</td>
                <td className="py-2 pl-4 text-right tabular-nums">{formatCount(row.requests_7d)}</td>
                <td className="py-2 pl-4 text-right tabular-nums">{formatTokens(row.tokens_5h)}</td>
                <td className="py-2 pl-4 text-right tabular-nums">{formatTokens(row.tokens_7d)}</td>
                <td className="py-2 pr-2 pl-4 text-right text-secondary">{formatAgo(row.last_at, now)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </section>
  );
}

function Accounts({ accounts, now }: { accounts: UsageAccountRow[]; now: number }) {
  const t = useTranslation();
  return (
    <section aria-labelledby="usage-accounts" className="flex flex-col gap-3">
      <h2 id="usage-accounts" className="text-sm font-medium text-foreground">
        Agent accounts
      </h2>
      <p className="text-sm text-secondary">
        What each account spent in the 5-hour and 7-day windows the CLI reads limits in. The CLI asks the provider for
        the remaining allowance when it runs and keeps no percent on disk, so run /usage in the CLI for it.
      </p>
      {accounts.length === 0 ? (
        <p className="text-sm text-secondary">No request in the last 7 days was made with a subscription account.</p>
      ) : (
        <div
          role="region"
          aria-label="Account activity by time window"
          tabIndex={0}
          className="overflow-x-auto focus-visible:[--focus-outline-offset:-2px]"
        >
          <table className="w-full text-sm whitespace-nowrap">
            <thead>
              <tr className="border-b border-border text-xs text-secondary">
                <th scope="col" className="py-2 pl-2 text-left font-normal">
                  {t("Provider")}
                </th>
                <th scope="col" className="py-2 pl-4 text-left font-normal">
                  Account
                </th>
                <th scope="col" className="py-2 pl-4 text-right font-normal">
                  Requests 5 h
                </th>
                <th scope="col" className="py-2 pl-4 text-right font-normal">
                  Requests 7 d
                </th>
                <th scope="col" className="py-2 pl-4 text-right font-normal">
                  Tokens 5 h
                </th>
                <th scope="col" className="py-2 pl-4 text-right font-normal">
                  Tokens 7 d
                </th>
                <th scope="col" className="py-2 pr-2 pl-4 text-right font-normal">
                  Last used
                </th>
              </tr>
            </thead>
            <tbody>
              {accounts.map((row) => (
                <tr key={`${row.provider}:${row.account}`} className="border-b border-border/50 hover:bg-hover">
                  <td className="py-2 pl-2 text-foreground">{providerLabel(row.provider)}</td>
                  <td className="py-2 pl-4 font-mono text-secondary">{row.account}</td>
                  <td className="py-2 pl-4 text-right tabular-nums">{formatCount(row.requests_5h)}</td>
                  <td className="py-2 pl-4 text-right tabular-nums">{formatCount(row.requests_7d)}</td>
                  <td className="py-2 pl-4 text-right tabular-nums">{formatTokens(row.tokens_5h)}</td>
                  <td className="py-2 pl-4 text-right tabular-nums">{formatTokens(row.tokens_7d)}</td>
                  <td className="py-2 pr-2 pl-4 text-right text-secondary">{formatAgo(row.last_at, now)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </section>
  );
}
