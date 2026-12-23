// The parts of "Use Agent in another app (MCP)", rendered to a string: what each state tells the owner and which
// controls it offers or withholds. The containers that call the app are read in external-mcp-settings.test.tsx and
// exercised by e2e/external-mcp.e2e.ts.
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import { MINUTE, NOW, access, device, ticket } from "./client-access-fixtures";
import { LEVELS, OPERATE, OTHER_REQUEST, mcp, pending, subscription, tool } from "./external-mcp-fixtures";
import { MCP_APPS, reaches, toolGroups, type McpApp, type Reach } from "./external-mcp-model";
import {
  AccessStep,
  AppStep,
  ApprovalCard,
  ApprovalCode,
  ConnectStep,
  CopyRow,
  GateMessage,
  PendingList,
  PendingRow,
  ToolList,
  WebhooksPanel,
  WizardSteps,
  type Choice,
} from "./external-mcp-views";

const noop = () => {};
/** Controls the owner cannot press. */
const disabledCount = (markup: string) => (markup.match(/\sdisabled=""/g) ?? []).length;
const html = (node: Parameters<typeof renderToStaticMarkup>[0]) => renderToStaticMarkup(node);
const decode = (markup: string) =>
  markup
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/&quot;/g, '"')
    .replace(/&#x27;/g, "'")
    .replace(/&amp;/g, "&");
/** What the owner reads: the markup without tags, its whitespace folded. */
const text = (markup: string) =>
  decode(markup.replace(/<[^>]+>/g, " "))
    .replace(/\s+/g, " ")
    .trim();
/** The words on the buttons of `markup`, in order, with whether each can be pressed. */
const buttons = (markup: string) =>
  [...markup.matchAll(/<button\b([^>]*)>(.*?)<\/button>/gs)].map((found) => ({
    label: text(found[2] ?? ""),
    disabled: /\sdisabled=""/.test(found[1] ?? ""),
    attributes: found[1] ?? "",
  }));
const button = (markup: string, label: string) => {
  const found = buttons(markup).find((candidate) => candidate.label === label);
  if (!found) throw new Error(`no button “${label}” among ${JSON.stringify(buttons(markup).map((b) => b.label))}`);
  return found;
};

const LOCAL = "http://127.0.0.1:41234";
const ROUTED = "https://studio.example.ts.net";
const app = (id: string): McpApp => {
  const found = MCP_APPS.find((candidate) => candidate.id === id);
  if (!found) throw new Error(`no app ${id}`);
  return found;
};
const [READ_LEVEL, OPERATE_LEVEL] = LEVELS as [(typeof LEVELS)[number], (typeof LEVELS)[number]];
const routed = access({ addresses: [{ origin: ROUTED, https: true }] });
const reach = (view: ReturnType<typeof access>, origin: string): Reach => {
  const found = reaches(view).find((candidate) => candidate.origin === origin);
  if (!found) throw new Error(`no reach ${origin}`);
  return found;
};

describe("why the wizard cannot run", () => {
  test("it shows the title, each reason once and what the container adds", () => {
    const shown = text(
      html(
        <GateMessage title="Turn on client access first" lines={["Nothing listens.", ""]}>
          <button type="button">Turn on client access</button>
        </GateMessage>,
      ),
    );
    expect(shown).toBe("Turn on client access first Nothing listens. Turn on client access");
  });
});

describe("the steps", () => {
  const drawn = (current: number) => html(<WizardSteps current={current} onStep={noop} />);

  test("the three steps are named in order and the current one is marked", () => {
    expect(buttons(drawn(1)).map((step) => step.label)).toEqual(["1. App", "2. Access", "3. Connect"]);
    expect(button(drawn(1), "2. Access").attributes).toContain('aria-current="step"');
    expect(button(drawn(1), "1. App").attributes).not.toContain("aria-current");
  });

  test("a step ahead opens with Next only: it cannot be pressed", () => {
    expect(buttons(drawn(0)).map((step) => step.disabled)).toEqual([false, true, true]);
    expect(buttons(drawn(1)).map((step) => step.disabled)).toEqual([false, false, true]);
    expect(buttons(drawn(2)).map((step) => step.disabled)).toEqual([false, false, false]);
  });
});

describe("which app", () => {
  const drawn = (choice: Choice | null, marks: Record<string, string> = {}) =>
    html(<AppStep choice={choice} marks={marks} onChoose={noop} />);

  test("every app with a known way in is offered, and any other app after them", () => {
    expect(buttons(drawn(null)).map((option) => option.label)).toEqual([
      "P Poke",
      "C Claude",
      "C ChatGPT",
      "G Grok Bot",
      "M Muse",
      "I Instinct",
      "O OpenClaw",
      "H Hermes Agent",
      "Something else…",
    ]);
    expect(text(drawn(null))).toContain("Which app?");
  });

  test("nothing is chosen until the owner chooses", () => {
    expect(drawn(null)).not.toContain('aria-pressed="true"');
    const chosen = buttons(drawn(app("claude"))).filter((option) => option.attributes.includes('aria-pressed="true"'));
    expect(chosen.map((option) => option.label)).toEqual(["C Claude"]);
    const other = buttons(drawn("other")).filter((option) => option.attributes.includes('aria-pressed="true"'));
    expect(other.map((option) => option.label)).toEqual(["Something else…"]);
  });

  test("an app shows its mark where Agent has one, and its first letter where it has none", () => {
    const markup = drawn(null, { claude: "/brands/claude.svg" });
    expect(markup).toContain('src="/brands/claude.svg"');
    expect((markup.match(/<img /g) ?? []).length).toBe(1);
    expect(buttons(markup).map((option) => option.label)).toContain("Claude");
  });
});

describe("what the app may do", () => {
  const drawn = (level = READ_LEVEL, view = mcp()) =>
    html(<AccessStep heading="What can Claude do?" levels={view.levels} level={level} mcp={view} onLevel={noop} />);

  test("the five levels are offered with what each does and how many tools it gives, the least first", () => {
    const shown = text(drawn());
    expect(shown).toContain("What can Claude do?");
    expect(shown).toContain("Read only What Read only lets an app do. 3 tools");
    expect(shown).toContain("Supervised What Supervised lets an app do. 5 tools");
    expect(shown).toContain("Full access What Full access lets an app do. 6 tools");
    const order = ["Read only", "Supervised", "Auto-accept edits", "Auto", "Full access"];
    expect(buttons(drawn()).map((option, at) => option.label.startsWith(`${order[at]} `))).toEqual(
      order.map(() => true),
    );
  });

  test("one level is checked, the one given", () => {
    const checked = (markup: string) =>
      buttons(markup)
        .filter((option) => option.attributes.includes('aria-checked="true"'))
        .map((option) => option.label.split(" What ")[0]);
    expect(checked(drawn(READ_LEVEL))).toEqual(["Read only"]);
    expect(checked(drawn(OPERATE_LEVEL))).toEqual(["Supervised"]);
  });

  test("it says what no level gives, and that a level is fixed at sign-in", () => {
    const shown = text(drawn());
    expect(shown).toContain(
      "A thread the app starts keeps the level's permission mode as its limit, and the app acts only on threads within it. No level lets an app approve an action.",
    );
    expect(shown).toContain("to change it, revoke the app and connect it again");
  });

  test("a level this computer does not give is not drawn, and one tool is one tool", () => {
    const narrow = mcp({ levels: [READ_LEVEL], tools: [tool()] });
    const shown = text(drawn(READ_LEVEL, narrow));
    expect(shown).toContain("1 tool ");
    expect(shown).not.toContain("1 tools");
    expect(shown).not.toContain("Supervised");
  });
});

describe("a value to copy", () => {
  test("it shows the value whole, and says once it was copied", () => {
    const markup = html(<CopyRow label="URL" value={`${LOCAL}/mcp`} copied={false} onCopy={noop} />);
    expect(text(markup)).toBe(`URL ${LOCAL}/mcp Copy`);
    expect(markup).toContain('aria-label="Copy URL"');
    expect(text(html(<CopyRow label="URL" value="x" copied onCopy={noop} />))).toBe("URL x Copied");
  });
});

describe("the code that approves a sign-in", () => {
  const drawn = (over: Partial<Parameters<typeof ApprovalCode>[0]> = {}) =>
    html(
      <ApprovalCode
        level={OPERATE_LEVEL}
        ticket={null}
        now={NOW}
        pending={false}
        error=""
        copied={false}
        onMint={noop}
        onCopy={noop}
        {...over}
      />,
    );

  test("no code exists until the owner asks for one", () => {
    const markup = drawn();
    expect(text(markup)).toBe("Code to approve Supervised Get code");
    expect(button(markup, "Get code").disabled).toBe(false);
  });

  test("a live code is shown with its time left, and no second one is offered beside it", () => {
    const markup = drawn({ ticket: ticket() });
    const shown = text(markup);
    expect(shown).toContain("TEST-0000-CODE");
    expect(shown).toContain("Expires 4:00 · one use · type it on the sign-in page the app opens");
    expect(buttons(markup).map((found) => found.label)).toEqual(["Copy"]);
    expect(text(drawn({ ticket: ticket(), now: NOW + 3 * MINUTE + 1000 }))).toContain("Expires 0:59");
    expect(text(drawn({ ticket: ticket(), copied: true }))).toContain("Copied");
  });

  test("an expired code is not shown any more, and a new one can be made", () => {
    const markup = drawn({ ticket: ticket(), now: NOW + 4 * MINUTE });
    const shown = text(markup);
    expect(shown).not.toContain("TEST-0000-CODE");
    expect(shown).toContain("The code expired.");
    expect(buttons(markup).map((found) => found.label)).toEqual(["New code"]);
  });

  test("a code an app signed in with is not shown any more, and says so", () => {
    const markup = drawn({ ticket: ticket(), used: true });
    const shown = text(markup);
    expect(shown).not.toContain("TEST-0000-CODE");
    expect(shown).toContain("This code no longer works: an app signed in with it, or it was cancelled.");
    expect(shown).not.toContain("The code expired.");
    expect(buttons(markup).map((found) => found.label)).toEqual(["New code"]);
    // Negative: a code that waits is not called used, and one whose time ran out is called expired.
    expect(text(drawn({ ticket: ticket(), used: false }))).toContain("TEST-0000-CODE");
    expect(text(drawn({ ticket: ticket(), used: true, now: NOW + 4 * MINUTE }))).toContain("The code expired.");
  });

  test("while a code is being made the button waits, and a refusal is said", () => {
    const waiting = drawn({ pending: true });
    expect(button(waiting, "Getting code…").disabled).toBe(true);
    const refused = drawn({ error: "Client access is off. Nothing was made." });
    expect(refused).toContain('role="alert"');
    expect(text(refused)).toContain("Client access is off. Nothing was made.");
  });

  test("the code is for the level named, whichever it is", () => {
    expect(text(drawn({ level: READ_LEVEL }))).toContain("Code to approve Read only");
  });
});

describe("handing the app the address", () => {
  const drawn = (over: Partial<Parameters<typeof ConnectStep>[0]> = {}) =>
    html(
      <ConnectStep
        choice={app("claude")}
        level={OPERATE_LEVEL}
        idleDays={30}
        reaches={reaches(routed)}
        reach={reach(routed, ROUTED)}
        anotherWay={false}
        copied=""
        code={<p>CODE PART</p>}
        onReach={noop}
        onAnotherWay={noop}
        onCopy={noop}
        onOpen={noop}
        onHandOff={noop}
        {...over}
      />,
    );

  test("an app with an add form gets one button, the address to copy, and the way by hand behind a button", () => {
    const markup = drawn();
    const shown = text(markup);
    expect(button(markup, "Open in Claude").disabled).toBe(false);
    expect(shown).toContain(`URL ${ROUTED}/mcp`);
    expect(shown).toContain("CODE PART");
    expect(buttons(markup).map((found) => found.label)).toContain("Set up another way");
    expect(shown).not.toContain("Choose Add custom connector");
  });

  test("it says how the sign-in is approved and how long the access lasts", () => {
    const shown = text(drawn());
    expect(shown).toContain("The app opens a sign-in page of this computer.");
    expect(shown).toContain("Type the code there, or approve the sign-in in Agent, where it shows as waiting.");
    expect(shown).toContain("Access through Supervised expires 30 days after sign-in. You can revoke it sooner.");
    expect(text(drawn({ idleDays: 1 }))).toContain("expires 1 day after sign-in.");
    expect(text(drawn({ level: READ_LEVEL }))).toContain("Access through Read only expires");
  });

  test("both addresses are offered, the one in use checked", () => {
    const markup = drawn();
    const options = buttons(markup).filter((found) => found.attributes.includes('role="radio"'));
    expect(options.map((found) => found.label)).toEqual([
      `This computer only (${LOCAL}) For an app that runs on this computer.`,
      `${ROUTED} For an app that can reach this address.`,
    ]);
    expect(options.map((found) => found.attributes.includes('aria-checked="true"'))).toEqual([false, true]);
  });

  test("with one address there is nothing to choose", () => {
    const only = access();
    const markup = drawn({ choice: app("openclaw"), reaches: reaches(only), reach: reach(only, LOCAL) });
    expect(markup).not.toContain('role="radiogroup"');
    expect(text(markup)).not.toContain("Reach this computer via");
  });

  test("a cloud app on this computer's own address is told why it cannot connect, and gets no button to try", () => {
    const only = access();
    const markup = drawn({ reaches: reaches(only), reach: reach(only, LOCAL), code: null });
    const shown = text(markup);
    expect(shown).toContain("Claude cannot reach this address");
    expect(shown).toContain("Claude runs in the cloud, so it cannot reach 127.0.0.1 on this computer.");
    expect(shown).toContain("Agent starts no tunnel for you.");
    expect(buttons(markup).map((found) => found.label)).not.toContain("Open in Claude");
  });

  test("an address that is not encrypted cannot be chosen", () => {
    const plain = access({ addresses: [{ origin: "http://studio.example.lan:41234", https: false }] });
    const markup = drawn({ choice: app("openclaw"), reaches: reaches(plain), reach: reach(plain, LOCAL) });
    const options = buttons(markup).filter((found) => found.attributes.includes('role="radio"'));
    expect(options.map((found) => found.disabled)).toEqual([false, true]);
    expect(options[1]?.label).toContain("Not encrypted, so an app cannot sign in through it.");
  });

  test("with no address at all it says so, and offers no address to copy", () => {
    const markup = drawn({ reaches: [], reach: null, code: null });
    const shown = text(markup);
    expect(shown).toContain("Claude cannot reach this address");
    expect(shown).toContain("No address an app can sign in through.");
    expect(shown).not.toContain("URL ");
    expect(buttons(markup).map((found) => found.label)).not.toContain("Open in Claude");
  });

  test("an app that takes a message gets it copied with one click, and shows it only by hand", () => {
    const markup = drawn({ choice: app("grok-bot") });
    expect(button(markup, "Copy message and open Grok Bot").disabled).toBe(false);
    expect(text(markup)).toContain("Shared with all your Grok Bots.");
    expect(text(markup)).not.toContain("Message Add the MCP server");
    const byHand = text(drawn({ choice: app("grok-bot"), anotherWay: true }));
    expect(byHand).toContain(`Message Add the MCP server ${ROUTED}/mcp and connect it.`);
    expect(byHand).toContain("Send this message to any of your Grok Bots.");
    expect(byHand).toContain("Back to one click");
    expect(byHand).not.toContain("Copy message and open Grok Bot");
  });

  test("an app set up with commands gets them to copy, and Agent runs none", () => {
    const only = access();
    const markup = drawn({ choice: app("openclaw"), reaches: reaches(only), reach: reach(only, LOCAL) });
    const shown = text(markup);
    expect(shown).toContain(`openclaw mcp add agent --url ${LOCAL}/mcp --transport streamable-http --auth oauth`);
    expect(shown).toContain("openclaw mcp login agent");
    expect(shown).toContain("Run these where OpenClaw runs. Agent runs none of them.");
    expect(markup).toContain('aria-label="Commands for OpenClaw"');
    const copied = drawn({
      choice: app("openclaw"),
      reaches: reaches(only),
      reach: reach(only, LOCAL),
      copied: "openclaw gateway stop",
    });
    expect(buttons(copied).filter((found) => found.label === "Copied")).toHaveLength(1);
    const byHand = text(
      drawn({ choice: app("openclaw"), reaches: reaches(only), reach: reach(only, LOCAL), anotherWay: true }),
    );
    expect(byHand).toContain("Open the Control UI");
    expect(byHand).toContain("Back to commands");
    expect(byHand).not.toContain("openclaw gateway stop");
  });

  test("any other app gets the address and the general steps, with no other way to switch to", () => {
    const only = access();
    const markup = drawn({ choice: "other", reaches: reaches(only), reach: reach(only, LOCAL), anotherWay: true });
    const shown = text(markup);
    expect(shown).toContain(`URL ${LOCAL}/mcp`);
    expect(shown).toContain("Add a remote MCP server with OAuth.");
    expect(shown).toContain("Apps that require their own client ID cannot connect.");
    expect(buttons(markup).map((found) => found.label)).toEqual(["Copy"]);
  });

  test("an app's help opens from the way by hand", () => {
    expect(buttons(drawn({ anotherWay: true })).map((found) => found.label)).toContain("Claude help");
    expect(buttons(drawn()).map((found) => found.label)).not.toContain("Claude help");
    expect(buttons(drawn({ choice: app("instinct"), anotherWay: true })).map((found) => found.label)).not.toContain(
      "Instinct help",
    );
  });

  test("it says what was copied last", () => {
    expect(text(drawn({ copied: "url" }))).toContain(`URL ${ROUTED}/mcp Copied`);
    expect(text(drawn({ copied: "" }))).toContain(`URL ${ROUTED}/mcp Copy `);
  });
});

describe("a sign-in to answer", () => {
  const drawn = (over: Partial<Parameters<typeof ApprovalCard>[0]> = {}) =>
    html(
      <ApprovalCard
        pending={pending()}
        levels={LEVELS}
        level={null}
        now={NOW}
        armed
        busy={null}
        error=""
        onLevel={noop}
        onApprove={noop}
        onDeny={noop}
        {...over}
      />,
    );

  test("it says who asks, that the name is the app's own word, and where the access goes", () => {
    const shown = text(drawn());
    expect(shown).toContain("Connect Example Assistant");
    expect(shown).toContain("This app wants to use the threads in every project on this computer.");
    expect(shown).toContain("App Example Assistant · name set by the app");
    expect(shown).toContain("Access goes to 127.0.0.1:53111 on the computer whose browser opened the sign-in");
    expect(shown).toContain("Only approve a sign-in you just started.");
    expect(shown).toContain("Asked 1 minute ago · stops waiting in 9 minutes.");
  });

  test("an address on another computer is called what it is", () => {
    const shown = text(drawn({ pending: pending({ redirect: "app.example.com", loopback: false }) }));
    expect(shown).toContain("Access goes to app.example.com · whoever runs it gets this access");
  });

  test("what the app asked for is shown and not taken: nothing is chosen, and nothing can be approved", () => {
    const markup = drawn();
    expect(text(markup)).toContain("It asked for Read and act on threads · you decide below");
    expect(markup).not.toContain('aria-checked="true"');
    expect(button(markup, "Choose what it may do").disabled).toBe(true);
    expect(button(markup, "Deny").disabled).toBe(false);
  });

  test("an app that asked for nothing shows no hint", () => {
    expect(text(drawn({ pending: pending({ asked: [] }) }))).not.toContain("It asked for");
  });

  test("the owner's choice names the button, and it works once the card has been on screen a moment", () => {
    const read = drawn({ level: READ_LEVEL });
    expect(button(read, "Approve Read only").disabled).toBe(false);
    expect(button(drawn({ level: OPERATE_LEVEL }), "Approve Supervised").disabled).toBe(false);
    const early = drawn({ level: READ_LEVEL, armed: false });
    expect(button(early, "Approve Read only").disabled).toBe(true);
    expect(button(early, "Deny").disabled).toBe(false);
  });

  test("while an answer is sent nothing else can be pressed", () => {
    const approving = drawn({ level: READ_LEVEL, busy: "approve" });
    expect(button(approving, "Approving…").disabled).toBe(true);
    expect(button(approving, "Deny").disabled).toBe(true);
    const denying = drawn({ level: READ_LEVEL, busy: "deny" });
    expect(button(denying, "Denying…").disabled).toBe(true);
    expect(button(denying, "Approve Read only").disabled).toBe(true);
    expect(disabledCount(denying)).toBe(LEVELS.length + 2);
  });

  test("a refusal of the answer is said, and the card stays", () => {
    const markup = drawn({ level: READ_LEVEL, error: "This sign-in is over. Nothing was approved." });
    expect(markup).toContain('role="alert"');
    expect(text(markup)).toContain("This sign-in is over. Nothing was approved.");
    expect(button(markup, "Approve Read only").disabled).toBe(false);
  });

  test("a level this computer does not give cannot be chosen: it is not there", () => {
    const narrow = [READ_LEVEL];
    const markup = drawn({ levels: narrow });
    const options = buttons(markup).filter((found) => found.attributes.includes('role="radio"'));
    expect(options.map((found) => found.label.startsWith("Read only"))).toEqual([true]);
  });
});

describe("the sign-ins that wait", () => {
  test("a row names the app and where its access goes, and opens it for the answer", () => {
    const markup = html(<PendingRow pending={pending()} now={NOW} onReview={noop} />);
    const shown = text(markup);
    expect(shown).toContain("Example Assistant");
    expect(shown).toContain("Access goes to 127.0.0.1:53111 on the computer whose browser opened the sign-in");
    expect(shown).toContain("Waiting");
    expect(markup).toContain('aria-label="Review Example Assistant"');
  });

  test("the list has one row for each, in the order they came", () => {
    const markup = html(
      <PendingList pending={[pending(), pending({ id: OTHER_REQUEST, app: "Other App" })]} now={NOW} onReview={noop} />,
    );
    expect(markup).toContain('aria-label="Sign-ins waiting for your approval"');
    expect([...markup.matchAll(/aria-label="Review ([^"]+)"/g)].map((found) => found[1])).toEqual([
      "Example Assistant",
      "Other App",
    ]);
  });

  test("an app's name is drawn as text, whatever it holds", () => {
    const markup = html(<PendingRow pending={pending({ app: '<img src=x onerror="1">' })} now={NOW} onReview={noop} />);
    expect(markup).not.toContain("<img");
    expect(text(markup)).toContain('<img src=x onerror="1">');
  });
});

