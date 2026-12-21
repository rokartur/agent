// The containers of "Use Agent in another app (MCP)" as they first paint, from what the app has already told the
// window: the Settings section, the wizard, the two pages of the window and the notice. What a click does is
// exercised by e2e/external-mcp.e2e.ts.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import { access, device } from "./client-access-fixtures";
import { CLIENT_ACCESS_QUERY, type ClientAccessView } from "./client-access-ipc";
import { OTHER_REQUEST, REQUEST, mcp, pending, subscription } from "./external-mcp-fixtures";
import { EXTERNAL_MCP_QUERY, type ExternalMcpView } from "./external-mcp-ipc";
import { ExternalMcpNotice } from "./external-mcp-notice";
import { ApproveAgentPage, ConnectAgentPage } from "./external-mcp-routes";
import {
  ApprovalFlow,
  Decided,
  ExternalMcpSettings,
  UseInAnotherApp,
  WIZARD_TITLE,
  decidedNote,
} from "./external-mcp-settings";

const noop = () => {};
const decode = (markup: string) =>
  markup
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/&quot;/g, '"')
    .replace(/&#x27;/g, "'")
    .replace(/&amp;/g, "&");
const text = (markup: string) =>
  decode(markup.replace(/<[^>]+>/g, " "))
    .replace(/\s+/g, " ")
    .trim();
const buttons = (markup: string) =>
  [...markup.matchAll(/<button\b([^>]*)>(.*?)<\/button>/gs)].map((found) => ({
    label: text(found[2] ?? ""),
    disabled: /\sdisabled=""/.test(found[1] ?? ""),
  }));
const labels = (markup: string) => buttons(markup).map((found) => found.label);

/** What the window has read: both views, one, or neither yet. */
type Read = { access?: ClientAccessView | null; mcp?: ExternalMcpView | null };

function render(node: ReactNode, read: Read = {}) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  if (read.access !== null) client.setQueryData(CLIENT_ACCESS_QUERY, read.access ?? access());
  if (read.mcp !== null) client.setQueryData(EXTERNAL_MCP_QUERY, read.mcp ?? mcp());
  return renderToStaticMarkup(<QueryClientProvider client={client}>{node}</QueryClientProvider>);
}

describe("the Settings section", () => {
  const drawn = (read: Read = {}) => render(<ExternalMcpSettings />, read);

  test("it says what an app gets and how it signs in, and gives this computer's MCP address", () => {
    const markup = drawn();
    const shown = text(markup);
    expect(shown).toContain(WIZARD_TITLE);
    expect(shown).toContain("Each app signs in with a one-time code you make here, or with your approval in Agent");
    expect(shown).toContain("Agent opens no tunnel");
    expect(shown).toContain("MCP URL http://127.0.0.1:41234/mcp");
    expect(shown).toContain("No app is connected.");
    expect(labels(markup)).toContain("Connect an app");
    expect(markup).toContain('id="mcp-url"');
  });

  test("nothing waits, so no list of sign-ins is drawn", () => {
    expect(text(drawn())).not.toContain("Waiting for your approval");
  });

  test("a sign-in that waits is listed with the button that opens it", () => {
    const markup = drawn({ mcp: mcp({ pending: [pending()] }) });
    const shown = text(markup);
    expect(shown).toContain("Waiting for your approval");
    expect(shown).toContain("Example Assistant");
    expect(shown).toContain("A sign-in waits 10 minutes.");
    expect(markup).toContain('aria-label="Review Example Assistant"');
  });

  test("with client access off there is no address to give, and it says why", () => {
    const shown = text(drawn({ access: access({ enabled: false, running: false }) }));
    expect(shown).toContain("Turn on client access first: no app can connect now.");
    expect(shown).not.toContain("MCP URL");
  });

  test("with client access on and not running there is no address either", () => {
    const shown = text(drawn({ access: access({ running: false, problem: "Port 41234 is taken." }) }));
    expect(shown).toContain("Client access is not running: no app can connect now.");
    expect(shown).not.toContain("MCP URL");
  });

  test("only clients paired as an app are counted as connected", () => {
    const one = access({ clients: [device(), device({ id: "c2", label: "Example Assistant", kind: "agent" })] });
    expect(text(drawn({ access: one }))).toContain("1 app is connected. It is listed under Authorized clients");
    const two = access({
      clients: [device({ id: "c2", kind: "agent" }), device({ id: "c3", kind: "agent" }), device()],
    });
    expect(text(drawn({ access: two }))).toContain("2 apps are connected.");
    expect(text(drawn({ access: access({ clients: [device()] }) }))).toContain("No app is connected.");
  });

  test("the tools and the events an app can follow are listed", () => {
    const shown = text(drawn());
    expect(shown).toContain("What an app can do");
    expect(shown).toContain("With View environment List threads agent_thread_list");
    expect(shown).toContain("Events an app can follow: thread.run_settled, thread.needs_input, thread.input_resolved.");
    expect(shown).toContain("never what was said");
    expect(shown).not.toContain("Open now:");
    expect(text(drawn({ mcp: mcp({ feeds: 2, streams: 1 }) }))).toContain("Open now: 2 event feeds, 1 streams.");
  });

  test("webhook delivery is off until the owner turns it on", () => {
    const shown = text(drawn());
    expect(shown).toContain("Event webhooks");
    expect(shown).toContain("No receiver is allowed.");
  });

  test("settings that cannot be used say so and lock the webhook controls", () => {
    const view = mcp({
      problem: "external-mcp.json was written by a newer Agent.",
      webhooks: {
        enabled: true,
        origins: ["https://hooks.example.com"],
        subscriptions: [subscription()],
        lease_minutes: 60,
      },
    });
    const markup = drawn({ mcp: view });
    const shown = text(markup);
    expect(shown).toContain("Agent cannot use its MCP settings");
    expect(shown).toContain("external-mcp.json was written by a newer Agent.");
    expect(shown).not.toContain("MCP URL");
    expect(buttons(markup).find((found) => found.label === "Remove")?.disabled).toBe(true);
  });

  test("before the app has answered it says that it is reading, and offers nothing", () => {
    const markup = drawn({ access: null, mcp: null });
    expect(text(markup)).toBe("Reading how apps reach this computer…");
    expect(buttons(markup)).toEqual([]);
    expect(text(drawn({ mcp: null }))).toBe("Reading how apps reach this computer…");
  });
});

