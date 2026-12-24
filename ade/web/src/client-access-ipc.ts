// Client access, `ade/tauri/src/client_access.rs`: the owner's other devices reach this computer's sessions. It is
// off until `clientAccessEnable(true)`, and then listens on this computer alone until `clientAccessSetNetworks` lets
// local networks in. A pairing's code leaves the app only in the `PairingTicket` these calls return to the owner's own window: nothing here logs or stores one.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect } from "react";
import type { ClientAccessView, PairingTicket_Serialize, Scope } from "./client-access-bindings";

export type {
  AddressView,
  ClientAccessView,
  ClientView,
  NetworkAddressView,
  PairingView,
  QrCode,
  Scope,
  ScopeOption,
} from "./client-access-bindings";
// Rust only sends a ticket, so the page reads it as Rust writes it: every field present.
export type PairingTicket = PairingTicket_Serialize;

/** The app's event when the view changed: a device paired, connected, left or was revoked. */
export const CLIENT_ACCESS_EVENT = "client-access";
export const CLIENT_ACCESS_QUERY = ["client-access"] as const;

export const clientAccessView = () => invoke<ClientAccessView>("client_access_view");
/** Starts or stops the listener. Off ends every live connection; paired devices stay paired. */
export const clientAccessEnable = (enabled: boolean) => invoke<ClientAccessView>("client_access_enable", { enabled });
/** Moves the listener to `port`. A running one restarts there, which ends every live connection. */
export const clientAccessSetPort = (port: number) => invoke<ClientAccessView>("client_access_set_port", { port });
/** Lets the devices of these local networks reach the listener too, named as `NetworkAddressView.network`, or none. */
export const clientAccessSetNetworks = (networks: string[]) =>
  invoke<ClientAccessView>("client_access_set_networks", { networks });
/** Declares an address devices use to reach this computer. Requests under any other name are refused. */
export const clientAccessAddAddress = (url: string) => invoke<ClientAccessView>("client_access_add_address", { url });
export const clientAccessRemoveAddress = (url: string) =>
  invoke<ClientAccessView>("client_access_remove_address", { url });
/** A one-time pairing for one device with `scopes`. Its link opens `address`, or this computer's own when null. */
export const clientAccessPair = (label: string, scopes: Scope[], address: string | null) =>
  invoke<PairingTicket>("client_access_pair", { label, scopes, address });
export const clientAccessSetTerminals = (enabled: boolean, confirmed: boolean) =>
  invoke<ClientAccessView>("client_access_set_terminals", { enabled, confirmed });
export const clientAccessPairTerminal = (label: string, address: string | null, confirmed: boolean) =>
  invoke<PairingTicket>("client_access_pair_terminal", { label, address, confirmed });
/** The code, link and QR code of a pairing that still waits. */
export const clientAccessTicket = (id: string) => invoke<PairingTicket>("client_access_ticket", { id });
export const clientAccessCancelPairing = (id: string) =>
  invoke<ClientAccessView>("client_access_cancel_pairing", { id });
/** Revokes a device: its token stops working with this call and what it has open ends. */
export const clientAccessRevoke = (id: string) => invoke<ClientAccessView>("client_access_revoke", { id });
export const clientAccessRevokeAll = () => invoke<ClientAccessView>("client_access_revoke_all");
export const clientAccessRename = (id: string, label: string) =>
  invoke<ClientAccessView>("client_access_rename", { id, label });

/** The client access view, read again whenever the app says it changed, and every few seconds while a pairing link
 * waits, so its time left and its end show without a change to wait for. */
export function useClientAccess() {
  const client = useQueryClient();
  useEffect(() => {
    let gone = false;
    let unlisten: (() => void) | undefined;
    void listen(CLIENT_ACCESS_EVENT, () => void client.invalidateQueries({ queryKey: CLIENT_ACCESS_QUERY })).then(
      (stop) => {
        if (gone) stop();
        else unlisten = stop;
      },
    );
    return () => {
      gone = true;
      unlisten?.();
    };
  }, [client]);
  return useQuery({
    queryKey: CLIENT_ACCESS_QUERY,
    queryFn: clientAccessView,
    refetchInterval: (query) => (query.state.data?.pairings.length ? 5000 : false),
  });
}
