import { Button } from "@rokartur/ui/button";
import { AlertDialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { invoke } from "@tauri-apps/api/core";
import { useState } from "react";
import { notify } from "./add-project-toasts";
import { visibleScript } from "./desktop-prompt-link";

type Approval = {
  path: string;
  branch: string;
  revision: string;
  risk: string[];
  ignored: string[];
  cleanup: string | null;
};
type Finish = Approval & {
  threads: number;
  repo: string;
  file: string | null;
  removed: boolean;
  notice: string | null;
};

export function ReviewFinish({
  id,
  busy,
  onRemoved,
}: {
  id: string;
  busy: boolean;
  onRemoved: (repo: string) => void;
}) {
  const [preview, setPreview] = useState<{ merge: boolean; data: Finish }>();
  const [pending, setPending] = useState(false);
  const [error, setError] = useState("");
  const finish = async (merge: boolean, confirmed: Approval | null = null) => {
    setError("");
    setPending(true);
    try {
      const data = await invoke<Finish>("worktree_finish", { id, merge, confirmed });
      if (data.removed) {
        setPreview(undefined);
        if (data.notice) notify({ type: "warning", title: "Worktree removed", description: data.notice });
        onRemoved(data.repo);
      } else setPreview({ merge, data });
    } catch (failure) {
      setPreview(undefined);
      setError(String(failure));
    } finally {
      setPending(false);
    }
  };
  const confirm = () => {
    if (!preview) return;
    const { path, branch, revision, risk, ignored, cleanup } = preview.data;
    void finish(preview.merge, { path, branch, revision, risk, ignored, cleanup });
  };
  return (
    <>
      <Button variant="ghost" size="sm" disabled={busy || pending} onClick={() => void finish(true)}>
        Merge worktree
      </Button>
      <Button variant="ghost" size="sm" disabled={busy || pending} onClick={() => void finish(false)}>
        Discard worktree
      </Button>
      {error && (
        <p role="alert" className="w-full break-words text-danger">
          {error}
        </p>
      )}
      <AlertDialog
        open={!!preview}
        onOpenChange={(open) => {
          if (!open && !pending) setPreview(undefined);
        }}
      >
        <DialogPopup className="max-w-lg">
          <DialogHeader
            title={preview?.merge ? "Merge and remove worktree?" : "Discard worktree?"}
            description={
              preview && preview.data.threads > 1
                ? `This removes the checkout and archives all ${preview.data.threads} threads using it.`
                : "This removes the checkout and archives this thread."
            }
          />
          <DialogBody>
            {preview && (
              <div className="flex flex-col gap-3 text-sm break-words">
                <code>
                  {preview.data.branch} · {preview.data.path}
                </code>
                {preview.data.notice && <p role="status">{preview.data.notice}</p>}
                {preview.data.risk.length > 0 && (
                  <div>
                    Changes that will be lost
                    <pre className="max-h-28 overflow-auto text-xs">{preview.data.risk.join("\n")}</pre>
                  </div>
                )}
                {preview.data.ignored.length > 0 && (
                  <div>
                    Ignored files that will be deleted
                    <pre className="max-h-28 overflow-auto text-xs">{preview.data.ignored.join("\n")}</pre>
                  </div>
                )}
                {preview.data.cleanup && (
                  <div>
                    Run this cleanup script from {preview.data.file}
                    <pre className="max-h-40 overflow-auto rounded bg-background p-2 text-xs">
                      {visibleScript(preview.data.cleanup)}
                    </pre>
                  </div>
                )}
                <div className="flex justify-end gap-2">
                  <Button variant="ghost" disabled={pending} onClick={() => setPreview(undefined)}>
                    Cancel
                  </Button>
                  <Button disabled={pending} onClick={confirm}>
                    {preview.merge ? "Merge and remove" : "Discard and remove"}
                  </Button>
                </div>
              </div>
            )}
          </DialogBody>
        </DialogPopup>
      </AlertDialog>
    </>
  );
}
