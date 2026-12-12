import { createHashHistory, createRootRoute, createRoute, createRouter, Outlet } from "@tanstack/react-router";
import { Home } from "./home";
import { Streams } from "./streams";

const rootRoute = createRootRoute({ component: Outlet });

const homeRoute = createRoute({ getParentRoute: () => rootRoute, path: "/", component: Home });

const streamsRoute = createRoute({ getParentRoute: () => rootRoute, path: "/streams", component: Streams });

// Hash history: the app's asset protocol serves index.html at its root only.
export const router = createRouter({
  routeTree: rootRoute.addChildren([homeRoute, streamsRoute]),
  history: createHashHistory(),
});

declare module "@tanstack/react-router" {
  interface Register {
    router: typeof router;
  }
}
