// The parts of Settings → Linked environments, rendered to a string: what each state tells the owner and which
// controls it offers or withholds. Ending a link (Forget, Revoke, Cancel) is never withheld by the switch or a managed
// policy; what reaches another computer is. What another computer sent is text, never markup.
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import { MINUTE, NOW, inbound, invitation, link, linked, request, ticket } from "./linked-hosts-fixtures";
import {
  AccessPicker,
  Balancing,
  InboundRow,
  InvitationCode,
  InvitationRow,
  InviteForm,
  LinkForm,
  LinkRow,
  LinkSeveralForm,
  LinkedSwitch,
  RequestCard,
  RequestForm,
  type LinkDraft,
} from "./linked-hosts-views";

const noop = () => {};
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
/** Each button: its name, as its label or its text, and whether it can be pressed. */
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
/** Whether the field with this placeholder can be used. */
const fieldDisabled = (markup: string, placeholder: string) =>
  /\sdisabled=""/.test(markup.match(new RegExp(`<input[^>]*placeholder="${placeholder}"[^>]*>`))?.[0] ?? "");
/** The opening tag of the first element with `role`, whatever element the kit draws it with. */
const roleTag = (markup: string, role: string) =>
  markup.match(new RegExp(`<[a-z]+[^>]*role="${role}"[^>]*>`))?.[0] ?? "";
/** A control that cannot be used, by any of the marks the kit gives one. */
const unusable = (tag: string) => /\sdisabled=""|\saria-disabled="true"|\sdata-disabled=""/.test(tag);

describe("the switch", () => {
  test("off by default, it says what linking does and that off answers no computer", () => {
    const shown = text(html(<LinkedSwitch view={linked({ enabled: false })} busy={false} onToggle={noop} />));
    expect(shown).toContain("Linked environments");
    expect(shown).toContain("Off, this computer reaches no linked computer and answers none; the links stay.");
  });

  test("a managed policy locks it and says why", () => {
    const markup = html(
      <LinkedSwitch
        view={linked({ enabled: false, locked: "Your organization turned linked environments off." })}
        busy={false}
        onToggle={noop}
      />,
    );
    expect(text(markup)).toContain("Linked environments are managed on this computer");
    expect(text(markup)).toContain("Your organization turned linked environments off.");
    expect(unusable(roleTag(markup, "switch"))).toBe(true);
    expect(unusable(roleTag(html(<LinkedSwitch view={linked()} busy={false} onToggle={noop} />), "switch"))).toBe(
      false,
    );
  });

  test("without client access, it says no computer can link to this one", () => {
    const shown = text(
      html(<LinkedSwitch view={linked({ sharing: { on: false, addresses: [] } })} busy={false} onToggle={noop} />),
    );
    expect(shown).toContain("Client access is off here, so no other computer can link to this one.");
  });
});