describe("the wizard", () => {
  const drawn = (read: Read = {}) =>
    render(<UseInAnotherApp onDone={noop} onManageAccess={noop} onReview={noop} />, read);

  test("it opens on the first step with nothing chosen, so it cannot go on", () => {
    const markup = drawn();
    expect(text(markup)).toContain("Which app?");
    expect(buttons(markup).find((found) => found.label === "Next")?.disabled).toBe(true);
    expect(markup).not.toContain('aria-pressed="true"');
    expect(labels(markup)).not.toContain("Manage access");
    expect(labels(markup)).not.toContain("Back");
  });

  test("it makes no code and shows no address before the last step", () => {
    const shown = text(drawn({ mcp: mcp({ pending: [pending()] }) }));
    expect(shown).not.toContain("Code to approve");
    expect(shown).not.toContain("/mcp");
    expect(shown).not.toContain("Waiting for your approval");
  });

  test("with client access off it offers to turn it on, and no app to choose", () => {
    const markup = drawn({ access: access({ enabled: false, running: false }) });
    const shown = text(markup);
    expect(shown).toContain("Turn on client access first");
    expect(shown).toContain("Turning it on connects nothing.");
    expect(labels(markup)).toEqual(["Turn on client access"]);
  });

  test("when client access cannot run, or settings cannot be used, it says why and offers nothing", () => {
    const stopped = drawn({ access: access({ running: false, problem: "Port 41234 is taken." }) });
    expect(text(stopped)).toBe("Client access is not running Port 41234 is taken.");
    expect(buttons(stopped)).toEqual([]);
    const locked = drawn({ access: access({ locked: true, problem: "The file is damaged." }) });
    expect(text(locked)).toBe("The client access settings cannot be used The file is damaged.");
    const own = drawn({ mcp: mcp({ problem: "external-mcp.json cannot be read." }) });
    expect(text(own)).toBe("Agent cannot use its MCP settings external-mcp.json cannot be read.");
    expect(buttons(own)).toEqual([]);
  });
});

