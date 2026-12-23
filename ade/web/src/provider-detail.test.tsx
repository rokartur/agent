// The providers page and the limit banner rendered to a string: what the user reads, which controls exist and which
// of them a lock or a running turn turns off. No value of a variable or secret is ever in the markup.
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import { ProviderDetail, type ProviderDetailProps } from "./provider-detail.tsx";
import { LimitBanner, StoppedPrompt } from "./provider-limits.tsx";
import { AddProvider, FailoverSettings, ProviderList } from "./providers-page.tsx";
import {
  resendFailed,
  type ProviderEntry,
  type ProviderStatus,
  type ProvidersView,
  type Resend,
  type SessionLimits,
  type Suggestion,
} from "./providers";

const NOW = Date.UTC(2026, 11, 20, 12, 0, 0);
const SECONDS = NOW / 1000;
const noop = () => {};
const html = (node: Parameters<typeof renderToStaticMarkup>[0]) => renderToStaticMarkup(node);

/** The buttons of a rendered string: their attributes, their visible text and whether they are off. */
function buttons(markup: string) {
  return [...markup.matchAll(/<button\b([^>]*)>([\s\S]*?)<\/button>/g)].map((found) => ({
    attrs: found[1] ?? "",
    text: (found[2] ?? "").replace(/<[^>]+>/g, ""),
    disabled: /\sdisabled=""/.test(found[1] ?? ""),
  }));
}

const button = (markup: string, text: string) => buttons(markup).find((found) => found.text.trim() === text);

function entry(patch: Partial<ProviderEntry> = {}): ProviderEntry {
  return {
    id: "codex",
    name: "Codex",
    t3: "codex",
    custom: false,
    run: "codex",
    command: ["codex", "app-server"],
    runs: ["codex", "app-server"],
    program: "codex",
    path: "~/.local/bin/codex",
    install: "npm install -g @openai/codex",
    enabled: true,
    accounts_supported: true,
    accounts: ["work", "personal"],
    default_account: "work",
    can_login: true,
    can_logout: true,
    login_methods: ["device"],
    models: "codex",
    env: [{ name: "OPENAI_API_KEY", source: "keychain", secret: true }],
    note: "",
    ...patch,
  };
}

function status(patch: Partial<ProviderStatus> = {}): ProviderStatus {
  return {
    id: "codex",
    account: "work",
    checked_at: NOW - 3 * 60_000,
    health: "ready",
    headline: "Signed in as dev@example.test · Pro",
    version: "0.179.0",
    auth: { state: "signed_in", method: "ChatGPT", email: "dev@example.test", plan: "Pro" },
    models: [
      {
        id: "gpt-5.5",
        name: "GPT-5.5",
        description: "Frontier model",
        default: true,
        efforts: ["low", "medium", "high"],
        default_effort: "medium",
      },
      { id: "gpt-5.5-mini", name: "GPT-5.5 mini", description: "", default: false, efforts: [], default_effort: "" },
    ],
    limits: { windows: [{ window: "5h", used: 64, resets_at: SECONDS + 3600 }], credits: "", reached: false },
    steps: [
      { name: "Program", ok: true, detail: "~/.local/bin/codex" },
      { name: "Limits", ok: false, detail: "account/rateLimits/read failed: [secret]" },
    ],
    ...patch,
  };
}

function detail(patch: Partial<ProviderDetailProps> = {}) {
  const props: ProviderDetailProps = {
    entry: entry(),
    account: "work",
    status: status(),
    accountStatuses: { work: status() },
    checking: false,
    failure: "",
    providersLocked: false,
    agentsLocked: false,
    now: NOW,
    session: null,
    onAccount: noop,
    onRefresh: noop,
    onLoadModels: noop,
    onAuth: noop,
    onChange: async () => true,
    onSwitchAccount: noop,
    onCliCommand: () => Promise.reject(new Error("no session")),
    ...patch,
  };
  return html(<ProviderDetail {...props} />);
}

