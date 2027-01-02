// One row a device across computers, and a revoke that says where it did not reach (issue 805).
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import type { ClientAccessView } from "./client-access-ipc";
import { ClientsTable } from "./client-access-views";
import {
  deviceRows,
  hiddenNotes,
  revocationOf,
  revokeDevice,
  type AccessComputer,
  type AccessDevice,
} from "./device-access";
import { translate as t } from "./internationalization";

const NOW = 1_800_000_000_000;
const phone = (id: string, over: Partial<AccessDevice> = {}): AccessDevice => ({
  id,
  label: "Phone",
  device: "Safari on iPhone",
  kind: "device",
  created: NOW - 86_400_000,
  last_seen: NOW - 120_000,
  connected: 0,
  ...over,
});
const computer = (link: string | null, name: string, over: Partial<AccessComputer> = {}): AccessComputer => ({
  link,
  name,
  state: "ready",
  problem: "",
  now: NOW,
  devices: [],
  revokes: true,
  ...over,
});
const laptop = computer(null, "Laptop", { devices: [phone("a"), phone("t", { label: "Tablet" })] });
const studio = computer("s", "Studio", { devices: [phone("b", { connected: 1 })] });
const office = computer("o", "Office", { state: "offline", revokes: true });

describe("one table of devices", () => {
  it("shows a device paired with two computers in one row", () => {
    const rows = deviceRows([laptop, studio], t);
    expect(rows.map((row) => [row.name, row.places.map((place) => place.computer.name)])).toEqual([
      ["Phone", ["Laptop", "Studio"]],
      ["Tablet", ["Laptop"]],
    ]);
    const view = { clients: [], pairings: [], now: NOW, scopes: [] } as unknown as ClientAccessView;
    const html = renderToStaticMarkup(
      <ClientsTable
        view={view}
        computers={[laptop, studio, office]}
        rows={rows}
        onDevice={vi.fn()}
        onPairing={vi.fn()}
      />,
    );
    expect(html.match(/>Phone</g)).toHaveLength(1);
    expect(html).toContain("Studio");
    expect(html).toContain("2m ago");
    expect(html).not.toContain("Office");
  });

  it("keeps two devices of one name apart while there is no other computer", () => {
    const twins = computer(null, "Laptop", { devices: [phone("a"), phone("b")] });
    expect(deviceRows([twins], t)).toHaveLength(2);
    expect(deviceRows([twins, studio], t)[0]!.places.map((place) => place.devices.length)).toEqual([2, 1]);
  });

  it("names a computer that is offline or does not tell", () => {
    const closed = computer("c", "Server", { state: "unread", problem: "No right." });
    expect(hiddenNotes([laptop, office, closed], t)).toEqual([
      "Not shown while offline: Office",
      "Can't see clients on Server. No right.",
    ]);
  });
});

describe("revoking a device", () => {
  it("reaches every computer with it and lists the one without a connection", async () => {
    const computers = [laptop, studio, office];
    const revocation = revocationOf(deviceRows(computers, t)[0]!, computers, t);
    expect(revocation.targets.map((target) => target.computer.name)).toEqual(["Laptop", "Studio"]);
    const revoke = vi.fn(async () => {});
    const result = await revokeDevice(revocation, revoke);
    expect(revoke.mock.calls).toEqual([
      [null, "a"],
      ["s", "b"],
    ]);
    expect(result.done.map(({ name }) => name)).toEqual(["Laptop", "Studio"]);
    expect(result.unreached).toEqual([{ computer: office, reason: "Not connected." }]);
  });

  it("does not count a computer that refused, or one this computer may not change", async () => {
    const readOnly = computer("r", "Server", { devices: [phone("d")], revokes: false });
    const computers = [laptop, studio, readOnly];
    const revocation = revocationOf(deviceRows(computers, t)[0]!, computers, t);
    const result = await revokeDevice(revocation, async (link) => {
      // oxlint-disable-next-line no-throw-literal -- what a failed `invoke` rejects with
      if (link === "s") throw "Studio did not answer.";
    });
    expect(result.done.map(({ name }) => name)).toEqual(["Laptop"]);
    expect(result.unreached.map(({ computer: { name }, reason }) => [name, reason])).toEqual([
      ["Studio", "Studio did not answer."],
      ["Server", "This link does not let this computer revoke devices there."],
    ]);
  });
});
