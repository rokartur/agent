// The parts of Settings → Client access, rendered to a string: what each state tells the owner and which controls
// it offers or withholds. The container that calls the app is exercised by e2e/client-access.e2e.ts.
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import { DAY, MINUTE, NOW, access, device, lan, ticket, waiting } from "./client-access-fixtures";
import {
  AccessSwitch,
  Addresses,
  ClientRow,
  Confirm,
  NetworkAccess,
  NetworkChoice,
  PairingForm,
  PairingRow,
  PortField,
  Ticket,
  ticketState,
} from "./client-access-views";

const noop = () => {};
/** Controls the owner cannot press; a `data-disabled` mark beside the attribute is the same control. */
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

const ADDRESS = "https://studio.example.ts.net";

describe("the switch", () => {
  const drawn = (over: Parameters<typeof access>[0] = {}, busy = false) =>
    html(<AccessSwitch view={access(over)} busy={busy} onToggle={noop} onCopy={noop} />);

  test("off, it says what turning it on does and that nothing listens", () => {
    const shown = text(drawn({ enabled: false, running: false }));
    expect(shown).toContain("Client access");
    expect(shown).toContain("listens on this computer only (127.0.0.1)");
    expect(shown).toContain("Off, nothing listens.");
    expect(shown).not.toContain("Running");
    expect(shown).not.toContain("Listening on");
  });

  test("running, it shows the one address the server listens on, to copy", () => {
    const shown = text(drawn());
    expect(shown).toContain("Running");
    expect(shown).toContain("Listening on http://127.0.0.1:41234");
    expect(shown).toContain("Copy address");
    expect(shown).not.toContain("no mobile client");
  });

  test("a build without the mobile client says what a paired browser gets", () => {
    expect(text(drawn({ mobile: false }))).toContain("a paired device's browser gets the pairing page only");
    expect(text(drawn({ mobile: false, running: false }))).not.toContain("pairing page only");
  });

  test("on and not running, it says why in the app's own words", () => {
    const problem = "Port 41234 on this computer is in use by another program. Client access is not running.";
    const shown = text(drawn({ running: false, problem }));
    expect(shown).toContain("Client access is not running");
    expect(shown).toContain(problem);
    expect(shown).not.toContain("Listening on");
  });

  test("settings that cannot be used lock the switch", () => {
    const locked = drawn({ enabled: false, running: false, locked: true, problem: "The file is damaged." });
    expect(text(locked)).toContain("The client access settings cannot be used");
    expect(disabledCount(locked)).toBeGreaterThan(disabledCount(drawn({ enabled: false, running: false })));
  });
});

describe("the port", () => {
  const drawn = (over: Parameters<typeof access>[0] = {}, value = "", error = "") =>
    html(<PortField view={access(over)} text={value} error={error} busy={false} onText={noop} onSubmit={noop} />);

  test("it shows the kept port and that it stays between starts", () => {
    const markup = drawn();
    expect(markup).toContain('placeholder="41234"');
    expect(text(markup)).toContain("Kept between starts");
  });

  test("before the first start the system picks one", () => {
    expect(text(drawn({ port: 0, local: "", running: false, enabled: false }))).toContain(
      "The system picks a free port the first time",
    );
  });

  test("nothing typed is nothing to change, and a wrong port says why", () => {
    expect(disabledCount(drawn())).toBe(1);
    expect(disabledCount(drawn({}, "50000"))).toBe(0);
    expect(text(drawn({}, "80", "Choose a port from 1024 to 65535."))).toContain("Choose a port from 1024 to 65535.");
  });
});

