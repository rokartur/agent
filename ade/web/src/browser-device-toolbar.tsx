// The browser tab's device toolbar and the rails around the page under it: a preset or a size typed in, the page turned
// on its side, its shape locked, and the edges dragged or stepped with the arrow keys. They draw in the tab's own
// DOM, beside the native page and never over it.
// The controls, their names and their order are T3 Code's: apps/web/src/browser/BrowserDeviceToolbar.tsx,
// BrowserViewportResizeHandles.tsx, useBrowserViewportResize.ts and ScreenRotationIcon.tsx at
// 3f4e5a218213c8885d9fe10f2c4478829385e5fc. Copyright (c) 2026 T3 Tools Inc. MIT license in
// public/licenses/t3-code-MIT.txt. The two link glyphs are Lucide's (public/licenses/lucide-static.txt).
import {
  SelectControl,
  SelectItem,
  SelectLabel,
  SelectList,
  SelectPopup,
  SelectRoot,
  SelectTrigger,
} from "@rokartur/ui/select";
import { SelectGroup, SelectGroupLabel } from "@ui-sdk/react/select";
import { cn } from "cn";
import {
  useEffect,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent as ReactKeyboardEvent,
  type PointerEvent as ReactPointerEvent,
  type ReactNode,
} from "react";
import {
  DEVICE_TOOLBAR_HEIGHT,
  FILL_VIEWPORT,
  isViewportSize,
  presetViewport,
  RESIZE_RAIL_SIZE,
  resizeFreeformViewport,
  resizeViewportFromRail,
  VIEWPORT_MAX_DIMENSION,
  VIEWPORT_MIN_DIMENSION,
  VIEWPORT_PRESETS,
  type DeviceViewport,
  type ResizeDirection,
  type ViewportLayout,
  type ViewportSetting,
  type ViewportSize,
} from "./browser-viewport";
import { Icon } from "./icon";

const RESPONSIVE = "responsive";

/** What the two size fields hold while the user types, and which one was typed in last. */
export interface TypedSize {
  readonly width: string;
  readonly height: string;
  readonly axis?: "width" | "height";
}

/** The size the fields ask for: with a locked shape the field typed in last decides the other. */
export function typedViewportSize(typed: TypedSize, aspectRatio: number | null): ViewportSize & { valid: boolean } {
  const width = Number(typed.width);
  const height = Number(typed.height);
  const size =
    aspectRatio === null || typed.axis === undefined
      ? { width, height }
      : resizeFreeformViewport(
          { width, height },
          { x: 0, y: 0 },
          1,
          typed.axis === "height" ? "south" : "east",
          aspectRatio,
        );
  const typedWithin = (value: number) =>
    Number.isInteger(value) && value >= VIEWPORT_MIN_DIMENSION && value <= VIEWPORT_MAX_DIMENSION;
  return { ...size, valid: typedWithin(width) && typedWithin(height) && isViewportSize(size) };
}

/** The fields after `value` was typed into one: with a locked shape the other follows, once the value is a size. */
export function typeViewportDimension(
  setting: DeviceViewport,
  current: TypedSize | null,
  axis: "width" | "height",
  value: string,
  aspectRatio: number | null,
): TypedSize {
  const next: TypedSize = {
    width: axis === "width" ? value : (current?.width ?? String(setting.width)),
    height: axis === "height" ? value : (current?.height ?? String(setting.height)),
    axis,
  };
  const typed = Number(value);
  if (
    aspectRatio === null ||
    !Number.isInteger(typed) ||
    typed < VIEWPORT_MIN_DIMENSION ||
    typed > VIEWPORT_MAX_DIMENSION
  )
    return next;
  const resized = resizeFreeformViewport(
    setting,
    axis === "width" ? { x: typed - setting.width, y: 0 } : { x: 0, y: typed - setting.height },
    1,
    axis === "width" ? "east" : "south",
    aspectRatio,
  );
  return {
    ...next,
    width: axis === "width" ? value : String(resized.width),
    height: axis === "height" ? value : String(resized.height),
  };
}

/** The viewport on its side: a preset stays that preset. */
export const rotatedViewport = (setting: DeviceViewport): DeviceViewport => ({
  ...setting,
  width: setting.height,
  height: setting.width,
});

