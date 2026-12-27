import { DAY, inbound, invitation, link, linked, NOW } from "../../src/linked-hosts-fixtures";
import { LinkedHostsSettings } from "../../src/linked-hosts-settings";
import { answered } from "../machines";

const view = linked({
  links: [link(), link({ id: "l2", label: "Build box", own_label: "Build box", environment: "env-build", icon: "cloud", access: "auto", status: "unreachable", reached: NOW - 2 * DAY, weight: 100 })],
  inbound: [inbound()],
  invitations: [invitation()],
});
const page = answered({ linked_hosts_view: view }, <LinkedHostsSettings />);
export default () => page;
