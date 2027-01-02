// The box a page floats over the chat in, after T3 Code's `ThreadPreviewMiniPlayer.tsx`. Copyright (c) 2026 T3 Tools Inc.
// MIT license in public/licenses/t3-code-MIT.txt.
//
// A native view draws above the window's DOM, so nothing of the box may lie over the page: the edges are caught outside
// it, and the dot has a strip of its own whose buttons grow upwards.
import { cn } from "cn";
import { useEffect, useRef, useState, type PointerEvent, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { fitBox, resizeBox, saveBox, savedBox, startBox, type Box, type Direction } from "./floating-frame-box";
import { GlyphButton } from "./forge-panel-parts";
import { useTranslation } from "./internationalization";

const EDGES: readonly { direction: Direction; className: string }[] = [
  { direction: "north", className: "inset-x-0 -top-1.5 h-2 cursor-ns-resize" },
  { direction: "south", className: "inset-x-0 -bottom-1.5 h-2 cursor-ns-resize" },
  { direction: "west", className: "inset-y-0 -left-1.5 w-2 cursor-ew-resize" },
  { direction: "east", className: "inset-y-0 -right-1.5 w-2 cursor-ew-resize" },
  { direction: "northwest", className: "-top-2 -left-2 size-3 cursor-nwse-resize" },
  { direction: "northeast", className: "-top-2 -right-2 size-3 cursor-nesw-resize" },
  { direction: "southwest", className: "-bottom-2 -left-2 size-3 cursor-nesw-resize" },
  { direction: "southeast", className: "-right-2 -bottom-2 size-3 cursor-nwse-resize" },
];

/** The chat's place in the window, which the box stays in. */
const chatCanvas = () => document.querySelector<HTMLElement>('[data-tab-content="chat"]');

export function FloatingFrame({
  recording = false,
  openInPanel,
  close,
  children,
}: {
  recording?: boolean;
  openInPanel?: () => void;
  close: () => void;
  children: ReactNode;
}) {
  const t = useTranslation();
  const [host] = useState(chatCanvas);
  const [box, setBox] = useState(() => host && boxIn(host));
  const gesture = useRef<{ x: number; y: number; box: Box; direction?: Direction } | null>(null);

  useEffect(() => {
    if (!host) return undefined;
    // The place the user chose comes back when the chat has room for it again.
    const size = new ResizeObserver(() => {
      if (host.clientWidth && !gesture.current) setBox(boxIn(host));
    });
    size.observe(host);
    return () => size.disconnect();
  }, [host]);

  if (!host || !box) return null;

  const begin = (event: PointerEvent<HTMLElement>, direction?: Direction) => {
    if (event.button !== 0) return;
    gesture.current = { x: event.clientX, y: event.clientY, box, direction };
    event.currentTarget.setPointerCapture(event.pointerId);
    event.preventDefault();
  };
  const drag = (event: PointerEvent<HTMLElement>) => {
    const from = gesture.current;
    if (!from) return;
    const by = { x: event.clientX - from.x, y: event.clientY - from.y };
    setBox(
      from.direction
        ? resizeBox(from.box, from.direction, by, sizeOf(host))
        : fitBox({ ...from.box, x: from.box.x + by.x, y: from.box.y + by.y }, sizeOf(host)),
    );
  };
  const end = () => {
    if (gesture.current && gesture.current.box !== box) saveBox(box);
    gesture.current = null;
  };
  const grip = (direction?: Direction) => ({
    onPointerDown: (event: PointerEvent<HTMLElement>) => begin(event, direction),
    onPointerMove: drag,
    onPointerUp: end,
    onLostPointerCapture: end,
  });

  return createPortal(
    <section
      aria-label={t("Floating browser preview")}
      data-floating-frame
      className="absolute z-20 flex flex-col rounded-[12px] bg-surface-muted px-[3px] pb-[3px] shadow-floating ring-1 ring-border/80 select-none"
      style={{ left: box.x, top: box.y, width: box.width, height: box.height }}
    >
      {EDGES.map(({ direction, className }) => (
        <div
          key={direction}
          role="presentation"
          className={cn("absolute z-10 touch-none", className)}
          {...grip(direction)}
        />
      ))}
      <div className="group relative h-4 flex-none cursor-grab touch-none active:cursor-grabbing" {...grip()}>
        <span
          role={recording ? "status" : undefined}
          aria-label={recording ? t("Recording preview") : undefined}
          className={cn(
            "absolute top-1 right-1 size-2 rounded-full transition-opacity group-focus-within:opacity-0 group-hover:opacity-0",
            recording ? "bg-danger motion-safe:animate-pulse" : "bg-foreground/25",
          )}
        />
        <div className="pointer-events-none absolute right-0 bottom-0.5 z-20 flex h-8 items-center gap-0.5 rounded-control border border-border/80 bg-surface-raised p-0.5 opacity-0 shadow-raised transition-opacity group-focus-within:pointer-events-auto group-focus-within:opacity-100 group-hover:pointer-events-auto group-hover:opacity-100">
          {recording && <span aria-hidden className="mx-2 size-2 rounded-full bg-danger motion-safe:animate-pulse" />}
          {openInPanel && (
            <GlyphButton
              icon="panel-right"
              label={t("Open in right panel")}
              onPointerDown={(event) => event.stopPropagation()}
              onClick={openInPanel}
            />
          )}
          <GlyphButton
            icon="close"
            label={t("Close floating preview")}
            onPointerDown={(event) => event.stopPropagation()}
            onClick={close}
          />
        </div>
      </div>
      <div className="min-h-0 flex-1 overflow-hidden rounded-[9px] bg-background">{children}</div>
    </section>,
    host,
  );
}

const sizeOf = (host: HTMLElement) => ({ width: host.clientWidth, height: host.clientHeight });

function boxIn(host: HTMLElement) {
  const saved = savedBox();
  return saved ? fitBox(saved, sizeOf(host)) : startBox(sizeOf(host), detailsIn(host));
}

/** Where the thread's details card ends in the chat. */
function detailsIn(host: HTMLElement) {
  const card = host.querySelector(".thread-details")?.getBoundingClientRect();
  if (!card?.width) return undefined;
  const from = host.getBoundingClientRect();
  return { right: card.right - from.left, bottom: card.bottom - from.top };
}