/** The preset the list shows as chosen: "responsive" for a size that is no preset's. */
export const selectedPreset = (setting: DeviceViewport): string =>
  setting.kind === "preset" && VIEWPORT_PRESETS.some((preset) => preset.id === setting.preset)
    ? setting.preset
    : RESPONSIVE;

const TOOL_BUTTON =
  "flex size-6 shrink-0 items-center justify-center rounded-md text-secondary hover:bg-surface-muted hover:text-foreground disabled:opacity-40 aria-pressed:bg-surface-muted aria-pressed:text-foreground";
const SIZE_FIELD =
  "h-6 rounded-md border border-border-subtle bg-transparent px-1 text-center font-mono text-xs tabular-nums text-foreground [appearance:textfield] aria-invalid:border-danger [&::-webkit-inner-spin-button]:appearance-none";

function Glyph({ children }: { children: ReactNode }) {
  return (
    <svg
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="2"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      className="size-3.5"
    >
      {children}
    </svg>
  );
}

export function DeviceToolbar({
  setting,
  width,
  aspectRatio,
  onAspectRatioChange,
  onChange,
}: {
  setting: DeviceViewport;
  /** The tab's width, which decides what the toolbar has room for. */
  width: number;
  /** The locked shape as width over height, or null. */
  aspectRatio: number | null;
  onAspectRatioChange: (aspectRatio: number | null) => void;
  onChange: (setting: ViewportSetting) => void;
}) {
  const [typed, setTyped] = useState<TypedSize | null>(null);
  const presented = typed ?? { width: String(setting.width), height: String(setting.height) };
  const custom = typedViewportSize(presented, aspectRatio);
  const options = [
    { value: RESPONSIVE, label: "Responsive" },
    ...VIEWPORT_PRESETS.map((preset) => ({ value: preset.id, label: preset.label })),
  ];

  const apply = (next: ViewportSetting, nextAspectRatio = aspectRatio) => {
    onChange(next);
    onAspectRatioChange(nextAspectRatio);
    setTyped(null);
  };
  const applyTyped = () => {
    if (!custom.valid || (custom.width === setting.width && custom.height === setting.height)) return setTyped(null);
    apply({ kind: "freeform", width: custom.width, height: custom.height });
  };
  const selectViewport = (value: string) => {
    if (value === RESPONSIVE) {
      if (setting.kind !== "freeform") apply({ kind: "freeform", width: setting.width, height: setting.height });
      return;
    }
    const preset = VIEWPORT_PRESETS.find((candidate) => candidate.id === value);
    if (preset) apply(presetViewport(preset.id), aspectRatio === null ? null : preset.width / preset.height);
  };
  const rotate = () => {
    const retyped = custom.valid && (custom.width !== setting.width || custom.height !== setting.height);
    const source: DeviceViewport = retyped ? { kind: "freeform", width: custom.width, height: custom.height } : setting;
    apply(rotatedViewport(source), aspectRatio === null ? null : 1 / aspectRatio);
  };

  return (
    <div
      role="toolbar"
      aria-label="Browser device toolbar"
      data-browser-device-toolbar=""
      className="absolute top-0 left-0 z-10 flex items-center gap-0.5 overflow-x-auto border-b border-border-subtle bg-background px-1.5 [scrollbar-width:none] [&::-webkit-scrollbar]:hidden"
      style={{ width, height: DEVICE_TOOLBAR_HEIGHT }}
      onBlur={(event) => {
        const next = event.relatedTarget;
        if (next instanceof Node && event.currentTarget.contains(next)) return;
        // The list of presets opens outside the toolbar: choosing from it is not leaving the size fields.
        const popup = '[role="listbox"]';
        if (next instanceof Element && next.closest(popup)) return;
        if (event.target instanceof Element && event.target.closest(popup)) return;
        applyTyped();
      }}
    >
      {width >= 560 && <span className="mr-0.5 shrink-0 text-[11px] font-medium text-muted">Dimensions</span>}
      <SelectRoot
        label="Browser device preset"
        options={options}
        value={selectedPreset(setting)}
        onValueChange={selectViewport}
        className={cn("shrink-0", width >= 440 ? "w-36" : "w-24")}
      >
        <SelectLabel className="sr-only" />
        <SelectControl>
          <SelectTrigger className="min-h-6 border-0 bg-transparent px-1.5 py-0 text-xs dark:bg-transparent" />
          <SelectPopup>
            <SelectList>
              <SelectItem option={options[0]!} />
              <SelectGroup>
                <SelectGroupLabel className="px-2.5 pt-1.5 pb-1 text-xs text-muted">Standard</SelectGroupLabel>
                {VIEWPORT_PRESETS.map((preset) => (
                  <SelectItem key={preset.id} label={preset.label} option={{ value: preset.id, label: preset.label }}>
                    {`${preset.label}  ${preset.detail}`}
                  </SelectItem>
                ))}
              </SelectGroup>
            </SelectList>
          </SelectPopup>
        </SelectControl>
      </SelectRoot>

      <form
        className="m-0 flex min-w-0 shrink-0 items-center gap-0.5 border-0 p-0"
        aria-label="Viewport dimensions"
        onSubmit={(event) => {
          event.preventDefault();
          applyTyped();
        }}
      >
        {(["width", "height"] as const).map((axis) => (
          <span key={axis} className="flex items-center gap-0.5">
            {axis === "height" && <span className="text-xs text-muted">×</span>}
            <input
              type="number"
              inputMode="numeric"
              min={VIEWPORT_MIN_DIMENSION}
              max={VIEWPORT_MAX_DIMENSION}
              value={presented[axis]}
              onChange={(event) =>
                setTyped((current) => typeViewportDimension(setting, current, axis, event.target.value, aspectRatio))
              }
              aria-label={axis === "width" ? "Viewport width" : "Viewport height"}
              aria-invalid={!custom.valid}
              className={cn(SIZE_FIELD, width >= 360 ? "w-14" : "w-13")}
            />
          </span>
        ))}
        <button type="submit" tabIndex={-1} aria-hidden className="sr-only" />
      </form>

      <button
        type="button"
        aria-label={aspectRatio === null ? "Lock viewport aspect ratio" : "Unlock viewport aspect ratio"}
        title={aspectRatio === null ? "Lock aspect ratio" : "Unlock aspect ratio"}
        aria-pressed={aspectRatio !== null}
        disabled={!custom.valid}
        // The press must not take the focus from a size field, which would apply what is half typed there.
        onPointerDown={(event) => event.preventDefault()}
        onClick={() => onAspectRatioChange(aspectRatio === null ? custom.width / custom.height : null)}
        className={TOOL_BUTTON}
      >
        <Glyph>
          <path d="M9 17H7A5 5 0 0 1 7 7h2" />
          <path d="M15 7h2a5 5 0 1 1 0 10h-2" />
          {aspectRatio !== null && <line x1="8" x2="16" y1="12" y2="12" />}
        </Glyph>
      </button>
      <button
        type="button"
        aria-label="Rotate viewport"
        title="Rotate viewport"
        onClick={rotate}
        className={TOOL_BUTTON}
      >
        <Glyph>
          <rect x="7.25" y="7.25" width="9.5" height="9.5" rx="1.4" transform="rotate(-45 12 12)" />
          <path d="M12.5 2a10 10 0 0 1 8.4 5.4" />
          <path d="M20.8 3.5v4h-4" />
          <path d="M11.5 22a10 10 0 0 1-8.4-5.4" />
          <path d="M3.2 20.5v-4h4" />
        </Glyph>
      </button>
      <span className="sticky right-0 ml-auto flex bg-background">
        <button
          type="button"
          aria-label="Close device toolbar"
          title="Close device toolbar"
          onClick={() => apply(FILL_VIEWPORT, null)}
          className={TOOL_BUTTON}
        >
          <Icon name="close" className="size-3.5" />
        </button>
      </span>
    </div>
  );
}