describe("the addresses", () => {
  const drawn = (over: Parameters<typeof access>[0] = {}, value = "") =>
    html(
      <Addresses
        view={access(over)}
        text={value}
        busy={false}
        onText={noop}
        onAdd={noop}
        onRemove={noop}
        onCopy={noop}
      />,
    );

  test("with none, only this computer opens the server, and Agent starts nothing for the owner", () => {
    const shown = text(drawn());
    expect(shown).toContain("No address yet: only this computer itself can open the server.");
    expect(shown).toContain("Agent runs no command and starts no tunnel for you.");
  });

  test("each declared address says whether it is encrypted and can be removed", () => {
    const markup = drawn({
      addresses: [
        { origin: ADDRESS, https: true },
        { origin: "http://studio.lan:41234", https: false },
      ],
    });
    const shown = text(markup);
    expect(shown).toContain(ADDRESS);
    expect(shown).toContain("HTTPS");
    expect(shown).toContain("Not encrypted");
    expect(markup).toContain(`aria-label="Remove ${ADDRESS}"`);
    expect(markup).toContain('aria-label="Remove http://studio.lan:41234"');
  });

  test("the routes it describes are the owner's to make: an SSH forward to copy, and no Tailscale command", () => {
    const shown = text(drawn());
    expect(shown).toContain("ssh -N -L 41234:127.0.0.1:41234 <user>@<this-computer>");
    expect(shown).toContain("do not use Funnel");
    expect(shown).not.toMatch(/tailscale (serve|funnel|up)\b/);
    expect(text(drawn({ port: 0, local: "", running: false, enabled: false }))).not.toContain("ssh -N");
  });

  test("an empty field adds nothing", () => {
    expect(disabledCount(drawn({}, "https://x.example"))).toBe(disabledCount(drawn()) - 1);
  });
});

describe("a paired device", () => {
  const drawn = (client = device(), renaming: string | null = null, over: Parameters<typeof access>[0] = {}) =>
    html(
      <ul>
        <ClientRow
          client={client}
          view={access(over)}
          busy={false}
          renaming={renaming}
          onRenameText={noop}
          onRename={noop}
          onRenameDone={noop}
          onRevoke={noop}
        />
      </ul>,
    );

  test("shows its name, what it may do, when it was used and when it has to pair again", () => {
    const markup = drawn();
    const shown = text(markup);
    expect(shown).toContain("Phone");
    expect(shown).toContain("View environment");
    expect(shown).toContain("Operate tasks");
    expect(shown).toContain(`Last used 5 minutes ago · Paired 3 days ago through ${ADDRESS} · iPhone · Safari`);
    expect(shown).toContain("Pairs again in 29 days unless it is used before (30 days unused).");
    expect(markup).toContain('aria-label="Revoke Phone"');
    expect(markup).toContain('aria-label="Rename Phone"');
    expect(shown).not.toContain("Connected");
  });

  test("a connected one says so, and an outside agent says what it is", () => {
    const shown = text(drawn(device({ connected: 2, kind: "mcp", label: "", device: "Editor" })));
    expect(shown).toContain("Editor");
    expect(shown).toContain("mcp");
    expect(shown).toContain("Connected now, 2 connections");
  });

  test("an outside app shows its level, and that its access ends used or not", () => {
    const shown = text(drawn(device({ kind: "agent", label: "Editor", level: "accept-edits" })));
    expect(shown).toContain("Auto-accept edits");
    expect(shown).not.toContain("Operate tasks");
    expect(shown).toContain("Signs in again in 29 days, used or not (30 days after it signed in).");
    expect(shown).not.toContain("unless it is used");
  });

  test("a scope this version does not know is shown by its name and grants nothing here", () => {
    expect(text(drawn(device({ scopes: ["orchestration:read", "terminal:operate"] })))).toContain("terminal:operate");
  });

  test("being renamed, it shows the name to edit in place of its buttons", () => {
    const markup = drawn(device(), "Kitchen tablet");
    expect(markup).toContain('value="Kitchen tablet"');
    expect(text(markup)).toContain("Save");
    expect(markup).not.toContain('aria-label="Revoke Phone"');
  });

  test("locked settings offer no change", () => {
    expect(disabledCount(drawn(device(), null, { locked: true }))).toBe(2);
    expect(disabledCount(drawn())).toBe(0);
  });
});

