// A picture in the thread and the viewer it opens in, with zoom.
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { useCallback, useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent } from "react";
import { dataUrlParts, nextZoom } from "./media";
import { Icon } from "./icon";
import { translate, useTranslation } from "./internationalization";
import { ease, ms, play, still } from "./motion";

/** A picture as a PNG for the clipboard, which takes no other image type. */
async function pngBlob(dataUrl: string) {
  const parts = dataUrlParts(dataUrl);
  if (!parts) throw new Error("not a stored picture");
  const source = new Blob([parts.bytes], { type: parts.mime });
  if (parts.mime === "image/png") return source;
  const bitmap = await createImageBitmap(source);
  const canvas = document.createElement("canvas");
  canvas.width = bitmap.width;
  canvas.height = bitmap.height;
  canvas.getContext("2d")?.drawImage(bitmap, 0, 0);
  bitmap.close();
  const blob = await new Promise<Blob | null>((taken) => canvas.toBlob(taken, "image/png"));
  if (!blob) throw new Error("no picture");
  return blob;
}

export async function copyImage(dataUrl: string) {
  // WebKit writes only during the click: the picture is handed over as a promise.
  await navigator.clipboard.write([new ClipboardItem({ "image/png": pngBlob(dataUrl) })]);
  return translate("Copied the image.");
}

/** A short line under an attachment after one of its actions, gone again after a few seconds. */
export function useNotice() {
  const [notice, setNotice] = useState("");
  useEffect(() => {
    if (!notice) return;
    const timer = setTimeout(() => setNotice(""), 4000);
    return () => clearTimeout(timer);
  }, [notice]);
  /** Shows what `action` resolves with, or why it failed. */
  const report = (action: Promise<string>) => {
    action.then(setNotice, (error: unknown) => setNotice(error instanceof Error ? error.message : String(error)));
  };
  return { notice, report };
}

const zoomButton =
  "inline-flex size-7 items-center justify-center rounded-md text-secondary hover:bg-surface-muted hover:text-foreground disabled:opacity-40";

/** The controls of the picture viewer. */
export function ViewerBar({
  zoom,
  onZoom,
  onCopy,
}: {
  zoom: number;
  onZoom: (zoom: number) => void;
  onCopy?: () => void;
}) {
  const t = useTranslation();
  return (
    <div role="toolbar" aria-label={t("Image viewer")} className="flex items-center gap-1 text-xs text-secondary">
      <button
        type="button"
        aria-label={t("Zoom out")}
        title={`${t("Zoom out")} (-)`}
        disabled={nextZoom(zoom, -1) === zoom}
        onClick={() => onZoom(nextZoom(zoom, -1))}
        className={zoomButton}
      >
        <Icon name="zoom-out" className="size-4" />
      </button>
      <span role="status" className="w-12 text-center tabular-nums">
        {Math.round(zoom * 100)}%
      </span>
      <button
        type="button"
        aria-label={t("Zoom in")}
        title={`${t("Zoom in")} (+)`}
        disabled={nextZoom(zoom, 1) === zoom}
        onClick={() => onZoom(nextZoom(zoom, 1))}
        className={zoomButton}
      >
        <Icon name="zoom-in" className="size-4" />
      </button>
      <Button variant="ghost" size="sm" disabled={zoom === 1} onClick={() => onZoom(1)}>
        {t("Fit")}
      </Button>
      {onCopy && (
        <Button variant="ghost" size="sm" onClick={onCopy}>
          {t("Copy image")}
        </Button>
      )}
    </div>
  );
}

/** The picture `shown` is a larger view of, when it is wholly in sight in the page. */
function thumbnailOf(shown: HTMLImageElement) {
  const src = shown.getAttribute("src");
  const popup = popupOf(shown);
  return [...document.images].find(
    (image) => image.getAttribute("src") === src && !popup.contains(image) && isInSight(image),
  );
}

const popupOf = (shown: HTMLElement) => shown.closest<HTMLElement>('[role="dialog"]')!;

function isInSight(node: Element) {
  const box = node.getBoundingClientRect();
  if (!box.width || !box.height) return false;
  for (let over = node.parentElement; over; over = over.parentElement) {
    if (getComputedStyle(over).overflowY === "visible") continue;
    const view = over.getBoundingClientRect();
    if (box.top < view.top - 1 || box.bottom > view.bottom + 1) return false;
  }
  return true;
}

