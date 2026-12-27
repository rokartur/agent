import type { EnvironmentsView_Serialize, HostView_Serialize } from "../../src/environment-bindings";
import { EnvironmentsSettings } from "../../src/environment-page";
import { answered } from "../machines";

const host = (id: string, more: Partial<HostView_Serialize> = {}): HostView_Serialize => ({
  id,
  name: id,
  label: id,
  icon: "",
  kind: "tailnet",
  online: true,
  saved: true,
  discovered: false,
  is_default: false,
  listener: { kind: "unknown" },
  route: null,
  weight: 50,
  often_offline: false,
  facts: null,
  ...more,
});
const device = (name: string, refused: string) => ({
  name,
  os: "macOS",
  online: true,
  admitted: !refused,
  refused,
  desktop: true,
});
const facts = {
  os: "Linux",
  arch: "x86_64",
  agent: "agent 0.1.140",
  latest: null,
  update_problem: null,
  service: "",
  tailscale: "",
  unsupported: false,
  checked: Date.now() - 60_000,
};
const view: EnvironmentsView_Serialize = {
  platform: "macos",
  checked: Date.now() - 5 * 60_000,
  agent: "agent 0.1.149",
  local: {
    name: "laptop",
    login: "me@example.com",
    tailscale: { kind: "running" },
    addresses: ["100.64.0.1"],
    tagged: false,
    serve_tailnet: true,
    port: 24368,
    service: { kind: "running", pid: 7 },
    service_log: "",
    listening: true,
    weight: 50,
  },
  default_environment: "studio",
  balancing: true,
  remote_only: false,
  hosts: [
    host("studio", { label: "Studio", is_default: true, listener: { kind: "up", sessions: 3, busy: 1 }, weight: 100 }),
    host("mini", { online: false, often_offline: true }),
    host("orchard", { saved: false, discovered: true, listener: { kind: "down", reason: "Connection refused" } }),
    host("ssh:build", { name: null, label: "Build box", kind: "ssh", route: { kind: "ssh", target: "build" }, facts }),
  ],
  devices: [device("studio", ""), device("ci", "a tagged device")],
  notices: [],
};
const page = answered(
  { environments_view: view, environments_refresh: view },
  <EnvironmentsSettings start={() => {}} />,
);
export default () => page;
