// Linked environments, `ade/host/src/linked_hosts.rs`: this computer working on other computers running Agent, and
// they on it (HOST-05, HOST-09, HOST-10, HOST-11, HOST-15, HOST-16). Off until `linkedHostsEnable(true)`. A pairing
// code typed here goes to the app in one call and is kept nowhere in the page; an invitation's code comes back once,
// in the `InvitationTicket` the owner's own window shows. What another computer sends (names, session records) is
// shown as text, never as markup.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useQuery, useQueryClient, type QueryClient } from "@tanstack/react-query";
import { useEffect } from "react";
import type {
  Access,
  Answer_Deserialize,
  BatchReport,
  Change,
  Devices,
  Forgotten,
  HostSettings,
  InvitationTicket,
  LinkResult,
  LinkView_Serialize,
  LinkedHostsView_Serialize,
  Placement,
  Pr,
  RequestView,
  SessionEvent,
} from "./linked-hosts-bindings";
import { linkedHostsInterval } from "./linked-hosts-model";
import { LINK_REQUEST_EVENT } from "./linked-hosts-request-gate";

export type {
  Access,
  AccessOption,
  BatchReport,
  Considered,
  Forgotten,
  InboundView,
  InvitationTicket,
  InvitationView,
  LinkResult,
  Linked,
  Outcome,
  Placement,
  Pr,
  Report,
  RequestState,
  RequestView,
  RouteView,
  SessionEvent,
  Sharing,
  Status,
} from "./linked-hosts-bindings";
// Rust only sends these, so the page reads them as Rust writes them: every field present.
export type LinkedHostsView = LinkedHostsView_Serialize;
export type LinkView = LinkView_Serialize;
// And only reads an answer: linking back is optional there.
export type Answer = Answer_Deserialize;

/** What starting a session on a linked computer answered. `sent` is false when the session was made but its first
 * prompt did not go; `error` says why. */
export type Started = { session: string; max_mode: string; sent: boolean; error?: string };

/** A pairing link for this window on a linked computer with full access. */
export type Connection = { link: string; expires: number };

/** The window events of the module. The request event is named where every session's tab hears it, by the gate. */
export const LINKED_HOSTS_EVENT = "linked-hosts";
export const LINKED_SESSION_EVENT = "linked-hosts-session";
export { LINK_REQUEST_EVENT };

export const LINKED_HOSTS_QUERY = ["linked-hosts"] as const;
export const LINKED_DEVICES_QUERY = ["linked-hosts", "devices"] as const;
export const HOST_SETTINGS_QUERY = ["host-settings"] as const;
/** This device's settings changed: its own pages read them again, and so does what stands beside other computers'. */
export const refreshOwnSettings = (client: QueryClient) =>
  Promise.all([["settings"], [...HOST_SETTINGS_QUERY, null]].map((queryKey) => client.invalidateQueries({ queryKey })));
export const linkRequestsQuery = (session: string | null) => ["linked-hosts", "requests", session ?? ""] as const;
export const linkedRecordsQuery = (link: string, session: string) =>
  ["linked-hosts", "records", link, session] as const;

/** `local`: this computer, where a weight or a placement names it. */
export const LOCAL = "local";

export const linkedHostsView = () => invoke<LinkedHostsView>("linked_hosts_view");
/** Turns linked environments on or off here. Off refuses every other computer at once; the links stay. */
export const linkedHostsEnable = (enabled: boolean) => invoke<LinkedHostsView>("linked_hosts_enable", { enabled });
/** Links this computer to the one at `address` with a pairing code made there. With `back`, that computer is linked
 * to this one too, with that access; `back` in the result says why that did not work, empty when it did. */
export const linkedHostsLink = (address: string, code: string, access: Access, pr: Pr, back: Access | null) =>
  invoke<LinkResult>("linked_hosts_link", { address, code, access, pr, back });
/** "Link several…": one computer a line, `address code`. */
export const linkedHostsLinkBatch = (text: string, access: Access, pr: Pr) =>
  invoke<BatchReport>("linked_hosts_link_batch", { text, access, pr });
/** Forgets a link here and tells the other computer, which ends it there too when it answers. */
export const linkedHostsForget = (id: string) => invoke<Forgotten>("linked_hosts_forget", { id });
export const linkedHostsDescribe = (id: string, name: string, icon: string) =>
  invoke<LinkedHostsView>("linked_hosts_describe", { id, name, icon });
