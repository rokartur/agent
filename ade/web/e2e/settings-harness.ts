// The page of the settings' browser tests (e2e/settings-browser.config.ts): SettingsPage as workspace.tsx mounts it,
// under a bar that stands for the window's, over a router with the one route Settings navigates to. The app behind it
// is the stub the spec installs before this module loads, so nothing here reaches a real app or a real home.
// `?project=` names the chat's project, `?page=` where Settings opens, and `?extra=1` hands the page a section of the
// window's own, as the workspace does through `sections`.
import "../src/index.css";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  RouterProvider,
  useRouterState,
} from "@tanstack/react-router";
import { createElement as h, StrictMode, Suspense, useSyncExternalStore } from "react";
import { createRoot } from "react-dom/client";
import { SettingsGroup, SettingsRow, SettingsSection } from "../src/settings-layout";
import { SettingsPage } from "../src/settings-page";
import type { SettingsSectionDefinition } from "../src/settings-sections";

export interface SettingsHarnessState {
  /** Whether Settings is on screen. */
  open: boolean;
  /** What the page was opened with, as the workspace's `settings(title)` passes it. */
  target: string | undefined;
  /** How often the page asked to close. */
  closes: number;
  /** The sessions the page asked to open. */
  sessions: string[];
  /** How often the page asked for the Workflows page. */
  workflows: number;
  /** The router's path: `/welcome` once About's row opened the welcome page. */
  path: string;
}

export interface SettingsHarness {
  /** Opens Settings as the workspace does: the page is keyed by its target, so the same target does not remount. */
  open: (target?: string) => void;
  state: () => SettingsHarnessState;
}

const params = new URLSearchParams(location.search);
const project = params.get("project") || undefined;

// A section as the window adds one: its place, its row for the search, and content that opens another section.
// The array is made once, as the page asks: a new one each time the window draws would rebuild the navigation.
const WINDOW_SECTIONS: readonly SettingsSectionDefinition[] = [
  {
    id: "web-client",
    title: "Web client",
    group: "connections",
    icon: "plug",
    scope: "device",
    after: "access",
    aliases: ["browser-client"],
    search: [{ id: "web-client-port", title: "Web client port", searchTerms: ["harness listen address"] }],
    render: (context) =>
      h(
        SettingsSection,
        { title: "Web client", hideTitle: true },
        h(
          SettingsGroup,
          null,
          h(SettingsRow, {
            id: "web-client-port",
            title: "Web client port",
            description: `Edits ${context.project ?? "this device"}; the chat is in ${context.chatProject ?? "no project"}.`,
            control: h(
              "button",
              { type: "button", onClick: () => context.open("/settings/general#time-format") },
              "Open the clock",
            ),
          }),
        ),
      ),
  },
];
const sections = params.get("extra") ? WINDOW_SECTIONS : undefined;

let state: Omit<SettingsHarnessState, "path"> = {
  open: true,
  target: params.get("page") || undefined,
  closes: 0,
  sessions: [],
  workflows: 0,
};
const listeners = new Set<() => void>();
function change(next: Partial<typeof state>) {
  state = { ...state, ...next };
  for (const listener of listeners) listener();
}
function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

function Harness() {
  const now = useSyncExternalStore(subscribe, () => state);
  const path = useRouterState({ select: (router) => router.location.pathname });
  return h(
    "div",
    null,
    h(
      "header",
      { className: "fixed inset-x-0 top-0 flex h-[52px] items-center gap-3 px-3 text-sm" },
      h("button", { type: "button", onClick: () => change({ open: true, target: undefined }) }, "Open settings"),
      // Text Broadcast mode hides, outside the page: the mode is the window's, not the page's.
      h("p", { "data-testid": "sensitive" }, "Reach ada@example.com at 203.0.113.7"),
      h("output", { "data-testid": "path" }, path),
    ),
    now.open &&
      h(
        "div",
        { className: "fixed inset-x-0 top-[52px] bottom-0 z-20 flex bg-background" },
        h(
          Suspense,
          { fallback: h("p", { role: "status" }, "Opening…") },
          h(SettingsPage, {
            key: now.target,
            initialPage: now.target,
            project,
            session: "harness-session",
            sessionTitle: "Harness",
            agent: ["agent"],
            sections,
            close: () => change({ open: false, closes: state.closes + 1 }),
            openSession: (id: string) => change({ sessions: [...state.sessions, id] }),
            openWorkflows: () => change({ workflows: state.workflows + 1 }),
          }),
        ),
      ),
  );
}

const rootRoute = createRootRoute({ component: Harness });
const router = createRouter({
  routeTree: rootRoute.addChildren([
    createRoute({ getParentRoute: () => rootRoute, path: "/" }),
    createRoute({ getParentRoute: () => rootRoute, path: "/welcome" }),
  ]),
  history: createMemoryHistory({ initialEntries: ["/"] }),
});

const harness: SettingsHarness = {
  open: (target) => change({ open: true, target }),
  state: () => ({ ...state, path: router.state.location.pathname }),
};
(window as unknown as { settingsHarness: SettingsHarness }).settingsHarness = harness;

const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
createRoot(document.getElementById("root")!).render(
  h(
    StrictMode,
    null,
    // The app registers its own router's type; this one has the same provider and two routes.
    h(QueryClientProvider, { client }, h(RouterProvider, { router: router as never })),
  ),
);
