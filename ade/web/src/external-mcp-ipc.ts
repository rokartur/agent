// Agent for an outside app that speaks MCP, `ade/tauri/src/external_mcp.rs`: the endpoint is a set of addresses of
// client access's listener, so it answers only while client access is on. These calls are the owner's side of it:
// the view Settings shows, a one-time code for an app, the answer to a sign-in that waits, and webhook delivery.
// A code leaves the app only in the `PairingTicket` `externalMcpPair` returns to the owner's own window.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect } from "react";
import { CLIENT_ACCESS_EVENT, type PairingTicket } from "./client-access-ipc";
import type { Access, ExternalMcpView } from "./external-mcp-bindings";

export type {
  ExternalMcpView,
  LevelView,
  PendingView,
  SubscriptionView,
  ToolView,
  WebhooksView,
} from "./external-mcp-bindings";

/** The app's event when the view changed: a sign-in waits or is over, a subscription came or went. */
export const EXTERNAL_MCP_EVENT = "external-mcp";
export const EXTERNAL_MCP_QUERY = ["external-mcp"] as const;

export const externalMcpView = () => invoke<ExternalMcpView>("external_mcp_view");
/** A one-time code for one outside app at `level`, for the person to type on the sign-in page. It pairs no
 * device, and a device's code signs no app in. `address` is the origin it is for, or this computer's own when null. */
export const externalMcpPair = (label: string, level: Access, address: string | null) =>
  invoke<PairingTicket>("external_mcp_pair", { label, level, address });
/** Approves sign-in `request` at `level`, in Agent's own window. Nothing is paired until the browser that asked
 * comes back for it. */
export const externalMcpApprove = (request: string, level: Access) =>
  invoke<ExternalMcpView>("external_mcp_approve", { request, level });
/** Refuses sign-in `request`: the browser that asked is sent back to the app with the refusal. */
export const externalMcpDeny = (request: string) => invoke<ExternalMcpView>("external_mcp_deny", { request });
/** Turns webhook delivery on or off. Off ends every subscription with the call. */
export const externalMcpSetWebhooks = (enabled: boolean) =>
  invoke<ExternalMcpView>("external_mcp_set_webhooks", { enabled });
/** Lets a subscription deliver to the origin of `url`: `https://` anywhere, or `http://` on this computer. */
export const externalMcpAllowWebhookOrigin = (url: string) =>
  invoke<ExternalMcpView>("external_mcp_allow_webhook_origin", { url });
/** Takes an origin off the list: its subscriptions end with the call. */
export const externalMcpForgetWebhookOrigin = (url: string) =>
  invoke<ExternalMcpView>("external_mcp_forget_webhook_origin", { url });
export const externalMcpEndSubscription = (id: string) =>
  invoke<ExternalMcpView>("external_mcp_end_subscription", { id });

/** The view, read again whenever the app says it or client access changed (which tools an app is offered is client
 * access's to say), and every few seconds while a sign-in waits or a subscription lives, so their time left shows. */
export function useExternalMcp() {
  const client = useQueryClient();
  useEffect(() => {
    let gone = false;
    const stops: (() => void)[] = [];
    const refresh = () => void client.invalidateQueries({ queryKey: EXTERNAL_MCP_QUERY });
    for (const event of [EXTERNAL_MCP_EVENT, CLIENT_ACCESS_EVENT]) {
      void listen(event, refresh).then((stop) => {
        if (gone) stop();
        else stops.push(stop);
      });
    }
    return () => {
      gone = true;
      for (const stop of stops) stop();
    };
  }, [client]);
  return useQuery({
    queryKey: EXTERNAL_MCP_QUERY,
    queryFn: externalMcpView,
    refetchInterval: (query) =>
      query.state.data?.pending.length || query.state.data?.webhooks.subscriptions.length ? 5000 : false,
  });
}
