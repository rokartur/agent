// An attachment as the thread shows it: a picture opens in a viewer with zoom, a recording plays in place, a video
// plays on request, any other file is a chip with its name. Each has the same context menu: copy, open, save.
import { Button } from "@rokartur/ui/button";
import { ContextMenuPanel, ContextMenuRoot, ContextMenuTrigger, type ContextMenuItem } from "@rokartur/ui/context-menu";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { useQuery } from "@tanstack/react-query";
import { useEffect, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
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
  type AttachmentAction,
} from "./media";
import { IconFile, IconMovie, IconZoomIn, IconZoomOut } from "./media-icons";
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
  await navigator.clipboard.write([new ClipboardItem({ "image/png": await pngBlob(dataUrl) })]);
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
  return (
    <div role="toolbar" aria-label="Image viewer" className="flex items-center gap-1 text-xs text-secondary">
      <button
        type="button"
        aria-label="Zoom out"
        title="Zoom out (-)"
        disabled={nextZoom(zoom, -1) === zoom}
        onClick={() => onZoom(nextZoom(zoom, -1))}
        className={zoomButton}
      >
        <IconZoomOut className="size-4" />
      </button>
      <span role="status" className="w-12 text-center tabular-nums">
        {Math.round(zoom * 100)}%
      </span>
      <button
        type="button"
        aria-label="Zoom in"
        title="Zoom in (+)"
        disabled={nextZoom(zoom, 1) === zoom}
        onClick={() => onZoom(nextZoom(zoom, 1))}
        className={zoomButton}
      >
        <IconZoomIn className="size-4" />
      </button>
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
    setZoom(next);
  };
  const zoomed = zoom > 1 && fit !== null;
  return (
    <Dialog
      open
      onOpenChange={(next) => {
        if (!next) onClose();
      }}
    >
      {/* On the dialog itself, so the keys zoom wherever its focus is, also right after it opens. */}
      <DialogPopup className="w-auto max-w-[96vw]" onKeyDown={onKeyDown}>
        <DialogHeader title={name} />
        <DialogBody>
          <div className="flex flex-col gap-2">
            <ViewerBar zoom={zoom} onZoom={setZoom} onCopy={() => report(copyImage(src))} />
            {notice && (
              <p role="status" className="text-xs text-secondary">
                {notice}
              </p>
            )}
            <div
              tabIndex={0}
              aria-label={`${name}, scrollable`}
              className="max-h-[76vh] max-w-[92vw] overflow-auto rounded-md"
            >
              <img
                src={src}
                alt={name}
                onLoad={(event) => {
                  const shown = event.currentTarget;
                  if (zoom === 1) setFit({ width: shown.clientWidth, height: shown.clientHeight });
                }}
                className={zoomed ? "block max-w-none" : "block max-h-[76vh] max-w-full object-contain"}
                style={zoomed && fit ? { width: fit.width * zoom, height: fit.height * zoom } : undefined}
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
    <span className="inline-flex max-w-64 items-center gap-1 rounded-md bg-surface-muted px-2 py-1 text-xs text-secondary">
      {icon ?? <IconFile className="size-3.5 shrink-0" />}
      <span className="truncate" title={name}>
        {name}
      </span>
      {children}
    </span>
  );
}

/** A picture an agent sent, or any picture given as a `data:` URL: click to view it large. */
export function MediaImage({ src, name = "image.png", className }: { src: string; name?: string; className?: string }) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <button type="button" aria-label={`Open ${name}`} onClick={() => setOpen(true)}>
        <img src={src} alt={name} className={className ?? "max-h-[360px] max-w-[480px] rounded-md"} />
      </button>
      {open && <Lightbox src={src} name={name} onClose={() => setOpen(false)} />}
    </>
  );
}

/** A video attachment: a tile until it is asked for, then the player. Where the app's policy or the codec refuses the
 * file, the tile stays and offers the system's player. */
function VideoPreview({ name, path, onOpen }: { name: string; path: string; onOpen: () => void }) {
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
        className="max-h-[360px] max-w-[480px] rounded-md bg-black"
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
    <FileChip name={name} icon={<IconMovie className="size-3.5 shrink-0" />}>
      {state === "refused" ? (
        <>
          <span role="status">cannot be played here</span>
          <Button variant="ghost" size="sm" onClick={onOpen}>
            Open
          </Button>
        </>
      ) : (
        <Button variant="ghost" size="sm" loading={state === "loading"} onClick={load}>
          Play
        </Button>
      )}
    </FileChip>
  );
}

function ImageThumb({ name, src }: { name: string; src: string }) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <button type="button" aria-label={`Open ${name}`} onClick={() => setOpen(true)}>
        <img src={src} alt={name} className="size-16 rounded-lg object-cover" />
      </button>
      {open && <Lightbox src={src} name={name} onClose={() => setOpen(false)} />}
    </>
  );
}

/** An attachment of a sent prompt, by the path the app's store keeps it at. */
export function MediaAttachment({ path }: { path: string }) {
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
    "copy-path": () => report(navigator.clipboard.writeText(path).then(() => "Copied the path.")),
    open,
    save: () => report(mediaSave(path).then((saved) => `Saved to ${saved}`)),
  };
  const items: ContextMenuItem[] = attachmentActions(name).map((action) => ({
    id: action.id,
    label: action.label,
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
