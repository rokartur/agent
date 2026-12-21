// What "Use Agent in another app (MCP)" says and offers, apart from how it draws it: why the wizard cannot run yet,
// the addresses an app can reach the endpoint under, what an app may be given, the apps with a known way in, and the
// words for a sign-in that waits, a tool and a webhook subscription.
// The steps, the app list and their wording are adapted from T3 Code, apps/web/src/components/mcp/mcpApps.ts,
// apps/web/src/components/mcp/UseInAnotherAppDialog.tsx and apps/web/src/components/auth/ConnectAgentSurface.tsx at
// 3f4e5a218213c8885d9fe10f2c4478829385e5fc, without T3 Connect: Agent opens no tunnel, so an app reaches this
// computer under its own address or one the owner routed to it.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import type { ClientAccessView, ScopeOption } from "./client-access-ipc";
import { since, until } from "./client-access-model";
import type { ExternalMcpView, PendingView, SubscriptionView, ToolView } from "./external-mcp-ipc";

export const READ = "orchestration:read";
export const OPERATE = "orchestration:operate";
/** How long Approve stays unarmed after a sign-in is shown, so a page that pops up under a click is not approved. */
export const ARM_DELAY_MS = 700;

/** Why the wizard cannot make an address or a code yet. */
export type Gate =
  | { kind: "open" }
  | { kind: "off" | "stopped" | "locked" | "problem"; title: string; lines: string[] };

export function gate(access: ClientAccessView, mcp: ExternalMcpView): Gate {
  if (mcp.problem) return { kind: "problem", title: "Agent cannot use its MCP settings", lines: [mcp.problem] };
  if (access.locked)
    return { kind: "locked", title: "The client access settings cannot be used", lines: [access.problem] };
  if (!access.enabled)
    return {
      kind: "off",
      title: "Turn on client access first",
      lines: [
        "An app reaches Agent through client access: a server on this computer only (127.0.0.1). It is off, so nothing listens.",
        "Turning it on connects nothing. Each app still needs a code from you, or your approval in Agent.",
      ],
    };
  if (!access.running) return { kind: "stopped", title: "Client access is not running", lines: [access.problem] };
  return { kind: "open" };
}

/** An address an app can reach the endpoint under. */
export type Reach = {
  /** The origin, as client access declares it; also what a code is made for. */
  origin: string;
  /** The MCP URL an app is given. */
  url: string;
  label: string;
  /** This computer's own address: only an app that runs here reaches it. */
  local: boolean;
  /** An app can sign in through it. Plain `http://` beyond this computer is refused by the endpoint. */
  usable: boolean;
  note: string;
};

/** The endpoint's address under `origin`. */
export const mcpUrl = (origin: string) => `${origin.replace(/\/+$/, "")}/mcp`;

/** The addresses the endpoint answers under: this computer's own first, then the ones the owner declared. */
export function reaches(access: ClientAccessView): Reach[] {
  const own: Reach[] = access.local
    ? [
        {
          origin: access.local,
          url: mcpUrl(access.local),
          label: `This computer only (${access.local})`,
          local: true,
          usable: true,
          note: "For an app that runs on this computer.",
        },
      ]
    : [];
  return [
    ...own,
    ...access.addresses.map((address) => ({
      origin: address.origin,
      url: mcpUrl(address.origin),
      label: address.origin,
      local: false,
      usable: address.https,
      note: address.https
        ? "For an app that can reach this address."
        : "Not encrypted, so an app cannot sign in through it. Route an https:// address instead.",
    })),
  ];
}

/** The address the Connect step starts on: the first an app of this kind can use, else the first usable one. */
export function startingReach(list: Reach[], app: McpApp | null): Reach | null {
  const usable = list.filter((reach) => reach.usable);
  return (app?.runs === "cloud" ? usable.find((reach) => !reach.local) : undefined) ?? usable[0] ?? null;
}

/** What the owner may let an app do. */
export type AccessLevel = {
  id: "read" | "operate";
  title: string;
  description: string;
  /** What client access is asked to pair the app with. */
  scopes: string[];
};

