import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { SidebarLayoutEditor } from "../../src/sidebar-layout-editor";
import { VIEWS_KEY } from "../../src/sidebar-prefs";
import { NavigationEntries } from "../../src/sidebar-settings";
import "../../src/sidebar.css";
import "../../src/settings-page.css";

const client = new QueryClient({ defaultOptions: { queries: { staleTime: Infinity } } });
client.setQueryData(VIEWS_KEY, { prefs: {}, sessions: [], scratch: "", local: false });
const set = () => {};

export default () => (
  <QueryClientProvider client={client}>
    <div className="settings-page" style={{ display: "flex", flexDirection: "column", gap: 16, padding: 24 }}>
      <NavigationEntries hidden={[]} onChange={set} />
      <SidebarLayoutEditor />
    </div>
  </QueryClientProvider>
);
