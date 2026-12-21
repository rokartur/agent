// What "Use Agent in another app (MCP)" says and offers, apart from how it draws it: the gate, the addresses an app
// can use, what an app may be given, how each app is handed the address, and the words for a sign-in, a tool and a
// subscription.
import { describe, expect, test } from "vitest";
import { MINUTE, NOW, access, device } from "./client-access-fixtures";
import { OPERATE, OTHER_REQUEST, READ, REQUEST, mcp, pending, subscription, tool } from "./external-mcp-fixtures";
import {
  MCP_APPS,
  OTHER_MCP_APP_STEPS,
  accessGoesTo,
  accessLevels,
  approvalState,
  askedLevel,
  clock,
  gate,
  handoffAction,
  levelOf,
  mcpUrl,
  noticeLine,
  pairedApps,
  pendingLine,
  reachProblem,
  reaches,
  startingReach,
  subscriptionLine,
  subscriptionOwner,
  toolCount,
  toolGroups,
  toolNote,
  webhookSwitchNote,
  type McpApp,
} from "./external-mcp-model";
import { agentSignInSearch } from "./external-mcp-search";

const LOCAL = "http://127.0.0.1:41234";
const ROUTED = "https://studio.example.ts.net";
const PLAIN = "http://studio.example.lan:41234";
const app = (id: string): McpApp => {
  const found = MCP_APPS.find((candidate) => candidate.id === id);
  if (!found) throw new Error(`no app ${id}`);
  return found;
};
const routed = (over: Parameters<typeof access>[0] = {}) =>
  access({ addresses: [{ origin: ROUTED, https: true }], ...over });

describe("the gate", () => {
  test("it is open only while client access is on and running and the MCP settings can be used", () => {
    expect(gate(access(), mcp())).toEqual({ kind: "open" });
  });

  test("off, it says what turning client access on does and that it connects nothing", () => {
    const closed = gate(access({ enabled: false, running: false }), mcp());
    expect(closed.kind).toBe("off");
    expect(closed).toMatchObject({ title: "Turn on client access first" });
    expect(JSON.stringify(closed)).toContain("Turning it on connects nothing");
  });

  test("on and not running, it gives client access's own reason", () => {
    const closed = gate(access({ running: false, problem: "Port 41234 is taken." }), mcp());
    expect(closed).toEqual({ kind: "stopped", title: "Client access is not running", lines: ["Port 41234 is taken."] });
  });

  test("a settings file that cannot be used closes it, whatever else holds", () => {
    expect(gate(access({ locked: true, problem: "client-access.json is from a newer Agent." }), mcp())).toEqual({
      kind: "locked",
      title: "The client access settings cannot be used",
      lines: ["client-access.json is from a newer Agent."],
    });
    const own = gate(access({ locked: true, problem: "other" }), mcp({ problem: "external-mcp.json cannot be read." }));
    expect(own).toEqual({
      kind: "problem",
      title: "Agent cannot use its MCP settings",
      lines: ["external-mcp.json cannot be read."],
    });
  });
});

