// Settings → Linked environments as a whole, rendered from a view already read: what shows off and on, what can be
// done while off (end a link, never make one), an agent's request, and what the dialogs send. The calls themselves
// are e2e/linked-hosts.e2e.ts's.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import { inbound, invitation, link, linked, request } from "./linked-hosts-fixtures";
import { LINKED_HOSTS_QUERY, linkRequestsQuery, type LinkedHostsView, type RequestView } from "./linked-hosts-ipc";
import { LinkRequests, LinkedHostsSettings, answerOf, draftFor, linkDraft, offNote } from "./linked-hosts-settings";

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
  [...markup.matchAll(/<button([^>]*)>([\s\S]*?)<\/button>/g)].map(([, attributes = "", inner = ""]) => ({
    name: decode(attributes.match(/\saria-label="([^"]*)"/)?.[1] ?? "") || text(inner),
    disabled: /\sdisabled=""/.test(attributes),
  }));
const button = (markup: string, name: string) => {
  const found = buttons(markup).find((each) => each.name === name);
  if (!found)
    throw new Error(
      `no button ${name} in ${buttons(markup)
        .map((each) => each.name)
        .join(", ")}`,
    );
  return found;
};
function drawn(node: Parameters<typeof renderToStaticMarkup>[0], view: LinkedHostsView, requests?: RequestView[]) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  client.setQueryData(LINKED_HOSTS_QUERY, view);
  if (requests) client.setQueryData(linkRequestsQuery("s1"), requests);
  return renderToStaticMarkup(<QueryClientProvider client={client}>{node}</QueryClientProvider>);
}
const settings = (view: LinkedHostsView) => drawn(<LinkedHostsSettings />, view);

describe("the settings", () => {
  test("off with nothing linked, only the switch shows", () => {
    const markup = settings(linked({ enabled: false, links: [], inbound: [] }));
    expect(text(markup)).toContain("Linked environments");
    expect(text(markup)).not.toContain("Linked from here");
    expect(text(markup)).not.toContain("Load balancing");
  });

  test("off with links, each can still be ended and none made", () => {
    const markup = settings(linked({ enabled: false, invitations: [invitation()] }));
    expect(text(markup)).toContain("Off: these links wait, and no computer is reached or answered.");
    for (const name of ["Forget Studio", "Revoke Laptop", "Cancel Laptop"])
      expect(button(markup, name).disabled, name).toBe(false);
    for (const name of ["Link…", "Invite…", "Link several…", "Check now", "Sessions"])
      expect(button(markup, name).disabled, name).toBe(true);
    expect(text(markup)).not.toContain("Load balancing");
  });

  test("on, both lists, the ways to link and invite, load balancing and pull request sharing", () => {
    const markup = settings(linked());
    const shown = text(markup);
    expect(shown).toContain("Linked from here");
    expect(shown).toContain("Linked to this computer");
    expect(shown).toContain("Each link ends after 30 days unused, on both computers. Links do not chain");
    expect(shown).toContain("Load balancing with linked computers");
    expect(shown).toContain("Pull request sharing");
    for (const name of ["Link…", "Invite…", "Link several…", "Check now", "Sessions", "Forget Studio", "Revoke Laptop"])
      expect(button(markup, name).disabled, name).toBe(false);
    expect(markup).toContain('aria-label="Show computers as"');
  });

  test("without client access here, no computer can be invited", () => {
    expect(button(settings(linked({ sharing: { on: false, addresses: [] } })), "Invite…").disabled).toBe(true);
  });

  test("an agent's request waits at the top until the owner answers", () => {
    const markup = settings(linked({ requests: [request(), request({ id: "r2", state: "declined" })] }));
    expect(text(markup)).toContain("Requests from agents");
    expect(text(markup)).toContain("An agent asks to work on Build box");
    expect(buttons(markup).filter((each) => each.name === "Review link…")).toHaveLength(1);
  });
});

describe("a session's requests", () => {
  test("each card under the session, Decline possible even off", () => {
    const markup = drawn(<LinkRequests session="s1" />, linked({ enabled: false }), [request()]);
    expect(text(markup)).toContain("An agent asks to work on Build box");
    expect(button(markup, "Decline").disabled).toBe(false);
    expect(button(markup, "Review link…").disabled).toBe(true);
  });

  test("nothing when the session asked for nothing", () => {
    expect(drawn(<LinkRequests session="s1" />, linked(), [])).toBe("");
  });
});

describe("what the dialogs send", () => {
  test("the Link dialog opens empty, or on a computer of the map or the list", () => {
    expect(linkDraft()).toEqual({
      address: "",
      code: "",
      access: "ask",
      pr: "off",
      back: false,
      backAccess: "ask",
      name: "",
    });
    const view = linked({ links: [link({ status: "expired", access: "auto", pr: "read" })] });
    expect(draftFor(view, { id: "l1", label: "Studio" })).toMatchObject({
      address: "https://studio.example.ts.net",
      name: "Studio",
      access: "auto",
      pr: "read",
      code: "",
    });
    expect(draftFor(view, { id: "in:i1", label: "Laptop" })).toMatchObject({
      address: "",
      name: "Laptop",
      access: "ask",
    });
    expect(draftFor(view, null)).toEqual(linkDraft());
  });

  test("a request is answered with the picked link, or the computer linked now and what to link back", () => {
    const draft = {
      ...linkDraft({ name: "Build box" }),
      address: " https://build.example.ts.net ",
      code: " WXYZ-2345-6789 ",
    };
    expect(answerOf("l1", draft)).toEqual({ kind: "existing", link: "l1" });
    expect(answerOf("", draft)).toEqual({
      kind: "link",
      address: "https://build.example.ts.net",
      code: "WXYZ-2345-6789",
      access: "ask",
      pr: "off",
      back: null,
    });
    expect(answerOf("", { ...draft, back: true, backAccess: "read-only", pr: "read" })).toMatchObject({
      pr: "read",
      back: "read-only",
    });
  });

  test("turning off says what it ends", () => {
    expect(offNote(linked())).toBe(
      "Until it is on again, agents here stop working on 1 linked computer, and 1 computer linked to this one is refused. The links stay, and can be forgotten or revoked at any time.",
    );
    expect(offNote(linked({ links: [link(), link({ id: "l2" })], inbound: [] }))).toContain(
      "agents here stop working on 2 linked computers.",
    );
    expect(offNote(linked({ links: [link({ status: "revoked" })], inbound: [inbound(), inbound({ id: "i2" })] }))).toBe(
      "Until it is on again, 2 computers linked to this one are refused. The links stay, and can be forgotten or revoked at any time.",
    );
  });
});
