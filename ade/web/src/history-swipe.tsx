import { listen } from "@tauri-apps/api/event";
import { useEffect, useEffectEvent, useState } from "react";
import { ToolbarGlyph } from "./icon";

type Direction = "back" | "forward";
type Indicator = { direction: Direction; distance: number; bounds: DOMRect; y: number; visible: boolean };
const threshold = 120;

function ownsScroll(path: EventTarget[]) {
  return path.some((node) => {
    if (!(node instanceof Element)) return false;
    if (
      node.matches(
        '[role="dialog"], [role="alertdialog"], [data-terminal], .xterm, [data-browser-viewport], [data-file-preview], [data-preview-viewport], [data-server-browser-surface]',
      )
    )
      return true;
    return node.scrollWidth > node.clientWidth && ["auto", "scroll"].includes(getComputedStyle(node).overflowX);
  });
}

// Five decaying deltas with nearly constant ratios indicate inertia, not finger movement.
function momentumTail(samples: number[]) {
  if (samples.length !== 5 || samples.some((n) => n <= 0)) return false;
  const ratios = samples.slice(1).map((value, index) => value / samples[index]!);
  return ratios.every((n) => n >= 0.7 && n < 1) && Math.max(...ratios) - Math.min(...ratios) < 0.1;
}

/** Install once per workspace. Resolve history again on release, since the current
 * thread may have changed while the user was scrolling. */
export function bindHistorySwipe(
  action: (direction: Direction) => (() => void) | undefined,
  show: React.Dispatch<React.SetStateAction<Indicator | undefined>>,
) {
  // A native begin and the first wheel can arrive in either order.
  let phase: "idle" | "pending" | "tracking" | "ignored" = "idle";
  let x = 0,
    y = 0,
    travelX = 0,
    travelY = 0,
    distance = 0,
    originY = 0;
  let direction: Direction = "back";
  let bounds: DOMRect;
  let native = false;
  let timer: number | undefined;
  const samples: number[] = [];
  const hide = () => show((current) => (current?.visible ? { ...current, visible: false } : current));
  const ignore = () => {
    phase = "ignored";
    hide();
  };
  const release = () => {
    const navigate = phase === "tracking" && distance >= threshold ? action(direction) : undefined;
    ignore();
    navigate?.();
  };
  const reset = () => {
    clearTimeout(timer);
    native = false;
    phase = "idle";
    hide();
  };
  const begin = () => {
    if (phase === "ignored" || native) reset();
    native = true;
    clearTimeout(timer);
  };
  const end = listen<boolean>("trackpad-scroll-end", ({ payload: cancelled }) => {
    if (cancelled) ignore();
    else release();
    native = true;
  });
  const start = listen("trackpad-scroll-begin", begin);
  const wheel = (event: WheelEvent) => {
    // For wheel streams without AppKit markers (e.g. a virtual input device),
    // a quiet period separates gestures. A native release always fences inertia.
    if (!native) {
      clearTimeout(timer);
      timer = window.setTimeout(() => {
        release();
        reset();
      }, 180);
    }
    if (phase === "ignored") return;
    if (event.ctrlKey || event.shiftKey || event.deltaMode !== WheelEvent.DOM_DELTA_PIXEL) return ignore();
    const dx = event.deltaX,
      dy = event.deltaY;
    // A mouse's tilt wheel turns in whole notches of 120; WebView2 tells it apart from a touchpad in no other way.
    if (phase === "idle" && !native && dx && (event as WheelEvent & { wheelDeltaX: number }).wheelDeltaX % 120 === 0)
      return ignore();
    if (phase === "idle") {
      if (ownsScroll(event.composedPath()) || document.querySelector("dialog[open], [aria-modal=true]"))
        return ignore();
      x = y = 0;
      originY = event.clientY;
      phase = "pending";
    }
    if (phase === "pending") {
      x += dx;
      y += dy;
      travelX = Math.abs(x);
      travelY = Math.abs(y);
      if (travelX + travelY < 8) return;
      direction = x < 0 ? "back" : "forward";
      if (travelX <= travelY || !action(direction) || ownsScroll(event.composedPath())) return ignore();
      const content = document.querySelector(".window-content");
      if (!content) return ignore();
      bounds = content.getBoundingClientRect();
      samples.length = 0;
      distance = travelX;
      phase = "tracking";
    } else {
      if (!dx && !dy) return release();
      travelX += Math.abs(dx);
      travelY += Math.abs(dy);
      const delta = direction === "back" ? -dx : dx;
      samples.push(delta);
      if (samples.length > 5) samples.shift();
      if (momentumTail(samples)) return release();
      distance = Math.max(0, distance + delta);
    }
    if (travelX + travelY >= 30 && travelX <= 2 * travelY) return ignore();
    show({ direction, distance, bounds, y: originY, visible: true });
  };
  window.addEventListener("wheel", wheel, { passive: true, capture: true });
  window.addEventListener("blur", reset);
  window.addEventListener("pointerdown", reset, true);
  return () => {
    clearTimeout(timer);
    void start.then((off) => off());
    void end.then((off) => off());
    window.removeEventListener("wheel", wheel, true);
    window.removeEventListener("blur", reset);
    window.removeEventListener("pointerdown", reset, true);
  };
}

export function HistorySwipe(actions: Partial<Record<Direction, () => void>>) {
  const [indicator, show] = useState<Indicator>();
  const action = useEffectEvent((direction: Direction) => actions[direction]);
  useEffect(() => bindHistorySwipe((direction) => action(direction), show), []);
  if (!indicator) return null;
  const { direction, distance, bounds, y, visible } = indicator;
  const back = direction === "back";
  const progress = visible ? Math.min(1, distance / threshold) : 0;
  return (
    <div
      aria-hidden="true"
      className="pointer-events-none fixed z-100 overflow-hidden"
      style={{ left: bounds.left, top: bounds.top, width: bounds.width, height: bounds.height }}
    >
      <div
        data-history-swipe={direction}
        data-armed={progress === 1}
        className={`absolute flex size-14 items-center rounded-full border border-border bg-surface-raised text-foreground shadow-raised ${back ? "left-0 justify-end pr-2" : "right-0 justify-start pl-2"} ${visible ? "" : "transition-[opacity,transform] duration-(--duration-exit) ease-exit"}`}
        style={{
          top: Math.max(0, Math.min(bounds.height - 56, y - bounds.top - 28)),
          opacity: visible ? 1 : 0,
          transform: `translateX(${(back ? -1 : 1) * (100 - progress * 50)}%)`,
        }}
      >
        <ToolbarGlyph
          name={back ? "arrow-left" : "arrow-right"}
          className={`size-4 transition-[opacity,scale] duration-(--duration-spring) ease-lively ${progress === 1 ? "" : "scale-80 opacity-40"}`}
        />
      </div>
    </div>
  );
}
