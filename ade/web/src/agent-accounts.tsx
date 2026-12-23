// Settings → Providers → Agent: the accounts Agent's threads run on, kept by its CLI in `~/.agents/accounts.json`.
// Subscriptions sign in with the CLI's own login; API keys are typed here and never come back over IPC.
import { Badge } from "@rokartur/ui/badge";
import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { SelectControl, SelectPopup, SelectRoot, SelectTrigger } from "@rokartur/ui/select";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { lazy, Suspense, useRef, useState } from "react";
import type { DeviceAccount, DeviceAccountEdit, DeviceAccounts, ProviderRouting } from "./bindings";
import type { AccountMode } from "./device-accounts";
import { Icon } from "./icon";
import type { TerminalCommand } from "./providers";
import { providerAuthCommand } from "./providers-ipc";

const DeviceAccountDialog = lazy(() => import("./device-accounts"));
const ProviderAuthTerminal = lazy(async () => ({
  default: (await import("./provider-auth-terminal")).ProviderAuthTerminal,
}));

export const ACCOUNTS_KEY = ["device-accounts"] as const;
const ROUTING_KEY = ["provider-routing"] as const;
const call = (change: DeviceAccountEdit | null) => invoke<DeviceAccounts>("device_accounts", { change });

const NAMES: Record<string, string> = {
  anthropic: "Anthropic",
  "openai-codex": "ChatGPT (Codex)",
  "github-copilot": "GitHub Copilot",
  "xai-grok": "Grok",
  usagefleet: "UsageFleet",
  openrouter: "OpenRouter",
  openai: "OpenAI",
  groq: "Groq",
  cerebras: "Cerebras",
  mistral: "Mistral",
  xai: "xAI",
  meta: "Meta",
  deepseek: "DeepSeek",
  together: "Together AI",
  fireworks: "Fireworks AI",
  deepinfra: "DeepInfra",
  novita: "Novita AI",
  perplexity: "Perplexity",
  huggingface: "Hugging Face",
  nvidia: "NVIDIA",
  baseten: "Baseten",
  nebius: "Nebius",
  scaleway: "Scaleway",
  stackit: "STACKIT",
  chutes: "Chutes",
  cortecs: "Cortecs",
  fpt: "FPT Cloud",
  firmware: "Firmware",
  "302ai": "302.AI",
  conifer: "Conifer",
  celeris: "Celeris",
  orcarouter: "OrcaRouter",
  "vercel-ai-gateway": "Vercel AI Gateway",
  opencode: "OpenCode Zen",
  "opencode-go": "OpenCode Go",
  moonshotai: "Moonshot AI",
  "moonshotai-cn": "Moonshot AI (China)",
  "kimi-coding": "Kimi for Coding",
  zai: "Z.ai",
  "zai-coding-cn": "Z.ai Coding (China)",
  minimax: "MiniMax",
  "minimax-cn": "MiniMax (China)",
  "alibaba-coding-plan": "Alibaba Coding Plan",
  "qwen-token-plan": "Qwen Token Plan",
  xiaomi: "Xiaomi MiMo",
  "ant-ling": "Ant Ling",
};
export const accountProvider = (id: string) => NAMES[id] ?? id;

/** The name in the key form: an OpenAI key can serve the models of a ChatGPT subscription or OpenAI's own list. */
const keyProvider = (id: string) => (id === "openai-codex" ? "OpenAI (Codex models)" : accountProvider(id));

/** The account a new thread starts on: the provider's default, else its first one, as Agent's CLI picks it. */
export const usedFirst = (rows: readonly DeviceAccount[], chosen: string | undefined) =>
  rows.find((row) => row.name === chosen) ?? rows[0];

/** The accounts under their providers, each provider's in the order Agent tries them. */
export function accountGroups(accounts: readonly DeviceAccount[]) {
  const groups = new Map<string, DeviceAccount[]>();
  for (const account of accounts) groups.set(account.provider, [...(groups.get(account.provider) ?? []), account]);
  return [...groups].map(([provider, rows]) => ({ provider, rows }));
}

/** A name no account of `provider` has: "openai", then "openai 2". */
export function freeName(accounts: readonly DeviceAccount[], provider: string) {
  const taken = new Set(accounts.filter((account) => account.provider === provider).map((account) => account.name));
  if (!taken.has(provider)) return provider;
  let next = 2;
  while (taken.has(`${provider} ${next}`)) next += 1;
  return `${provider} ${next}`;
}

