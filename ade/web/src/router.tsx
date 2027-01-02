import {
  createHashHistory,
  createRootRoute,
  createRoute,
  createRouter,
  lazyRouteComponent,
  Outlet,
  useLocation,
  redirect,
} from "@tanstack/react-router";
import { lazy, Suspense, useSyncExternalStore } from "react";
import { Home } from "./home";
import { RenderFailure } from "./render-error-boundary";
import type { Tab } from "./ipc";
import { PopOut } from "./pop-out";
import { Streams } from "./streams";
import { PopOutQuit, StandaloneQuit, WorkspacePage } from "./workspace";
import { environmentsSearch } from "./environment-search";
import { FirstRunGate, validateWelcomeSearch } from "./onboarding-route";
import { appearanceSnapshot, subscribeAppearance } from "./appearance";
import { setReducedMotion } from "./native";

import { agentSignInSearch } from "./external-mcp-search";
import { useTranslation } from "./internationalization";
const rootRoute = createRootRoute({
  component: function Root() {
    // The workspace flushes its own drafts. Standalone pages, including first run, have no workspace mounted.
    const path = useLocation({ select: (location) => location.pathname });
    // While rendering, as the components below read it on their first render.
    setReducedMotion(useSyncExternalStore(subscribeAppearance, () => appearanceSnapshot().reducedMotion));
    return (
      <>
        {path === "/pop-out" && <PopOutQuit />}
        {path !== "/" && path !== "/pop-out" && <StandaloneQuit />}
        <Outlet />
      </>
    );
  },
});

const workspaceRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/",
  validateSearch: (search): { settings?: string } =>
    typeof search.settings === "string" ? { settings: search.settings } : {},
  component: () => (
    <FirstRunGate>
      <WorkspacePage />
    </FirstRunGate>
  ),
});

// A settings link targets the overlay in the current workspace. Redirect before changing the
// mounted route so that opening the link keeps the active terminal, conversation and draft.
const settingsRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/settings/$",
  beforeLoad: ({ location }) => {
    const target = location.pathname + (location.hash ? `#${location.hash}` : "");
    throw redirect({ to: "/", search: { settings: target }, replace: true });
  },
});

const welcomeRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/welcome",
  validateSearch: validateWelcomeSearch,
  component: lazyRouteComponent(() => import("./onboarding-page"), "WelcomePage"),
});

const AppearancePage = lazy(async () => ({ default: (await import("./appearance-page")).AppearancePage }));
const appearanceRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/appearance",
  component: function AppearanceRoute() {
    const t = useTranslation();
    const navigate = appearanceRoute.useNavigate();
    return (
      <Suspense
        fallback={
          <p role="status" className="p-4 text-sm text-secondary">
            {t("Reading appearance…")}
          </p>
        }
      >
        <div className="h-dvh overflow-y-auto p-4">
          <AppearancePage close={() => void navigate({ to: "/" })} />
        </div>
      </Suspense>
    );
  },
});

const EnvironmentsPage = lazyRouteComponent(() => import("./environment-route"), "EnvironmentsRoute");
const environmentsRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/environments",
  validateSearch: environmentsSearch,
  component: function EnvironmentRoute() {
    const navigate = environmentsRoute.useNavigate();
    const search = environmentsRoute.useSearch();
    return <EnvironmentsPage search={search} close={() => void navigate({ to: "/" })} />;
  },
});

const aboutRoute = createRoute({ getParentRoute: () => rootRoute, path: "/about", component: Home });

// `pop_out` in window.rs opens this with the tab as JSON; TanStack Router parses a JSON search value itself.
const popOutRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/pop-out",
  validateSearch: (search) => ({
    tab: search.tab as Tab,
    session: typeof search.session === "string" ? search.session : null,
  }),
  component: function PopOutRoute() {
    const { tab, session } = popOutRoute.useSearch();
    return <PopOut tab={tab} owner={session} />;
  },
});

const streamsRoute = createRoute({ getParentRoute: () => rootRoute, path: "/streams", component: Streams });

// xterm.js loads with this bench only, so the first paint does not parse it.
const terminalBenchRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/terminal-bench",
  component: lazyRouteComponent(() => import("./terminal-bench"), "TerminalBench"),
});

// NAV-20: the @rokartur/ui gallery, with its demos in chunks of their own, is a test page. Only a build with
// ADE_GALLERY=1 or the dev server has the route; a production build drops it with its page, demos and styles.
const componentsRoute = () =>
  createRoute({
    getParentRoute: () => rootRoute,
    path: "/components",
    validateSearch: (search): { theme: "light" | "dark" } => ({ theme: search.theme === "dark" ? "dark" : "light" }),
    loader: async () => (await import("./components-page")).loadDemos(),
    component: lazyRouteComponent(() => import("./components-page"), "ComponentsPage"),
  });

// Hash history: the app's asset protocol serves index.html at its root only.
const ConnectAgentPage = lazyRouteComponent(() => import("./external-mcp-routes"), "ConnectAgentPage");
const ApproveAgentPage = lazyRouteComponent(() => import("./external-mcp-routes"), "ApproveAgentPage");
const connectAgentRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/connect-agent",
  component: function ConnectAgentRoute() {
    const navigate = connectAgentRoute.useNavigate();
    return (
      <ConnectAgentPage
        close={() => void navigate({ to: "/" })}
        review={(request) => void navigate({ to: "/approve-agent", search: { request } })}
      />
    );
  },
});
const approveAgentRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/approve-agent",
  validateSearch: agentSignInSearch,
  component: function ApproveAgentRoute() {
    const navigate = approveAgentRoute.useNavigate();
    const { request } = approveAgentRoute.useSearch();
    return (
      <ApproveAgentPage
        request={request}
        review={(next) => void navigate({ to: "/approve-agent", search: next ? { request: next } : {} })}
        connect={() => void navigate({ to: "/connect-agent" })}
        close={() => void navigate({ to: "/" })}
      />
    );
  },
});

export const router = createRouter({
  defaultErrorComponent: RenderFailure,
  routeTree: rootRoute.addChildren([
    workspaceRoute,
    settingsRoute,
    connectAgentRoute,
    approveAgentRoute,
    welcomeRoute,
    aboutRoute,
    appearanceRoute,
    environmentsRoute,
    popOutRoute,
    streamsRoute,
    terminalBenchRoute,
    ...(__ADE_GALLERY__ ? [componentsRoute()] : []),
  ]),
  history: createHashHistory(),
});

declare module "@tanstack/react-router" {
  interface Register {
    router: typeof router;
  }
}
