import { createHashHistory, createRootRoute, createRoute, createRouter, Outlet } from "@tanstack/react-router";
import { Home } from "./home";
import { Streams } from "./streams";
import { TerminalBench } from "./terminal-bench";

const rootRoute = createRootRoute({ component: Outlet });

const homeRoute = createRoute({ getParentRoute: () => rootRoute, path: "/", component: Home });

const streamsRoute = createRoute({ getParentRoute: () => rootRoute, path: "/streams", component: Streams });

const terminalBenchRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/terminal-bench",
  component: TerminalBench,
});

// Hash history: the app's asset protocol serves index.html at its root only.
export const router = createRouter({
  routeTree: rootRoute.addChildren([homeRoute, streamsRoute, terminalBenchRoute]),
  history: createHashHistory(),
});

declare module "@tanstack/react-router" {
  interface Register {
    router: typeof router;
  }
}
