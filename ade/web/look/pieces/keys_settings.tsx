import { holds } from "./keys_app";
import "../../src/settings-page.css";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { KeybindingsSettings } from "../../src/keys-settings";

holds(`[
  {"key": "mod+shift+u", "command": "ade::ToggleSidebar", "when": "!terminalFocus && nowhere"},
  {"key": "mod+n", "command": "ade::GoBack"},
  {"key": "mod+zz", "command": "ade::GoForward"}
]`);
const client = new QueryClient();

export default () => (
  <QueryClientProvider client={client}>
    <section className="settings-page" style={{ height: "100vh" }}>
      <div className="settings-scroll">
        <div className="settings-column">
          <KeybindingsSettings />
        </div>
      </div>
    </section>
  </QueryClientProvider>
);
