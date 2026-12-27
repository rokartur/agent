import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { useState } from "react";
import { LinkQuestionBody, linkQuestion } from "../../src/desktop-shell";
import type { EverythingPlan } from "../../src/update-everything";
import { UpdateEverythingFace } from "../../src/update-everything-dialog";
import { RecordingFace, SourceList, SourceNotes } from "../../src/window-snapshot-dialogs";
import { sourceOptions } from "../../src/window-snapshot-model";

const none = () => {};
const sources = {
  windows: ["Notes", "Safari"].map((label, index) => ({ id: index + 1, app: label, title: "", label })),
  devices: [],
  notes: [],
};
const hint = {
  pane: "screen_recording" as const,
  text: "Allow Screen Recording for Agent to capture pictures and recordings of windows.",
};
const question = linkQuestion({
  kind: "missing-repository",
  repository: { host: "github.com", path: "example/widgets", url: "https://github.com/example/widgets" },
  destination: "~/widgets",
});
const plan: EverythingPlan = {
  machines: [
    {
      id: "local",
      label: "This computer",
      items: [
        { id: "provider:codex", kind: "provider", machine: "local", name: "@openai/codex", from: "0.90.0", to: "0.91.0" },
        { id: "app", kind: "app", machine: "local", name: "Agent", from: "0.1.149", to: "0.1.150" },
      ],
    },
    {
      id: "studio",
      label: "Studio",
      items: [{ id: "agent:studio", kind: "agent", machine: "studio", name: "agent", from: "0.1.149", to: null }],
    },
  ],
  skipped: [{ label: "box", reason: "Not connected." }],
};

type Shown = "question" | "window" | "recording" | "saving" | "ready" | "ended";

export default () => {
  const [shown, setShown] = useState<Shown | null>(null);
  const close = () => setShown(null);
  const record = shown === "recording" || shown === "saving";
  return (
    <div style={{ padding: 24, display: "flex", gap: 8 }}>
      {(["question", "window", "recording", "saving", "ready", "ended"] as const).map((name) => (
        <Button key={name} onClick={() => setShown(name)}>
          {name}
        </Button>
      ))}
      <Dialog open={shown === "question"} onOpenChange={close}>
        <DialogPopup className="w-[30rem] max-w-[94vw]">
          <DialogHeader title={question.title} />
          <DialogBody>
            <LinkQuestionBody body={question.body} actions={question.actions} onAnswer={none} />
          </DialogBody>
        </DialogPopup>
      </Dialog>
      <Dialog open={shown === "window"} onOpenChange={close}>
        <DialogPopup>
          <DialogHeader
            title="Attach a window snapshot"
            description="Choose a window to attach its picture and accessible text."
          />
          <DialogBody>
            <div className="flex flex-col gap-2">
              <SourceList options={sourceOptions(sources, "windows")} empty="" busy="" onPick={none} />
              <SourceNotes hint={hint} notes={[]} onSettings={none} />
            </div>
          </DialogBody>
        </DialogPopup>
      </Dialog>
      <Dialog open={record} onOpenChange={close}>
        <DialogPopup>
          <DialogHeader
            title="Record a window"
            description="Choose what to record. The recording is attached to this message when you stop it."
          />
          <DialogBody>
            <div className="flex flex-col gap-2">
              <RecordingFace name="Notes" elapsed={65} limit={180} saving={shown === "saving"} onStop={none} onDiscard={none} />
            </div>
          </DialogBody>
        </DialogPopup>
      </Dialog>
      <UpdateEverythingFace
        open={shown === "ready" || shown === "ended"}
        phase={shown === "ended" ? "ended" : "ready"}
        plan={plan}
        progress={
          shown === "ended"
            ? {
                "provider:codex": { status: "failed", detail: "npm is missing." },
                app: { status: "done", detail: "Ready. Restarts last." },
                "agent:studio": { status: "done", detail: "" },
              }
            : {}
        }
        asked={null}
        countdown={null}
        failure=""
        onAnswer={async () => {}}
        onClose={close}
        onUpdate={none}
        onRetry={none}
        onLater={none}
        onRestart={none}
      />
    </div>
  );
};
