// The accounts Agent's threads run on, as Settings → Providers and the sign-in dialog show them.
import type { AccountUsage_Serialize as AccountUsage, DeviceAccount, DeviceLogin } from "./bindings";
import { msg } from "./internationalization";
import type { Release } from "./provider-registry";
import type { Tone } from "./providers";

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
export const keyProvider = (id: string) => (id === "openai-codex" ? "OpenAI (Codex models)" : accountProvider(id));

export interface SignInMethod {
  id: string;
  name: string;
  description?: string;
}

/** Named as the flags of `claude auth login`. */
export const CLAUDE_METHODS: readonly SignInMethod[] = [
  {
    id: "claudeai",
    name: msg("Claude subscription"),
    description: msg("Use a Claude Pro, Max, Team, or Enterprise plan."),
  },
  {
    id: "console",
    name: msg("Anthropic Console"),
    description: msg("Use API usage billing from an Anthropic Console account."),
  },
  { id: "sso", name: msg("Single sign-on"), description: msg("Use your organization's SSO.") },
];

export const COPILOT_METHODS: readonly SignInMethod[] = [
  { id: "github", name: "GitHub.com" },
  { id: "enterprise", name: "GitHub Enterprise Cloud (ghe.com)" },
];

/** The subscriptions `agent --login-stdio` signs in, with the name `/login` suggests for a first account. The ids of
 * `methods` are the CLI's. */
export const SUBSCRIPTIONS: { provider: string; name: string; account: string; methods?: readonly SignInMethod[] }[] = [
  { provider: "anthropic", name: "Claude", account: "claude", methods: CLAUDE_METHODS },
  { provider: "openai-codex", name: "ChatGPT", account: "codex" },
  {
    provider: "github-copilot",
    name: "GitHub Copilot",
    account: "copilot",
    methods: COPILOT_METHODS,
  },
  { provider: "xai-grok", name: "Grok", account: "grok" },
];
export const subscriptionOf = (provider: string) => SUBSCRIPTIONS.find((known) => known.provider === provider);

/** The accounts under their providers, each provider's in the order Agent tries them: subscriptions, then API keys. */
export function accountGroups(accounts: readonly DeviceAccount[]) {
  const groups = new Map<string, DeviceAccount[]>();
  for (const account of accounts.toSorted((a, b) => Number(a.key) - Number(b.key)))
    groups.set(account.provider, [...(groups.get(account.provider) ?? []), account]);
  return [...groups].map(([provider, rows]) => ({ provider, rows }));
}

/** `name` where no account of `provider` has it: "openai", then "openai 2". */
export function freeName(accounts: readonly DeviceAccount[], provider: string, name = provider) {
  const taken = new Set(accounts.filter((account) => account.provider === provider).map((account) => account.name));
  if (!taken.has(name)) return name;
  let next = 2;
  while (taken.has(`${name} ${next}`)) next += 1;
  return `${name} ${next}`;
}

/** The dot of a provider's row: green only once the limits of each account were read, a warning when a read failed. */
export function accountsTone(
  rows: readonly DeviceAccount[],
  usage: readonly AccountUsage[] | undefined,
  failed: boolean,
): Tone {
  const read = rows.map((account) =>
    usage?.find((row) => row.provider === account.provider && row.name === account.name),
  );
  if (failed || read.some((row) => row?.error)) return "warning";
  return read.every(Boolean) ? "success" : "neutral";
}

/** What the list of providers calls the row of a provider with accounts, where an agent can have the provider's id. */
export const accountRow = (provider: string) => `accounts of ${provider}`;

/** What Add provider adds: an account of Agent, or another agent. */
export type Choice =
  | { kind: "subscription"; provider: string }
  | { kind: "pool"; login: DeviceLogin }
  | { kind: "key" }
  | { kind: "command" }
  | { kind: "agent"; release: Release };

export function choiceKey(choice: Choice) {
  if (choice.kind === "subscription") return choice.provider;
  if (choice.kind === "pool") return `${choice.login.plugin}/${choice.login.name}`;
  return choice.kind === "agent" ? `agent:${choice.release.id}` : choice.kind;
}

/** Whether an account of the choice's kind is saved. */
export const isAdded = (accounts: readonly DeviceAccount[], choice: Choice) =>
  accounts.some((account) => {
    if (choice.kind === "subscription") return account.provider === choice.provider && !account.key;
    return choice.kind === "pool" ? account.pool : choice.kind === "key" && account.key;
  });

/** The form of one choice as typed. A field that is absent still has its suggestion. */
export interface Draft {
  name?: string;
  provider?: string;
  server?: string;
  secret?: string;
  program?: string;
  args?: string;
  auto?: boolean;
}

/** Where the dialog opens when it is asked for one provider; `again` names the saved account to renew. */
export type Start = { choice: Choice; draft?: Draft; again?: string };

/** "Add account" of `provider`: its sign-in, the only plugin that offers a pool, or its API key. */
export function startAt(provider: string, methods: readonly DeviceLogin[], keys: readonly string[]): Start | undefined {
  if (subscriptionOf(provider)) return { choice: { kind: "subscription", provider } };
  if (provider === "usagefleet" && methods.length === 1) return { choice: { kind: "pool", login: methods[0]! } };
  return keys.includes(provider) ? { choice: { kind: "key" }, draft: { provider } } : undefined;
}

/** The provider an account of the choice belongs to; none for another agent. */
export function choiceProvider(choice: Choice, draft: Draft) {
  if (choice.kind === "subscription") return choice.provider;
  if (choice.kind === "pool") return "usagefleet";
  return choice.kind === "key" ? (draft.provider ?? "anthropic") : undefined;
}

/** The form with its suggestions filled in. */
export function filled(choice: Choice, draft: Draft, accounts: readonly DeviceAccount[]) {
  const provider = choiceProvider(choice, draft);
  const suggested = choice.kind === "subscription" ? subscriptionOf(choice.provider)!.account : (provider ?? "");
  return {
    provider: provider ?? "",
    name:
      draft.name ??
      (choice.kind === "agent" ? choice.release.name : provider ? freeName(accounts, provider, suggested) : ""),
    server: draft.server ?? (choice.kind === "pool" ? choice.login.url : ""),
    secret: draft.secret ?? "",
    program: draft.program ?? "",
    args: draft.args ?? "",
    auto: draft.auto ?? false,
  };
}

/** What stops the form, by field, in English: the dialog translates it. */
export function draftProblems(
  choice: Choice,
  form: ReturnType<typeof filled>,
  accounts: readonly DeviceAccount[],
  again?: string,
) {
  const problems: Partial<Record<"name" | "server" | "secret" | "program", string>> = {};
  const name = form.name.trim();
  if (!name) problems.name = msg("Enter a name.");
  else if (!again && accounts.some((account) => account.provider === form.provider && account.name === name))
    problems.name = msg("This account already exists. Choose another name.");
  if (choice.kind === "pool" && !form.server.trim()) problems.server = msg("Enter the address of the server.");
  if (choice.kind === "pool" && !form.secret.trim()) problems.secret = msg("Enter the device token.");
  if (choice.kind === "key" && !form.secret.trim()) problems.secret = msg("Enter the API key.");
  if (choice.kind === "command" && !form.program.trim())
    problems.program = msg("Enter the command that starts the agent.");
  if (choice.kind === "agent" && !choice.release.verified && !form.program.trim())
    problems.program = msg("Enter the full path of the agent's program.");
  return problems;
}
