import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { useQueryClient } from "@tanstack/react-query";
import { useRef, useState } from "react";
import type { SessionInfo } from "./ipc";
import { prepareCommandTerminal } from "./terminal-view";
import { worktreeActionCommand } from "./worktrees-ipc";
import type { Action } from "./worktrees";

export type ProjectCommand = { session: SessionInfo; action: Action };

export function ProjectActionDialog({
  request,
  close,
  run,
}: {
  request: ProjectCommand;
  close: () => void;
  run: (terminal: string) => void;
}) {
  const { session, action } = request;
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
      prepareCommandTerminal(terminal, session.cwd, command);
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
              {action.command}
            </pre>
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