describe("a pairing link that waits", () => {
  const drawn = (pairing = waiting()) =>
    html(
      <ul>
        <PairingRow pairing={pairing} view={access()} busy={false} onShow={noop} onCancel={noop} />
      </ul>,
    );

  test("shows its name, its scopes, where it opens and when it ends, and never its code", () => {
    const markup = drawn();
    const shown = text(markup);
    expect(shown).toContain("Living room iPad");
    expect(shown).toContain("Waiting");
    expect(shown).toContain("View environment");
    expect(shown).toContain(`Opens ${ADDRESS} · Created 1 minute ago · Expires in 4 minutes`);
    expect(markup).toContain('aria-label="Show Living room iPad"');
    expect(markup).toContain('aria-label="Cancel Living room iPad"');
    expect(markup).not.toContain("token=");
  });

  test("outside app and linked computer codes can be cancelled but never shown as device codes", () => {
    for (const kind of ["agent", "link"]) {
      const row = drawn(waiting({ kind, label: "Waiting client" }));
      expect(row).not.toContain('aria-label="Show Waiting client"');
      expect(row).toContain('aria-label="Cancel Waiting client"');
      expect(text(row)).toContain(kind === "agent" ? "External app" : "Linked computer");
    }
  });

  test("one without a name is a pairing link", () => {
    expect(drawn(waiting({ label: "" }))).toContain('aria-label="Show Pairing link"');
  });
});

describe("network access", () => {
  const drawn = (
    network: Partial<ReturnType<typeof access>["network"]> = {},
    over: Parameters<typeof access>[0] = {},
  ) =>
    html(
      <NetworkAccess
        view={access({ ...over, network: { enabled: false, problem: "", addresses: [lan()], ...network } })}
        busy={false}
        onToggle={noop}
        onAllow={noop}
        onCopy={noop}
      />,
    );

  test("off, it says what it opens and lists no address", () => {
    const shown = text(drawn());
    expect(shown).toContain("over plain HTTP that others on the network can read");
    expect(shown).toContain("Off, the port is closed to the network.");
    expect(shown).not.toContain("192.168.1.20");
    expect(disabledCount(drawn())).toBe(0);
  });

  test("it waits for client access and for an address on a private network", () => {
    expect(disabledCount(drawn({}, { running: false, enabled: false }))).toBeGreaterThan(0);
    expect(disabledCount(drawn({ addresses: [] }))).toBeGreaterThan(0);
    expect(text(drawn({ addresses: [] }))).toContain("Public addresses, your tailnet and most VPNs are left out.");
  });

  test("on, it shows where devices open it and what stays closed until the owner allows it", () => {
    const other = lan({
      address: "10.0.0.7",
      origin: "http://10.0.0.7:41234",
      network: "10.0.0.0/24",
      interface: "en5",
    });
    const markup = drawn({ enabled: true, addresses: [lan({ allowed: true, listening: true }), other] });
    const shown = text(markup);
    expect(shown).toContain("http://192.168.1.20:41234 en0 Not encrypted Copy");
    expect(shown).toContain("10.0.0.7 en5 Closed Allow this network");
    expect(shown).not.toContain("http://10.0.0.7");
    expect(markup).toContain('aria-label="Allow the network of 10.0.0.7"');
    expect(shown).not.toContain("not on a network you allowed");
  });

  test("away from the allowed networks it says the port is closed, and it can always be turned off", () => {
    const away = drawn({ enabled: true, addresses: [lan()] });
    expect(text(away)).toContain("This computer is not on a network you allowed, so the port is closed");
    expect(disabledCount(drawn({ enabled: true, addresses: [] }, { running: false }))).toBe(0);
    expect(text(drawn({ enabled: true, problem: "Port 41234 is in use." }))).toContain("Port 41234 is in use.");
  });
});

describe("the question about network access", () => {
  const vpn = lan({ address: "10.8.3.4", network: "10.8.0.0/16", interface: "Corporate VPN", software: true });
  const drawn = (chosen: string[]) =>
    html(
      <Confirm
        note="It is plain HTTP."
        action="Turn on"
        danger
        busy={false}
        error=""
        ready={chosen.length > 0}
        onConfirm={noop}
        onCancel={noop}
      >
        <NetworkChoice addresses={[lan(), vpn]} chosen={chosen} busy={false} onChoose={noop} />
      </Confirm>,
    );

  test("lists every network with what made its adapter, and opens only the chosen ones", () => {
    const shown = text(drawn([lan().network]));
    expect(shown).toContain("192.168.1.20 (en0)");
    expect(shown).toContain("10.8.3.4 (Corporate VPN)");
    expect(shown).toContain("A program made this adapter: for virtual machines, containers or a VPN.");
    expect(drawn([lan().network]).match(/aria-checked="true"/g)).toHaveLength(1);
    expect(disabledCount(drawn([lan().network]))).toBe(0);
  });

  test("cannot be confirmed with none chosen", () => {
    expect(disabledCount(drawn([]))).toBeGreaterThan(0);
  });
});