/** How often new sessions start on a linked computer, or here with `LOCAL`, when the load is balanced. */
export const linkedHostsWeigh = (id: string, weight: number) =>
  invoke<LinkedHostsView>("linked_hosts_weigh", { id, weight });
export const linkedHostsBalance = (enabled: boolean) => invoke<LinkedHostsView>("linked_hosts_balance", { enabled });
/** Pull request sharing with a linked computer, as this computer allows it. */
export const linkedHostsSharePrs = (id: string, pr: Pr) =>
  invoke<LinkedHostsView>("linked_hosts_share_prs", { id, pr });
/** Adds a route, kept once it proves it leads to that computer. */
export const linkedHostsAddRoute = (id: string, address: string) =>
  invoke<LinkedHostsView>("linked_hosts_add_route", { id, address });
export const linkedHostsRemoveRoute = (id: string, address: string) =>
  invoke<LinkedHostsView>("linked_hosts_remove_route", { id, address });
export const linkedHostsReorderRoutes = (id: string, routes: string[]) =>
  invoke<LinkedHostsView>("linked_hosts_reorder_routes", { id, routes });
/** Looks at every linked computer now: which route answers and how busy it is. */
export const linkedHostsCheck = () => invoke<LinkedHostsView>("linked_hosts_check");
/** A code another computer links to this one with, for at most `access`, shown once. With `settings`, that computer may
 * also change this one's settings, no further than its access. */
export const linkedHostsInvite = (label: string, access: Access, pr: Pr, settings: boolean) =>
  invoke<InvitationTicket>("linked_hosts_invite", { label, access, pr, settings });
/** Takes back a linked computer's right to change this one's settings; it is given only with an invitation. */
export const linkedHostsWithdrawSettings = (id: string) =>
  invoke<LinkedHostsView>("linked_hosts_withdraw_settings", { id });
/** The settings of a linked computer, or of this one for null, that may be changed from another computer. */
export const linkedHostsSettings = (id: string | null, project: string | null) =>
  invoke<HostSettings>("linked_hosts_settings", { id, project });
/** Changes one of them, once: what the computer refused, or that it did not answer, is the error. */
export const linkedHostsChangeSettings = (id: string | null, change: Change) =>
  invoke<null>("linked_hosts_change_settings", { id, change });
/** The devices that can open a linked computer, when its owner let this one change its settings. */
export const linkedHostsDevices = (id: string) => invoke<Devices>("linked_hosts_devices", { id });
/** Revokes one of them there, once. An error says it may still have access. */
export const linkedHostsRevokeDevice = (id: string, client: string) =>
  invoke<null>("linked_hosts_revoke_device", { id, client });
export const linkedHostsCancelInvite = (id: string) => invoke<LinkedHostsView>("linked_hosts_cancel_invite", { id });
/** Revokes a computer's link to this one, and its client access client with it. */
export const linkedHostsRevokeInbound = (id: string) => invoke<LinkedHostsView>("linked_hosts_revoke_inbound", { id });
/** Pull request sharing with a computer linked to this one, as this computer allows it. */
export const linkedHostsInboundPr = (id: string, pr: Pr) =>
  invoke<LinkedHostsView>("linked_hosts_inbound_pr", { id, pr });
/** Where a new session would start when the load is balanced, and why. */
export const linkedHostsPlace = () => invoke<Placement>("linked_hosts_place");
export const linkedHostsSessions = (id: string) => invoke<unknown>("linked_hosts_sessions", { id });
export const linkedHostsProjects = (id: string) => invoke<unknown>("linked_hosts_projects", { id });
export const linkedHostsStart = (id: string, prompt: string, cwd: string, command: string[]) =>
  invoke<Started>("linked_hosts_start", { id, prompt, cwd, command });
export const linkedHostsSend = (id: string, session: string, text: string) =>
  invoke<null>("linked_hosts_send", { id, session, text });
export const linkedHostsStop = (id: string, session: string) => invoke<null>("linked_hosts_stop", { id, session });
export const linkedHostsRecords = (id: string, session: string, after: number | null) =>
  invoke<unknown>("linked_hosts_records", { id, session, after });
