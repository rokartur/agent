// The bots' pages and their panel without a host: its answers are the bots of `kept.ts`.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { useRef, type CSSProperties, type ReactNode } from "react";
import type { BotPlace } from "../../../src/bots-model";
import { BotsPages } from "../../../src/bots-page";
import { BotRooms, BotsPanel, useBotsInList } from "../../../src/bots-panel";
import { kept } from "./kept";

const { log: _, ...file } = kept(Date.now());
const answers: Record<string, unknown> = {
  bots_view: { ...file, sessions: [], imports: [], revision: 1 },
  bots_log: [],
  bots_shared: [],
  bots_options: [],
  bots_import_local: "",
  bots_import_prompt: "Export this conversation.",
  agents_on_path: [],
  projects_list: [],
  automations_view: { tasks: [], revision: 1 },
  automations_upcoming: [],
  automation_runs: [],
  sessions: [],
};
let last = 0;
Object.assign(window, {
  __TAURI_INTERNALS__: {
    invoke: async (command: string) => (command.startsWith("plugin:") ? ++last : (answers[command] ?? null)),
    transformCallback: () => ++last,
    metadata: { currentWindow: { label: "main" }, currentWebview: { label: "main" } },
  },
  __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener: () => {} },
});

const client = new QueryClient({ defaultOptions: { queries: { staleTime: Infinity, retry: false } } });
client.setQueryData(["bots"], answers.bots_view);
const nowhere = () => {};
const Client = ({ children }: { children: ReactNode }) => <QueryClientProvider client={client}>{children}</QueryClientProvider>;

export const Pages = ({ place }: { place: BotPlace }) => (
  <Client>
    <div style={{ display: "flex", height: "100vh" }}>
      <BotsPages place={place} go={nowhere} close={nowhere} openSession={nowhere} />
    </div>
  </Client>
);

function List() {
  const scroll = useRef<HTMLDivElement>(null);
  const bots = useBotsInList({ enabled: true, place: null, go: nowhere, openSession: nowhere, unread: false, query: "", hidden: new Set(), titleOf: () => undefined, onGiven: nowhere });
  return (
    <div
      ref={scroll}
      className="session-list"
      style={{ "--window-font": "system-ui", width: 256, height: "100vh", overflow: "auto", display: "block", background: "none", border: 0 } as CSSProperties}
    >
      <BotsPanel bots={bots} width={256} scroll={scroll} projects={false} query="" open={undefined} seen={null} />
      <BotRooms bots={bots} query="" now={Date.now()} />
      <hr className="bots-rule" />
    </div>
  );
}

export const Panel = ({ layout }: { layout: "faces" | "rows" }) => {
  localStorage.setItem("ade.bots.panel.v1", JSON.stringify({ layout }));
  return (
    <Client>
      <List />
    </Client>
  );
};
