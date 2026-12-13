import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider } from "@tanstack/react-router";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "./index.css";
import { launchInfo, reportFirstPaint } from "./ipc";
import { router } from "./router";
import { followSystem } from "./theme";

followSystem();
matchMedia("(prefers-color-scheme: dark)").addEventListener("change", followSystem);

const queryClient = new QueryClient();

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <QueryClientProvider client={queryClient}>
      <RouterProvider router={router} />
    </QueryClientProvider>
  </StrictMode>,
);

// The second frame after the first render is the first one on screen.
requestAnimationFrame(() => requestAnimationFrame(() => void reportFirstPaint()));

void launchInfo().then((info) => {
  if (info.bench === "streams") void router.navigate({ to: "/streams" });
  if (info.bench === "terminal") void router.navigate({ to: "/terminal-bench" });
});
