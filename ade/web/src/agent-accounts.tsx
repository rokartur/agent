// Settings → Providers: the accounts Agent's threads run on, kept by its CLI in `~/.agents/accounts.json`. The dialog of
// `device-accounts.tsx` adds them.
import { Badge } from "@rokartur/ui/badge";
import { Button } from "@rokartur/ui/button";
import { Menu, MenuContent, MenuItem, MenuSeparator, MenuTrigger } from "@rokartur/ui/menu";
import { keepPreviousData, useQuery, useQueryClient } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { useRef, useState } from "react";
import { AccountLimits, peakUsed, switchPercent, usageNote } from "./agent-account-limits";
import { accountGroups, accountProvider, subscriptionOf } from "./agent-accounts-model";
import type {
  AccountUsage_Serialize as AccountUsage,
  DeviceAccount,
  DeviceAccountEdit,
  DeviceAccounts,
} from "./bindings";
import { Icon } from "./icon";
import { msg, useTranslation } from "./internationalization";
import { useRowMotion } from "./row-motion";
import { useSessionLimits } from "./settings-session-limits";
import { ProviderMark } from "./usage-mark";

export const ACCOUNTS_KEY = ["device-accounts"] as const;
const ROUTING_KEY = ["provider-routing"] as const;
const USAGE_KEY = ["account-usage"] as const;
export const deviceAccounts = (change: DeviceAccountEdit | null) =>
  invoke<DeviceAccounts>("device_accounts", { change });

const kindOf = (account: DeviceAccount) =>
  account.key ? msg("API key") : account.pool ? "UsageFleet" : msg("Subscription");

/** The saved accounts with their limits and rules, for the list of providers and the accounts of the picked one. */
export function useAgentAccounts({
  locked,
  installed,
  onChanged,
}: {
  locked: boolean;
  installed: boolean;
  /** An account came, went or moved: Agent's status and the open thread read them again. */
  onChanged: () => void;
}) {
  const client = useQueryClient();
  const view = useQuery({
    queryKey: ACCOUNTS_KEY,
    queryFn: () => deviceAccounts(null),
    retry: false,
    enabled: !locked,
  });
  const rules = useSessionLimits("accounts", locked);
  const limits = rules.data;
  // The CLI says which account goes next, so it is asked again when the accounts or a rule change.
  const usage = useQuery({
    queryKey: [
      ...USAGE_KEY,
      view.data?.accounts,
      limits?.start_on,
      limits?.switch_at_percent,
      limits?.switch_at,
      limits?.defaults,
    ],
    queryFn: () => invoke<AccountUsage[]>("account_usage"),
    retry: false,
    enabled: !locked && installed && !!view.data?.accounts.length && !!limits,
    placeholderData: keepPreviousData,
    refetchInterval: 60_000,
  });
  const [error, fail] = useState("");
  const [busy, working] = useState(false);
  const [asked, ask] = useState("");
  const saving = useRef(false);
  // "Default account for …" on this page lists the accounts too.
  const changed = () => {
    void client.invalidateQueries({ queryKey: ROUTING_KEY });
    onChanged();
  };
  // The key stays out of query keys, mutation variables and query data.
  const save = async (change: DeviceAccountEdit) => {
    if (saving.current) return;
    saving.current = true;
    working(true);
    fail("");
    try {
      const next = await deviceAccounts(change);
      await client.cancelQueries({ queryKey: ACCOUNTS_KEY });
      client.setQueryData(ACCOUNTS_KEY, next);
      ask("");
      changed();
    } catch (cause) {
      fail(String(cause));
    } finally {
      saving.current = false;
      working(false);
    }
  };
  const reread = () => {
    void client.invalidateQueries({ queryKey: ACCOUNTS_KEY });
    void client.invalidateQueries({ queryKey: USAGE_KEY });
    changed();
  };
  return {
    view,
    usage,
    rules,
    save,
    reread,
    busy,
    asked,
    ask,
    locked,
    installed,
    groups: accountGroups(view.data?.accounts ?? []),
    error: error || rules.error || (view.error ? String(view.error) : ""),
  };
}

export function accountCount(rows: readonly DeviceAccount[], t: ReturnType<typeof useTranslation>) {
  return rows.length === 1 ? t("1 account") : t("{count} accounts", { count: rows.length });
}

