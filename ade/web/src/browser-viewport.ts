// The size the browser tab's page lays out at. "fill" is the tab's own size. "freeform" and "preset" are a size of their
// own under the device toolbar: the page is drawn centred in what the toolbar and the rails leave of the tab, scaled
// down when it does not fit, and dragged to a new size by the rails.
// The limits, the presets and the arithmetic are T3 Code's: packages/contracts/src/preview.ts,
// packages/shared/src/previewViewport.ts, apps/web/src/browser/browserViewportLayout.ts, browserDefaults.ts and
// browserDeviceToolbarState.ts at 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.

export const VIEWPORT_MIN_DIMENSION = 240;
export const VIEWPORT_MAX_DIMENSION = 3840;
export const VIEWPORT_MAX_AREA = 3840 * 2160;

export interface ViewportSize {
  readonly width: number;
  readonly height: number;
}

export const VIEWPORT_PRESET_IDS = [
  "iphone-se",
  "iphone-xr",
  "iphone-12-pro",
  "iphone-14-pro-max",
  "pixel-7",
  "samsung-galaxy-s8-plus",
  "samsung-galaxy-s20-ultra",
  "ipad-mini",
  "ipad-air",
  "ipad-pro",
  "surface-pro-7",
  "surface-duo",
  "galaxy-z-fold-5",
  "asus-zenbook-fold",
  "samsung-galaxy-a51-71",
  "nest-hub",
  "nest-hub-max",
] as const;
export type ViewportPresetId = (typeof VIEWPORT_PRESET_IDS)[number];

export interface ViewportPreset extends ViewportSize {
  readonly id: ViewportPresetId;
  readonly label: string;
  readonly category: "Tablet" | "Phone";
  /** The size as the list shows it beside the name. */
  readonly detail: string;
}

type PresetDefinition = readonly [label: string, category: ViewportPreset["category"], width: number, height: number];

// Chromium's EmulatedDevices.ts CSS viewport sizes, in the order Chrome DevTools lists its default devices.
const PRESET_DEFINITIONS: Record<ViewportPresetId, PresetDefinition> = {
  "iphone-se": ["iPhone SE", "Phone", 375, 667],
  "iphone-xr": ["iPhone XR", "Phone", 414, 896],
  "iphone-12-pro": ["iPhone 12 Pro", "Phone", 390, 844],
  "iphone-14-pro-max": ["iPhone 14 Pro Max", "Phone", 430, 932],
  "pixel-7": ["Pixel 7", "Phone", 412, 915],
  "samsung-galaxy-s8-plus": ["Samsung Galaxy S8+", "Phone", 360, 740],
  "samsung-galaxy-s20-ultra": ["Samsung Galaxy S20 Ultra", "Phone", 412, 915],
  "ipad-mini": ["iPad Mini", "Tablet", 768, 1024],
  "ipad-air": ["iPad Air", "Tablet", 820, 1180],
  "ipad-pro": ["iPad Pro", "Tablet", 1024, 1366],
  "surface-pro-7": ["Surface Pro 7", "Tablet", 912, 1368],
  "surface-duo": ["Surface Duo", "Phone", 540, 720],
  "galaxy-z-fold-5": ["Galaxy Z Fold 5", "Phone", 344, 882],
  "asus-zenbook-fold": ["Asus Zenbook Fold", "Tablet", 853, 1280],
  "samsung-galaxy-a51-71": ["Samsung Galaxy A51/71", "Phone", 412, 914],
  "nest-hub": ["Nest Hub", "Tablet", 1024, 600],
  "nest-hub-max": ["Nest Hub Max", "Tablet", 1280, 800],
};

export const VIEWPORT_PRESETS: readonly ViewportPreset[] = VIEWPORT_PRESET_IDS.map((id) => {
  const [label, category, width, height] = PRESET_DEFINITIONS[id];
  return { id, label, category, width, height, detail: `${width} × ${height}` };
});

export type ViewportSetting =
  | { readonly kind: "fill" }
  | ({ readonly kind: "freeform" } & ViewportSize)
  | ({ readonly kind: "preset"; readonly preset: ViewportPresetId } & ViewportSize);

/** A viewport with a size of its own, which the device toolbar shows. */
export type DeviceViewport = Exclude<ViewportSetting, { readonly kind: "fill" }>;

export const FILL_VIEWPORT: ViewportSetting = Object.freeze({ kind: "fill" });