type HandleKind = "horizontal" | "vertical" | "corner";

const HANDLES: readonly {
  direction: ResizeDirection;
  label: string;
  kind: HandleKind;
  cursor: string;
  place: (edges: {
    left: number;
    top: number;
    right: number;
    bottom: number;
    width: number;
    height: number;
  }) => CSSProperties;
}[] = [
  {
    direction: "west",
    label: "Resize browser viewport from left edge",
    kind: "vertical",
    cursor: "cursor-ew-resize",
    place: ({ left, top, height }) => ({ left: left - RESIZE_RAIL_SIZE, top, width: RESIZE_RAIL_SIZE, height }),
  },
  {
    direction: "east",
    label: "Resize browser viewport from right edge",
    kind: "vertical",
    cursor: "cursor-ew-resize",
    place: ({ right, top, height }) => ({ left: right, top, width: RESIZE_RAIL_SIZE, height }),
  },
  {
    direction: "south",
    label: "Resize browser viewport from bottom edge",
    kind: "horizontal",
    cursor: "cursor-ns-resize",
    place: ({ left, bottom, width }) => ({ left, top: bottom, width, height: RESIZE_RAIL_SIZE }),
  },
  {
    direction: "southwest",
    label: "Resize browser viewport from bottom-left corner",
    kind: "corner",
    cursor: "cursor-nesw-resize",
    place: ({ left, bottom }) => ({
      left: left - RESIZE_RAIL_SIZE,
      top: bottom,
      width: RESIZE_RAIL_SIZE,
      height: RESIZE_RAIL_SIZE,
    }),
  },
  {
    direction: "southeast",
    label: "Resize browser viewport from bottom-right corner",
    kind: "corner",
    cursor: "cursor-nwse-resize",
    place: ({ right, bottom }) => ({ left: right, top: bottom, width: RESIZE_RAIL_SIZE, height: RESIZE_RAIL_SIZE }),
  },
];

