import {
  createHashHistory,
  createRootRoute,
  createRoute,
  createRouter,
  lazyRouteComponent,
  Outlet,
} from "@tanstack/react-router";
import { Home } from "./home";
import { Streams } from "./streams";

const rootRoute = createRootRoute({ component: Outlet });

const homeRoute = createRoute({ getParentRoute: () => rootRoute, path: "/", component: Home });

const streamsRoute = createRoute({ getParentRoute: () => rootRoute, path: "/streams", component: Streams });

// xterm.js loads with this bench only, so the first paint does not parse it.
const terminalBenchRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/terminal-bench",
  component: lazyRouteComponent(() => import("./terminal-bench"), "TerminalBench"),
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
