// What the linked environments tests draw and count: a view as `ade/tauri/src/linked_hosts.rs` sends it, with made-up
// computers, addresses and codes. No real computer, address or code is in here.
import type {
  InboundView,
  InvitationTicket,
  InvitationView,
  LinkView,
  LinkedHostsView,
  RequestView,
} from "./linked-hosts-ipc";
import { ACCESSES, DAY, MINUTE, accessDescription, accessTitle } from "./linked-hosts-model";

export { DAY, MINUTE };
export const NOW = 1_800_000_000_000;

/** A computer this one links to, reachable, linked two days ago. */
export const link = (over: Partial<LinkView> = {}): LinkView => ({
  id: "l1",
  environment: "env-studio",
  label: "Studio",
  own_label: "Studio",
  icon: "server",
  routes: [{ origin: "https://studio.example.ts.net", in_use: true, refused: false }],
  access: "ask",
  pr: "off",
  remote_pr: "off",
  weight: 50,
  status: "reachable",
  detail: "",
  created: NOW - 2 * DAY,
  reached: NOW - 5 * MINUTE,
  expires: NOW + 28 * DAY,
  expires_in_days: null,
  often_offline: false,
  busy: 0,
  started: 0,
  ...over,
});

/** A computer linked to this one. */
export const inbound = (over: Partial<InboundView> = {}): InboundView => ({
  id: "i1",
  client: "c9",
  environment: "env-laptop",
  label: "Laptop",
  access: "ask",
  pr: "off",
  settings: false,
  created: NOW - DAY,
  used: NOW - DAY,
  expires: NOW + 29 * DAY,
  started: 0,
  ...over,
});

/** An invitation that waits for its computer. */
export const invitation = (over: Partial<InvitationView> = {}): InvitationView => ({
  id: "p1",
  label: "Laptop",
  access: "ask",
  pr: "off",
  settings: false,
  expires: NOW + 4 * MINUTE,
  ...over,
});

/** An invitation's code, as the owner's window gets it once. */
export const ticket = (over: Partial<InvitationTicket> = {}): InvitationTicket => ({
  id: "p1",
  code: "WXYZ-2345-6789",
  label: "Laptop",
  access: "ask",
  pr: "off",
  settings: false,
  addresses: ["https://desk.example.ts.net"],
  expires: NOW + 5 * MINUTE,
  ...over,
});

/** An agent's request to link a computer. */
export const request = (over: Partial<RequestView> = {}): RequestView => ({
  id: "r1",
  session: "s1",
  name: "Build box",
  address: "https://build.example.ts.net",
  access: "auto",
  reason: "Run the slow test suite there.",
  created: NOW - MINUTE,
  state: "pending",
  outcome: "",
  link: "",
  ...over,
});

/** Linked environments on, one computer linked each way, client access on. */
export const linked = (over: Partial<LinkedHostsView> = {}): LinkedHostsView => ({
  enabled: true,
  locked: "",
  environment: "env-desk",
  name: "Desk",
  links: [link()],
  inbound: [inbound()],
  invitations: [],
  requests: [],
  balancing: false,
  local_weight: 50,
  local_busy: 0,
  accesses: ACCESSES.map((access) => ({ access, title: accessTitle(access), description: accessDescription(access) })),
  icons: ["", "laptop", "desktop", "server", "cloud", "terminal", "home", "box"],
  sharing: { on: true, addresses: ["https://desk.example.ts.net"] },
  link_days: 30,
  now: NOW,
  ...over,
});
