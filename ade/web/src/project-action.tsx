import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { useQueryClient } from "@tanstack/react-query";
import { useRef, useState } from "react";
import { visibleScript } from "./desktop-prompt-link";
import type { SessionInfo } from "./ipc";
import { prepareCommandTerminal } from "./terminal-view";
import { worktreeActionCommand } from "./worktrees-ipc";
import type { Action } from "./worktrees";

export type ProjectCommand = { session: SessionInfo; action: Action };

export function ProjectActionDialog({
  request,
  preview,
  close,
  run,
}: {
  request: ProjectCommand;
  preview: (url: string) => void;
  close: () => void;
  run: (terminal: string) => void;
}) {
  const { session, action } = request;
  const url = previewUrl(action.preview_url);
  const [showPreview, setShowPreview] = useState(!!action.auto_open_preview);
  const client = useQueryClient();
  const [problem, setProblem] = useState("");
  const [busy, setBusy] = useState(false);
  const started = useRef(false);
  const confirm = async () => {
    if (started.current) return;
    started.current = true;
    setBusy(true);
    setProblem("");
    try {
      const command = await worktreeActionCommand(session.id, session.cwd, action);
      const terminal = session.id + "-" + crypto.randomUUID().replaceAll("-", "");
      prepareCommandTerminal(
        terminal,
        session.cwd,
        command,
        action.stop_on_settle ? action.id : undefined,
        url && showPreview ? () => preview(url) : undefined,
      );
      run(terminal);
    } catch (reason) {
      setProblem(String(reason));
      void client.invalidateQueries({ queryKey: ["worktree-actions", session.project] });
      started.current = false;
      setBusy(false);
    }
  };
  return (
    <Dialog
      open
      onOpenChange={(shown) => {
        if (!shown && !busy) close();
      }}
    >
      <DialogPopup className="w-[36rem] max-w-[94vw]">
        <DialogHeader
          title={"Run " + action.name + "?"}
          description={"From " + action.source + " in " + session.project}
        />
        <DialogBody>
          <div className="flex flex-col gap-3 text-sm">
            <p>
              Review the command first. It will run with your permissions in{" "}
              <span className="font-mono break-all">{session.cwd}</span>.
            </p>
            <pre className="max-h-72 overflow-auto rounded-md border border-border p-3 font-mono text-xs whitespace-pre-wrap select-text">
              {visibleScript(action.command)}
            </pre>
            {url && (
              <label className="flex items-center gap-2 break-all">
                <input
                  type="checkbox"
                  checked={showPreview}
                  onChange={(event) => setShowPreview(event.target.checked)}
                />
                Open preview at {url}
              </label>
            )}
            {problem && (
              <p role="alert" className="text-danger">
                {problem}
              </p>
            )}
            <div className="flex justify-end gap-2">
              <Button size="sm" variant="ghost" disabled={busy} onClick={close}>
                Cancel
              </Button>
              <Button size="sm" disabled={busy} onClick={() => void confirm()}>
                {busy ? "Checking script…" : "Run in terminal"}
              </Button>
            </div>
          </div>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

function previewUrl(raw: string | null | undefined) {
  if (!raw) return;
  try {
    const url = new URL(raw);
    if (["http:", "https:"].includes(url.protocol) && !url.username && !url.password) return url.href;
  } catch {
    return;
  }
}