/** The poses of a picture of the viewer's size at its thumbnail and in the viewer, whose window may still be growing. */
function posesOf(shown: HTMLImageElement, thumbnail: HTMLImageElement) {
  const popup = popupOf(shown);
  const [frame, box, small] = [popup, shown, thumbnail].map((node) => node.getBoundingClientRect());
  const grown = frame.width / popup.offsetWidth;
  const [width, height] = [box.width / grown, box.height / grown];
  const left = popup.offsetLeft + (box.left - frame.left) / grown;
  const top = popup.offsetTop + (box.top - frame.top) / grown;
  // The thumbnail covers its box, so it may show the middle of the picture only.
  const scale = Math.max(small.width / width, small.height / height);
  const [x, y] = [(width - small.width / scale) / 2, (height - small.height / scale) / 2];
  let round: Element = thumbnail;
  while (parseFloat(getComputedStyle(round).borderRadius) === 0 && round.parentElement) round = round.parentElement;
  const radius = parseFloat(getComputedStyle(round).borderRadius) / scale;
  return {
    size: { width, height },
    small: {
      transform: `translate(${small.left - x * scale}px, ${small.top - y * scale}px) scale(${scale})`,
      clipPath: `inset(${y}px ${x}px round ${radius}px)`,
    },
    large: { transform: `translate(${left}px, ${top}px) scale(1)`, clipPath: "inset(0px 0px round 6px)" },
  };
}

/** A copy of the picture goes from its thumbnail to the viewer and back, over the window of the viewer. */
function useFlight() {
  const copy = useRef<HTMLImageElement | null>(null);
  const fly = (shown: HTMLImageElement, back: boolean) => {
    const thumbnail = still() || !("showPopover" in shown) ? undefined : thumbnailOf(shown);
    if (!thumbnail) {
      copy.current?.remove();
      return;
    }
    const { size, small, large } = posesOf(shown, thumbnail);
    let from = back ? large : small;
    if (copy.current) {
      const { transform, clipPath } = getComputedStyle(copy.current);
      from = { transform, clipPath };
      copy.current.remove();
    }
    const flying = shown.cloneNode() as HTMLImageElement;
    copy.current = flying;
    flying.alt = "";
    flying.popover = "manual";
    flying.className = "";
    flying.style.cssText = `position:fixed;inset:0 auto auto 0;width:${size.width}px;height:${size.height}px;max-width:none;max-height:none;margin:0;padding:0;border:0;background:none;transform-origin:0 0;pointer-events:none`;
    document.body.append(flying);
    flying.showPopover();
    shown.style.visibility = "hidden";
    const flight = play(flying, [from, back ? small : large], {
      duration: back ? ms.spring : ms.considered,
      ease: back ? ease.exit : ease.enter,
    })!;
    flight.onfinish = () => {
      if (!back) shown.style.visibility = "";
      flying.remove();
      copy.current = null;
    };
  };
  return fly;
}

