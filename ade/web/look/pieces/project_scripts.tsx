import { useState } from "react";
import { emptyForm, type ScriptView, type Snapshot } from "../../src/project-settings-model";
import { LayoutView, ScriptForm, ScriptList, SourcesView } from "../../src/project-settings-views";
import { ProjectMark } from "../../src/sidebar-row";
import type { ScriptStatus } from "../../src/worktrees";
import { ApprovalsView } from "../../src/worktrees.tsx";
import "../../src/sidebar.css";
import data from "./projects.json";

const none = () => {};

const snapshot: Snapshot = {
  kind: "repository",
  folder: "/work/site",
  project: "/work/site",
  revision: "f:00",
  sources: [
    { file: "t3.json", path: "/work/site/t3.json", state: "ok", detail: null, scripts: 2, reformats: false },
    {
      file: "agent.json",
      path: "/work/site/agent.json",
      state: "broken",
      detail: "agent.json is not valid JSON. Agent left it unchanged; fix it by hand, then reload.",
      scripts: 1,
      reformats: false,
    },
  ],
  scripts: data.scripts as ScriptView[],
  warnings: ['The action "x" has no command and is left out.'],
  max_scripts: 50,
  write_blocked: null,
  setup: { script: "bun install --frozen-lockfile\nbun run build", file: "t3.json", approved: true },
  cleanup: null,
  worktree: { shared: ["node_modules"], branch_prefix: "agent/", start_from: null, sparse: [], submodules: "none" },
  layout_error: null,
};

function Section({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <section className="flex flex-col gap-2">
      <h2 className="text-sm font-medium">{title}</h2>
      {children}
    </section>
  );
}

export default function Page() {
  const [adds, setAdds] = useState(false);
  const list = { scripts: snapshot.scripts, blocked: null, full: false, busy: false, onEdit: none, onDelete: none };
  const form = { form: emptyForm(), editing: null, mode: { kind: "add" } as const, problem: null, busy: false };
  return (
    <div style={{ padding: 24 }} className="flex flex-col gap-6">
      <details className="text-sm">
        <summary className="cursor-pointer">
          <span className="inline-flex items-center gap-2 align-middle">
            <ProjectMark label="site" icon={null} /> Project icon
          </span>
        </summary>
      </details>
      <Section title="Actions">
        <div className="flex flex-col gap-3">
          {adds ? (
            <ScriptForm {...form} onChange={none} onReview={none} onCancel={none} />
          ) : (
            <ScriptList {...list} onAdd={() => setAdds(true)} />
          )}
        </div>
      </Section>
      <Section title="Sources">
        <SourcesView snapshot={snapshot} />
      </Section>
      <Section title="Worktree layout">
        <LayoutView snapshot={snapshot} />
      </Section>
      <Section title="Scripts that run by themselves">
        <p className="text-sm text-secondary">
          Approving covers exactly the text shown. Change one byte and you are asked again.
        </p>
        <ApprovalsView scripts={data.approvals as ScriptStatus[]} onApprove={none} onRevoke={none} />
      </Section>
    </div>
  );
}
