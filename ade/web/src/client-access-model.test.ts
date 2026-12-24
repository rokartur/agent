import { describe, expect, test } from "vitest";
import { DAY, MINUTE, NOW, SCOPES, access, device, lan } from "./client-access-fixtures";
import {
  clientName,
  clientStatus,
  connectedDevices,
  disconnectNote,
  linkAddresses,
  networkNote,
  networkOffNote,
  parsePort,
  portNote,
  presetScopes,
  qrViewBox,
  removeAddressNote,
  scopeTitles,
  since,
  span,
  sshForward,
  suggestedNetworks,
  switchNote,
  toggleScope,
  until,
} from "./client-access-model";

describe("the port field", () => {
  test("a port is a whole number the system lets a program listen on", () => {
    expect(parsePort("41234")).toEqual({ port: 41234 });
    expect(parsePort(" 8080 ")).toEqual({ port: 8080 });
    expect(parsePort("1024")).toEqual({ port: 1024 });
    expect(parsePort("65535")).toEqual({ port: 65535 });
  });

  test("anything else says what a port is and changes nothing", () => {
    for (const text of ["", "abc", "12.5", "1e3", "-1", "0x50", "123456", "４１２３４"]) {
      expect(parsePort(text), text).toHaveProperty("error");
    }
    expect(parsePort("80")).toEqual({ error: "Choose a port from 1024 to 65535." });
    expect(parsePort("65536")).toEqual({ error: "Choose a port from 1024 to 65535." });
  });
});

describe("the scopes of a pairing", () => {
  test("Standard is what Agent suggests and Read only is everything that changes nothing", () => {
    expect(presetScopes(SCOPES, "standard")).toEqual([
      "orchestration:read",
      "orchestration:operate",
      "source-control:write",
      "diagnostics:read",
    ]);
    expect(presetScopes(SCOPES, "read")).toEqual(["orchestration:read", "diagnostics:read", "filesystem:read"]);
  });

  test("a scope is checked and unchecked in the dialog's order, and the one every client has stays", () => {
    const standard = presetScopes(SCOPES, "standard");
    expect(toggleScope(standard, "filesystem:read", true, SCOPES)).toEqual([...standard, "filesystem:read"]);
    expect(toggleScope(standard, "orchestration:operate", false, SCOPES)).toEqual([
      "orchestration:read",
      "source-control:write",
      "diagnostics:read",
    ]);
    expect(toggleScope(["filesystem:read"], "orchestration:operate", true, SCOPES)).toEqual([
      "orchestration:read",
      "orchestration:operate",
      "filesystem:read",
    ]);
    expect(toggleScope(standard, "orchestration:read", false, SCOPES)).toEqual(standard);
    expect(toggleScope([], "orchestration:read", false, SCOPES)).toEqual(["orchestration:read"]);
  });

  test("a device's scopes read as the dialog names them, and an unknown one as it is stored", () => {
    expect(scopeTitles(["orchestration:read", "terminal:operate"], SCOPES)).toEqual([
      "View environment",
      "terminal:operate",
    ]);
  });
});

describe("times in words", () => {
  test("a span is said in its largest whole unit", () => {
    expect(span(30 * 1000)).toBe("less than a minute");
    expect(span(MINUTE)).toBe("1 minute");
    expect(span(4 * MINUTE + 59 * 1000)).toBe("4 minutes");
    expect(span(60 * MINUTE)).toBe("1 hour");
    expect(span(47 * 60 * MINUTE)).toBe("1 day");
    expect(span(30 * DAY)).toBe("30 days");
  });

  test("the past and what is to come", () => {
    expect(since(NOW - 20 * 1000, NOW)).toBe("just now");
    expect(since(NOW - 5 * MINUTE, NOW)).toBe("5 minutes ago");
    expect(until(NOW + 4 * MINUTE, NOW)).toBe("in 4 minutes");
    expect(until(NOW + 20 * 1000, NOW)).toBe("in less than a minute");
    expect(until(NOW, NOW)).toBe("now");
    expect(until(NOW - MINUTE, NOW)).toBe("now");
  });
});

describe("a paired device", () => {
  test("says whether it is connected or when it last was", () => {
    expect(clientStatus(device(), NOW)).toBe("Last used 5 minutes ago");
    expect(clientStatus(device({ connected: 1 }), NOW)).toBe("Connected now");
    expect(clientStatus(device({ connected: 3 }), NOW)).toBe("Connected now, 3 connections");
  });

  test("is called by the owner's name for it, else its own, else what it is", () => {
    expect(clientName(device())).toBe("Phone");
    expect(clientName(device({ label: "" }))).toBe("iPhone · Safari");
    expect(clientName(device({ label: "", device: "" }))).toBe("Unnamed device");
    expect(clientName(device({ label: "", device: "", kind: "agent" }))).toBe("Unnamed agent");
  });
});