/** Whether a size is one a viewport may have: whole numbers within the limits, and no more area than 4K. */
export function isViewportSize(size: ViewportSize): boolean {
  const within = (value: number) =>
    Number.isInteger(value) && value >= VIEWPORT_MIN_DIMENSION && value <= VIEWPORT_MAX_DIMENSION;
  return within(size.width) && within(size.height) && size.width * size.height <= VIEWPORT_MAX_AREA;
}

/** The preset's viewport, turned to `orientation` when one is asked for. */
export function presetViewport(id: ViewportPresetId, orientation?: "portrait" | "landscape"): DeviceViewport {
  const preset = VIEWPORT_PRESETS.find((candidate) => candidate.id === id)!;
  const upright = preset.height >= preset.width;
  const swap = (orientation === "landscape" && upright) || (orientation === "portrait" && !upright);
  return {
    kind: "preset",
    preset: id,
    width: swap ? preset.height : preset.width,
    height: swap ? preset.width : preset.height,
  };
}

/** A stored viewport, or null for anything that is not one: a size out of range, a preset this build does not know. */
export function parseViewport(value: unknown): ViewportSetting | null {
  if (typeof value !== "object" || value === null) return null;
  const { kind, width, height, preset } = value as Record<string, unknown>;
  if (kind === "fill") return FILL_VIEWPORT;
  if (typeof width !== "number" || typeof height !== "number" || !isViewportSize({ width, height })) return null;
  if (kind === "freeform") return { kind, width, height };
  if (kind === "preset" && VIEWPORT_PRESET_IDS.some((id) => id === preset))
    return { kind, preset: preset as ViewportPresetId, width, height };
  return null;
}

export const viewportKey = (setting: ViewportSetting): string =>
  setting.kind === "fill"
    ? "fill"
    : `${setting.kind}:${setting.width}:${setting.height}:${setting.kind === "preset" ? setting.preset : ""}`;

export const sameViewport = (left: ViewportSetting, right: ViewportSetting) => viewportKey(left) === viewportKey(right);

/** Where the page is drawn in the tab, in the tab's own pixels from its top left corner. */
export interface ViewportLayout {
  readonly canvasWidth: number;
  readonly canvasHeight: number;
  readonly viewportX: number;
  readonly viewportY: number;
  readonly viewportWidth: number;
  readonly viewportHeight: number;
  /** How much smaller than its size the page is drawn, to fit; 1 when it fits. */
  readonly viewportScale: number;
  readonly fillsPanel: boolean;
}

export const DEVICE_TOOLBAR_HEIGHT = 38;
export const RESIZE_RAIL_SIZE = 10;

export type ResizeDirection =
  | "north"
  | "northeast"
  | "east"
  | "southeast"
  | "south"
  | "southwest"
  | "west"
  | "northwest";

const zoomOf = (zoom: number): number => (Number.isFinite(zoom) && zoom > 0 ? zoom : 1);

/** What the device toolbar and the rails leave of the tab for the page. */
export function deviceViewportArea(container: ViewportSize): ViewportSize {
  return {
    width: Math.max(1, container.width - RESIZE_RAIL_SIZE * 2),
    height: Math.max(1, container.height - DEVICE_TOOLBAR_HEIGHT - RESIZE_RAIL_SIZE),
  };
}

/** The page centred in `container`, at `zoom`, scaled down when it is larger. */
export function viewportLayout(container: ViewportSize, setting: ViewportSetting, zoom = 1): ViewportLayout {
  const containerWidth = Math.max(1, Math.round(container.width));
  const containerHeight = Math.max(1, Math.round(container.height));
  if (setting.kind === "fill") {
    return {
      canvasWidth: containerWidth,
      canvasHeight: containerHeight,
      viewportX: 0,
      viewportY: 0,
      viewportWidth: containerWidth,
      viewportHeight: containerHeight,
      viewportScale: 1,
      fillsPanel: true,
    };
  }
  const renderedWidth = setting.width * zoomOf(zoom);
  const renderedHeight = setting.height * zoomOf(zoom);
  const viewportScale = Math.min(1, containerWidth / renderedWidth, containerHeight / renderedHeight);
  const viewportWidth = renderedWidth * viewportScale;
  const viewportHeight = renderedHeight * viewportScale;
  return {
    canvasWidth: containerWidth,
    canvasHeight: containerHeight,
    viewportX: Math.max(0, Math.round((containerWidth - viewportWidth) / 2)),
    viewportY: Math.max(0, Math.round((containerHeight - viewportHeight) / 2)),
    viewportWidth,
    viewportHeight,
    viewportScale,
    fillsPanel: false,
  };
}