/** The accounts of one provider: their limits, their order and what can be done with each. */
export function ProviderAccounts({
  provider,
  rows,
  saved,
  onAdd,
  onRenew,
  onToken,
}: {
  provider: string;
  rows: readonly DeviceAccount[];
  saved: ReturnType<typeof useAgentAccounts>;
  onAdd: () => void;
  /** Signs a saved subscription in once more, or gives an API key's account a new key. */
  onRenew: (account: DeviceAccount) => void;
  onToken: () => void;
}) {
  const t = useTranslation();
  const { usage, rules, save, busy, asked, ask, locked } = saved;
  const limits = rules.data;
  const now = Date.now();
  const list = useRowMotion(rows, (account) => account.name);
  return (
    <div className="space-y-3 px-3 py-4 sm:px-4">
      <header className="flex items-center gap-3">
        <ProviderMark provider={provider} className="size-6 flex-none text-xs" />
        <div className="min-w-0 flex-1">
          <h3 className="truncate text-base font-semibold">{accountProvider(provider)}</h3>
          <p className="text-xs text-secondary">{accountCount(rows, t)}</p>
        </div>
        <Button
          size="sm"
          variant="secondary"
          className="shrink-0"
          disabled={locked || !saved.installed}
          onClick={onAdd}
        >
          {t("Add account")}
        </Button>
      </header>
      <div
        role="group"
        aria-label={accountProvider(provider)}
        ref={list}
        className="relative overflow-hidden rounded-panel border border-border/60 bg-surface *:not-first:border-t *:not-first:border-border/50"
      >
        {rows.map((account, place) => {
          const id = `${account.provider}/${account.name}`;
          const move = (up: boolean) => void save({ type: "move", provider: account.provider, name: account.name, up });
          const up = rows[place - 1]?.key === account.key;
          const down = rows[place + 1]?.key === account.key;
          const read = usage.data?.find((row) => row.provider === account.provider && row.name === account.name);
          const { percent, own } = limits ? switchPercent(limits, provider, account.name) : { percent: 0, own: false };
          const renews = account.key
            ? !!saved.view.data?.keys.includes(provider)
            : !account.pool && !!subscriptionOf(provider);
          const setPercent = (next: number | null) =>
            rules.save(`switch_at:${id}`, next === null ? null : String(next));
          return (
            <div
              key={account.name}
              data-account={id}
              data-item-key={account.name}
              className="flex min-h-12 flex-wrap items-center gap-x-4 gap-y-1 px-3 py-2"
            >
              <div className="min-w-40 flex-1">
                <div className="flex items-center gap-2">
                  <span className="truncate text-sm font-medium">{account.name}</span>
                  {rows.length > 1 && read?.next && (
                    <Badge size="sm" tone="info">
                      {t("Next thread")}
                    </Badge>
                  )}
                  {percent > 0 && peakUsed(read) >= percent && (
                    <Badge size="sm" tone="warning">
                      {t("Past its line")}
                    </Badge>
                  )}
                  {account.key && !rows[0]!.key && !read?.next && (
                    <Badge size="sm" tone="neutral">
                      {t("After subscriptions")}
                    </Badge>
                  )}
                </div>
                <span className="block text-xs break-words text-secondary">
                  {[t(kindOf(account)), account.server, read && usageNote(read, account.key, now, t)]
                    .filter(Boolean)
                    .join(" · ")}
                </span>
              </div>
              {read && read.windows.length > 0 && (
                <div className="min-w-72 flex-2">
                  <AccountLimits
                    name={account.name}
                    usage={read}
                    percent={percent}
                    own={own}
                    now={now}
                    locked={rules.fixed}
                    onPercent={setPercent}
                  />
                </div>
              )}
              <div className="flex items-center gap-1">
                {asked === id ? (
                  <>
                    <Button size="sm" variant="ghost" onClick={() => ask("")}>
                      {t("Keep")}
                    </Button>
                    <Button
                      size="sm"
                      variant="danger"
                      disabled={busy}
                      onClick={() => void save({ type: "remove", provider: account.provider, name: account.name })}
                    >
                      {t("Remove {name}", { name: account.name })}
                    </Button>
                  </>
                ) : (
                  <Menu>
                    <MenuTrigger
                      render={<Button variant="ghost" size="icon-sm" />}
                      disabled={locked || busy}
                      aria-label={t("Actions for {command}", { command: account.name })}
                    >
                      <Icon name="ellipsis" className="size-4" />
                    </MenuTrigger>
                    <MenuContent align="end">
                      {up && <MenuItem onClick={() => move(true)}>{t("Move up")}</MenuItem>}
                      {down && <MenuItem onClick={() => move(false)}>{t("Move down")}</MenuItem>}
                      {own && (
                        <MenuItem onClick={() => void setPercent(null)}>
                          {t("Use the shared {percent}%", { percent: limits!.switch_at_percent })}
                        </MenuItem>
                      )}
                      {account.pool && <MenuItem onClick={onToken}>{t("Update token")}</MenuItem>}
                      {renews && (
                        <MenuItem onClick={() => onRenew(account)}>
                          {account.key ? t("Replace key") : t("Sign in again")}
                        </MenuItem>
                      )}
                      {(up || down || own || account.pool || renews) && <MenuSeparator />}
                      <MenuItem variant="danger" onClick={() => ask(id)}>
                        {t("Remove…")}
                      </MenuItem>
                    </MenuContent>
                  </Menu>
                )}
              </div>
            </div>
          );
        })}
      </div>
      <p className="text-xs text-secondary">
        {t(
          "A thread moves to the next account when a bar reaches the line on it, and to an API key once no subscription is left.",
        )}
      </p>
      {usage.error && <p className="text-xs text-secondary">{String(usage.error)}</p>}
    </div>
  );
}