describe("the pairing dialog", () => {
  const drawn = (over: Partial<Parameters<typeof PairingForm>[0]> = {}) =>
    html(
      <PairingForm
        view={access({ addresses: [{ origin: ADDRESS, https: true }] })}
        label=""
        scopes={["orchestration:read", "orchestration:operate", "diagnostics:read"]}
        address=""
        busy={false}
        error=""
        onLabel={noop}
        onScope={noop}
        onPreset={noop}
        onAddress={noop}
        onSubmit={noop}
        onCancel={noop}
        {...over}
      />,
    );

  test("terminal links require separate confirmation and grant no ordinary device powers beyond read", () => {
    const form = drawn({
      terminal: true,
      confirmed: false,
      onConfirm: noop,
      view: access({ terminals: true, addresses: [{ origin: "http://insecure.example", https: false }] }),
      scopes: ["orchestration:read", "terminal:operate"],
    });
    expect(text(form)).toContain("run shell commands as your user");
    expect(text(form)).not.toContain("Operate tasks");
    expect(text(form)).not.toContain("insecure.example");
    const disabledSubmit = /<button[^>]*type="submit"[^>]*aria-disabled="true"/;
    expect(form).toMatch(disabledSubmit);
    expect(drawn({ terminal: true, confirmed: true, view: access({ terminals: true }) })).not.toMatch(disabledSubmit);
    expect(drawn({ terminal: true, confirmed: true, view: access({ terminals: false }) })).toMatch(disabledSubmit);
    expect(text(drawn())).not.toContain("run shell commands as your user");
  });

  test("a terminal link never offers the local network", () => {
    const network = { enabled: true, problem: "", addresses: [lan({ allowed: true, listening: true })] };
    expect(text(drawn({ view: access({ network }) }))).toContain(
      "http://192.168.1.20:41234 (local network, not encrypted)",
    );
    expect(text(drawn({ view: access({ network, terminals: true }), terminal: true }))).not.toContain("192.168.1.20");
  });

  test("asks for a name, the permissions and the address, in T3 Code's words", () => {
    const markup = drawn();
    const shown = text(markup);
    expect(shown).toContain("Client label (optional)");
    expect(markup).toContain('placeholder="e.g. Living room iPad"');
    expect(shown).toContain("Permissions");
    expect(shown).toContain("Limit what the paired client can do.");
    expect(shown).toContain("Read only");
    expect(shown).toContain("Standard");
    for (const title of ["View environment", "Operate tasks", "View diagnostics and usage", "Read files"]) {
      expect(shown).toContain(title);
    }
    expect(shown).toContain("Reach this machine via");
    expect(shown).toContain("This computer only (http://127.0.0.1:41234)");
    expect(shown).toContain(ADDRESS);
    expect(shown).toContain("Create link");
    expect(shown).not.toContain("Select at least one permission.");
  });

  test("says that permissions are fixed at pairing and how to change them", () => {
    expect(text(drawn())).toContain("To change them later, revoke the device and pair it again.");
  });

  test("the address the link opens is the one chosen", () => {
    const chosen = (markup: string) =>
      [...markup.matchAll(/role="radio" aria-checked="true"[^>]*>([^<]*)</g)].map((found) => decode(found[1] ?? ""));
    expect(chosen(drawn())).toEqual(["This computer only (http://127.0.0.1:41234)"]);
    expect(chosen(drawn({ address: ADDRESS }))).toEqual([ADDRESS]);
  });

  test("without a permission there is nothing to create", () => {
    const markup = drawn({ scopes: [] });
    expect(text(markup)).toContain("Select at least one permission.");
    expect(disabledCount(markup)).toBeGreaterThan(disabledCount(drawn()));
  });

  test("with no declared address it says where the link can open", () => {
    const shown = text(
      html(
        <PairingForm
          view={access()}
          label=""
          scopes={["orchestration:read"]}
          address=""
          busy={false}
          error=""
          onLabel={noop}
          onScope={noop}
          onPreset={noop}
          onAddress={noop}
          onSubmit={noop}
          onCancel={noop}
        />,
      ),
    );
    expect(shown).toContain("the link opens only on this computer or through an SSH forward to it");
  });

  test("what the app refuses is shown in its words, and a link being created cannot be asked for twice", () => {
    expect(text(drawn({ error: "Turn client access on first. Nothing was created." }))).toContain(
      "Turn client access on first. Nothing was created.",
    );
    const busy = drawn({ busy: true });
    expect(text(busy)).toContain("Creating…");
    expect(disabledCount(busy)).toBeGreaterThan(disabledCount(drawn()));
  });
});

