import {
  createHashHistory,
  createRootRoute,
  createRoute,
  createRouter,
  lazyRouteComponent,
  Outlet,
} from "@tanstack/react-router";
import { Home } from "./home";
import type { Tab } from "./ipc";
import { PopOut } from "./pop-out";
import { Streams } from "./streams";
import { WorkspacePage } from "./workspace";

const rootRoute = createRootRoute({ component: Outlet });

const workspaceRoute = createRoute({ getParentRoute: () => rootRoute, path: "/", component: WorkspacePage });

const aboutRoute = createRoute({ getParentRoute: () => rootRoute, path: "/about", component: Home });

// `pop_out` in window.rs opens this with the tab as JSON; TanStack Router parses a JSON search value itself.
const popOutRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/pop-out",
  validateSearch: (search): { tab: Tab } => ({ tab: search.tab as Tab }),
  component: function PopOutRoute() {
    return <PopOut tab={popOutRoute.useSearch().tab} />;
  },
});

const streamsRoute = createRoute({ getParentRoute: () => rootRoute, path: "/streams", component: Streams });

// xterm.js loads with this bench only, so the first paint does not parse it.
const terminalBenchRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/terminal-bench",
  component: lazyRouteComponent(() => import("./terminal-bench"), "TerminalBench"),
});

// 412 demos in chunks of their own: only this page loads them.
const componentsRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/components",
  validateSearch: (search): { theme: "light" | "dark" } => ({ theme: search.theme === "dark" ? "dark" : "light" }),
  loader: async () => (await import("./components-page")).loadDemos(),
  component: lazyRouteComponent(() => import("./components-page"), "ComponentsPage"),
});

// Hash history: the app's asset protocol serves index.html at its root only.
export const router = createRouter({
  routeTree: rootRoute.addChildren([
    workspaceRoute,
    aboutRoute,
    popOutRoute,
    streamsRoute,
    terminalBenchRoute,
    componentsRoute,
  ]),
  history: createHashHistory(),
});

declare module "@tanstack/react-router" {
  interface Register {
    router: typeof router;
  }
}
