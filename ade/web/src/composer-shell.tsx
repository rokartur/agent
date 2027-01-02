import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "./internationalization";
import { previewShell, runShell } from "./ipc";

type Review = Awaited<ReturnType<typeof previewShell>> & { finish: (confirmed: boolean) => void };

/** Hold the queue until the user reviews the exact command and directory on the live CLI connection. */
export function useShellReview(id: string) {
  const t = useTranslation();
  const [review, setReview] = useState<Review | null>(null);
  const pending = useRef<Review | null>(null);
  const mounted = useRef(false);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
      pending.current?.finish(false);
    };
  }, [id]);
  const ask = async (text: string) => {
    const preview = await previewShell(id, text);
    if (
      !mounted.current ||
      !preview.cwd ||
      !Number.isSafeInteger(preview.ticket) ||
      preview.command !== text.replace(/^!+/, "").trim() ||
      preview.keep !== !text.startsWith("!!")
    )
      throw new Error("The thread changed. Review the command again.");
    const confirmed = await new Promise<boolean>((resolve) => {
      const next = {
        ...preview,
        finish: (approved: boolean) => {
          if (pending.current !== next) return;
          pending.current = null;
          if (mounted.current) setReview(null);
          resolve(approved);
        },
      };
      pending.current = next;
      setReview(next);
    });
    if (!confirmed || !mounted.current)
      throw new Error("Command cancelled. Edit or remove it, or resume to review it again.");
    const result = await runShell(id, preview.ticket);
    if (result.started !== true)
      throw new Error("Check the thread before trying again. The command start was not confirmed.");
  };
  const dialog = review && (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open) review.finish(false);
      }}
    >
      <DialogPopup>
        <DialogHeader
          title={t("Run local command?")}
          description={
            review.keep
              ? t("The command and its output will be included in the next message to the model.")
              : t("The command and its output will stay out of the next message to the model.")
          }
        />
        <DialogBody>
          <div className="space-y-3">
            <div className="break-all text-sm text-secondary">
              {t("Working directory")} <code>{review.cwd}</code>
            </div>
            <pre
              dir="ltr"
              className="max-h-[45vh] overflow-auto rounded-md border p-3 whitespace-pre-wrap break-all select-text"
            >
              {review.command}
            </pre>
            <div className="flex justify-end gap-2">
              <Button variant="secondary" onClick={() => review.finish(false)}>
                {t("Cancel")}
              </Button>
              <Button
                variant="primary"
                onClick={(event) => {
                  if (event.isTrusted) review.finish(true);
                }}
              >
                {t("Run command")}
              </Button>
            </div>
          </div>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
  return { ask, dialog };
}