describe("the addresses", () => {
  test("the MCP URL is the address with /mcp, whatever slash it ended with", () => {
    expect(mcpUrl(LOCAL)).toBe(`${LOCAL}/mcp`);
    expect(mcpUrl(`${ROUTED}/`)).toBe(`${ROUTED}/mcp`);
  });

  test("this computer's own address comes first, then the ones the owner declared", () => {
    const list = reaches(routed());
    expect(list.map((reach) => reach.url)).toEqual([`${LOCAL}/mcp`, `${ROUTED}/mcp`]);
    expect(list.map((reach) => reach.local)).toEqual([true, false]);
    expect(list.every((reach) => reach.usable)).toBe(true);
  });

  test("a plain http address beyond this computer is listed and cannot be used", () => {
    const [, plain] = reaches(access({ addresses: [{ origin: PLAIN, https: false }] }));
    expect(plain).toMatchObject({ origin: PLAIN, usable: false, local: false });
    expect(plain?.note).toContain("Not encrypted");
  });

  test("before the first start there is no address of this computer", () => {
    expect(reaches(access({ local: "", enabled: false, running: false }))).toEqual([]);
  });

  test("an app on this computer starts on this computer's address, a cloud app on a routed one", () => {
    const list = reaches(routed());
    expect(startingReach(list, app("openclaw"))?.origin).toBe(LOCAL);
    expect(startingReach(list, null)?.origin).toBe(LOCAL);
    expect(startingReach(list, app("claude"))?.origin).toBe(ROUTED);
  });

  test("a cloud app with no routed address starts on this computer's, where the step says why it cannot connect", () => {
    const list = reaches(access());
    const start = startingReach(list, app("claude"));
    expect(start?.origin).toBe(LOCAL);
    expect(reachProblem(app("claude"), start)).toContain("Claude runs in the cloud");
  });

  test("an address that cannot be used is never where the step starts", () => {
    const plainOnly = reaches(access({ local: "", addresses: [{ origin: PLAIN, https: false }] }));
    expect(startingReach(plainOnly, app("claude"))).toBeNull();
    expect(startingReach(plainOnly, null)).toBeNull();
    const withPlain = reaches(access({ addresses: [{ origin: PLAIN, https: false }] }));
    expect(startingReach(withPlain, app("claude"))?.origin).toBe(LOCAL);
  });

  test("why an app cannot be handed an address", () => {
    const [local, https] = reaches(routed());
    const [, plain] = reaches(access({ addresses: [{ origin: PLAIN, https: false }] }));
    expect(reachProblem(app("claude"), null)).toContain("No address an app can sign in through");
    expect(reachProblem(app("claude"), plain ?? null)).toContain("Not encrypted");
    const cloud = reachProblem(app("chatgpt"), local ?? null);
    expect(cloud).toContain("ChatGPT runs in the cloud, so it cannot reach 127.0.0.1");
    expect(cloud).toContain("Agent starts no tunnel for you.");
    expect(reachProblem(app("chatgpt"), https ?? null)).toBe("");
    expect(reachProblem(app("hermes-agent"), local ?? null)).toBe("");
    expect(reachProblem(null, local ?? null)).toBe("");
  });
});

describe("what an app may be given", () => {
  test("two levels, the least first, and each asks client access for exactly its scopes", () => {
    expect(accessLevels(mcp()).map((level) => [level.id, level.title, level.scopes])).toEqual([
      ["read", "Read only", [READ]],
      ["operate", "Operate tasks", [READ, OPERATE]],
    ]);
  });

  test("a level whose scope this computer does not give an outside app is not offered", () => {
    expect(accessLevels(mcp({ scopes: [READ] })).map((level) => level.id)).toEqual(["read"]);
    expect(accessLevels(mcp({ scopes: [] }))).toEqual([]);
    expect(accessLevels(mcp({ scopes: [OPERATE] }))).toEqual([]);
  });

  test("no level carries a scope beyond reading and operating", () => {
    const every = accessLevels(mcp({ scopes: [READ, OPERATE, "diagnostics:read", "filesystem:read"] }));
    expect(new Set(every.flatMap((level) => level.scopes))).toEqual(new Set([READ, OPERATE]));
  });

  test("scopes amount to the widest level they cover, and never to more", () => {
    const levels = accessLevels(mcp());
    expect(levelOf([READ], levels)?.id).toBe("read");
    expect(levelOf([], levels)?.id).toBe("read");
    expect(levelOf([OPERATE], levels)?.id).toBe("operate");
    expect(levelOf([READ, OPERATE, "filesystem:read"], levels)?.id).toBe("operate");
    expect(levelOf(["filesystem:read"], levels)?.id).toBe("read");
    expect(levelOf([READ, OPERATE], accessLevels(mcp({ scopes: [READ] })))?.id).toBe("read");
    expect(levelOf([READ, OPERATE], [])).toBeNull();
  });
});