describe("the tools an app gets", () => {
  const drawn = (view = mcp()) => html(<ToolList groups={toolGroups(view, access().scopes)} />);

  test("they are listed under the permission that gives them, with their names", () => {
    const shown = text(drawn());
    expect(shown).toContain("With View environment List threads agent_thread_list");
    expect(shown).toContain("With Operate tasks Start a thread agent_thread_launch");
  });

  test("a tool this computer keeps from outside apps is struck through and says so", () => {
    const kept = mcp({
      tools: [
        tool(),
        tool({ name: "agent_thread_send", title: "Send a message to a thread", scope: OPERATE, offered: false }),
        tool({ name: "agent_pending_request", title: "Answer an agent's question", limited: true }),
      ],
    });
    const markup = drawn(kept);
    expect((markup.match(/line-through/g) ?? []).length).toBe(1);
    const shown = text(markup);
    expect(shown).toContain(
      "Send a message to a thread agent_thread_send Not offered: this computer keeps it from outside apps",
    );
    expect(shown).toContain("agent_pending_request Reads only: this computer keeps its action from outside apps");
    expect(text(drawn())).not.toContain("Not offered");
  });
});

describe("webhooks", () => {
  const drawn = (view = mcp(), over: Partial<Parameters<typeof WebhooksPanel>[0]> = {}) =>
    html(
      <WebhooksPanel
        mcp={view}
        access={access({ clients: [device({ id: "c9", label: "Example Assistant", kind: "agent" })] })}
        text=""
        busy={false}
        locked={false}
        onToggle={noop}
        onText={noop}
        onAllow={noop}
        onForget={noop}
        onEnd={noop}
        {...over}
      />,
    );
  const on = (over: Partial<ReturnType<typeof mcp>["webhooks"]> = {}) =>
    mcp({
      webhooks: {
        enabled: true,
        origins: ["https://hooks.example.com"],
        subscriptions: [],
        lease_minutes: 60,
        ...over,
      },
    });

  test("off, it says that Agent calls no address for an app and that apps still follow events themselves", () => {
    const shown = text(drawn());
    expect(shown).toContain("Send events to webhooks");
    expect(shown).toContain("Off, Agent calls no address for an app");
    expect(shown).toContain("apps still poll or stream events over their own connection");
    expect(shown).toContain("No receiver is allowed.");
  });

  test("a receiver is added only once something is typed", () => {
    expect(button(drawn(), "Allow receiver").disabled).toBe(true);
    expect(button(drawn(mcp(), { text: "https://hooks.example.com" }), "Allow receiver").disabled).toBe(false);
    expect(button(drawn(mcp(), { text: "   " }), "Allow receiver").disabled).toBe(true);
  });

  test("the receivers the owner allowed are listed, each with the button that removes it", () => {
    const markup = drawn(on());
    expect(text(markup)).toContain("https://hooks.example.com Remove");
    expect(markup).toContain('aria-label="Remove https://hooks.example.com"');
    expect(text(markup)).not.toContain("No receiver is allowed.");
  });

  test("a subscription names the app that holds it, what it follows and where it delivers", () => {
    const markup = drawn(on({ subscriptions: [subscription()] }));
    const shown = text(markup);
    expect(shown).toContain("Example Assistant · thread.run_settled → https://hooks.example.com/agent");
    expect(shown).toContain("Ends in 40 minutes unless the app renews it · nothing delivered yet");
    expect(markup).toContain('aria-label="End the subscription to https://hooks.example.com/agent"');
    expect(shown).not.toContain("Failing");
  });

  test("a subscription whose last delivery failed is marked, and one of a revoked app says so", () => {
    const shown = text(drawn(on({ subscriptions: [subscription({ client: "gone", last_error: "timeout" })] })));
    expect(shown).toContain("A revoked app · thread.run_settled");
    expect(shown).toContain("last try failed: the receiver took too long");
    expect(shown).toContain("Failing");
  });

  test("settings that cannot be used lock every change, and a subscription can still be ended", () => {
    const view = on({ subscriptions: [subscription()] });
    const locked = drawn(view, { locked: true, text: "https://other.example.com" });
    expect(button(locked, "Remove").disabled).toBe(true);
    expect(button(locked, "Allow receiver").disabled).toBe(true);
    expect(button(locked, "End").disabled).toBe(false);
    expect(disabledCount(locked)).toBeGreaterThan(disabledCount(drawn(view, { text: "https://other.example.com" })));
  });

  test("while a change is sent nothing else can be pressed", () => {
    const busy = drawn(on({ subscriptions: [subscription()] }), { busy: true, text: "https://other.example.com" });
    expect(button(busy, "Remove").disabled).toBe(true);
    expect(button(busy, "Allow receiver").disabled).toBe(true);
    expect(button(busy, "End").disabled).toBe(true);
  });
});
