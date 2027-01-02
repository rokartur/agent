import { Button } from "@rokartur/ui/button";
import { AlertDialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { invoke } from "@tauri-apps/api/core";
import { useState } from "react";
import { notify } from "./add-project-toasts";
import { visibleScript } from "./desktop-prompt-link";
import { useTranslation } from "./internationalization";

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

/** Ends the worktree of a thread, once what is lost with it was shown in `dialog`. */
export function useFinish(id: string, onRemoved: (repo: string) => void) {
  const t = useTranslation();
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
        if (data.notice) notify({ type: "warning", title: t("Worktree removed"), description: data.notice });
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
  const dialog = (
    <AlertDialog
      open={!!preview}
      onOpenChange={(open) => {
        if (!open && !pending) setPreview(undefined);
      }}
    >
      <DialogPopup>
        <DialogHeader
          title={preview?.merge ? t("Merge and remove worktree?") : t("Discard worktree?")}
          description={
            preview && preview.data.threads > 1
              ? t("This removes the checkout and archives all {count} threads using it.", {
                  count: preview.data.threads,
                })
              : t("This removes the checkout and archives this thread.")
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
                  {t("Changes that will be lost")}
                  <pre
                    tabIndex={0}
                    role="group"
                    aria-label={t("Changes that will be lost")}
                    className="max-h-28 overflow-auto text-xs"
                  >
                    {preview.data.risk.join("\n")}
                  </pre>
                </div>
              )}
              {preview.data.ignored.length > 0 && (
                <div>
                  {t("Ignored files that will be deleted")}
                  <pre
                    tabIndex={0}
                    role="group"
                    aria-label={t("Ignored files that will be deleted")}
                    className="max-h-28 overflow-auto text-xs"
                  >
                    {preview.data.ignored.join("\n")}
                  </pre>
                </div>
              )}
              {preview.data.cleanup && (
                <div>
                  {t("Run this cleanup script from {file}", { file: preview.data.file ?? "" })}
                  <pre
                    tabIndex={0}
                    role="group"
                    aria-label={t("Cleanup script")}
                    className="max-h-40 overflow-auto rounded bg-background p-2 text-xs"
                  >
                    {visibleScript(preview.data.cleanup)}
                  </pre>
                </div>
              )}
              <div className="flex justify-end gap-2">
                <Button variant="ghost" disabled={pending} onClick={() => setPreview(undefined)}>
                  {t("Cancel")}
                </Button>
                <Button disabled={pending} onClick={confirm}>
                  {preview.merge ? t("Merge and remove") : t("Discard and remove")}
                </Button>
              </div>
            </div>
          )}
        </DialogBody>
      </DialogPopup>
    </AlertDialog>
  );
  return { finish, pending, error, forget: () => setError(""), dialog };
}