/** The rails beside and below the page, and the two corners between them. */
export function ViewportResizeHandles({
  layout,
  active,
  onPointerDown,
  onKeyDown,
}: {
  layout: ViewportLayout;
  /** The rail being dragged or stepped. */
  active: ResizeDirection | null;
  onPointerDown: (direction: ResizeDirection, event: ReactPointerEvent<HTMLButtonElement>) => void;
  onKeyDown: (direction: ResizeDirection, event: ReactKeyboardEvent<HTMLButtonElement>) => void;
}) {
  const edges = {
    left: layout.viewportX,
    top: layout.viewportY,
    right: layout.viewportX + layout.viewportWidth,
    bottom: layout.viewportY + layout.viewportHeight,
    width: layout.viewportWidth,
    height: layout.viewportHeight,
  };
  return (
    <>
      {HANDLES.map(({ direction, label, kind, cursor, place }) => (
        <button
          key={direction}
          type="button"
          aria-label={`${label}. Use arrow keys to resize.`}
          data-browser-resize={direction}
          className={cn(
            "group absolute z-10 touch-none border-0 bg-transparent p-0 outline-none focus-visible:bg-foreground/5",
            kind === "corner" && "z-20",
            cursor,
          )}
          style={place(edges)}
          onPointerDown={(event) => onPointerDown(direction, event)}
          onKeyDown={(event) => onKeyDown(direction, event)}
        >
          <span
            aria-hidden="true"
            className={cn(
              "pointer-events-none absolute top-1/2 left-1/2 flex -translate-x-1/2 -translate-y-1/2 items-center justify-center text-muted group-hover:text-foreground group-focus-visible:text-foreground",
              kind === "vertical" && "h-8 w-1.5 gap-px",
              kind === "horizontal" && "h-1.5 w-8 flex-col gap-px",
              kind === "corner" && "size-3",
              active === direction && "text-foreground",
            )}
          >
            {kind === "corner" ? (
              <span className={cn("relative block size-3", direction === "southwest" && "-scale-x-100")}>
                <span className="absolute bottom-[3px] left-0 h-px w-3 -rotate-45 rounded-full bg-current" />
                <span className="absolute bottom-0 left-[5px] h-px w-2 -rotate-45 rounded-full bg-current" />
              </span>
            ) : (
              [0, 1].map((line) => (
                <span
                  key={line}
                  className={cn("rounded-full bg-current", kind === "vertical" ? "h-6 w-px" : "h-px w-6")}
                />
              ))
            )}
          </span>
        </button>
      ))}
    </>
  );
}

/** How long the arrow keys' steps wait for another before the page takes the new size. */
const KEYBOARD_RESIZE_COMMIT_MS = 150;

/**
 * Dragging and stepping the rails. While one is held or stepped the size is `drag`, which the tab lays the page out at
 * as it goes; `onChange` gets the size once the rail is let go or the keys rest.
 */
