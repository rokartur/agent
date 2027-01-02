// What a device's row opens when it is revoked: the question with every computer it is about, then what each answered,
// after T3 Code's `AccessRevokeDialog.tsx`.
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { useQueries, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { CLIENT_ACCESS_QUERY, clientAccessRevoke, type ClientAccessView } from "./client-access-ipc";
import { since } from "./client-access-model";
import {
  computerNames,
  revokeDevice,
  unreachedReason,
  type AccessComputer,
  type AccessDevice,
  type DeviceRow,
  type Revocation,
  type Revoked,
  type Unreached,
} from "./device-access";
import { DialogFooter } from "./dialog-footer";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import {
  LINKED_DEVICES_QUERY,
  linkedHostsDevices,
  linkedHostsRevokeDevice,
  useLinkedHosts,
  type LinkView,
} from "./linked-hosts-ipc";
import { linkStatus } from "./linked-hosts-model";

const GONE = ["unreachable", "unchecked"];
const ENDED = ["expired", "revoked"];

/** This computer and every one linked to it, each with its devices or why they are not known. */
export function useAccessComputers(view: ClientAccessView | undefined, here: string): AccessComputer[] {
  const t = useTranslation();
  const linked = useLinkedHosts().data;
  const links: LinkView[] = linked?.enabled ? linked.links : [];
  const answers = useQueries({
    queries: links.map((link) => ({
      queryKey: [...LINKED_DEVICES_QUERY, link.id],
      queryFn: () => linkedHostsDevices(link.id),
      enabled: !ENDED.includes(link.status),
      retry: false,
      staleTime: 15_000,
      refetchInterval: 60_000,
    })),
  });
  if (!view) return [];
  const own: AccessComputer = {
    link: null,
    name: here,
    state: "ready",
    problem: view.locked ? t("Locked by your organization") : "",
    now: view.now,
    devices: view.clients,
    revokes: !view.locked,
  };
  return [
    own,
    ...links.map((link, index): AccessComputer => {
      const { data, error } = answers[index]!;
      const ended = ENDED.includes(link.status);
      // A computer that stopped answering is not shown by what it said before.
      const state = ended
        ? "unread"
        : error
          ? GONE.includes(link.status)
            ? "offline"
            : "unread"
          : data
            ? "ready"
            : "pending";
      return {
        link: link.id,
        name: link.label || link.own_label,
        state,
        problem: state !== "unread" ? "" : ended ? linkStatus(link, t).text : String(error),
        now: data?.now ?? 0,
        devices: data?.devices ?? [],
        revokes: link.access === "full-access",
      };
    }),
  ];
}

/** Where the device has access, a line for each time it was paired, with Revoke on that one alone. */
export function AccessPlaces({
  row,
  onOpen,
  onRevoke,
  onRevokeAll,
}: {
  row: DeviceRow;
  /** Opens a device of this computer, where it can be renamed. */
  onOpen: (device: AccessDevice) => void;
  onRevoke: (computer: AccessComputer, device: AccessDevice) => void;
  onRevokeAll: () => void;
}) {
  const t = useTranslation();
  const lines = row.places.flatMap(({ computer, devices }) => devices.map((device) => ({ computer, device })));
  return (
    <div className="grid gap-4">
      <ul
        aria-label={t("Computers this device can open")}
        className="divide-y divide-border/50 rounded-control border border-border/50"
      >
        {lines.map(({ computer, device }) => (
          <li key={`${computer.link}:${device.id}`} className="flex min-h-10 items-center gap-2 px-3 py-1.5 text-sm">
            <Icon name="monitor" className="size-4 shrink-0 text-muted" />
            <span className="min-w-0 flex-1">
              <span className="block truncate font-medium">{computer.name}</span>
              <span className="block truncate text-xs text-muted">
                {device.connected > 0 ? t("Now") : since(device.last_seen, computer.now, t)}
                {" · "}
                {t("Paired {when}", { when: since(device.created, computer.now, t) })}
              </span>
            </span>
            {computer.link === null && (
              <Button size="sm" variant="ghost" onClick={() => onOpen(device)}>
                {t("Details")}
              </Button>
            )}
            <Button
              size="sm"
              variant="ghost"
              disabled={!computer.revokes}
              title={computer.revokes ? undefined : unreachedReason(computer, t)}
              aria-label={t("Revoke on {environment}", { environment: computer.name })}
              onClick={() => onRevoke(computer, device)}
            >
              {t("Revoke")}
            </Button>
          </li>
        ))}
      </ul>
      <p className="text-xs text-muted">
        {t(
          "Devices are matched by name. Give a device the same name on every computer to see and revoke it in one place.",
        )}
      </p>
      <DialogFooter>
        <Button variant="danger" disabled={!row.places.some(({ computer }) => computer.revokes)} onClick={onRevokeAll}>
          {t("Revoke everywhere")}
        </Button>
      </DialogFooter>
    </div>
  );
}

function UnreachedList({ unreached }: { unreached: readonly Unreached[] }) {
  const t = useTranslation();
  return (
    <div className="text-sm">
      <p className="font-medium text-warning">{t("Not revoked on:")}</p>
      <ul className="mt-1 grid gap-1">
        {unreached.map(({ computer, reason }) => (
          <li key={computer.link ?? ""} className="wrap-anywhere">
            {computer.name}: <span className="text-secondary">{reason}</span>
          </li>
        ))}
      </ul>
    </div>
  );
}

/** Asks before a device is revoked, then stays open with what was not reached. */
export function RevokeDeviceDialog({ revocation, onClose }: { revocation: Revocation; onClose: () => void }) {
  const t = useTranslation();
  const client = useQueryClient();
  const [busy, setBusy] = useState(false);
  const [revoked, setRevoked] = useState<Revoked | null>(null);
  const { name, targets, unreached } = revocation;
  const computers = targets.map(({ computer }) => computer);
  const many = targets.some(({ devices }) => devices.length > 1);
  const confirm = async () => {
    setBusy(true);
    const result = await revokeDevice(revocation, (link, device) =>
      link === null ? clientAccessRevoke(device) : linkedHostsRevokeDevice(link, device),
    );
    await Promise.all(
      [CLIENT_ACCESS_QUERY, LINKED_DEVICES_QUERY].map((queryKey) => client.invalidateQueries({ queryKey })),
    );
    setBusy(false);
    if (result.unreached.length) setRevoked(result);
    else onClose();
  };
  return (
    <Dialog open onOpenChange={(shown) => !shown && !busy && onClose()}>
      <DialogPopup className="w-[30rem] max-w-[94vw]">
        <DialogHeader
          title={
            revoked
              ? t("{name} may still have access", { name })
              : targets.length === 1
                ? t("Revoke {name} on {environment}?", { name, environment: computers[0]!.name })
                : t("Revoke {name} on {count} environments?", { name, count: targets.length })
          }
        />
        <DialogBody>
          <div className="grid gap-4" aria-live="polite">
            {revoked ? (
              <>
                {revoked.done.length > 0 && (
                  <p className="text-sm">
                    {t("Revoked on: {environments}", { environments: computerNames(revoked.done) })}
                  </p>
                )}
                <UnreachedList unreached={revoked.unreached} />
              </>
            ) : (
              <>
                <p className="text-sm">
                  {t("This signs this client out of {environments}.", { environments: computerNames(computers) })}
                </p>
                {many && (
                  <p className="text-sm">
                    {t("Every device with this name is signed out. They may be different devices.")}
                  </p>
                )}
                {unreached.length > 0 && <UnreachedList unreached={unreached} />}
              </>
            )}
            <DialogFooter>
              {revoked ? (
                <Button variant="primary" onClick={onClose}>
                  {t("Close")}
                </Button>
              ) : (
                <>
                  <Button variant="secondary" disabled={busy} onClick={onClose}>
                    {t("Cancel")}
                  </Button>
                  <Button variant="danger" disabled={busy || !targets.length} onClick={() => void confirm()}>
                    {busy
                      ? t("Working…")
                      : targets.length > 1
                        ? t("Revoke on {count}", { count: targets.length })
                        : t("Revoke")}
                  </Button>
                </>
              )}
            </DialogFooter>
          </div>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}