describe("what a change that ends live connections says first", () => {
  const busy = access({
    clients: [device({ id: "a", connected: 2 }), device({ id: "b", connected: 1 }), device({ id: "c" })],
  });

  test("the devices connected now are counted, not their connections", () => {
    expect(connectedDevices(busy)).toBe(2);
    expect(disconnectNote(busy)).toBe("2 connected devices disconnect now.");
    expect(disconnectNote(access({ clients: [device({ connected: 4 })] }))).toBe("1 connected device disconnects now.");
    expect(disconnectNote(access())).toBe("No device is connected now.");
  });

  test("turning it on says where the server listens and that nothing reaches it by itself", () => {
    const note = switchNote(access({ enabled: false, running: false }), true);
    expect(note).toContain("this computer only (127.0.0.1) on port 41234");
    expect(note).toContain("Nothing on your network reaches it until you route an address to it");
    expect(note).toContain("only after you pair them");
    expect(switchNote(access({ enabled: false, running: false, port: 0, local: "" }), true)).toContain(
      "(127.0.0.1). Nothing",
    );
  });

  test("turning it off says the server stops, who disconnects, and that devices stay paired", () => {
    const note = switchNote(busy, false);
    expect(note).toContain("The server stops and its port closes.");
    expect(note).toContain("2 connected devices disconnect now.");
    expect(note).toContain("stay paired");
  });

  test("network access says who reaches the port, that the network can read it, and that the server restarts", () => {
    const [who, read, known, restart] = networkNote(busy, [
      lan(),
      lan({ address: "10.0.0.7", interface: "en5" }),
    ]).split("\n\n");
    expect(who).toContain("Agent opens port 41234 on 192.168.1.20 (en0) and 10.0.0.7 (en5).");
    expect(who).toContain("Every device on the same network can then reach the port");
    expect(who).toContain("Only a device you pair gets further.");
    expect(read).toContain("plain HTTP. Others on the network can read what passes");
    expect(read).toContain("the key that keeps the device paired");
    expect(known).toContain("by its address range and its router. On any other the port stays closed");
    expect(restart).toBe("The server restarts. 2 connected devices disconnect now.");
    expect(networkNote(busy, [lan({ software: true })])).toContain("the other devices of a VPN");
    expect(networkNote(busy, [lan(), lan({ address: "10.0.0.7", interface: "en5", router: false })])).toContain(
      "Agent sees no router on 10.0.0.7 (en5), so it knows that network by its address range alone.",
    );
    expect(networkNote(busy, [])).toContain("Choose the networks on which Agent opens port 41234.");
  });

  test("turning network access off says the port closes, who disconnects and what the paired devices lose", () => {
    const note = networkOffNote(busy);
    expect(note).toContain("The port closes on the network and what devices have open there ends at once.");
    expect(note).toContain("The server restarts on this computer only. 2 connected devices disconnect now.");
    expect(note).toContain("cannot connect while this is off");
    const on = { ...busy, network: { enabled: true, problem: "", addresses: [lan()] } };
    expect(switchNote(on, false)).toContain("Network access is turned off with it.");
    expect(portNote(on, 50000)).toContain("Devices on your network open the new port too.");
  });

  test("the question suggests a network only when there is no choice to make", () => {
    const wifi = lan({ interface: "en1", address: "192.168.1.21" });
    const office = lan({ address: "10.0.0.7", network: "10.0.0.0/24", interface: "en5", router: false });
    const vpn = lan({ address: "10.8.3.4", network: "10.8.0.0/16", interface: "Corporate VPN", software: true });
    expect(suggestedNetworks([lan(), vpn])).toEqual([lan().network]);
    expect(suggestedNetworks([lan(), wifi]), "two addresses on one network").toEqual([lan().network]);
    expect(suggestedNetworks([vpn])).toEqual([vpn.network]);
    expect(suggestedNetworks([lan(), office]), "the owner chooses").toEqual([]);
    expect(suggestedNetworks([vpn, lan({ ...vpn, network: "192.168.64.0/24" })])).toEqual([]);
    expect(suggestedNetworks([])).toEqual([]);
  });

  test("a new port restarts a running server and moves what the owner pointed at it", () => {
    const note = portNote(busy, 50000);
    expect(note).toContain("The server restarts on port 50000.");
    expect(note).toContain("2 connected devices disconnect now.");
    expect(note).toContain("points at port 41234 has to point at 50000");
    expect(portNote(access({ running: false }), 50000)).toBe(
      "Client access will listen on port 50000 when you turn it on.",
    );
  });

  test("removing an address says what stops and what stays", () => {
    const origin = "https://studio.example.ts.net";
    const pairing = { id: "p", label: "", scopes: [], address: origin, created: NOW, expires: NOW + MINUTE };
    const note = removeAddressNote(
      { ...busy, pairings: [pairing, { ...pairing, id: "q", address: "http://127.0.0.1:41234" }] },
      origin,
    );
    expect(note).toContain(`Requests to ${origin} are refused from now on.`);
    expect(note).toContain("Its 1 waiting pairing link is cancelled.");
    expect(note).toContain("2 connected devices disconnect now.");
    expect(note).toContain("stay paired and work through any other address");
    expect(removeAddressNote(access(), origin)).not.toContain("pairing link");
  });
});

describe("what the page offers to copy", () => {
  test("an SSH forward to the port, with nothing of this computer filled in for the owner", () => {
    expect(sshForward(41234)).toBe("ssh -N -L 41234:127.0.0.1:41234 <user>@<this-computer>");
  });

  test("a pairing link opens this computer's own address or a declared one", () => {
    const view = access({ addresses: [{ origin: "https://studio.example.ts.net", https: true }] });
    expect(linkAddresses(view)).toEqual([
      { value: "", label: "This computer only (http://127.0.0.1:41234)" },
      { value: "https://studio.example.ts.net", label: "https://studio.example.ts.net" },
    ]);
    const addresses = [lan({ allowed: true, listening: true }), lan({ origin: "http://10.0.0.7:41234" })];
    expect(linkAddresses(access({ network: { enabled: true, problem: "", addresses } }))[1]).toEqual({
      value: "http://192.168.1.20:41234",
      label: "http://192.168.1.20:41234 (local network, not encrypted)",
    });
    expect(linkAddresses(access({ network: { enabled: true, problem: "", addresses } }))).toHaveLength(2);
  });

  test("a QR code is drawn in its own square", () => {
    expect(qrViewBox({ size: 37, path: "M4 4h7v1h-7z" })).toBe("0 0 37 37");
  });
});