describe("the apps", () => {
  const URL = `${ROUTED}/mcp`;

  test("each has an id of its own and a way by hand", () => {
    expect(new Set(MCP_APPS.map((candidate) => candidate.id)).size).toBe(MCP_APPS.length);
    for (const candidate of MCP_APPS) expect(candidate.steps.length, candidate.id).toBeGreaterThan(0);
    expect(OTHER_MCP_APP_STEPS).toEqual(["Add a remote MCP server with OAuth."]);
  });

  test("every page an app is opened on is https, and so is its help", () => {
    for (const candidate of MCP_APPS) {
      const action = handoffAction(candidate, URL);
      if (action) expect(action.link, candidate.id).toMatch(/^https:\/\/[a-z0-9.-]+(\/|$)/);
      if (candidate.docs) expect(candidate.docs, candidate.id).toMatch(/^https:\/\//);
    }
  });

  test("an app with an add form is opened with the address filled in, and nothing is copied", () => {
    const action = handoffAction(app("claude"), URL);
    expect(action?.label).toBe("Open in Claude");
    expect(action?.link).toBe(
      `https://claude.ai/customize/connectors?modal=add-custom-connector&connectorName=Agent&connectorUrl=${encodeURIComponent(URL)}`,
    );
    expect(action?.copy).toBeNull();
    expect(handoffAction(app("poke"), URL)?.link).toBe(
      `https://poke.com/integrations/new?name=Agent&url=${encodeURIComponent(URL)}`,
    );
  });

  test("an app without one gets the address or a message copied, then its page opened", () => {
    expect(handoffAction(app("chatgpt"), URL)).toEqual({
      label: "Copy URL and open ChatGPT",
      link: "https://chatgpt.com/plugins",
      copy: { text: URL, title: "URL copied" },
    });
    expect(handoffAction(app("grok-bot"), URL)).toEqual({
      label: "Copy message and open Grok Bot",
      link: "https://x.ai/bot",
      copy: { text: `Add the MCP server ${URL} and connect it.`, title: "Message copied" },
    });
  });

  test("an app set up with commands has no page to open: its commands name the address and only its own tool", () => {
    for (const id of ["openclaw", "hermes-agent"]) {
      const candidate = app(id);
      expect(handoffAction(candidate, `${LOCAL}/mcp`), id).toBeNull();
      if (candidate.handoff.kind !== "commands") throw new Error(`${id} is not set up with commands`);
      const commands = candidate.handoff.commands(`${LOCAL}/mcp`);
      expect(
        commands.some((command) => command.includes(`${LOCAL}/mcp`)),
        id,
      ).toBe(true);
      const binary = id === "openclaw" ? "openclaw" : "hermes";
      for (const command of commands) {
        expect(command.startsWith(`${binary} `), command).toBe(true);
        expect(command, command).not.toMatch(/[;&|`$<>]/);
      }
    }
  });

  test("nothing an app is handed carries a code or a token", () => {
    for (const candidate of MCP_APPS) {
      const action = handoffAction(candidate, URL);
      const handed = [
        action?.link ?? "",
        action?.copy?.text ?? "",
        ...(candidate.handoff.kind === "commands" ? candidate.handoff.commands(URL) : []),
      ].join("\n");
      expect(handed, candidate.id).not.toMatch(/code=|token|secret|password|bearer/i);
    }
  });

  test("the apps that come from the internet are marked so, and the ones run by command are not", () => {
    expect(MCP_APPS.filter((candidate) => candidate.runs === "local").map((candidate) => candidate.id)).toEqual([
      "openclaw",
      "hermes-agent",
    ]);
    for (const candidate of MCP_APPS)
      expect(candidate.runs === "local", candidate.id).toBe(candidate.handoff.kind === "commands");
  });
});

describe("a code's time left", () => {
  test("it counts down in minutes and seconds and stops at zero", () => {
    expect(clock(NOW + 4 * MINUTE, NOW)).toBe("4:00");
    expect(clock(NOW + 61_000, NOW)).toBe("1:01");
    expect(clock(NOW + 999, NOW)).toBe("0:00");
    expect(clock(NOW - MINUTE, NOW)).toBe("0:00");
  });
});

describe("a sign-in that waits", () => {
  test("where the access goes says whose computer that is", () => {
    expect(accessGoesTo(pending())).toEqual({
      host: "127.0.0.1:53111",
      note: "on the computer whose browser opened the sign-in",
    });
    expect(accessGoesTo(pending({ redirect: "app.example.com", loopback: false }))).toEqual({
      host: "app.example.com",
      note: "· whoever runs it gets this access",
    });
  });

  test("what the app asked for is a hint, and an app that asked for nothing gives none", () => {
    const levels = accessLevels(mcp());
    expect(askedLevel(pending(), levels)?.id).toBe("operate");
    expect(askedLevel(pending({ asked: [READ] }), levels)?.id).toBe("read");
    expect(askedLevel(pending({ asked: [] }), levels)).toBeNull();
  });

  test("it says when it was asked and when it stops waiting", () => {
    expect(pendingLine(pending(), NOW)).toBe("Asked 1 minute ago · stops waiting in 9 minutes");
    expect(pendingLine(pending({ created: NOW - 1000, expires: NOW - 1 }), NOW)).toBe(
      "Asked just now · stops waiting now",
    );
  });

  test("the approval page reviews the sign-in a link names, and no other in its place", () => {
    const waiting = [pending(), pending({ id: OTHER_REQUEST, app: "Other App" })];
    expect(approvalState(mcp({ pending: waiting }), OTHER_REQUEST)).toEqual({ kind: "review", pending: waiting[1] });
    expect(approvalState(mcp({ pending: [waiting[0]!] }), OTHER_REQUEST)).toEqual({ kind: "over" });
    expect(approvalState(mcp(), REQUEST)).toEqual({ kind: "over" });
  });

  test("with no sign-in named it lists the ones that wait, or says none does", () => {
    const waiting = [pending(), pending({ id: OTHER_REQUEST })];
    expect(approvalState(mcp({ pending: waiting }), undefined)).toEqual({ kind: "list", pending: waiting });
    expect(approvalState(mcp(), undefined)).toEqual({ kind: "none" });
  });

  test("the window's notice names the one app that asks, counts several, and is empty when none waits", () => {
    expect(noticeLine([])).toBe("");
    expect(noticeLine([pending()])).toBe("“Example Assistant” asks to connect to Agent.");
    expect(noticeLine([pending(), pending({ id: OTHER_REQUEST, app: "Other App" })])).toBe(
      "2 apps ask to connect to Agent.",
    );
  });

  test("a link names a sign-in only with an id of the shape Agent makes", () => {
    expect(agentSignInSearch({ request: REQUEST })).toEqual({ request: REQUEST });
    expect(agentSignInSearch({})).toEqual({});
    expect(agentSignInSearch({ request: "short" })).toEqual({});
    expect(agentSignInSearch({ request: `${REQUEST}x` })).toEqual({});
    expect(agentSignInSearch({ request: "test-request-0000-aa/a" })).toEqual({});
    expect(agentSignInSearch({ request: 1234567890123456 })).toEqual({});
    expect(agentSignInSearch({ request: { id: REQUEST } })).toEqual({});
    expect(agentSignInSearch({ other: REQUEST })).toEqual({});
  });
});

describe("the tools", () => {
  test("they are listed by the permission that gives them, in the order an app lists them", () => {
    const groups = toolGroups(mcp(), access().scopes);
    expect(groups.map((group) => [group.title, group.tools.map((listed) => listed.name)])).toEqual([
      ["View environment", ["agent_thread_list", "agent_thread_read", "agent_pending_request"]],
      ["Operate tasks", ["agent_thread_launch", "agent_thread_send", "agent_project_create"]],
    ]);
  });

  test("a permission with no tool has no group, and one client access does not name keeps its scope name", () => {
    const readOnly = mcp({ tools: [tool()] });
    expect(toolGroups(readOnly, access().scopes).map((group) => group.title)).toEqual(["View environment"]);
    expect(toolGroups(readOnly, []).map((group) => group.title)).toEqual([READ]);
  });

  test("a tool of a scope an outside app is not given is in no group", () => {
    const odd = mcp({ tools: [tool(), tool({ name: "agent_files", scope: "filesystem:read" })] });
    expect(toolGroups(odd, access().scopes).flatMap((group) => group.tools.map((listed) => listed.name))).toEqual([
      "agent_thread_list",
    ]);
  });

  test("it says when this computer keeps a tool, or its acting, from outside apps", () => {
    expect(toolNote(tool())).toBe("");
    expect(toolNote(tool({ offered: false }))).toBe("Not offered: this computer keeps it from outside apps");
    expect(toolNote(tool({ limited: true }))).toBe("Reads only: this computer keeps its action from outside apps");
    expect(toolNote(tool({ offered: false, limited: true }))).toContain("Not offered");
  });

  test("a level counts the tools an app paired at it is offered, and no tool that is kept back", () => {
    const [read, operate] = accessLevels(mcp());
    if (!read || !operate) throw new Error("two levels");
    expect(toolCount(mcp(), read)).toBe(3);
    expect(toolCount(mcp(), operate)).toBe(6);
    const kept = mcp({
      tools: [tool(), tool({ name: "agent_thread_send", scope: OPERATE, offered: false })],
    });
    expect(toolCount(kept, read)).toBe(1);
    expect(toolCount(kept, operate)).toBe(1);
  });
});

describe("webhooks", () => {
  test("a subscription says when it ends and how its deliveries went", () => {
    expect(subscriptionLine(subscription(), NOW)).toBe(
      "Ends in 40 minutes unless the app renews it · nothing delivered yet",
    );
    expect(subscriptionLine(subscription({ last_delivery: NOW - 5 * MINUTE }), NOW)).toBe(
      "Ends in 40 minutes unless the app renews it · last delivered 5 minutes ago",
    );
    expect(subscriptionLine(subscription({ last_error: "http_5xx" }), NOW)).toContain(
      "· last try failed: the receiver failed",
    );
    expect(subscriptionLine(subscription({ last_error: "something_new" }), NOW)).toContain(
      "· last try failed: something_new",
    );
  });

  test("turning delivery on says what leaves this computer, and what never does", () => {
    const note = webhookSwitchNote(mcp(), true);
    expect(note).toContain("the only connection it opens outwards for an app");
    expect(note).toContain("only to the receivers you list here");
    expect(note).toContain("never what was said");
    expect(note).toContain("lasts 60 minutes");
  });

  test("turning it off says how many subscriptions end", () => {
    const held = (count: number) =>
      mcp({
        webhooks: {
          enabled: true,
          origins: ["https://hooks.example.com"],
          subscriptions: Array.from({ length: count }, (_, index) => subscription({ id: `s${index}` })),
          lease_minutes: 60,
        },
      });
    expect(webhookSwitchNote(held(0), false)).toContain("No subscription is held now.");
    expect(webhookSwitchNote(held(1), false)).toContain("1 subscription ends now.");
    expect(webhookSwitchNote(held(3), false)).toContain("3 subscriptions end now.");
    expect(webhookSwitchNote(held(3), false)).toContain("Apps can still poll or stream events");
  });

  test("a subscription is named after its client, and a client that is gone is called revoked", () => {
    const known = access({ clients: [device({ id: "c9", label: "Example Assistant", kind: "agent" })] });
    expect(subscriptionOwner(subscription(), known)).toBe("Example Assistant");
    const unnamed = access({ clients: [device({ id: "c9", label: "", device: "example-cli", kind: "agent" })] });
    expect(subscriptionOwner(subscription(), unnamed)).toBe("example-cli");
    const blank = access({ clients: [device({ id: "c9", label: "", device: "", kind: "agent" })] });
    expect(subscriptionOwner(subscription(), blank)).toBe("Unnamed app");
    expect(subscriptionOwner(subscription(), access())).toBe("A revoked app");
  });
});

describe("the apps that are connected", () => {
  test("only clients paired as an outside app count, not the owner's devices", () => {
    const view = access({
      clients: [
        device(),
        device({ id: "c2", label: "Example Assistant", kind: "agent" }),
        device({ id: "c3", kind: "link" }),
      ],
    });
    expect(pairedApps(view).map((client) => client.id)).toEqual(["c2"]);
    expect(pairedApps(access())).toEqual([]);
  });
});
