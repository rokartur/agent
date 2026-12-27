import { Button } from "@rokartur/ui/button";
import { useState } from "react";
import type { Definition, Run, Settings } from "../../src/automations-ipc";
import { WorkflowsFace, type Pick, type WorkflowTab } from "../../src/automations-workflows";
import data from "./automations.json";

const none = () => {};

/** `WorkflowsPage` of automations-workflows.tsx, with what it reads given to it. */
export default () => {
  const [tab, setTab] = useState<WorkflowTab>("needs");
  const [pick, setPick] = useState<Pick | null>(null);
  return (
    <div style={{ height: "100vh", display: "flex", flexDirection: "column" }}>
      <section className="automations-page min-h-0 flex-1 overflow-y-auto bg-background outline-none">
        <div className="automations-column">
          <header className="flex flex-wrap items-center gap-x-3 gap-y-2">
            <div className="min-w-0 flex-1">
              <h1 className="truncate text-base font-medium">Workflows</h1>
              <p className="truncate text-xs text-secondary">
                Saved scripts that run several agents in order, each run in a session of its own
              </p>
            </div>
            <Button variant="secondary" size="sm">
              Done
            </Button>
          </header>
          <WorkflowsFace
            settings={data.view.settings as Settings}
            runs={data.runs as unknown as Run[]}
            definitions={data.definitions as Definition[]}
            tab={tab}
            selected="asked"
            pick={pick}
            now={Date.now()}
            onTab={setTab}
            onSelect={none}
            onPick={setPick}
            onAnswer={none}
            onResume={none}
            onCancel={none}
            onOpenSession={none}
            onToggleLinked={none}
            onTurnOn={none}
            onImport={none}
            onNew={none}
            onEdit={none}
            onStart={none}
            onDelete={none}
          />
        </div>
      </section>
    </div>
  );
};
