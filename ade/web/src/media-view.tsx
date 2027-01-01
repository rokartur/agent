// An attachment as the thread shows it: a picture opens in a viewer with zoom, a recording plays in place, a video
// plays on request, any other file is a chip with its name. Each has the same context menu: copy, open, save.
import { Button } from "@rokartur/ui/button";
import { ContextMenuPanel, ContextMenuRoot, ContextMenuTrigger, type ContextMenuItem } from "@rokartur/ui/context-menu";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { useQuery } from "@tanstack/react-query";
import { useCallback, useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { claimPlayback } from "./audio";
import { AudioPlayerView } from "./audio-player";
import { attachmentPreview } from "./ipc";
import {
  attachmentActions,
  baseName,
  dataUrlParts,
  decodable,
  mediaKind,
  mimeFor,
  nextZoom,
  relativeMediaPath,
  type AttachmentAction,
} from "./media";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { mediaAttachment, mediaOpen, mediaSave } from "./media-ipc";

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

async function copyImage(dataUrl: string) {
  // WebKit writes only during the click: the picture is handed over as a promise.
  await navigator.clipboard.write([new ClipboardItem({ "image/png": pngBlob(dataUrl) })]);
  return "Copied the image.";
}

/** A short line under an attachment after one of its actions, gone again after a few seconds. */
function useNotice() {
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
  return (
    <div role="toolbar" aria-label="Image viewer" className="flex items-center gap-1 text-xs text-secondary">
      <Button
        size="icon-sm"
        variant="ghost"
        type="button"
        aria-label="Zoom out"
        title="Zoom out (-)"
        disabled={nextZoom(zoom, -1) === zoom}
        onClick={() => onZoom(nextZoom(zoom, -1))}
      >
        <Icon name="zoom-out" className="size-4" />
      </Button>
      <span role="status" className="w-12 text-center tabular-nums">
        {Math.round(zoom * 100)}%
      </span>
      <Button
        size="icon-sm"
        variant="ghost"
        type="button"
        aria-label="Zoom in"
        title="Zoom in (+)"
        disabled={nextZoom(zoom, 1) === zoom}
        onClick={() => onZoom(nextZoom(zoom, 1))}
      >
        <Icon name="zoom-in" className="size-4" />
      </Button>
      <Button variant="ghost" size="sm" disabled={zoom === 1} onClick={() => onZoom(1)}>
        Fit
      </Button>
      {onCopy && (
        <Button variant="ghost" size="sm" onClick={onCopy}>
          Copy image
        </Button>
      )}
    </div>
  );
}

/** A picture over the window: fitted at first, up to eight times larger with `+`, back with `-` and `0`. */
export function Lightbox({ src, name, onClose }: { src: string; name: string; onClose: () => void }) {
  const [zoom, setZoom] = useState(1);
  /** The size the picture has when it fits, which the zoom multiplies. */
  const [fit, setFit] = useState<{ width: number; height: number } | null>(null);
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
      open
      onOpenChange={(next) => {
        if (!next) onClose();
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
              aria-description="Click or press Enter to toggle zoom. Pinch or Ctrl+scroll to zoom. Drag to pan."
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
              aria-label={`${name}, zoomable image`}
              className="mx-auto max-h-[76vh] max-w-[92vw] overflow-auto overscroll-contain rounded-control [--focus-outline-offset:-2px]"
            >
              <img
                draggable={false}
                src={src}
                alt={name}
                onLoad={(event) => {
                  const shown = event.currentTarget;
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

/** A file that has no preview: its icon and name. */
export function FileChip({ name, icon, children }: { name: string; icon?: ReactNode; children?: ReactNode }) {
  return (
    <span className="inline-flex min-h-control-sm max-w-64 items-center gap-1.5 rounded-control bg-selected px-2 text-xs text-secondary has-[button]:pr-0.5">
      {icon ?? <Icon name="file" className="size-3.5 shrink-0" />}
      <span className="truncate" title={name}>
        {name}
      </span>
      {children}
    </span>
  );
}

/** A picture an agent sent, or any picture given as a `data:` URL: click to view it large. */
export function MediaImage({ src, name = "image.png", className }: { src: string; name?: string; className?: string }) {
  const t = useTranslation();
  const [open, setOpen] = useState(false);
  return (
    <>
      <button
        type="button"
        className="press rounded-control"
        aria-label={t("Open {name}", { name })}
        onClick={() => setOpen(true)}
      >
        <img src={src} alt={name} className={className ?? "max-h-[360px] max-w-[480px] rounded-control"} />
      </button>
      {open && <Lightbox src={src} name={name} onClose={() => setOpen(false)} />}
    </>
  );
}

/** A video attachment: a tile until it is asked for, then the player. Where the app's policy or the codec refuses the
 * file, the tile stays and offers the system's player. */
function VideoPreview({ name, path, onOpen }: { name: string; path: string; onOpen: () => void }) {
  const t = useTranslation();
  const [url, setUrl] = useState("");
  const [state, setState] = useState<"tile" | "loading" | "playing" | "refused">("tile");
  const release = useRef(() => {});
  useEffect(
    () => () => {
      release.current();
      if (url) URL.revokeObjectURL(url);
    },
    [url],
  );
  const load = () => {
    setState("loading");
    mediaAttachment(path).then(
      (bytes) => {
        setUrl(URL.createObjectURL(new Blob([bytes], { type: mimeFor(name) })));
        setState("playing");
      },
      () => setState("refused"),
    );
  };
  if (state === "playing" && url) {
    return (
      <video
        src={url}
        controls
        autoPlay
        aria-label={name}
        className="max-h-[360px] max-w-[480px] rounded-control bg-black"
        onPlay={(event) => {
          const video = event.currentTarget;
          release.current = claimPlayback(() => video.pause());
        }}
        onPause={() => release.current()}
        onError={() => setState("refused")}
      />
    );
  }
  return (
    <FileChip name={name} icon={<Icon name="clapperboard" className="size-3.5 shrink-0" />}>
      {state === "refused" ? (
        <>
          <span role="status">cannot be played here</span>
          <Button variant="ghost" size="xs" onClick={onOpen}>
            {t("Open")}
          </Button>
        </>
      ) : (
        <Button variant="ghost" size="xs" loading={state === "loading"} onClick={load}>
          Play
        </Button>
      )}
    </FileChip>
  );
}

function ImageThumb({ name, src }: { name: string; src: string }) {
  const t = useTranslation();
  const [open, setOpen] = useState(false);
  return (
    <>
      <button
        type="button"
        className="press rounded-control"
        aria-label={t("Open {name}", { name })}
        onClick={() => setOpen(true)}
      >
        <img src={src} alt={name} className="size-16 rounded-control object-cover" />
      </button>
      {open && <Lightbox src={src} name={name} onClose={() => setOpen(false)} />}
    </>
  );
}

/** An attachment of a sent prompt, by the path the app's store keeps it at. */
export function MediaAttachment({ path, cwd }: { path: string; cwd?: string }) {
  const t = useTranslation();
  const relative = relativeMediaPath(path, cwd);
  const name = baseName(path);
  const kind = mediaKind(name);
  // A picture the webview cannot draw (a HEIC photo) is a file with a name, not a broken thumbnail.
  const drawn = decodable(name);
  const { notice, report } = useNotice();
  // The same key as the thread used before, so a thumbnail already loaded is not asked for again.
  const preview = useQuery({
    queryKey: ["preview", path],
    queryFn: () => attachmentPreview(path),
    staleTime: Infinity,
    enabled: drawn,
  });
  const open = () => report(mediaOpen(path).then(() => ""));
  const run: Record<AttachmentAction, () => void> = {
    "copy-image": () =>
      report(preview.data ? copyImage(preview.data) : Promise.reject(new Error("The image is not loaded yet."))),
    "copy-full-path": () => report(navigator.clipboard.writeText(path).then(() => "Copied the path.")),
    "copy-relative-path": () =>
      relative && report(navigator.clipboard.writeText(relative).then(() => "Copied the relative path.")),
    "open-file": open,
    save: () => report(mediaSave(path).then((saved) => `Saved to ${saved}`)),
  };
  const items: ContextMenuItem[] = attachmentActions(name, undefined, relative).map((action) => ({
    id: action.id,
    label: t(action.label),
    disabled:
      action.id === "copy-image" &&
      (!preview.data ||
        typeof navigator === "undefined" ||
        !navigator.clipboard?.write ||
        typeof ClipboardItem === "undefined"),
    onSelect: run[action.id],
  }));
  const view =
    drawn && preview.data ? (
      <ImageThumb name={name} src={preview.data} />
    ) : kind === "audio" ? (
      <AudioPlayerView key={path} name={name} load={() => mediaAttachment(path)} />
    ) : kind === "video" ? (
      <VideoPreview name={name} path={path} onOpen={open} />
    ) : null;
  return (
    <ContextMenuRoot label={`${name} attachment`} items={items}>
      <ContextMenuTrigger className="flex max-w-full flex-col items-end gap-1">
        {view ? (
          // The trigger opens its menu on any click. A click on a picture, a player or the viewer they open is theirs
          // alone; the menu stays on the right click and the menu key. A plain file's chip opens the menu on a click.
          <div className="contents" onClick={(event) => event.stopPropagation()}>
            {view}
          </div>
        ) : (
          <FileChip name={name} />
        )}
        {notice && (
          <span role="status" className="text-xs text-secondary">
            {notice}
          </span>
        )}
      </ContextMenuTrigger>
      <ContextMenuPanel />
    </ContextMenuRoot>
  );
}
