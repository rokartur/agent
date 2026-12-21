// The page of the keybinding editor's browser tests (e2e/keys-settings-browser.config.ts): Settings → Keybindings as
// settings-keybindings.tsx renders it, in the settings column it has in the window, with the warning workspace.tsx
// raises and the toasts the window shows. The app behind it is the stub the spec installs before this module loads,
// so nothing here reaches a real app or a real home.
import "../src/index.css";
import "../src/settings-page.css";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createElement as h, StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { AddProjectToaster } from "../src/add-project-toasts";
import { installAppearance } from "../src/appearance";
import { KeybindingsSettings } from "../src/keys-settings";
import { useKeybindingsWarning } from "../src/keys-warning";

// The theme follows the system's, as main.tsx has it, so a test can paint either.
installAppearance();

function Page() {
  useKeybindingsWarning();
  return h(
    "section",
    { "aria-label": "Settings", className: "settings-page" },
    h(
      "div",
      { "data-settings-page-scroll": "", className: "settings-scroll" },
      h("div", { "data-settings-section-body": "", className: "settings-column" }, h(KeybindingsSettings)),
    ),
  );
}

createRoot(document.getElementById("root")!).render(
  h(
    StrictMode,
    null,
    h(
      QueryClientProvider,
      { client: new QueryClient({ defaultOptions: { queries: { retry: false } } }) },
      h(Page),
      h(AddProjectToaster, { openProject: () => undefined, activeProject: null }),
    ),
  ),
);
