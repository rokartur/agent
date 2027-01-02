// The Limits view: what an agent last reported about its windows, and what the Agent CLI's accounts spent lately. The
// percent of a subscription window is shown only where an agent reported it, with when; the CLI keeps none on disk.
import type { ReactNode } from "react";
import type { UsageLimits } from "./bindings";
import { ChatGptSharedUsage } from "./chatgpt-plan";
import { useLocale, useTranslation } from "./internationalization";
import { LimitPools } from "./usage-limit-pools";
import { ProviderMark } from "./usage-mark";
import { formatAgo, formatCount, formatTokens, limitNotes, limitPools, providerLabel } from "./usage-model";

export function LimitsView({
  limits,
  now,
  openSession,
  children,
}: {
  limits: UsageLimits;
  now: number;
  openSession: (id: string) => void;
  /** What a provider answers itself, between the reports and the local spending. */
  children?: ReactNode;
}) {
  const t = useTranslation();
  const notes = limitNotes(limits);
  return (
    <div className="flex flex-col gap-8">
      {limits.chatgpt && <ChatGptSharedUsage />}
      {limits.groups.length > 0 ? (
        <LimitPools pools={limitPools(limits.groups, now)} now={now} openSession={openSession} />
      ) : (
        <p className="text-sm text-muted">
          {t("No provider on the selected environments reports subscription limits.")}
        </p>
      )}
      {children}
      {limits.local.length > 0 && (
        <SpendingTable
          title={t("Used on this computer")}
          about={t(
            "What agents run on their own spent here in the last 5 hours and 7 days, from their own history. This is spending, not what is left of a plan.",
          )}
          rows={limits.local}
          now={now}
        />
      )}
      {limits.accounts.length > 0 && (
        <SpendingTable
          title={t("Agent accounts")}
          about={t(
            "What each account spent in the 5-hour and 7-day windows the CLI reads limits in. The CLI asks the provider for the remaining allowance when it runs and keeps no percent on disk, so run /usage in the CLI for it.",
          )}
          rows={limits.accounts}
          now={now}
        />
      )}
      {notes.length > 0 && (
        <ul className="flex flex-col gap-1 text-xs text-muted" aria-label={t("About these limits")}>
          {notes.map((note) => (
            <li key={note}>{note}</li>
          ))}
        </ul>
      )}
    </div>
  );
}

type Spending = UsageLimits["local"][number] & { account?: string };

function SpendingTable({
  title,
  about,
  rows,
  now,
}: {
  title: string;
  about: string;
  rows: readonly Spending[];
  now: number;
}) {
  const { translate: t, formattingLocale } = useLocale();
  const count = (value: number) => formatCount(value, formattingLocale);
  const tokens = (value: number) => formatTokens(value, formattingLocale);
  return (
    <section aria-label={title} className="flex flex-col gap-3">
      <h2 className="text-sm font-medium">{title}</h2>
      <p className="text-xs text-muted">{about}</p>
      <div
        role="region"
        aria-label={title}
        tabIndex={0}
        className="overflow-x-auto focus-visible:[--focus-outline-offset:-2px]"
      >
        <table className="w-full border-separate border-spacing-0 text-right text-sm whitespace-nowrap tabular-nums">
          <thead>
            <tr className="*:border-b *:border-border text-xs text-muted [&>th]:font-normal">
              <th className="py-2 pl-2 text-left">{t("Provider")}</th>
              <th className="py-2 pl-4">{t("Requests 5 h")}</th>
              <th className="py-2 pl-4">{t("Requests 7 d")}</th>
              <th className="py-2 pl-4">{t("Tokens 5 h")}</th>
              <th className="py-2 pl-4">{t("Tokens 7 d")}</th>
              <th className="py-2 pr-2 pl-4">{t("Last used")}</th>
            </tr>
          </thead>
          <tbody>
            {rows.map((row) => (
              <tr
                key={`${row.provider}:${row.account}`}
                className="*:border-b *:border-border/50 transition-colors hover:bg-surface-muted/50"
              >
                <td className="py-2 pl-2">
                  <span className="flex items-center gap-2">
                    <ProviderMark provider={row.provider} className="size-3.5" />
                    {providerLabel(row.provider)}
                    {row.account && <span className="text-muted">{row.account}</span>}
                  </span>
                </td>
                <td className="py-2 pl-4">{count(row.requests_5h)}</td>
                <td className="py-2 pl-4">{count(row.requests_7d)}</td>
                <td className="py-2 pl-4 text-muted">{tokens(row.tokens_5h)}</td>
                <td className="py-2 pl-4 text-muted">{tokens(row.tokens_7d)}</td>
                <td className="py-2 pr-2 pl-4 text-muted">{formatAgo(row.last_at, now, t)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </section>
  );
}