describe("the access picker", () => {
  test("every access with what it allows, the chosen one checked, and what no access gives", () => {
    const markup = html(
      <AccessPicker
        legend="What agents here may do there"
        options={linked().accesses}
        value="auto"
        busy={false}
        onChange={noop}
      />,
    );
    const radios = [...markup.matchAll(/<input[^>]*type="radio"[^>]*>/g)].map(([input]) => input);
    expect(radios).toHaveLength(5);
    expect(radios.filter((radio) => /\schecked=""/.test(radio))).toEqual([expect.stringContaining('value="auto"')]);
    expect(new Set(radios.map((radio) => radio.match(/name="([^"]*)"/)?.[1])).size, "one group").toBe(1);
    const shown = text(markup);
    expect(shown).toContain("Supervised Start sessions there and message them. Ask before commands and file changes.");
    expect(shown).toContain("An agent never gets more access there than its own mode here.");
  });
});

describe("a computer this one links to", () => {
  const row = (over: Parameters<typeof link>[0] = {}, view = linked(), busy = false, route = "") =>
    html(
      <ul>
        <LinkRow
          link={link(over)}
          view={view}
          busy={busy}
          route={route}
          routeError=""
          onRouteText={noop}
          onAddRoute={noop}
          onRemoveRoute={noop}
          onMoveRoute={noop}
          onPr={noop}
          onDescribe={noop}
          onSessions={noop}
          onRelink={noop}
          onForget={noop}
        />
      </ul>,
    );

  test("its name, the name it gives itself, its access, its state and when it was used", () => {
    const shown = text(row({ label: "Build", own_label: "studio-2", busy: 2, started: 3 }));
    expect(shown).toContain("Build calls itself studio-2");
    expect(shown).toContain("Reachable");
    expect(shown).toContain("Supervised");
    expect(shown).toContain(
      "Linked 2 days ago · Last reached 5 minutes ago · 3 sessions started there · 2 working now · Ends in 28 days unless used",
    );
    expect(text(row({ expires_in_days: 2 }))).toContain("Expires in 2 days");
    expect(text(row({ often_offline: true }))).toContain("Often offline");
  });

  test("what that computer calls itself is drawn as text", () => {
    const markup = row({ label: '<img src=x onerror="alert(1)">', own_label: "<script>alert(2)</script>" });
    expect(markup).not.toContain("<img src=x");
    expect(markup).not.toContain("<script>");
    expect(text(markup)).toContain('<img src=x onerror="alert(1)">');
  });

  test("its routes in the order tried, each movable, the last one kept", () => {
    const routes = [
      { origin: "https://studio.example.ts.net", in_use: true, refused: false },
      { origin: "http://100.100.1.2:4000", in_use: false, refused: true },
    ];
    const markup = row({ routes });
    expect(text(markup)).toContain("https://studio.example.ts.net In use");
    expect(text(markup)).toContain("http://100.100.1.2:4000 Refused");
    expect(button(markup, "Try https://studio.example.ts.net sooner").disabled).toBe(true);
    expect(button(markup, "Try https://studio.example.ts.net later").disabled).toBe(false);
    expect(button(markup, "Try http://100.100.1.2:4000 later").disabled).toBe(true);
    expect(button(markup, "Remove http://100.100.1.2:4000").disabled).toBe(false);
    expect(button(row(), "Remove https://studio.example.ts.net").disabled, "a link keeps one route").toBe(true);
    expect(text(markup)).toContain("A route that does not answer is passed over.");
  });

  test("a route typed wrong says why before it is sent", () => {
    const markup = row({}, linked(), false, "http://studio.example.com");
    expect(text(markup)).toContain("Plain http would send the link's credentials unencrypted.");
    expect(button(markup, "Add route").disabled).toBe(true);
    expect(button(row({}, linked(), false, "https://other.example.ts.net"), "Add route").disabled).toBe(false);
  });

  test("off, it reaches nothing, and Forget still works", () => {
    const markup = row({}, linked({ enabled: false }), false, "https://other.example.ts.net");
    expect(button(markup, "Add route").disabled).toBe(true);
    expect(fieldDisabled(markup, "https://its-other-name.example.ts.net")).toBe(true);
    expect(button(markup, "Sessions").disabled).toBe(true);
    expect(button(markup, "Forget Studio").disabled).toBe(false);
    expect(button(markup, "Rename Studio").disabled, "its name here is this computer's own setting").toBe(false);
  });

  test("under a managed policy nothing changes but Forget", () => {
    const markup = row({}, linked({ enabled: false, locked: "Managed." }));
    expect(button(markup, "Rename Studio").disabled).toBe(true);
    expect(markup).toMatch(/<select[^>]*aria-label="Pull request sharing with Studio"[^>]*disabled=""/);
    expect(button(markup, "Forget Studio").disabled).toBe(false);
    expect(button(row({}, linked(), true), "Forget Studio").disabled, "only a call under way holds it").toBe(true);
  });

  test("an ended link offers to link it again, and neither sessions nor sharing", () => {
    const markup = row({ status: "expired" });
    expect(text(markup)).toContain("Expired. Link it again with a new pairing code.");
    expect(button(markup, "Link again").disabled).toBe(false);
    expect(buttons(markup).map((each) => each.name)).not.toContain("Sessions");
    expect(markup).not.toContain("Pull request sharing with Studio");
    expect(markup).not.toContain("its-other-name");
  });

  test("pull request sharing says what is in effect on both sides", () => {
    expect(text(row({ pr: "act", remote_pr: "read" }))).toContain("Reading only: Studio allows reading, not acting.");
  });
});

describe("a computer linked to this one, and an invitation", () => {
  test("Revoke works off and under a policy; its sharing does not change under a policy", () => {
    const view = linked({ enabled: false, locked: "Managed." });
    const markup = html(
      <ul>
        <InboundRow
          inbound={inbound({ access: "auto" })}
          view={view}
          busy={false}
          onPr={noop}
          onWithdraw={noop}
          onRevoke={noop}
        />
      </ul>,
    );
    expect(button(markup, "Revoke Laptop").disabled).toBe(false);
    expect(markup).toMatch(/<select[^>]*aria-label="Pull request sharing with Laptop"[^>]*disabled=""/);
    expect(text(markup)).toContain("Auto · Linked 1 day ago · ends in 29 days unless used");
  });

  test("the right to change settings shows only where it was given, and can be taken back", () => {
    const row = (settings: boolean) =>
      html(
        <ul>
          <InboundRow
            inbound={inbound({ settings })}
            view={linked()}
            busy={false}
            onPr={noop}
            onWithdraw={noop}
            onRevoke={noop}
          />
        </ul>,
      );
    expect(text(row(false))).not.toContain("settings");
    expect(text(row(true))).toContain("May change this computer's settings");
    expect(button(row(true), "Stop Laptop from changing settings").disabled).toBe(false);
  });

  test("an invitation shows its time left, never its code, and can be cancelled any time", () => {
    const markup = html(
      <ul>
        <InvitationRow invitation={invitation()} view={linked({ enabled: false })} busy={false} onCancel={noop} />
      </ul>,
    );
    expect(text(markup)).toContain("Laptop Waiting Supervised Expires in 4 minutes");
    expect(text(markup)).not.toContain("WXYZ");
    expect(button(markup, "Cancel Laptop").disabled).toBe(false);
  });
});

describe("linking", () => {
  test("an invitation gives the right to change settings only when its box is checked", () => {
    const invite = (settings: boolean, busy = false) =>
      html(
        <InviteForm
          view={linked()}
          draft={{ label: "", access: "ask", pr: "off", settings }}
          busy={busy}
          error=""
          onDraft={noop}
          onSubmit={noop}
          onCancel={noop}
        />,
      );
    expect(roleTag(invite(false), "checkbox")).toContain('aria-checked="false"');
    expect(roleTag(invite(true), "checkbox")).toContain('aria-checked="true"');
    expect(unusable(roleTag(invite(false, true), "checkbox"))).toBe(true);
    expect(text(invite(false))).toContain("Only full access may see or change scripts");
  });

  const draft = (over: Partial<LinkDraft> = {}): LinkDraft => ({
    address: "",
    code: "",
    access: "ask",
    pr: "off",
    back: false,
    backAccess: "ask",
    name: "",
    ...over,
  });
  const form = (over: Partial<LinkDraft> = {}, view = linked()) =>
    html(
      <LinkForm view={view} draft={draft(over)} busy={false} error="" onDraft={noop} onSubmit={noop} onCancel={noop} />,
    );

  test("it asks for the address, a code made there, the access, pull requests and the link back", () => {
    const shown = text(form({ name: "Studio" }));
    expect(shown).toContain("Make one on Studio: Settings → Environments → Linked environments → Invite.");
    expect(shown).toContain("What agents here may do there");
    expect(shown).toContain("Also link Studio back to Desk");
    expect(button(form(), "Link").disabled, "nothing typed").toBe(true);
    expect(button(form({ address: "https://studio.example.ts.net", code: "WXYZ-2345-6789" }), "Link").disabled).toBe(
      false,
    );
  });

  test("a wrong address or code says why, and the address blocks Link", () => {
    const markup = form({ address: "http://example.com", code: "ABC" });
    expect(text(markup)).toContain("Plain http would send");
    expect(text(markup)).toContain("A pairing code is 12 letters and digits.");
    expect(button(markup, "Link").disabled).toBe(true);
  });

  test("the link back waits for client access here and an access that starts sessions", () => {
    const back = (markup: string) => unusable(roleTag(markup, "checkbox"));
    expect(back(form())).toBe(false);
    expect(back(form({ access: "read-only" }))).toBe(true);
    expect(back(form({}, linked({ sharing: { on: false, addresses: [] } })))).toBe(true);
    const asked = text(form({ name: "Studio", back: true, backAccess: "read-only" }));
    expect(asked).toContain("What agents on Studio may do here");
    expect(asked).toContain("Read only See its sessions and read them.");
  });

  test("a computer already linked says linking again renews it", () => {
    expect(text(form({ name: "Studio" }))).toContain(
      "Already linked. Linking again renews it with the access you pick.",
    );
    expect(text(form({ name: "Elsewhere" }))).not.toContain("Already linked");
  });

  test("Link several… reports each line in words", () => {
    const report = {
      summary: "1 of 2 linked.",
      reports: [
        { line: 1, origin: "https://a.example.ts.net", outcome: "linked" as const, message: "" },
        {
          line: 2,
          origin: "https://b.example.ts.net",
          outcome: "code-refused" as const,
          message: "Make a new code there.",
        },
      ],
    };
    const markup = html(
      <LinkSeveralForm
        view={linked()}
        text={"https://a.example.ts.net AAAA-BBBB-CCCC"}
        access="ask"
        pr="off"
        busy={false}
        error=""
        report={report}
        onText={noop}
        onAccess={noop}
        onPr={noop}
        onSubmit={noop}
        onCancel={noop}
      />,
    );
    const shown = text(markup);
    expect(shown).toContain("1 of 2 linked.");
    expect(shown).toContain("Line 2 https://b.example.ts.net Code refused Make a new code there.");
    expect(button(markup, "Done").disabled).toBe(false);
  });
});

describe("an invitation's code", () => {
  const shown = (view = linked({ invitations: [invitation()] }), made = ticket()) =>
    text(html(<InvitationCode ticket={made} view={view} copied="" onCopy={noop} onDone={noop} />));

  test("while it waits, the code once, the addresses to give with it, and who may use it", () => {
    const words = shown();
    expect(words).toContain("WXYZ-2345-6789");
    expect(words).toContain("https://desk.example.ts.net");
    expect(words).toContain("share it only with your own computer");
    expect(words).toContain("At most Supervised");
    expect(words).toContain("Copy pairing link");
  });

  test("used or expired, the code is gone", () => {
    expect(shown(linked())).toContain("A computer used this code and is linked.");
    expect(shown(linked({ invitations: [invitation()] }), ticket({ expires: NOW - MINUTE }))).toContain(
      "This code has expired.",
    );
    expect(shown(linked())).not.toContain("WXYZ");
    expect(
      shown(linked({ invitations: [invitation()], sharing: { on: true, addresses: [] } }), ticket({ addresses: [] })),
    ).toContain("No address: add one under Client access");
  });
});

describe("load balancing", () => {
  test("off when linked environments are off; on, each computer's weight and where the next session starts", () => {
    const off = html(
      <Balancing view={linked({ enabled: false })} placement={null} busy={false} onToggle={noop} onWeigh={noop} />,
    );
    expect(unusable(roleTag(off, "switch"))).toBe(true);
    const view = linked({
      balancing: true,
      links: [
        link({ weight: 100, busy: 1 }),
        link({ id: "l2", label: "Reader", access: "read-only" }),
        link({ id: "l3", label: "Old", status: "expired" }),
      ],
    });
    const placement = {
      id: "l1",
      reason: "Studio has the least load for its weight: 1 working.",
      considered: [
        { id: "local", name: "Desk", busy: 3, weight: 50, skipped: "" },
        { id: "l2", name: "Reader", busy: 0, weight: 50, skipped: "its link is read only" },
      ],
    };
    const markup = html(<Balancing view={view} placement={placement} busy={false} onToggle={noop} onWeigh={noop} />);
    const shown = text(markup);
    expect(shown).toContain("The next session would start on Studio");
    expect(shown).toContain("Studio has the least load for its weight: 1 working.");
    expect(shown).toContain("Reader: its link is read only (Normal)");
    expect(shown).toContain("Read only: a session never starts there.");
    expect(markup).toContain('aria-label="This computer load preference"');
    expect(markup).toContain('aria-label="Studio load preference"');
    expect(markup, "an ended link takes no session").not.toContain('aria-label="Old load preference"');
  });
});

describe("an agent's request to link a computer", () => {
  const card = (over: Parameters<typeof request>[0] = {}, reviewable = true) =>
    html(
      <RequestCard
        request={request(over)}
        busy={false}
        error=""
        reviewable={reviewable}
        onReview={noop}
        onDecline={noop}
      />,
    );

  test("it says what the agent asked and why, and the owner answers", () => {
    const markup = card();
    const shown = text(markup);
    expect(shown).toContain("An agent asks to work on Build box");
    expect(shown).toContain("Run the slow test suite there.");
    expect(shown).toContain("https://build.example.ts.net · Suggested access: Auto");
    expect(button(markup, "Review link…").disabled).toBe(false);
    expect(button(markup, "Decline").disabled).toBe(false);
  });

  test("off, it can still be declined, and says why it cannot be linked", () => {
    const markup = card({}, false);
    expect(text(markup)).toContain("Linked environments are off here: turn them on to link a computer.");
    expect(button(markup, "Review link…").disabled).toBe(true);
    expect(button(markup, "Decline").disabled).toBe(false);
  });

  test("answered, it says what became of it and offers nothing", () => {
    const markup = card({ state: "declined" });
    expect(text(markup)).toContain("Declined. The agent was told.");
    expect(buttons(markup)).toEqual([]);
  });

  test("the owner answers with a live link or links one now; the agent never sees a code", () => {
    const view = linked({ links: [link(), link({ id: "l2", label: "Old", status: "revoked" })] });
    const form = (existing: string) =>
      html(
        <RequestForm
          view={view}
          request={request()}
          existing={existing}
          draft={{
            address: "https://build.example.ts.net",
            code: "",
            access: "auto",
            pr: "off",
            back: false,
            backAccess: "ask",
            name: "Build box",
          }}
          busy={false}
          error=""
          onExisting={noop}
          onDraft={noop}
          onSubmit={noop}
          onCancel={noop}
        />,
      );
    const fresh = form("");
    expect(fresh).toContain('<option value="l1">Studio (Supervised)</option>');
    expect(fresh, "an ended link answers nothing").not.toContain('value="l2"');
    expect(text(fresh)).toContain("Pairing code");
    const existing = form("l1");
    expect(button(existing, "Use this link").disabled).toBe(false);
    expect(text(existing)).toContain("never more than its own mode");
    expect(existing).not.toContain("Pairing code");
  });
});
