import { HostQueueList } from "../../src/host-queue";
import type { UpdateState } from "../../src/update-ipc";
import { pillView } from "../../src/update-model";
import { UpdatePanel, UpdatePillFace } from "../../src/update-pill";
import "../../src/composer-editor.css";

const update = (status: UpdateState["status"], more: Partial<UpdateState> = {}): UpdateState => ({
  status,
  channel: "latest",
  current_version: "0.1.149",
  available_version: "0.1.150",
  downloaded_version: null,
  release_notes: [],
  omitted_release_count: 0,
  download_percent: null,
  checked_at: null,
  message: null,
  error_step: null,
  refused: false,
  can_retry: false,
  not_applied_version: null,
  rolled_back_from: null,
  revision: 0,
  ...more,
});
const ready = update("downloaded", { downloaded_version: "0.1.150" });
const notes = [
  { version: "0.1.150", body: "The sidebar is faster.\nLists of thousands scroll." },
  { version: "0.1.149", body: "" },
];
const updates: [UpdateState, number | null][] = [
  [update("available", { release_notes: notes, omitted_release_count: 2 }), null],
  [ready, null],
  [ready, 4],
  [
    update("error", {
      error_step: "verify",
      refused: true,
      can_retry: true,
      message: "The signature does not match. Agent kept 0.1.149.",
    }),
    null,
  ],
];
const message = (id: string, text: string, held: boolean, error: string) => ({ id, text, from: "Shortcuts", held, error });
const none = () => {};

export default () => (
  <div style={{ display: "flex", flexDirection: "column", alignItems: "flex-start", gap: 16, padding: 24 }}>
    <div style={{ width: 480 }}>
      <HostQueueList
        messages={[
          message("1", "Run the tests again and tell me which of them still fail", true, ""),
          message("2", "Then write the notes", false, "The session is archived."),
        ]}
        error=""
        onSend={none}
        onCancel={none}
      />
    </div>
    {updates.map(([state, countdown], at) => {
      const props = { state, view: pillView(state)!, countdown, failure: null, pending: false, onAction: none };
      return (
        <div key={at} className="text-sm" style={{ display: "flex", flexDirection: "column", alignItems: "flex-start", gap: 8 }}>
          <UpdatePillFace {...props} />
          <UpdatePanel {...props} onEverything={none} />
        </div>
      );
    })}
  </div>
);
