import "./engine-gaps";
import "./ime";
import { createTauriHost, isTauri, UiHostProvider } from "@rokartur/ui/host";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider } from "@tanstack/react-router";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "./index.css";
import { installNative } from "./native";
import { followTheme } from "./window-state";
import { launchInfo, openLink, reportFirstPaint } from "./ipc";
import { MemoryEditor } from "./memory-editor";
import { router } from "./router";
import { startSettings } from "./settings-start";
import { installAppearance } from "./appearance";

import { backOutOfPanel } from "./panel-keys";
import { setPhones } from "./phones";
import { UiLanguage } from "./ui-locale";
import { dropUnusedOptions } from "./unused-queries";
import { WindowCaption } from "./window-caption";

installNative();
document.addEventListener("keydown", backOutOfPanel, true);
startSettings();
installAppearance();
followTheme();

const queryClient = new QueryClient();
dropUnusedOptions(queryClient);
const host = isTauri()
  ? createTauriHost({
      openUrl: async (url) => {
        if (/^(https?:|mailto:)/i.test(url)) await openLink("", url);
      },
    })
  : undefined;

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <UiHostProvider host={host}>
      <UiLanguage>
        <QueryClientProvider client={queryClient}>
          <RouterProvider router={router} />
          <MemoryEditor />
          <WindowCaption />
        </QueryClientProvider>
      </UiLanguage>
    </UiHostProvider>
  </StrictMode>,
);

// The second frame after the first render is the first one on screen.
requestAnimationFrame(() => requestAnimationFrame(() => void reportFirstPaint()));

void launchInfo().then(
  (info) => {
    setPhones(info.phones);
    if (info.bench === "streams") void router.navigate({ to: "/streams" });
    if (info.bench === "terminal") void router.navigate({ to: "/terminal-bench" });
  },
  () => setPhones(false),
);