/** The page under the device toolbar and between the rails. */
export function deviceViewportLayout(container: ViewportSize, setting: DeviceViewport, zoom = 1): ViewportLayout {
  const layout = viewportLayout(deviceViewportArea(container), setting, zoom);
  return {
    ...layout,
    canvasWidth: Math.max(1, Math.round(container.width)),
    canvasHeight: Math.max(1, Math.round(container.height)),
    viewportX: layout.viewportX + RESIZE_RAIL_SIZE,
    viewportY: layout.viewportY + DEVICE_TOOLBAR_HEIGHT,
  };
}

/**
 * What the native view emulates for a viewport that is not the tab's own size: the size the page lays out at, in the
 * view's pixels before the page's zoom, and how much smaller it is drawn. Null for "fill".
 */
export function viewportEmulation(
  setting: ViewportSetting,
  layout: ViewportLayout,
  zoom = 1,
): { width: number; height: number; scale: number } | null {
  if (setting.kind === "fill") return null;
  return {
    width: Math.round(setting.width * zoomOf(zoom)),
    height: Math.round(setting.height * zoomOf(zoom)),
    scale: layout.viewportScale,
  };
}

const clampDimension = (value: number): number =>
  Math.min(VIEWPORT_MAX_DIMENSION, Math.max(VIEWPORT_MIN_DIMENSION, value));

const validAspectRatio = (aspectRatio: number | undefined): aspectRatio is number =>
  aspectRatio !== undefined && Number.isFinite(aspectRatio) && aspectRatio > 0;

function resizeAtAspectRatio(desired: number, aspectRatio: number, primaryAxis: "width" | "height"): ViewportSize {
  if (primaryAxis === "width") {
    const minimum = Math.ceil(Math.max(VIEWPORT_MIN_DIMENSION, VIEWPORT_MIN_DIMENSION * aspectRatio));
    const maximum = Math.floor(
      Math.min(
        VIEWPORT_MAX_DIMENSION,
        VIEWPORT_MAX_DIMENSION * aspectRatio,
        Math.sqrt(VIEWPORT_MAX_AREA * aspectRatio),
      ),
    );
    let width = Math.min(maximum, Math.max(minimum, Math.round(desired)));
    let height = Math.round(width / aspectRatio);
    while (width * height > VIEWPORT_MAX_AREA && width > minimum) {
      width -= 1;
      height = Math.round(width / aspectRatio);
    }
    return { width, height };
  }
  const minimum = Math.ceil(Math.max(VIEWPORT_MIN_DIMENSION, VIEWPORT_MIN_DIMENSION / aspectRatio));
  const maximum = Math.floor(
    Math.min(VIEWPORT_MAX_DIMENSION, VIEWPORT_MAX_DIMENSION / aspectRatio, Math.sqrt(VIEWPORT_MAX_AREA / aspectRatio)),
  );
  let height = Math.min(maximum, Math.max(minimum, Math.round(desired)));
  let width = Math.round(height * aspectRatio);
  while (width * height > VIEWPORT_MAX_AREA && height > minimum) {
    height -= 1;
    width = Math.round(height * aspectRatio);
  }
  return { width, height };
}

/**
 * `start` after its `direction` edge moved by `delta` screen pixels at `zoom`, kept within the limits, and at
 * `aspectRatio` (width over height) when one is locked.
 */
export function resizeFreeformViewport(
  start: ViewportSize,
  delta: { readonly x: number; readonly y: number },
  zoom = 1,
  direction: ResizeDirection = "southeast",
  aspectRatio?: number,
): ViewportSize {
  const scale = zoomOf(zoom);
  const horizontalDelta = direction.includes("east") ? delta.x : direction.includes("west") ? -delta.x : 0;
  const verticalDelta = direction.includes("south") ? delta.y : direction.includes("north") ? -delta.y : 0;
  const desiredWidth = start.width + horizontalDelta / scale;
  const desiredHeight = start.height + verticalDelta / scale;
  if (validAspectRatio(aspectRatio)) {
    const controlsWidth = horizontalDelta !== 0 || direction === "east" || direction === "west";
    const controlsHeight = verticalDelta !== 0 || direction === "north" || direction === "south";
    const primaryAxis =
      controlsWidth && !controlsHeight
        ? "width"
        : controlsHeight && !controlsWidth
          ? "height"
          : Math.abs(desiredWidth - start.width) / start.width >= Math.abs(desiredHeight - start.height) / start.height
            ? "width"
            : "height";
    return resizeAtAspectRatio(primaryAxis === "width" ? desiredWidth : desiredHeight, aspectRatio, primaryAxis);
  }
  let width = clampDimension(Math.round(desiredWidth));
  let height = clampDimension(Math.round(desiredHeight));
  if (width * height <= VIEWPORT_MAX_AREA) return { width, height };
  if (Math.abs(horizontalDelta) >= Math.abs(verticalDelta)) {
    width = Math.max(VIEWPORT_MIN_DIMENSION, Math.floor(VIEWPORT_MAX_AREA / height));
  } else {
    height = Math.max(VIEWPORT_MIN_DIMENSION, Math.floor(VIEWPORT_MAX_AREA / width));
  }
  return { width, height };
}

