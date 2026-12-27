import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { SidebarLayoutEditor } from "../../src/sidebar-layout-editor";
import { DEFAULT_PREFS } from "../../src/sidebar-model";
import { VIEWS_KEY } from "../../src/sidebar-prefs";
import { NavigationEntries, SidebarConfirmationSettings, SidebarLabsSettings, SidebarThreadSettings } from "../../src/sidebar-settings";
import "../../src/sidebar.css";
import "../../src/settings-page.css";

const client = new QueryClient({ defaultOptions: { queries: { staleTime: Infinity } } });
client.setQueryData(VIEWS_KEY, { prefs: {}, sessions: [], scratch: "", local: false });
const set = () => {};

export default () => (
  <QueryClientProvider client={client}>
    <div className="settings-page" style={{ display: "flex", flexDirection: "column", gap: 16, padding: 24 }}>
      <SidebarThreadSettings prefs={DEFAULT_PREFS} set={set} now={new Date()} />
      <SidebarConfirmationSettings prefs={DEFAULT_PREFS} set={set} />
      <SidebarLabsSettings prefs={DEFAULT_PREFS} set={set} />
      <NavigationEntries hidden={[]} onChange={set} />
      <SidebarLayoutEditor />
    </div>
  </QueryClientProvider>
);