describe("a pairing's code, link and QR code", () => {
  const view = access({ pairings: [waiting()] });
  const drawn = (made = ticket(), shown = view, copied: "link" | "code" | null = null) =>
    html(<Ticket ticket={made} view={shown} copied={copied} onCopy={noop} onDone={noop} />);

  test("while it waits, the three ways to hand it over are there, with what it is good for", () => {
    const markup = drawn();
    const shown = text(markup);
    expect(markup).toContain('aria-label="Pairing link. Scan to open on another device"');
    expect(markup).toContain('viewBox="0 0 37 37"');
    expect(markup).toContain('d="M4 4h7v1h-7zM4 5h1v1h-1z"');
    expect(shown).toContain(`${ADDRESS}/pair#token=TEST0000CODE`);
    expect(shown).toContain("TEST-0000-CODE");
    expect(shown).toContain("Copy link");
    expect(shown).toContain("Copy code only");
    expect(shown).toContain("It pairs one device, once, and expires in 4 minutes.");
    expect(shown).toContain("share it only with your own device");
  });

  test("the QR code is black on white whatever the theme, so a camera reads it", () => {
    const markup = drawn();
    expect(markup).toContain('fill="#ffffff"');
    expect(markup).toContain('fill="#000000"');
  });

  test("a copied one says so on its own button", () => {
    expect(text(drawn(ticket(), view, "link"))).toContain("Copied");
    expect(text(drawn(ticket(), view, "link"))).toContain("Copy code only");
    expect(text(drawn(ticket(), view, "code"))).toContain("Copy link");
  });

  test("a link too long to draw is still a link and a code", () => {
    const shown = text(drawn(ticket({ qr: null })));
    expect(shown).toContain("too long for a QR code");
    expect(shown).toContain("TEST-0000-CODE");
  });

  test("once a device used it, the code is gone from the page", () => {
    const used = access({ pairings: [] });
    expect(ticketState(ticket(), used)).toBe("used");
    const shown = text(drawn(ticket(), used));
    expect(shown).toContain("A device used this link and is paired. The code no longer works.");
    expect(shown).not.toContain("TEST-0000-CODE");
    expect(shown).not.toContain("token=");
  });

  test("once its time is up, the code is gone from the page too", () => {
    const late = access({ pairings: [], now: NOW + 5 * MINUTE });
    expect(ticketState(ticket(), late)).toBe("expired");
    expect(ticketState(ticket(), access({ pairings: [waiting()], now: NOW + DAY }))).toBe("expired");
    const shown = text(drawn(ticket(), late));
    expect(shown).toContain("This link has expired and its code no longer works. Create a new one.");
    expect(shown).not.toContain("TEST-0000-CODE");
  });
});

describe("a change that is asked about first", () => {
  const drawn = (over: Partial<Parameters<typeof Confirm>[0]> = {}) =>
    html(
      <Confirm
        note="The server stops and its port closes."
        action="Turn off"
        danger
        busy={false}
        error=""
        onConfirm={noop}
        onCancel={noop}
        {...over}
      />,
    );

  test("says what it does and offers to go on or not", () => {
    const shown = text(drawn());
    expect(shown).toContain("The server stops and its port closes.");
    expect(shown).toContain("Cancel");
    expect(shown).toContain("Turn off");
  });

  test("while it is made neither button answers, and what failed is said", () => {
    expect(disabledCount(drawn({ busy: true }))).toBe(2);
    expect(
      text(drawn({ error: "Port 50000 on this computer is in use by another program. It still runs on port 41234." })),
    ).toContain("It still runs on port 41234.");
  });
});
