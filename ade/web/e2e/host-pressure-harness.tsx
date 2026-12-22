// Feed samples to the actual popover without exhausting physical resources.
import "../src/index.css";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { useState } from "react";
import { createRoot } from "react-dom/client";
import { HostWarnings } from "../src/host-pressure";
import type { ThreadRow } from "../src/sidebar-model";
import type { PressureNotice } from "../src/diagnostics-bindings";

const client = new QueryClient({ defaultOptions: { queries: { enabled: false } } });
function Page() {
  const [stopped, setStopped] = useState("Ready");
  const [notices, setNotices] = useState<PressureNotice[]>([{ kind: "memory", since: 100 }]);
  window.showPressure = setNotices;
  const agents = [{ session: "t", turn: "turn1", bytes: 1024 * 1024 * 200, cpu: 90 }];
  return (
    <main className="p-8">
      <HostWarnings
        local={{ notices, agents }}
        rows={[{ id: "t", title: "Pears" } as ThreadRow]}
        stop={(row, turn) => setStopped(row.id + " · " + turn)}
      />
      <output>{stopped}</output>
    </main>
  );
}
createRoot(document.getElementById("root")!).render(
  <QueryClientProvider client={client}>
    <Page />
  </QueryClientProvider>,
);