describe("a provider's detail", () => {
  test("a signed-in Codex shows its login, accounts, models, limits and checks", () => {
    const out = detail();
    expect(out).toContain("Ready");
    expect(out).toContain("Signed in as dev@example.test · Pro");
    expect(out).toContain("checked 3 min ago");
    expect(out).toContain("Codex app server");
    expect(button(out, "Refresh provider status")?.disabled).toBe(false);
    expect(button(out, "Sign in")).toBeDefined();
    expect(button(out, "Sign in with a device code")).toBeDefined();
    expect(button(out, "Sign out")).toBeDefined();
    expect(out).toContain("Sign-in · work");
    for (const name of ["Show Default login", "Show work", "Show personal"]) {
      expect(buttons(out).some((found) => found.attrs.includes(`aria-label="${name}"`))).toBe(true);
    }
    expect(buttons(out).find((found) => found.attrs.includes('aria-label="Move work up"'))?.disabled).toBe(true);
    expect(buttons(out).find((found) => found.attrs.includes('aria-label="Move work down"'))?.disabled).toBe(false);
    expect(out).toContain("GPT-5.5");
    expect(out).toContain("Reasoning: low, medium (default), high");
    expect(out).toContain('aria-valuenow="36"');
    expect(out).toContain("36% remaining · resets in 1 h");
    expect(out).toContain("account/rateLimits/read failed: [secret]");
    expect(button(out, "Copy diagnostics")).toBeDefined();
  });

  test("a variable shows its name and where its value comes from", () => {
    const out = detail();
    expect(out).toContain("OPENAI_API_KEY");
    expect(out).toContain("Keychain");
    expect(buttons(out).find((found) => found.attrs.includes('aria-label="Remove OPENAI_API_KEY"'))?.disabled).toBe(
      false,
    );
  });

  test("a provider that is not installed says how to install it and runs nothing", () => {
    const out = detail({ entry: entry({ path: null }), status: undefined });
    expect(out).toContain("Not installed");
    expect(out).toContain("npm install -g @openai/codex");
    expect(button(out, "Refresh provider status")?.disabled).toBe(true);
    expect(button(out, "Sign in")?.disabled).toBe(true);
  });

  test("a lock of policy.json leaves the accounts and variables read-only", () => {
    expect(button(detail(), "Make default")?.disabled).toBe(false);
    const out = detail({ agentsLocked: true });
    expect(button(out, "Make default")?.disabled).toBe(true);
    expect(button(out, "Remove")?.disabled).toBe(true);
    expect(buttons(out).find((found) => found.attrs.includes('aria-label="Remove OPENAI_API_KEY"'))?.disabled).toBe(
      true,
    );
  });

  test("a session of the provider can move to another account, but not during a turn", () => {
    const session = { id: "s1", agent: "Codex", account: "work", agentCli: false, slashCommands: false, running: true };
    const out = detail({ session });
    expect(out).toContain("This session");
    const use = button(out, "Use in this session");
    expect(use?.disabled).toBe(true);
    expect(use?.attrs).toContain("A turn is running");
  });

  test("an ACP agent loads its models on request and a local one can be removed", () => {
    const custom = entry({
      id: "custom:Devin",
      name: "Devin",
      t3: "acpRegistry",
      custom: true,
      run: "acp",
      command: ["dsh", "acp"],
      runs: ["dsh", "acp"],
      program: "dsh",
      accounts_supported: false,
      accounts: [],
      default_account: "",
      can_login: false,
      can_logout: false,
      login_methods: [],
      models: "session",
      env: [],
    });
    const out = detail({ entry: custom, status: status({ id: custom.id, account: "", models: [], limits: null }) });
    expect(button(out, "Load models")?.disabled).toBe(false);
    expect(button(out, "Remove Devin")).toBeDefined();
    expect(out).toContain("Environment");
    expect(out).toContain("Value or reference");
    expect(out).not.toContain("Sign-in");
  });

  test("Agent CLI keeps its own accounts and models, read from a live session's slash commands", () => {
    const agent = entry({
      id: "agent-serve",
      name: "agent serve",
      t3: null,
      run: "agent_serve",
      accounts_supported: false,
      accounts: [],
      default_account: "",
      login_methods: [],
      models: "agent_cli",
    });
    const alone = detail({ entry: agent, status: status({ id: "agent-serve", models: [], limits: null }) });
    expect(alone).toContain("Open a thread to see its models");
    expect(button(alone, "Accounts")).toBeUndefined();
    const session = {
      id: "s1",
      agent: "agent serve",
      account: "",
      agentCli: true,
      slashCommands: true,
      running: false,
    };
    const live = detail({ entry: agent, session, status: status({ id: "agent-serve", models: [], limits: null }) });
    for (const name of ["Accounts", "Models", "Usage"]) expect(button(live, name)).toBeDefined();
  });
});

