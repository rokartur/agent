// What `/connect-agent` and `/approve-agent` read from their address. It is apart from the pages so the router can
// check a link without loading them.

/** A sign-in's id as `ade/tauri/src/external_mcp/oauth.rs` makes it: 16 random bytes, base64url without padding. */
const REQUEST = /^[A-Za-z0-9_-]{22}$/;

export type AgentSignInSearch = { request?: string };

/** The sign-in a link names. Anything that is not an id names none: the page then lists the ones that wait. */
export function agentSignInSearch(search: Record<string, unknown>): AgentSignInSearch {
  return typeof search.request === "string" && REQUEST.test(search.request) ? { request: search.request } : {};
}
