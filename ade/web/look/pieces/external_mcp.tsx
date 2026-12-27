import { access } from "../../src/client-access-fixtures";
import { mcp, pending, subscription } from "../../src/external-mcp-fixtures";
import { ExternalMcpSettings } from "../../src/external-mcp-settings";
import { answered } from "../machines";

const webhooks = { enabled: true, origins: ["https://hooks.example.com"], subscriptions: [subscription()], lease_minutes: 60 };
const page = answered({ client_access_view: access(), external_mcp_view: mcp({ pending: [pending()], webhooks }) }, <ExternalMcpSettings />);
export default () => page;
