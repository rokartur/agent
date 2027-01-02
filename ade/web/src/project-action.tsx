import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { useQueryClient } from "@tanstack/react-query";
import { useRef, useState } from "react";
import { visibleScript } from "./desktop-prompt-link";
import { useTranslation } from "./internationalization";
import { previewUrl, type ProjectCommand } from "./project-script";

export function ProjectActionDialog({
  request,
  close,
  run,
}: {
  request: ProjectCommand;
  close: () => void;
  /** Runs the script, and opens the page `preview` once it does; what it rejects with shows here. */
  run: (preview: string | undefined) => Promise<void>;
}) {
  const t = useTranslation();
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
      await run(showPreview ? url : undefined);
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
      <DialogPopup size="lg">
        <DialogHeader
          title={t("Run {name}?", { name: action.name })}
          description={t("From {source} in {project}", { source: action.source, project: session.project })}
        />
        <DialogBody>
          <div className="flex flex-col gap-3 text-sm">
            <p>
              {t("Review the command first. It will run with your permissions in")}{" "}
              <span className="font-mono break-all">{session.cwd}</span>.
            </p>
            <pre className="max-h-72 overflow-auto rounded-control border border-border bg-surface-muted p-3 font-mono text-xs whitespace-pre-wrap select-text">
              {visibleScript(action.command)}
            </pre>
            {url && (
              <label className="flex items-center gap-2 break-all">
                <input
                  type="checkbox"
                  checked={showPreview}
                  onChange={(event) => setShowPreview(event.target.checked)}
                />
                {t("Open preview at {url}", { url })}
              </label>
            )}
            {problem && (
              <p role="alert" className="text-danger">
                {problem}
              </p>
            )}
            <div className="flex justify-end gap-2">
              <Button size="sm" variant="ghost" disabled={busy} onClick={close}>
                {t("Cancel")}
              </Button>
              <Button size="sm" disabled={busy} onClick={() => void confirm()}>
                {busy ? t("Checking script…") : t("Run in terminal")}
              </Button>
            </div>
          </div>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}
