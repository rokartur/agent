import { translate, useTranslation } from "./internationalization";
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { useRef, useState, type PointerEvent } from "react";
import {
  captureArea,
  captureFile,
  commentFile,
  type BrowserComment,
  type CaptureArea,
  type CapturePoint,
} from "./browser-capture";
import { CommentVoice } from "./review-voice";

async function crop(image: HTMLImageElement, area: CaptureArea, name: string) {
  const canvas = document.createElement("canvas");
  const { x, y, width, height } = area;
  canvas.width = width;
  canvas.height = height;
  const painter = canvas.getContext("2d");
  if (!painter) throw new Error(translate("Cannot create the selected image."));
  painter.drawImage(image, x, y, width, height, 0, 0, width, height);
  const blob = await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, "image/png"));
  if (!blob) throw new Error(translate("Cannot save the selected image."));
  return new File([blob], name.replace(/\.png$/, "-area.png"), { type: "image/png" });
}

export function BrowserCommentDialog({
  context,
  onAttach,
  onCancel,
}: {
  context: BrowserComment;
  onAttach: (files: File[]) => void;
  onCancel: () => void;
}) {
  const t = useTranslation();
  const { shot, pick } = context;
  const [field, setField] = useState<HTMLTextAreaElement | null>(null);
  const [comment, setComment] = useState("");
  const [area, setArea] = useState<CaptureArea | null>(null);
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);
  const image = useRef<HTMLImageElement>(null);
  const drag = useRef<{ id: number; start: CapturePoint } | null>(null);
  const point = (event: PointerEvent<HTMLImageElement>) => {
    const box = event.currentTarget.getBoundingClientRect();
    return {
      x: ((event.clientX - box.left) * shot.width) / box.width,
      y: ((event.clientY - box.top) * shot.height) / box.height,
    };
  };
  const move = (event: PointerEvent<HTMLImageElement>) => {
    if (drag.current?.id !== event.pointerId) return;
    setArea(captureArea(drag.current.start, point(event), shot.width, shot.height));
  };
  const attach = async () => {
    if (saving || !image.current || (!pick && !area)) return;
    setSaving(true);
    try {
      const screenshot = area ? await crop(image.current, area, shot.name) : captureFile(shot);
      if (image.current) onAttach([commentFile(context, comment, area), screenshot]);
    } catch (reason) {
      setError(String(reason));
      setSaving(false);
    }
  };
  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open && !saving) onCancel();
      }}
    >
      <DialogPopup className="w-auto max-w-[min(94vw,60rem)]" initialFocus="content">
        <DialogHeader
          title={pick ? t("Comment on element") : t("Comment on area")}
          description={
            pick
              ? t("Attach the element details and this screenshot to your draft.")
              : t("Drag on the image to select the part to attach.")
          }
        />
        <DialogBody>
          <div className="flex flex-col gap-3">
            {pick && <code className="truncate text-xs">{pick.element.selector}</code>}
            <div className="relative mx-auto w-fit overflow-hidden rounded-control">
              <img
                ref={image}
                alt={t("Page preview")}
                draggable={false}
                src={"data:image/png;base64," + shot.data}
                className="block max-h-[50vh] max-w-full touch-none select-none"
                style={{ cursor: pick ? "default" : "crosshair" }}
                onPointerDown={(event) => {
                  if (pick || saving || event.button !== 0 || !event.isPrimary) return;
                  event.currentTarget.setPointerCapture(event.pointerId);
                  drag.current = { id: event.pointerId, start: point(event) };
                  setArea(null);
                }}
                onPointerMove={move}
                onPointerUp={(event) => {
                  if (drag.current?.id !== event.pointerId) return;
                  move(event);
                  drag.current = null;
                  field?.focus();
                }}
                onLostPointerCapture={(event) => {
                  if (drag.current?.id === event.pointerId) {
                    drag.current = null;
                    setArea(null);
                  }
                }}
              />
              {area && (
                <div
                  className="pointer-events-none absolute border-2 border-white ring-1 ring-black"
                  style={{
                    left: (area.x / shot.width) * 100 + "%",
                    top: (area.y / shot.height) * 100 + "%",
                    width: (area.width / shot.width) * 100 + "%",
                    height: (area.height / shot.height) * 100 + "%",
                    boxShadow: "0 0 0 100vmax rgb(0 0 0 / 45%)",
                  }}
                />
              )}
            </div>
            <textarea
              ref={setField}
              aria-label={t("Comment")}
              placeholder={t("Describe the change…")}
              value={comment}
              maxLength={4000}
              rows={2}
              className="field min-w-64 rounded-control border p-2 text-sm placeholder:text-muted"
              onChange={(event) => setComment(event.target.value)}
            />
            {error && (
              <span role="alert" className="text-sm text-danger">
                {error}
              </span>
            )}
            <div className="flex items-center gap-2">
              <CommentVoice field={field} />
              <span className="flex-1 text-xs text-secondary" aria-live="polite">
                {area && `${area.width} × ${area.height} px`}
              </span>
              <Button variant="ghost" size="sm" disabled={saving} onClick={onCancel}>
                {t("Cancel")}
              </Button>
              <Button size="sm" disabled={saving || (!pick && !area) || !comment.trim()} onClick={() => void attach()}>
                {t("Attach to draft")}
              </Button>
            </div>
          </div>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}