const LEVELS: AccessLevel[] = [
  {
    id: "read",
    title: "Read only",
    description: "Read projects and threads. Cannot start, message or change anything.",
    scopes: [READ],
  },
  {
    id: "operate",
    title: "Operate tasks",
    description:
      "Also start, message, stop and file threads, and answer an agent's questions. Approving an action and the permission mode stay with you in Agent.",
    scopes: [READ, OPERATE],
  },
];

/** The levels this computer gives an outside app, least first. One whose scope the app refuses is not offered. */
export function accessLevels(mcp: ExternalMcpView): AccessLevel[] {
  return LEVELS.filter((level) => level.scopes.every((scope) => mcp.scopes.includes(scope)));
}

/** The level `scopes` amount to: the widest one they cover, or null when they cover none. */
export function levelOf(scopes: readonly string[], levels: AccessLevel[]): AccessLevel | null {
  const held = new Set([READ, ...scopes]);
  return levels.findLast((level) => level.scopes.every((scope) => held.has(scope))) ?? null;
}

/** How an app is handed the endpoint's address. Every `link` is https. */
export type McpAppHandoff =
  /** Opens the app's add form with Agent filled in. */
  | { kind: "open"; link: (url: string) => string }
  /** Copies the URL, then opens the page it goes on. */
  | { kind: "copy-url"; link: string }
  /** Copies a message for the app's chat, then opens the app. */
  | { kind: "copy-message"; link: string; message: (url: string) => string }
  /** Commands to run where the app runs. */
  | { kind: "commands"; commands: (url: string) => string[] };

export type McpApp = {
  id: string;
  name: string;
  /** Its mark in `brands.ts`, when Agent has one. */
  brand?: string;
  /** A cloud app comes from the internet: it needs an `https://` address open to it. A local one runs where its
   * commands are run. */
  runs: "cloud" | "local";
  handoff: McpAppHandoff;
  /** "Set up another way", next to the URL. */
  steps: string[];
  /** One line under the primary action. */
  note?: string;
  docs?: string;
};

const encoded = encodeURIComponent;

export const MCP_APPS: McpApp[] = [
  {
    id: "poke",
    name: "Poke",
    runs: "cloud",
    handoff: { kind: "open", link: (url) => `https://poke.com/integrations/new?name=Agent&url=${encoded(url)}` },
    steps: ["Open poke.com/integrations/new.", "Paste the URL and add the integration."],
    docs: "https://poke.com/docs/mcp-servers",
  },
  {
    id: "claude",
    name: "Claude",
    brand: "claude",
    runs: "cloud",
    handoff: {
      kind: "open",
      link: (url) =>
        `https://claude.ai/customize/connectors?modal=add-custom-connector&connectorName=Agent&connectorUrl=${encoded(url)}`,
    },
    steps: [
      "In Claude, open Customize, then Connectors.",
      "Choose Add custom connector and paste the URL.",
      "The Free plan allows one custom connector.",
    ],
    docs: "https://claude.com/docs/connectors/building/directory-vs-custom",
  },
  {
    id: "chatgpt",
    name: "ChatGPT",
    brand: "openai",
    runs: "cloud",
    handoff: { kind: "copy-url", link: "https://chatgpt.com/plugins" },
    steps: [
      "Open chatgpt.com/plugins on the web, then + and Add custom MCP server.",
      "Paste the URL. Choose OAuth.",
      "Create it as a plugin, then install it.",
    ],
    docs: "https://developers.openai.com/api/docs/guides/custom-mcp-server",
  },
  {
    id: "grok-bot",
    name: "Grok Bot",
    brand: "grok",
    runs: "cloud",
    handoff: {
      kind: "copy-message",
      link: "https://x.ai/bot",
      message: (url) => `Add the MCP server ${url} and connect it.`,
    },
    steps: ["Send this message to any of your Grok Bots."],
    note: "Shared with all your Grok Bots.",
    docs: "https://docs.x.ai/grok-bot/computer-and-apps",
  },
  {
    id: "muse",
    name: "Muse",
    runs: "cloud",
    handoff: {
      kind: "copy-message",
      link: "https://muse.ai",
      message: (url) => `Create a custom connector for the MCP server ${url}.`,
    },
    steps: ["Send this message to Muse."],
    docs: "https://www.meta.com/help/artificial-intelligence/1687253048996149/",
  },
  {
    id: "instinct",
    name: "Instinct",
    runs: "cloud",
    handoff: {
      kind: "copy-message",
      link: "https://app.instinct.com",
      message: (url) => `Connect the MCP server ${url}.`,
    },
    steps: ["In Instinct, open Settings, then MCP connections, if your account has it."],
  },
  {
    id: "openclaw",
    name: "OpenClaw",
    runs: "local",
    handoff: {
      kind: "commands",
      commands: (url) => [
        // Its MCP commands refuse to write while the Gateway runs.
        "openclaw gateway stop",
        `openclaw mcp add agent --url ${url} --transport streamable-http --auth oauth`,
        "openclaw mcp login agent",
        "openclaw gateway start",
      ],
    },
    steps: [
      "Open the Control UI, then + and Plugins, and choose Add MCP server.",
      "Paste the URL, and choose Streamable HTTP and OAuth.",
      "Select Sign in for it under Settings → MCP.",
    ],
    docs: "https://docs.openclaw.ai/tools/mcp",
  },
  {
    id: "hermes-agent",
    name: "Hermes Agent",
    runs: "local",
    handoff: {
      kind: "commands",
      commands: (url) => [
        // `add` signs in on its first connection, 30 s by default: too short to get a code.
        `hermes mcp add agent --url ${url} --auth oauth --connect-timeout 315`,
      ],
    },
    steps: [
      "Add agent under mcp_servers in ~/.hermes/config.yaml, with the URL and auth: oauth.",
      "Run hermes mcp login agent.",
    ],
    note: "On a remote host, paste the final URL back when asked.",
    docs: "https://hermes-agent.nousresearch.com/docs/user-guide/features/mcp",
  },
];

