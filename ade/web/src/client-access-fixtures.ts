// What the client access tests draw and count: a view as `ade/tauri/src/client_access.rs` sends it, with made-up
// devices and addresses. No real device, address or code is in here.
import type {
  ClientAccessView,
  ClientView,
  NetworkAddressView,
  PairingTicket,
  PairingView,
  ScopeOption,
} from "./client-access-ipc";

export const MINUTE = 60 * 1000;
export const DAY = 24 * 60 * MINUTE;
export const NOW = 1_800_000_000_000;

/** The scopes as `ade/tauri/src/client_access/scope.rs` offers them. */
export const SCOPES: ScopeOption[] = [
  {
    scope: "orchestration:read",
    title: "View environment",
    description: "Read sessions.",
    required: true,
    preset: true,
  },
  {
    scope: "orchestration:operate",
    title: "Operate tasks",
    description: "Start and stop.",
    required: false,
    preset: true,
  },
  {
    scope: "source-control:write",
    title: "Change pull requests and issues",
    description: "Write to the host.",
    required: false,
    preset: true,
  },
  {
    scope: "diagnostics:read",
    title: "View diagnostics and usage",
    description: "Usage.",
    required: false,
    preset: true,
  },
  { scope: "filesystem:read", title: "Read files", description: "List files.", required: false, preset: false },
];

export const device = (over: Partial<ClientView> = {}): ClientView => ({
  id: "c1",
  label: "Phone",
  device: "iPhone · Safari",
  kind: "",
  scopes: ["orchestration:read", "orchestration:operate"],
  level: null,
  created: NOW - 3 * DAY,
  last_seen: NOW - 5 * MINUTE,
  expires: NOW - 5 * MINUTE + 30 * DAY,
  via: "https://studio.example.ts.net",
  connected: 0,
  ...over,
});

export const lan = (over: Partial<NetworkAddressView> = {}): NetworkAddressView => ({
  address: "192.168.1.20",
  origin: "http://192.168.1.20:41234",
  network: "192.168.1.0/24@a4:2b:00:00:00:01",
  router: true,
  interface: "en0",
  software: false,
  allowed: false,
  listening: false,
  ...over,
});

export const access = (over: Partial<ClientAccessView> = {}): ClientAccessView => ({
  enabled: true,
  running: true,
  port: 41234,
  local: "http://127.0.0.1:41234",
  problem: "",
  locked: false,
  restricted: "",
  terminals: false,
  network: { enabled: false, problem: "", addresses: [] },
  addresses: [],
  clients: [],
  pairings: [],
  scopes: SCOPES,
  mobile: true,
  idle_days: 30,
  pairing_minutes: 5,
  now: NOW,
  ...over,
});

export const waiting = (over: Partial<PairingView> = {}): PairingView => ({
  id: "p1",
  label: "Living room iPad",
  scopes: ["orchestration:read"],
  level: null,
  address: "https://studio.example.ts.net",
  created: NOW - MINUTE,
  expires: NOW + 4 * MINUTE,
  ...over,
});

/** A ticket whose code is no code of any computer: the alphabet of real ones has no 0, 1, I or O. */
export const ticket = (over: Partial<PairingTicket> = {}): PairingTicket => ({
  id: "p1",
  code: "TEST-0000-CODE",
  link: "https://studio.example.ts.net/pair#token=TEST0000CODE",
  address: "https://studio.example.ts.net",
  scopes: ["orchestration:read"],
  expires: NOW + 4 * MINUTE,
  qr: { size: 37, path: "M4 4h7v1h-7zM4 5h1v1h-1z" },
  ...over,
});