describe("the list", () => {
  const providers = [
    entry(),
    entry({ id: "kiro", name: "Kiro", path: null }),
    entry({ id: "fx", name: "fx", enabled: false }),
  ];
  const statuses = [
    { status: status(), failure: "" },
    { status: undefined, failure: "" },
    { status: undefined, failure: "" },
  ];

  test("each row says its state in words, the selected one is current and its switch is named", () => {
    const out = html(
      <ProviderList
        providers={providers}
        statuses={statuses}
        selected="codex"
        locked={false}
        onSelect={noop}
        onToggle={noop}
        onAdd={noop}
      />,
    );
    expect(out).toContain('aria-current="true"');
    expect(out).toContain('data-provider="codex"');
    expect(out).toContain("Signed in as dev@example.test · Pro");
    expect(out).toContain("Not installed");
    expect(out).toContain("Turned off");
    for (const name of ["Codex", "Kiro", "fx"]) expect(out).toContain(`aria-label="Enable ${name}"`);
    expect(button(out, "Add provider")?.disabled).toBe(false);
  });

  test("a lock of policy.json leaves the providers as they are", () => {
    const out = html(
      <ProviderList
        providers={providers}
        statuses={statuses}
        selected="codex"
        locked
        onSelect={noop}
        onToggle={noop}
        onAdd={noop}
      />,
    );
    expect(button(out, "Add provider")?.disabled).toBe(true);
  });
});

describe("the failover", () => {
  const view = (patch: Partial<ProvidersView> = {}): ProvidersView => ({
    providers: [entry(), entry({ id: "muse", name: "Muse Code", run: "terminal" })],
    failover: { mode: "auto", when_all_limited: "fallback", resume: true, fallback: "codex" },
    providers_locked: false,
    agents_locked: false,
    max_mode: "",
    ...patch,
  });

  test("its choices show, the fallback only when every account is limited", () => {
    const out = html(<FailoverSettings view={view()} onChange={noop} />);
    expect(out).toContain("When a limit is reached");
    expect(out).toContain("Once its turn ends, the session moves to the next account that no limit holds.");
    expect(out).toContain("Fall back to");
    expect(out).toContain('aria-label="Send the stopped prompt again"');
    const waits = html(
      <FailoverSettings view={view({ failover: { ...view().failover, when_all_limited: "wait" } })} onChange={noop} />,
    );
    expect(waits).not.toContain("Fall back to");
  });

  test("a lock shows the policy as words", () => {
    const out = html(<FailoverSettings view={view({ providers_locked: true })} onChange={noop} />);
    expect(out).toContain("Automatic");
    expect(out).toContain("Codex");
  });

  test("the local ACP dialog stays closed until asked for", () => {
    expect(html(<AddProvider open={false} onClose={noop} onAdd={async () => ""} />)).not.toContain("Add agent");
  });
});