/** The "Something else…" choice: the URL and general steps only. */
export const OTHER_MCP_APP_STEPS = ["Add a remote MCP server with OAuth."];

/** The primary button for `app`: its label, the https page it opens, and what it copies first. Null for an app set
 * up with commands. It never copies a code. */
export function handoffAction(
  app: McpApp,
  url: string,
): { label: string; link: string; copy: { text: string; title: string } | null } | null {
  const { handoff } = app;
  switch (handoff.kind) {
    case "open":
      return { label: `Open in ${app.name}`, link: handoff.link(url), copy: null };
    case "copy-url":
      return { label: `Copy URL and open ${app.name}`, link: handoff.link, copy: { text: url, title: "URL copied" } };
    case "copy-message":
      return {
        label: `Copy message and open ${app.name}`,
        link: handoff.link,
        copy: { text: handoff.message(url), title: "Message copied" },
      };
    case "commands":
      return null;
  }
}

/** Why `app` cannot be handed `reach`, in words for the owner; empty when it can. */
export function reachProblem(app: McpApp | null, reach: Reach | null): string {
  if (!reach) return "No address an app can sign in through. Turn on client access, or add an https:// address.";
  if (!reach.usable) return reach.note;
  if (app?.runs === "cloud" && reach.local)
    return `${app.name} runs in the cloud, so it cannot reach 127.0.0.1 on this computer. Route an https:// address it can reach to this computer, add it under “Reachable at”, and choose it here. Agent starts no tunnel for you.`;
  return "";
}

/** The time left until `expires` as `m:ss`; `0:00` once it is over. */
export function clock(expires: number, now: number): string {
  const left = Math.max(0, Math.floor((expires - now) / 1000));
  return `${Math.floor(left / 60)}:${String(left % 60).padStart(2, "0")}`;
}

/** Where a sign-in's access goes, and who that is. */
export function accessGoesTo(pending: PendingView): { host: string; note: string } {
  return {
    host: pending.redirect,
    note: pending.loopback ? "on the computer whose browser opened the sign-in" : "· whoever runs it gets this access",
  };
}

/** The level an app asked for, as a hint for the owner: their choice decides, never this. */
export function askedLevel(pending: PendingView, levels: AccessLevel[]): AccessLevel | null {
  return pending.asked.length === 0 ? null : levelOf(pending.asked, levels);
}

/** When a sign-in stops waiting. */
export function pendingLine(pending: PendingView, now: number): string {
  return `Asked ${since(pending.created, now)} · stops waiting ${until(pending.expires, now)}`;
}