export function useViewportResize({
  viewport,
  available,
  zoom,
  scale,
  aspectRatio,
  onChange,
}: {
  viewport: ViewportSetting;
  /** The room the device toolbar and the rails leave for the page. */
  available: ViewportSize;
  zoom: number;
  /** How much smaller than its size the page is drawn now. */
  scale: number;
  aspectRatio: number | null;
  onChange: (setting: ViewportSetting) => void;
}) {
  const [drag, setDrag] = useState<(ViewportSize & { direction: ResizeDirection }) | null>(null);
  const stop = useRef<(() => void) | null>(null);
  const keyboard = useRef<{ timer: ReturnType<typeof setTimeout>; size: ViewportSize } | null>(null);
  const latest = useRef({ viewport, available, zoom, scale, aspectRatio, onChange });
  latest.current = { viewport, available, zoom, scale, aspectRatio, onChange };

  const settle = () => {
    stop.current?.();
    if (keyboard.current) clearTimeout(keyboard.current.timer);
    keyboard.current = null;
  };
  useEffect(() => settle, []);

  const commit = (size: ViewportSize) => {
    setDrag(null);
    latest.current.onChange({ kind: "freeform", ...size });
  };

  const onKeyDown = (direction: ResizeDirection, event: ReactKeyboardEvent<HTMLButtonElement>) => {
    const { viewport, zoom, aspectRatio } = latest.current;
    if (viewport.kind === "fill") return;
    const controlsWidth = direction.includes("east") || direction.includes("west");
    const controlsHeight = direction.includes("north") || direction.includes("south");
    const step = (event.shiftKey ? 50 : 10) * zoom;
    const delta =
      event.key === "ArrowLeft" && controlsWidth
        ? { x: -step, y: 0 }
        : event.key === "ArrowRight" && controlsWidth
          ? { x: step, y: 0 }
          : event.key === "ArrowUp" && controlsHeight
            ? { x: 0, y: -step }
            : event.key === "ArrowDown" && controlsHeight
              ? { x: 0, y: step }
              : null;
    if (!delta) return;
    event.preventDefault();
    event.stopPropagation();
    const base = keyboard.current?.size ?? viewport;
    const next = resizeFreeformViewport(base, delta, zoom, direction, aspectRatio ?? undefined);
    if (next.width === base.width && next.height === base.height) return;
    if (keyboard.current) clearTimeout(keyboard.current.timer);
    setDrag({ ...next, direction });
    keyboard.current = {
      size: next,
      timer: setTimeout(() => {
        keyboard.current = null;
        commit(next);
      }, KEYBOARD_RESIZE_COMMIT_MS),
    };
  };

  const onPointerDown = (direction: ResizeDirection, event: ReactPointerEvent<HTMLButtonElement>) => {
    const { viewport, available, zoom, scale, aspectRatio } = latest.current;
    if (viewport.kind === "fill" || event.button !== 0) return;
    event.preventDefault();
    event.stopPropagation();
    settle();
    const { pointerId } = event;
    const target = event.currentTarget;
    const origin = { x: event.clientX, y: event.clientY };
    const start = { width: viewport.width, height: viewport.height };
    let size = start;
    setDrag({ ...start, direction });
    try {
      target.setPointerCapture(pointerId);
    } catch {
      // A pointer that is already gone cannot be captured; the window still hears it move.
    }
    const move = (moved: PointerEvent) => {
      if (moved.pointerId !== pointerId) return;
      moved.preventDefault();
      size = resizeViewportFromRail(
        start,
        { x: moved.clientX - origin.x, y: moved.clientY - origin.y },
        available,
        zoom * scale,
        direction,
        aspectRatio ?? undefined,
      );
      setDrag({ ...size, direction });
    };
    const cleanup = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", finish);
      window.removeEventListener("pointercancel", cancel);
      stop.current = null;
      try {
        target.releasePointerCapture(pointerId);
      } catch {
        // Already released on pointerup.
      }
    };
    function finish(up: PointerEvent) {
      if (up.pointerId !== pointerId) return;
      cleanup();
      if (size.width === start.width && size.height === start.height) setDrag(null);
      else commit(size);
    }
    function cancel(cancelled: PointerEvent) {
      if (cancelled.pointerId !== pointerId) return;
      cleanup();
      setDrag(null);
    }
    stop.current = cleanup;
    window.addEventListener("pointermove", move, { passive: false });
    window.addEventListener("pointerup", finish);
    window.addEventListener("pointercancel", cancel);
  };

  return { drag, onKeyDown, onPointerDown };
}