/** Follows sessions of a linked computer: each change arrives as a `LINKED_SESSION_EVENT` of the returned id. */
export const linkedHostsFollow = (id: string, sessions: string[]) =>
  invoke<string>("linked_hosts_follow", { id, sessions });
export const linkedHostsUnfollow = (follow: string) => invoke<null>("linked_hosts_unfollow", { follow });
/** The agents' requests to link a computer: those of `session`, or every one. */
export const linkedHostsRequests = (session: string | null) =>
  invoke<RequestView[]>("linked_hosts_requests", { session });
export const linkedHostsAnswerRequest = (id: string, answer: Answer) =>
  invoke<RequestView>("linked_hosts_answer_request", { id, answer });
/** Reads or changes pull requests through a linked computer, when both computers share them for this link. */
export const linkedHostsPr = (id: string, method: string, params: unknown) =>
  invoke<unknown>("linked_hosts_pr", { id, method, params });
/** A one-time pairing link for this window on a linked computer, for a link with full access. */
export const linkedHostsConnect = (id: string) => invoke<Connection>("linked_hosts_connect", { id });

/** Calls `run` on each of the app's `event`, until the component that asked unmounts. */
function useAppEvent<T>(event: string, run: (payload: T) => void, deps: readonly unknown[]) {
  useEffect(() => {
    let gone = false;
    let unlisten: (() => void) | undefined;
    void listen<T>(event, (message) => run(message.payload)).then((stop) => {
      if (gone) stop();
      else unlisten = stop;
    });
    return () => {
      gone = true;
      unlisten?.();
    };
    // oxlint-disable-next-line react-hooks/exhaustive-deps
  }, deps);
}

/** The linked environments view, read again whenever the app says it changed. With `poll`, as Settings shows it, also
 * every minute, and every few seconds while an invitation waits, so its time left and its end show; a session's card
 * reads it only as the app says it changed. A look at each computer is the app's, every five minutes; reading the
 * view reaches nothing. */
export function useLinkedHosts({ poll = true }: { poll?: boolean } = {}) {
  const client = useQueryClient();
  // Exact: a linked computer's sessions and records are read from it, and only when they are asked for again.
  const reread = () => void client.invalidateQueries({ queryKey: LINKED_HOSTS_QUERY, exact: true });
  useAppEvent(LINKED_HOSTS_EVENT, reread, [client]);
  useAppEvent(LINK_REQUEST_EVENT, reread, [client]);
  return useQuery({
    queryKey: LINKED_HOSTS_QUERY,
    queryFn: linkedHostsView,
    refetchInterval: poll ? (query) => linkedHostsInterval(query.state.data) : false,
  });
}

/** The agents' requests to link a computer, those of `session` or every one, as the app answers them. */
export function useLinkRequests(session: string | null) {
  const client = useQueryClient();
  useAppEvent(LINK_REQUEST_EVENT, () => void client.invalidateQueries({ queryKey: linkRequestsQuery(session) }), [
    client,
    session,
  ]);
  return useQuery({ queryKey: linkRequestsQuery(session), queryFn: () => linkedHostsRequests(session) });
}

/** Follows `session` of the linked computer `link` while the component is shown: `onEvent` hears each of its events,
 * `closed` last. Nothing is followed while `link` or `session` is empty. */
export function useLinkedSessionEvents(link: string, session: string, onEvent: (event: SessionEvent) => void) {
  useEffect(() => {
    if (!link || !session) return;
    let gone = false;
    let follow = "";
    let unlisten: (() => void) | undefined;
    void listen<SessionEvent>(LINKED_SESSION_EVENT, (message) => {
      if (message.payload.follow === follow) onEvent(message.payload);
    }).then((stop) => {
      if (gone) stop();
      else unlisten = stop;
    });
    void linkedHostsFollow(link, [session]).then(
      (id) => {
        if (gone) void linkedHostsUnfollow(id);
        else follow = id;
      },
      (failure) => onEvent({ follow: "", link, event: "closed", data: String(failure) }),
    );
    return () => {
      gone = true;
      unlisten?.();
      if (follow) void linkedHostsUnfollow(follow);
    };
    // oxlint-disable-next-line react-hooks/exhaustive-deps
  }, [link, session]);
}