describe("answering a sign-in", () => {
  test("the card opens with nothing chosen and nothing to approve", () => {
    const markup = render(<ApprovalFlow pending={pending()} mcp={mcp()} onDecided={noop} />);
    expect(text(markup)).toContain("Connect Example Assistant");
    expect(markup).not.toContain('aria-checked="true"');
    expect(buttons(markup).find((found) => found.label === "Choose what it may do")?.disabled).toBe(true);
    expect(buttons(markup).find((found) => found.label === "Deny")?.disabled).toBe(false);
  });

  test("an approval says that nothing is paired until the browser comes back for it", () => {
    expect(decidedNote("approved")).toContain("Go back to the browser that asked");
    expect(decidedNote("approved")).toContain("Nothing is paired before that.");
    expect(decidedNote("denied")).toBe(
      "Denied. The browser that asked sends the app back with the refusal. Nothing was paired.",
    );
  });

  test("a sign-in that ended elsewhere says so, and leaves nothing to approve", () => {
    const markup = render(<Decided answer={null} onDone={noop} />);
    expect(text(markup)).toContain("This sign-in is over");
    expect(text(markup)).toContain("Nothing is left to approve.");
    expect(labels(markup)).toEqual(["Done"]);
    expect(text(render(<Decided answer="approved" onDone={noop} />))).toContain("Approved.");
  });
});

describe("the page that connects an app", () => {
  test("it is the wizard under its title, with a way out", () => {
    const markup = render(<ConnectAgentPage close={noop} review={noop} />);
    expect(markup).toContain(`<h1 class="flex-1 text-lg font-medium">${WIZARD_TITLE}</h1>`);
    expect(text(markup)).toContain("Which app?");
    expect(labels(markup)).toContain("Close");
  });
});

describe("the page that answers a sign-in", () => {
  const drawn = (request: string | undefined, read: Read = {}, wizard = true) =>
    render(<ApproveAgentPage request={request} review={noop} connect={wizard ? noop : undefined} close={noop} />, read);
  const waiting = mcp({ pending: [pending(), pending({ id: OTHER_REQUEST, app: "Other App" })] });

  test("a link to a sign-in that waits opens that one for the answer", () => {
    const markup = drawn(OTHER_REQUEST, { mcp: waiting });
    const shown = text(markup);
    expect(shown).toContain("Agent sign-in");
    expect(shown).toContain("Connect Other App");
    expect(shown).not.toContain("Connect Example Assistant");
    expect(buttons(markup).find((found) => found.label === "Choose what it may do")?.disabled).toBe(true);
  });

  test("a link to a sign-in that is over opens no other in its place", () => {
    const markup = drawn(OTHER_REQUEST, { mcp: mcp({ pending: [pending()] }) });
    const shown = text(markup);
    expect(shown).toContain("This sign-in is over");
    expect(shown).not.toContain("Connect Example Assistant");
    expect(labels(markup)).not.toContain("Deny");
    expect(labels(markup)).toContain("1 other sign-in waits");
    expect(labels(drawn(REQUEST))).toEqual(["Close", "Done"]);
  });

  test("with no sign-in named it lists the ones that wait", () => {
    const markup = drawn(undefined, { mcp: waiting });
    const shown = text(markup);
    expect(shown).toContain("Only approve a sign-in you just started. A sign-in waits 10 minutes.");
    expect([...markup.matchAll(/aria-label="Review ([^"]+)"/g)].map((found) => found[1])).toEqual([
      "Example Assistant",
      "Other App",
    ]);
    expect(labels(markup)).not.toContain("Deny");
  });

  test("when none waits it says so, and offers the wizard only where the window has it", () => {
    const markup = drawn(undefined);
    expect(text(markup)).toContain("No sign-in is waiting.");
    expect(labels(markup)).toEqual(["Close", "Connect an app"]);
    expect(labels(drawn(undefined, {}, false))).toEqual(["Close"]);
  });

  test("before the app has answered it says that it is reading", () => {
    const markup = drawn(REQUEST, { mcp: null });
    expect(text(markup)).toBe("Agent sign-in Close Reading the sign-ins that wait…");
  });
});

describe("the window's notice", () => {
  const drawn = (read: Read = {}) => render(<ExternalMcpNotice review={noop} />, read);

  test("it draws nothing while no sign-in waits, or before the app has answered", () => {
    expect(drawn()).toBe("");
    expect(drawn({ mcp: null })).toBe("");
  });

  test("it names the app that asks and offers to review it", () => {
    const markup = drawn({ mcp: mcp({ pending: [pending()] }) });
    expect(text(markup)).toBe("“Example Assistant” asks to connect to Agent. Review");
    expect(markup).toContain('role="status"');
  });

  test("several are counted, not named", () => {
    const markup = drawn({ mcp: mcp({ pending: [pending(), pending({ id: OTHER_REQUEST, app: "Other App" })] }) });
    expect(text(markup)).toBe("2 apps ask to connect to Agent. Review");
  });
});