const kindOf = (account: DeviceAccount) => (account.key ? "API key" : account.pool ? "UsageFleet" : "Subscription");

export function AgentAccounts({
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
  const view = useQuery({ queryKey: ACCOUNTS_KEY, queryFn: () => call(null), retry: false, enabled: !locked });
  const routing = useQuery({
    queryKey: ROUTING_KEY,
    queryFn: () => invoke<ProviderRouting>("provider_routing", { change: null }),
    retry: false,
    enabled: !locked,
  });
  const [adding, add] = useState(false);
  const [error, fail] = useState("");
  const [busy, working] = useState(false);
  const [asked, ask] = useState("");
  const [terminal, setTerminal] = useState<TerminalCommand>();
  const [dialog, open] = useState<AccountMode>();
  const saving = useRef(false);
  const accounts = view.data?.accounts ?? [];
  // "Default account for …" on this page lists the accounts too.
  const changed = () => {
    void client.invalidateQueries({ queryKey: ROUTING_KEY });
    onChanged();
  };
  // The key stays out of query keys, mutation variables and query data.
  const save = async (change: DeviceAccountEdit) => {
    if (saving.current) return false;
    saving.current = true;
    working(true);
    fail("");
    try {
      const next = await call(change);
      await client.cancelQueries({ queryKey: ACCOUNTS_KEY });
      client.setQueryData(ACCOUNTS_KEY, next);
      ask("");
      changed();
      return true;
    } catch (cause) {
      fail(String(cause));
      return false;
    } finally {
      saving.current = false;
      working(false);
    }
  };
  const reread = () => {
    void client.invalidateQueries({ queryKey: ACCOUNTS_KEY });
    changed();
  };
  const subscribe = async () => {
    fail("");
    // A plugin's own sign-in, such as UsageFleet's, is a form of the login dialog; the rest is the CLI's panel.
    if (view.data?.methods.length) return open("/login");
    try {
      setTerminal(await providerAuthCommand("agent-serve", "", "login"));
    } catch (cause) {
      fail(String(cause));
    }
  };
  return (
    <section aria-label="Accounts" className="space-y-2">
      <div className="flex min-h-7 flex-wrap items-center gap-2">
        <h4 className="flex-1 text-sm font-medium">Accounts</h4>
        <Button
          size="sm"
          variant="secondary"
          className="shrink-0"
          disabled={locked || !installed}
          onClick={() => void subscribe()}
        >
          Add subscription
        </Button>
        <Button
          size="sm"
          variant="secondary"
          className="shrink-0"
          disabled={locked || !view.data}
          onClick={() => add(!adding)}
        >
          {adding ? "Cancel" : "Add API key"}
        </Button>
      </div>
      <p className="text-xs text-secondary">
        Add as many as you like, several to a provider too. A thread uses a provider’s default account, or its first
        one, and moves to the next one when it reaches its limit. Antigravity’s accounts are on its own page.
      </p>
      {adding && view.data && (
        <KeyForm
          accounts={accounts}
          providers={view.data.keys}
          busy={busy}
          onSave={async (change) => {
            if (await save(change)) add(false);
          }}
        />
      )}
      {accountGroups(accounts).map(({ provider, rows }) => (
        <div key={provider} role="group" aria-label={accountProvider(provider)} className="space-y-1">
          <h5 className="px-0.5 pt-1 text-xs text-secondary">{accountProvider(provider)}</h5>
          <div className="overflow-hidden rounded-xl border border-border/60 bg-surface *:not-first:border-t *:not-first:border-border/50">
            {rows.map((account, place) => {
              const id = `${account.provider}/${account.name}`;
              const move = (up: boolean) =>
                void save({ type: "move", provider: account.provider, name: account.name, up });
              return (
                <div
                  key={account.name}
                  data-account={id}
                  className="flex min-h-12 flex-wrap items-center gap-x-3 gap-y-1 px-3 py-2"
                >
                  <div className="min-w-0 flex-1">
                    <span className="block truncate text-sm font-medium">{account.name}</span>
                    <span className="block truncate text-xs text-secondary">
                      {kindOf(account)}
                      {account.server && ` · ${account.server}`}
                    </span>
                  </div>
                  {rows.length > 1 && account === usedFirst(rows, routing.data?.limits?.defaults[provider]) && (
                    <Badge size="sm" tone="info">
                      Used first
                    </Badge>
                  )}
                  <div className="flex items-center gap-1">
                    {account.pool && (
                      <Button size="sm" variant="ghost" disabled={locked || busy} onClick={() => open("/usagefleet")}>
                        Update token
                      </Button>
                    )}
                    {rows.length > 1 && (
                      <>
                        <Button
                          size="sm"
                          variant="ghost"
                          aria-label={`Move ${account.name} up`}
                          disabled={locked || busy || place === 0}
                          onClick={() => move(true)}
                        >
                          <Icon name="arrow-up" />
                        </Button>
                        <Button
                          size="sm"
                          variant="ghost"
                          aria-label={`Move ${account.name} down`}
                          disabled={locked || busy || place === rows.length - 1}
                          onClick={() => move(false)}
                        >
                          <Icon name="arrow-down" />
                        </Button>
                      </>
                    )}
                    {asked === id ? (
                      <>
                        <Button size="sm" variant="ghost" onClick={() => ask("")}>
                          Keep
                        </Button>
                        <Button
                          size="sm"
                          variant="danger"
                          disabled={busy}
                          onClick={() => void save({ type: "remove", provider: account.provider, name: account.name })}
                        >
                          Remove {account.name}
                        </Button>
                      </>
                    ) : (
                      <Button
                        size="sm"
                        variant="ghost"
                        aria-label={`Remove ${account.name}…`}
                        disabled={locked || busy}
                        onClick={() => ask(id)}
                      >
                        Remove
                      </Button>
                    )}
                  </div>
                </div>
              );
            })}
          </div>
        </div>
      ))}
      {view.data && accounts.length === 0 && !adding && (
        <p className="text-xs text-secondary">No accounts yet. Sign in with a subscription or add an API key.</p>
      )}
      {(error || view.error) && (
        <p role="alert" className="text-xs text-danger">
          {error || String(view.error)}
        </p>
      )}
      <Suspense fallback={null}>
        {terminal && (
          <ProviderAuthTerminal
            command={terminal}
            onClose={() => {
              setTerminal(undefined);
              reread();
            }}
          />
        )}
        {dialog && (
          <DeviceAccountDialog
            mode={dialog}
            close={() => {
              open(undefined);
              reread();
            }}
          />
        )}
      </Suspense>
    </section>
  );
}

function KeyForm({
  accounts,
  providers,
  busy,
  onSave,
}: {
  accounts: readonly DeviceAccount[];
  providers: readonly string[];
  busy: boolean;
  onSave: (change: DeviceAccountEdit) => Promise<void>;
}) {
  const [provider, pick] = useState("anthropic");
  const [named, setNamed] = useState<string>();
  const [confirmed, confirm] = useState(false);
  const suggested = freeName(accounts, provider);
  const name = named ?? suggested;
  return (
    <form
      aria-label="Add API key"
      autoComplete="off"
      className="space-y-3 rounded-xl border border-border/60 bg-surface p-3"
      onSubmit={(event) => {
        event.preventDefault();
        const key = String(new FormData(event.currentTarget).get("key") ?? "").trim();
        const taken = accounts.some((account) => account.provider === provider && account.name === name.trim());
        if (taken && !confirmed) return confirm(true);
        void onSave({ type: "key", provider, name: name.trim(), key, replace: taken });
      }}
    >
      <div className="flex flex-wrap items-end gap-3">
        <SelectRoot
          label="Provider"
          options={providers.map((id) => ({ value: id, label: keyProvider(id) }))}
          value={provider}
          onValueChange={(next) => {
            pick(next);
            confirm(false);
          }}
        >
          <SelectControl>
            <SelectTrigger aria-label="API key provider" className="w-52 gap-1 px-2" />
            <SelectPopup />
          </SelectControl>
        </SelectRoot>
        <div className="min-w-40 flex-1">
          <Input
            required
            label="Account name"
            value={name}
            spellCheck={false}
            onChange={(event) => {
              setNamed(event.target.value);
              confirm(false);
            }}
          />
        </div>
      </div>
      <Input required label="API key" name="key" type="password" autoComplete="new-password" spellCheck={false} />
      <p className="text-xs text-secondary">
        Kept on this device in ~/.agents/accounts.json, which only you can read. This page never shows it again.
      </p>
      {confirmed && (
        <p role="alert" className="text-xs">
          {name.trim()} already exists. Save again to replace its key.
        </p>
      )}
      <Button type="submit" size="sm" loading={busy} disabled={!name.trim()}>
        {confirmed ? "Replace key" : "Save API key"}
      </Button>
    </form>
  );
}
