import { access, device, lan, NOW, waiting } from "../../src/client-access-fixtures";
import { ClientAccessSettings } from "../../src/client-access-settings";
import { answered } from "../machines";

const view = access({
  network: { enabled: false, problem: "", addresses: [lan()] },
  clients: [device(), device({ id: "c2", label: "", kind: "terminal", device: "Agent CLI", last_seen: NOW, connected: 1 })],
  pairings: [waiting()],
});
const page = answered({ client_access_view: view }, <ClientAccessSettings />);
export default () => page;