/** What the approval page shows. */
export type ApprovalState =
  | { kind: "review"; pending: PendingView }
  /** The sign-in a link named does not wait: it was answered, or its time ran out. */
  | { kind: "over" }
  | { kind: "list"; pending: PendingView[] }
  | { kind: "none" };

/** The sign-in `request` names, when it waits. A link to one that is over reviews no other in its place. */
export function approvalState(mcp: ExternalMcpView, request: string | undefined): ApprovalState {
  if (request !== undefined) {
    const pending = mcp.pending.find((waiting) => waiting.id === request);
    return pending ? { kind: "review", pending } : { kind: "over" };
  }
  return mcp.pending.length > 0 ? { kind: "list", pending: mcp.pending } : { kind: "none" };
}

/** What the window says while sign-ins wait; empty when none does. An app's name is the app's own word for itself. */
export function noticeLine(pending: PendingView[]): string {
  const [first] = pending;
  if (!first) return "";
  return pending.length === 1
    ? `“${first.app}” asks to connect to Agent.`
    : `${pending.length} apps ask to connect to Agent.`;
}

/** The tools as the owner reads them: by the permission that gives them, in the order an app lists them. */
export type ToolGroup = { scope: string; title: string; tools: ToolView[] };

export function toolGroups(mcp: ExternalMcpView, options: ScopeOption[]): ToolGroup[] {
  return mcp.scopes
    .map((scope) => ({
      scope,
      title: options.find((option) => option.scope === scope)?.title ?? scope,
      tools: mcp.tools.filter((tool) => tool.scope === scope),
    }))
    .filter((group) => group.tools.length > 0);
}

/** What is different about a tool on this computer; empty when an app gets all of it. */
export function toolNote(tool: ToolView): string {
  if (!tool.offered) return "Not offered: this computer keeps it from outside apps";
  if (tool.limited) return "Reads only: this computer keeps its action from outside apps";
  return "";
}

/** How many tools an app paired at `level` is offered. */
export function toolCount(mcp: ExternalMcpView, level: AccessLevel): number {
  return mcp.tools.filter((tool) => tool.offered && level.scopes.includes(tool.scope)).length;
}

const DELIVERY_ERRORS: Record<string, string> = {
  http_4xx: "the receiver refused it",
  http_5xx: "the receiver failed",
  connection_refused: "nothing answered at the address",
  timeout: "the receiver took too long",
  tls_error: "the receiver's certificate was not accepted",
};

/** How a webhook subscription stands. */
export function subscriptionLine(subscription: SubscriptionView, now: number): string {
  const delivered =
    subscription.last_delivery > 0
      ? `last delivered ${since(subscription.last_delivery, now)}`
      : "nothing delivered yet";
  const failed = subscription.last_error
    ? ` · last try failed: ${DELIVERY_ERRORS[subscription.last_error] ?? subscription.last_error}`
    : "";
  return `Ends ${until(subscription.expires, now)} unless the app renews it · ${delivered}${failed}`;
}

/** What turning webhook delivery on or off does, for the dialog that asks first. */
export function webhookSwitchNote(mcp: ExternalMcpView, enable: boolean): string {
  if (enable)
    return `Agent will send an event to an address a paired app names, the only connection it opens outwards for an app. It sends only to the receivers you list here, signed, and only that a thread finished, needs input or got its answer: never what was said. A subscription lasts ${mcp.webhooks.lease_minutes} minutes unless the app renews it.`;
  const held = mcp.webhooks.subscriptions.length;
  const ends =
    held === 0
      ? "No subscription is held now."
      : held === 1
        ? "1 subscription ends now."
        : `${held} subscriptions end now.`;
  return `Agent stops sending events to receivers. ${ends} Apps can still poll or stream events over their own connection.`;
}

/** The name of the client a subscription belongs to, as client access lists it. */
export function subscriptionOwner(subscription: SubscriptionView, access: ClientAccessView): string {
  const client = access.clients.find((known) => known.id === subscription.client);
  return client ? client.label || client.device || "Unnamed app" : "A revoked app";
}

/** The apps paired through the endpoint, as client access lists them. */
export function pairedApps(access: ClientAccessView) {
  return access.clients.filter((client) => client.kind === "agent");
}
