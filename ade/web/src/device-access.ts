// One row a device across this computer and the ones linked to it, and what revoking it reaches, after T3 Code's
// `packages/client-runtime/src/accessMatrix.ts`. Agent keeps no key for a device, so two computers' devices are one row
// when they have the same name and called themselves the same: every place a revoke touches is named before it is made.
import type { ClientView } from "./client-access-ipc";
import { clientName } from "./client-access-model";
import type { Translate } from "./internationalization";

export type AccessDevice = Pick<ClientView, "id" | "label" | "device" | "kind" | "created" | "last_seen" | "connected">;

export type AccessComputer = {
  /** The link to it; null for this computer. */
  link: string | null;
  name: string;
  state: "ready" | "pending" | "offline" | "unread";
  /** Why its devices are not known. */
  problem: string;
  /** Its own clock, by which its devices' times are read. */
  now: number;
  devices: readonly AccessDevice[];
  /** Whether this computer may revoke devices there. */
  revokes: boolean;
};

export type AccessPlace = { computer: AccessComputer; devices: AccessDevice[] };
export type DeviceRow = { key: string; name: string; device: string; kind: string; places: AccessPlace[] };

const rowKey = ({ kind, label, device }: AccessDevice) => JSON.stringify([kind, label || device, device]);

export function deviceRows(computers: readonly AccessComputer[], t: Translate): DeviceRow[] {
  const rows = new Map<string, DeviceRow>();
  const alone = computers.length === 1;
  for (const computer of computers) {
    if (computer.state !== "ready") continue;
    for (const device of computer.devices) {
      // With no other computer to match, two devices of one name stay two rows.
      const key = alone ? device.id : rowKey(device);
      const row = rows.get(key) ?? {
        key,
        name: clientName(device, t),
        device: device.device,
        kind: device.kind,
        places: [],
      };
      rows.set(key, row);
      const place = row.places.find((known) => known.computer === computer);
      if (place) place.devices.push(device);
      else row.places.push({ computer, devices: [device] });
    }
  }
  return [...rows.values()];
}

/** A computer a revoke does not reach, and why. */
export type Unreached = { computer: AccessComputer; reason: string };
export type Revocation = { name: string; targets: AccessPlace[]; unreached: Unreached[] };

export function unreachedReason(computer: AccessComputer, t: Translate): string {
  if (computer.state === "offline") return t("Not connected.");
  if (computer.state === "pending") return t("It has not answered yet.");
  return computer.problem || t("This link does not let this computer revoke devices there.");
}

/** Revoking `row` everywhere. Every computer where the device has, or may have, access is in one list or the other. */
export function revocationOf(row: DeviceRow, computers: readonly AccessComputer[], t: Translate): Revocation {
  const has = (computer: AccessComputer) => row.places.some((place) => place.computer === computer);
  const left = computers.filter((computer) => computer.state !== "ready" || (!computer.revokes && has(computer)));
  return {
    name: row.name,
    targets: row.places.filter(({ computer }) => computer.revokes),
    unreached: left.map((computer) => ({ computer, reason: unreachedReason(computer, t) })),
  };
}

export type Revoked = { done: AccessComputer[]; unreached: Unreached[] };

/** Revokes the device on each target at once. A computer that refuses or does not answer stays listed with why. */
export async function revokeDevice(
  { targets, unreached }: Revocation,
  revoke: (link: string | null, device: string) => Promise<unknown>,
): Promise<Revoked> {
  const done: AccessComputer[] = [];
  const failed: Unreached[] = [];
  await Promise.all(
    targets.map(async ({ computer, devices }) => {
      try {
        for (const device of devices) await revoke(computer.link, device.id);
        done.push(computer);
      } catch (error) {
        failed.push({ computer, reason: error instanceof Error ? error.message : String(error) });
      }
    }),
  );
  return { done, unreached: [...failed, ...unreached] };
}

export const computerNames = (computers: readonly AccessComputer[]) => computers.map(({ name }) => name).join(", ");

/** What the table leaves out, in words: the computers that are offline, and those that do not tell. */
export function hiddenNotes(computers: readonly AccessComputer[], t: Translate): string[] {
  const offline = computers.filter(({ state }) => state === "offline");
  return [
    ...(offline.length ? [t("Not shown while offline: {environments}", { environments: computerNames(offline) })] : []),
    ...computers
      .filter(({ state }) => state === "unread")
      .map(({ name, problem }) =>
        problem
          ? `${t("Can't see clients on {environments}.", { environments: name })} ${problem}`
          : t("Can't see clients on {environments}.", { environments: name }),
      ),
  ];
}