describe("the banner", () => {
  const limits = (patch: Partial<SessionLimits> = {}): SessionLimits => ({
    session: "s1",
    agent: "Codex",
    account: "work",
    agent_cli: false,
    slash_commands: false,
    accounts_supported: true,
    chatgpt: false,
    limits: { windows: [{ window: "5h", used: 100, resets_at: SECONDS + 7200 }], credits: "", reached: true },
    seq: 7,
    resets_at: SECONDS + 7200,
    running: false,
    accounts: [
      { name: "work", current: true, limits: null, limited: true, resets_at: SECONDS + 7200 },
      { name: "personal", current: false, limits: null, limited: false, resets_at: 0 },
      { name: "spare", current: false, limits: null, limited: false, resets_at: 0 },
    ],
    policy: { mode: "ask", when_all_limited: "wait", resume: false, fallback: "" },
    suggestion: { type: "switch_account", account: "personal" },
    ...patch,
  });
  const banner = (shown: SessionLimits, running = false) =>
    html(
      <LimitBanner
        limits={shown}
        now={NOW}
        running={running}
        busy={false}
        note=""
        onSwitchAccount={noop}
        onSwitchAgent={noop}
        onDismiss={noop}
      />,
    );

  test("it names the account, the window and its reset, and offers the next account first", () => {
    const out = banner(limits());
    expect(out).toContain("Usage limit reached");
    expect(out).toContain("Codex · work · resets in 2 h");
    expect(out).toContain('aria-valuenow="0"');
    const offered = buttons(out).filter((found) => found.text.startsWith("Switch to"));
    expect(offered.map((found) => found.text)).toEqual(["Switch to personal", "Switch to spare"]);
  });

  test("a ChatGPT connection names ChatGPT, shows no window and links to its usage page", () => {
    const out = banner(limits({ chatgpt: true, limits: { windows: [], credits: "", reached: true }, resets_at: 0 }));
    expect(out).toContain("ChatGPT usage limit reached");
    expect(out).not.toContain('role="progressbar"');
    expect(button(out, "Manage usage")).toBeTruthy();
    expect(button(banner(limits()), "Manage usage")).toBeFalsy();
  });

  test("a switch waits for the turn to end", () => {
    const out = banner(limits(), true);
    expect(out).toContain("A switch waits for the turn to end.");
    expect(button(out, "Switch to personal")?.disabled).toBe(true);
  });

  test("with every account limited it says when the first resets, and Agent CLI is left to itself", () => {
    const all = limits({ accounts: [], suggestion: { type: "wait", until: SECONDS + 600 } });
    expect(banner(all)).toContain("Every account is limited: resets in 10 min");
    const cli = banner(limits({ agent: "agent serve", agent_cli: true, accounts_supported: false, accounts: [] }));
    expect(cli).toContain("/account in the session picks one");
  });

  test("a fallback agent is offered by name", () => {
    const suggestion: Suggestion = { type: "switch_agent", name: "Claude Code", command: ["claude-agent-acp"] };
    const out = banner(limits({ accounts: [], suggestion }));
    expect(button(out, "Switch to Claude Code")).toBeDefined();
  });
});

describe("the stopped prompt", () => {
  const prompt = (patch: Partial<Resend> = {}): Resend => ({
    text: "fix the build\nthen push",
    attachments: [],
    actions: [],
    draft: false,
    ...patch,
  });
  const panel = (resend: Resend, failed = "") =>
    html(<StoppedPrompt resend={resend} failed={failed} onSend={noop} onClose={noop} />);
  const labels = (markup: string) => buttons(markup).map((found) => found.text.trim());

  test("a turn that acted lists what may happen twice, and the prompt goes once more only on Send it again", () => {
    const actions = ["cargo test", "Edit src/lib.rs", "Changed /work/src/lib.rs", "git push", "Started the task docs"];
    const out = panel(prompt({ actions, draft: true }));
    expect(out).toContain('role="status"');
    expect(out).toContain("Send the stopped prompt again?");
    expect(out).toContain("“fix the build”");
    expect(out).not.toContain("then push");
    expect(out).toContain("Its turn already did this before the limit stopped it, and sending it again may do");
    expect(out).toContain("A new draft waits in the composer. Sending this prompt leaves it as it is.");
    expect(out).toContain('<li class="truncate">git push</li>');
    expect(out).toContain('<li class="truncate">and 1 more</li>');
    expect(out).not.toContain("Started the task docs");
    expect(labels(out)).toEqual(["Send it again", "Copy prompt", "Don&#x27;t send"]);
  });

  test("a new draft alone is the reason to ask, with nothing listed", () => {
    const out = panel(prompt({ draft: true }));
    expect(out).toContain("A new draft waits in the composer.");
    expect(out).not.toContain("<ul");
  });

  test("a send the window refused is an alert with the reason and no way to send it again from here", () => {
    const out = panel(prompt(), resendFailed("A turn is running. Your draft is unchanged."));
    expect(out).toContain('role="alert"');
    expect(out).toContain("The stopped prompt was not sent again");
    expect(out).toContain("A turn is running. Your draft is unchanged. It is not retried, so nothing runs twice");
    expect(out).not.toContain("Its turn already did this");
    expect(labels(out)).toEqual(["Copy prompt", "Close"]);
  });
});