/** A picture over the window: fitted at first, up to eight times larger with `+`, back with `-` and `0`. */
export function Lightbox({ src, name, onClose }: { src: string; name: string; onClose: () => void }) {
  const [open, setOpen] = useState(true);
  const closed = useRef(onClose);
  closed.current = onClose;
  useEffect(() => {
    if (open) return;
    // The dialog and the picture are on their way out until then.
    const timer = setTimeout(() => closed.current(), still() ? 0 : ms.spring);
    return () => clearTimeout(timer);
  }, [open]);
  const picture = useRef<HTMLImageElement>(null);
  const fly = useFlight();
  const [zoom, setZoom] = useState(1);
  /** The size the picture has when it fits, which the zoom multiplies. */
  const [fit, setFit] = useState<{ width: number; height: number } | null>(null);
  const t = useTranslation();
  const { notice, report } = useNotice();
  const viewport = useRef<HTMLDivElement>(null);
  const anchor = useRef<{ x: number; y: number; offsetX: number; offsetY: number } | null>(null);
  const drag = useRef<{ id: number; x: number; y: number; left: number; top: number } | null>(null);
  const moved = useRef(false);
  const [dragging, setDragging] = useState(false);
  const changeZoom = useCallback(
    (value: number, point?: { clientX: number; clientY: number }) => {
      const view = viewport.current;
      const next = Math.min(8, Math.max(1, value));
      if (!view || next === zoom) return;
      const bounds = view.getBoundingClientRect();
      const offsetX = point ? point.clientX - bounds.left : view.clientWidth / 2;
      const offsetY = point ? point.clientY - bounds.top : view.clientHeight / 2;
      anchor.current = {
        x: (view.scrollLeft + offsetX) / zoom,
        y: (view.scrollTop + offsetY) / zoom,
        offsetX,
        offsetY,
      };
      setZoom(next);
    },
    [zoom],
  );
  useLayoutEffect(() => {
    const view = viewport.current;
    const saved = anchor.current;
    if (view && saved) view.scrollTo(saved.x * zoom - saved.offsetX, saved.y * zoom - saved.offsetY);
    anchor.current = null;
  }, [zoom]);
  useEffect(() => {
    const view = viewport.current;
    if (!view) return;
    const wheel = (event: WheelEvent) => {
      if (!event.ctrlKey) return;
      event.preventDefault();
      const unit = event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? view.clientHeight : 1;
      changeZoom(zoom * Math.exp((-event.deltaY * unit) / 100), event);
    };
    view.addEventListener("wheel", wheel, { passive: false });
    return () => view.removeEventListener("wheel", wheel);
  }, [zoom, changeZoom]);
  useEffect(() => {
    const resize = () => setZoom(1);
    window.addEventListener("resize", resize);
    return () => window.removeEventListener("resize", resize);
  }, []);
  const cancelDrag = () => {
    drag.current = null;
    setDragging(false);
  };
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.metaKey || event.ctrlKey || event.altKey) return;
    const next =
      event.key === "+" || event.key === "="
        ? nextZoom(zoom, 1)
        : event.key === "-"
          ? nextZoom(zoom, -1)
          : event.key === "0"
            ? 1
            : null;
    if (next === null) return;
    event.preventDefault();
    changeZoom(next);
  };
  const zoomed = zoom > 1 && fit !== null;
  const scale = fit ? Math.min(1, (window.innerWidth * 0.92) / fit.width, (window.innerHeight * 0.76) / fit.height) : 1;
  return (
    <Dialog
      open={open}
      onOpenChange={(next) => {
        if (next || !open) return;
        if (zoom === 1 && picture.current) fly(picture.current, true);
        setOpen(false);
      }}
    >
      {/* On the dialog itself, so the keys zoom wherever its focus is, also right after it opens. */}
      <DialogPopup className="h-[94vh] w-[96vw] max-w-[96vw]" onKeyDown={onKeyDown}>
        <DialogHeader title={name} />
        <DialogBody>
          <div className="flex h-full flex-col items-center justify-center gap-2">
            <ViewerBar zoom={zoom} onZoom={changeZoom} onCopy={() => report(copyImage(src))} />
            {notice && (
              <p role="status" className="text-xs text-secondary">
                {notice}
              </p>
            )}
            <div
              ref={viewport}
              role="region"
              aria-description={t("Click or press Enter to toggle zoom. Pinch or Ctrl+scroll to zoom. Drag to pan.")}
              onClick={(event) => {
                if (moved.current || event.detail > 1) return;
                changeZoom(zoom > 1 ? 1 : 2, event);
              }}
              onKeyDown={(event) => {
                if (event.ctrlKey || event.metaKey || event.altKey || !["Enter", " "].includes(event.key)) return;
                event.preventDefault();
                if (!event.repeat) changeZoom(zoom > 1 ? 1 : 2);
              }}
              onPointerDown={(event) => {
                moved.current = false;
                if (zoom <= 1 || event.button !== 0 || event.pointerType !== "mouse") return;
                const view = event.currentTarget;
                const bounds = view.getBoundingClientRect();
                if (event.clientX - bounds.left >= view.clientWidth || event.clientY - bounds.top >= view.clientHeight)
                  return;
                drag.current = {
                  id: event.pointerId,
                  x: event.clientX,
                  y: event.clientY,
                  left: view.scrollLeft,
                  top: view.scrollTop,
                };
                view.setPointerCapture(event.pointerId);
                setDragging(true);
              }}
              onPointerMove={(event) => {
                const start = drag.current;
                if (!start || start.id !== event.pointerId) return;
                const x = event.clientX - start.x;
                const y = event.clientY - start.y;
                if (Math.hypot(x, y) > 4) moved.current = true;
                event.currentTarget.scrollTo(start.left - x, start.top - y);
              }}
              onLostPointerCapture={cancelDrag}
              onPointerCancel={cancelDrag}
              onPointerUp={cancelDrag}
              style={{ cursor: !zoomed ? "zoom-in" : dragging ? "grabbing" : "grab" }}
              tabIndex={0}
              aria-label={t("{name}, zoomable image", { name })}
              className="mx-auto max-h-[76vh] max-w-[92vw] overflow-auto overscroll-contain rounded-control [--focus-outline-offset:-2px]"
            >
              <img
                ref={picture}
                draggable={false}
                src={src}
                alt={name}
                onLoad={(event) => {
                  const shown = event.currentTarget;
                  if (open) fly(shown, false);
                  setFit({ width: shown.naturalWidth, height: shown.naturalHeight });
                }}
                className={zoomed ? "block max-w-none" : "block max-h-[76vh] max-w-full object-contain"}
                style={
                  zoomed && fit ? { width: fit.width * scale * zoom, height: fit.height * scale * zoom } : undefined
                }
              />
            </div>
          </div>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

/** A picture an agent sent, or any picture given as a `data:` URL: click to view it large. */
export function MediaImage({ src, name = "image.png", className }: { src: string; name?: string; className?: string }) {
  const t = useTranslation();
  const [open, setOpen] = useState(false);
  return (
    <>
      <button type="button" aria-label={t("Open {name}", { name })} onClick={() => setOpen(true)}>
        <img src={src} alt={name} className={className ?? "max-h-[360px] max-w-[480px] rounded-control"} />
      </button>
      {open && <Lightbox src={src} name={name} onClose={() => setOpen(false)} />}
    </>
  );
}