// The page is centred, so an edge moves half as far as the size changes while the page fits, and as far once it does
// not: these keep the rail that was grabbed under the pointer on both sides of that boundary.
const resizeFromEndRail = (start: number, pointerDelta: number, available: number): number => {
  const startEdge = start < available ? (available + start) / 2 : start;
  const targetEdge = startEdge + pointerDelta;
  return targetEdge <= available ? targetEdge * 2 - available : targetEdge;
};

const resizeFromStartRail = (start: number, pointerDelta: number, available: number): number => {
  if (start > available) {
    const distanceToFit = start - available;
    return pointerDelta <= distanceToFit ? start - pointerDelta : available - (pointerDelta - distanceToFit) * 2;
  }
  const targetEdge = (available - start) / 2 + pointerDelta;
  return targetEdge >= 0 ? available - targetEdge * 2 : available - targetEdge;
};

/** `start` after the rail at `direction` was dragged by `pointerDelta`, with `available` room for the page. */
export function resizeViewportFromRail(
  start: ViewportSize,
  pointerDelta: { readonly x: number; readonly y: number },
  available: ViewportSize,
  zoom = 1,
  direction: ResizeDirection = "southeast",
  aspectRatio?: number,
): ViewportSize {
  const scale = zoomOf(zoom);
  const startWidth = start.width * scale;
  const startHeight = start.height * scale;
  const desiredWidth = direction.includes("east")
    ? resizeFromEndRail(startWidth, pointerDelta.x, available.width)
    : direction.includes("west")
      ? resizeFromStartRail(startWidth, pointerDelta.x, available.width)
      : startWidth;
  const desiredHeight = direction.includes("south")
    ? resizeFromEndRail(startHeight, pointerDelta.y, available.height)
    : direction.includes("north")
      ? resizeFromStartRail(startHeight, pointerDelta.y, available.height)
      : startHeight;
  const widthDelta = desiredWidth - startWidth;
  const heightDelta = desiredHeight - startHeight;
  return resizeFreeformViewport(
    start,
    {
      x: direction.includes("west") ? -widthDelta : widthDelta,
      y: direction.includes("north") ? -heightDelta : heightDelta,
    },
    scale,
    direction,
    aspectRatio,
  );
}

/** The size that fills what the device toolbar leaves of `container`, within the limits. */
export function responsiveViewportSize(container: ViewportSize, zoom = 1): ViewportSize {
  const area = deviceViewportArea(container);
  const scale = zoomOf(zoom);
  return resizeFreeformViewport({ width: area.width / scale, height: area.height / scale }, { x: 0, y: 0 });
}

const FALLBACK_RESPONSIVE_SIZE: ViewportSize = { width: 1024, height: 768 };

/**
 * The viewport the device toolbar starts with: the default from Settings when that is a size, otherwise the size the
 * page has now.
 */
export function viewportForToggle(input: {
  readonly defaultViewport: ViewportSetting;
  readonly panel: ViewportSize | null;
  readonly zoom: number;
}): DeviceViewport {
  if (input.defaultViewport.kind !== "fill") return input.defaultViewport;
  const size = input.panel ? responsiveViewportSize(input.panel, input.zoom) : FALLBACK_RESPONSIVE_SIZE;
  return { kind: "freeform", ...size };
}

/**
 * The ratio locked earlier while the viewport still rounds to it, so rounded sizes do not drift from it; a viewport
 * changed some other way gives its own ratio as the new lock.
 */
export function lockedAspectRatio(locked: number | null, viewport: ViewportSetting): number | null {
  if (locked === null || viewport.kind === "fill") return null;
  const { width, height } = viewport;
  return Math.round(width / locked) === height || Math.round(height * locked) === width ? locked : width / height;
}
