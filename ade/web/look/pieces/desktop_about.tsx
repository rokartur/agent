import { UpdateSettingsFace } from "../../src/update-settings";
import type { UpdateState } from "../../src/update-ipc";

const none = () => {};
const state = {
  status: "available",
  channel: "latest",
  current_version: "0.1.149",
  available_version: "0.1.150",
  revision: 1,
} as UpdateState;

/** `JumpChips` of palette.tsx, which keeps it to itself. */
const Chips = ({ field, names, chosen }: { field: string; names: string[]; chosen?: string }) => (
  <div role="group" aria-label={`Filter by ${field}`} className="flex flex-wrap gap-1 px-3 py-1">
    {names.map((name) => (
      <button
        key={name}
        aria-pressed={chosen === name}
        className="rounded px-2 py-1 text-xs text-secondary aria-pressed:bg-surface-muted aria-pressed:text-foreground"
      >
        {name}
      </button>
    ))}
  </div>
);

export default () => (
  <div style={{ padding: 24, width: 640 }}>
    <UpdateSettingsFace
      state={state}
      cli={{
        status: "failed",
        program: "/usr/local/bin/agent",
        version_before: "0.1.149",
        version_after: "0.1.149",
        output: ["agent 0.1.149", "Cannot reach GitHub to check for updates."],
        exit_code: 1,
        message: "agent update exited with 1: Cannot reach GitHub to check for updates.",
        revision: 4,
      }}
      now={0}
      pending={null}
      error="No update is downloaded yet."
      onCheck={none}
      onPickChannel={none}
      onConfirmChannel={none}
      onCancelChannel={none}
      onCli={none}
    />
    <div style={{ marginTop: 24 }}>
      <Chips field="status" names={["Idle", "Needs you", "Working"]} chosen="Working" />
      <Chips field="agent" names={["claude", "codex"]} />
    </div>
  </div>
);
