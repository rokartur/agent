import { describe, expect, it } from "vitest";
import {
  DEVICE_TOOLBAR_HEIGHT,
  deviceViewportArea,
  deviceViewportLayout,
  FILL_VIEWPORT,
  isViewportSize,
  lockedAspectRatio,
  parseViewport,
  presetViewport,
  RESIZE_RAIL_SIZE,
  resizeFreeformViewport,
  resizeViewportFromRail,
  responsiveViewportSize,
  sameViewport,
  VIEWPORT_MAX_AREA,
  VIEWPORT_PRESET_IDS,
  VIEWPORT_PRESETS,
  viewportEmulation,
  viewportForToggle,
  viewportKey,
  viewportLayout,
} from "./browser-viewport";

describe("the presets (WEB-06)", () => {
  it("are T3 Code's seventeen, phones and tablets, each a size a viewport may have", () => {
    expect(VIEWPORT_PRESETS.map((preset) => preset.id)).toEqual([...VIEWPORT_PRESET_IDS]);
    expect(VIEWPORT_PRESETS).toHaveLength(17);
    expect(new Set(VIEWPORT_PRESETS.map((preset) => preset.category))).toEqual(new Set(["Phone", "Tablet"]));
    for (const preset of VIEWPORT_PRESETS) {
      expect(isViewportSize(preset), preset.id).toBe(true);
      expect(preset.detail).toBe(`${preset.width} × ${preset.height}`);
    }
    expect(VIEWPORT_PRESETS.find((preset) => preset.id === "iphone-12-pro")).toMatchObject({
      label: "iPhone 12 Pro",
      category: "Phone",
      width: 390,
      height: 844,
    });
    expect(VIEWPORT_PRESETS.find((preset) => preset.id === "nest-hub")).toMatchObject({
      category: "Tablet",
      width: 1024,
      height: 600,
    });
  });

  it("turn to the orientation asked for, and keep their own without one", () => {
    expect(presetViewport("iphone-se")).toEqual({ kind: "preset", preset: "iphone-se", width: 375, height: 667 });
    expect(presetViewport("iphone-se", "landscape")).toMatchObject({ width: 667, height: 375 });
    expect(presetViewport("iphone-se", "portrait")).toMatchObject({ width: 375, height: 667 });
    // The Nest Hub lies down by itself.
    expect(presetViewport("nest-hub")).toMatchObject({ width: 1024, height: 600 });
    expect(presetViewport("nest-hub", "portrait")).toMatchObject({ width: 600, height: 1024 });
    expect(presetViewport("nest-hub", "landscape")).toMatchObject({ width: 1024, height: 600 });
  });
});

describe("a viewport's size", () => {
  it("is whole numbers from 240 to 3840 and no more area than 4K", () => {
    expect(isViewportSize({ width: 240, height: 240 })).toBe(true);
    expect(isViewportSize({ width: 3840, height: 2160 })).toBe(true);
    expect(isViewportSize({ width: 239, height: 600 })).toBe(false);
    expect(isViewportSize({ width: 3841, height: 600 })).toBe(false);
    expect(isViewportSize({ width: 3840, height: 2161 })).toBe(false);
    expect(isViewportSize({ width: 800.5, height: 600 })).toBe(false);
    expect(isViewportSize({ width: Number.NaN, height: 600 })).toBe(false);
  });

  it("is read from storage only when it is one", () => {
    expect(parseViewport({ kind: "fill" })).toEqual(FILL_VIEWPORT);
    expect(parseViewport({ kind: "freeform", width: 800, height: 600 })).toEqual({
      kind: "freeform",
      width: 800,
      height: 600,
    });
    expect(parseViewport({ kind: "preset", preset: "pixel-7", width: 915, height: 412 })).toEqual({
      kind: "preset",
      preset: "pixel-7",
      width: 915,
      height: 412,
    });
    for (const stored of [
      null,
      "fill",
      {},
      { kind: "freeform", width: 100, height: 600 },
      { kind: "freeform", width: "800", height: 600 },
      { kind: "preset", preset: "iphone-99", width: 375, height: 667 },
      { kind: "preset", width: 375, height: 667 },
      { kind: "window", width: 800, height: 600 },
    ])
      expect(parseViewport(stored), JSON.stringify(stored)).toBeNull();
  });

  it("has a key that tells two viewports apart", () => {
    expect(viewportKey(FILL_VIEWPORT)).toBe("fill");
    expect(viewportKey({ kind: "freeform", width: 800, height: 600 })).toBe("freeform:800:600:");
    expect(viewportKey(presetViewport("pixel-7"))).toBe("preset:412:915:pixel-7");
    expect(sameViewport(presetViewport("pixel-7"), presetViewport("samsung-galaxy-s20-ultra"))).toBe(false);
    expect(sameViewport({ kind: "fill" }, FILL_VIEWPORT)).toBe(true);
  });
});

describe("where the page is drawn", () => {
  it("fills the tab when the viewport is the tab's own", () => {
    expect(viewportLayout({ width: 800.4, height: 600.6 }, FILL_VIEWPORT)).toEqual({
      canvasWidth: 800,
      canvasHeight: 601,
      viewportX: 0,
      viewportY: 0,
      viewportWidth: 800,
      viewportHeight: 601,
      viewportScale: 1,
      fillsPanel: true,
    });
    expect(viewportEmulation(FILL_VIEWPORT, viewportLayout({ width: 800, height: 600 }, FILL_VIEWPORT))).toBeNull();
  });

  it("centres a page that fits, at its own size", () => {
    const layout = viewportLayout({ width: 1000, height: 900 }, presetViewport("iphone-se"));
    expect(layout).toMatchObject({
      viewportX: 313,
      viewportY: 117,
      viewportWidth: 375,
      viewportHeight: 667,
      viewportScale: 1,
      fillsPanel: false,
    });
  });

  it("scales a page that does not fit, keeping its shape", () => {
    const layout = viewportLayout({ width: 640, height: 500 }, { kind: "freeform", width: 1280, height: 800 });
    expect(layout.viewportScale).toBe(0.5);
    expect(layout).toMatchObject({ viewportX: 0, viewportY: 50, viewportWidth: 640, viewportHeight: 400 });
  });

  it("draws a zoomed page larger, and scales that", () => {
    const setting = presetViewport("iphone-se");
    const roomy = viewportLayout({ width: 1000, height: 1100 }, setting, 1.5);
    expect(roomy).toMatchObject({ viewportWidth: 562.5, viewportHeight: 1000.5, viewportScale: 1 });
    // The page lays out at the preset's size whatever the zoom: the view is told the size before zoom.
    expect(viewportEmulation(setting, roomy, 1.5)).toEqual({ width: 563, height: 1001, scale: 1 });
    const tight = viewportLayout({ width: 1000, height: 667 }, setting, 2);
    expect(tight).toMatchObject({ viewportWidth: 375, viewportHeight: 667, viewportScale: 0.5, viewportX: 313 });
    expect(viewportEmulation(setting, tight, 2)).toEqual({ width: 750, height: 1334, scale: 0.5 });
    expect(viewportEmulation(setting, viewportLayout({ width: 1000, height: 1000 }, setting), 1)).toEqual({
      width: 375,
      height: 667,
      scale: 1,
    });
  });

  it("leaves room for the device toolbar above and the rails beside and below", () => {
    const container = { width: 420, height: 800 };
    expect(deviceViewportArea(container)).toEqual({
      width: 420 - RESIZE_RAIL_SIZE * 2,
      height: 800 - DEVICE_TOOLBAR_HEIGHT - RESIZE_RAIL_SIZE,
    });
    const layout = deviceViewportLayout(container, presetViewport("iphone-se"));
    expect(layout).toMatchObject({
      canvasWidth: 420,
      canvasHeight: 800,
      viewportX: RESIZE_RAIL_SIZE + 13,
      viewportY: DEVICE_TOOLBAR_HEIGHT + 43,
      viewportWidth: 375,
      viewportHeight: 667,
      viewportScale: 1,
    });
    // A tab smaller than the toolbar and the rails still has a page of some size.
    expect(deviceViewportArea({ width: 5, height: 5 })).toEqual({ width: 1, height: 1 });
  });
});

describe("resizing by a rail", () => {
  it("keeps the grabbed rail under the pointer across the boundary where the page stops fitting", () => {
    const available = { width: 1120, height: 818 };
    expect(
      resizeViewportFromRail({ width: 1120, height: 818 }, { x: -100, y: -50 }, available, 1, "southeast"),
    ).toEqual({ width: 920, height: 718 });
    expect(
      resizeViewportFromRail({ width: 800, height: 600 }, { x: 300, y: 0 }, { width: 1200, height: 800 }, 1, "east"),
    ).toEqual({ width: 1300, height: 600 });
    expect(resizeViewportFromRail({ width: 560, height: 409 }, { x: -100, y: 0 }, available, 2, "east")).toEqual({
      width: 460,
      height: 409,
    });
  });

  it("moves the left rail the other way", () => {
    expect(
      resizeViewportFromRail({ width: 800, height: 600 }, { x: 50, y: 0 }, { width: 1200, height: 800 }, 1, "west"),
    ).toEqual({ width: 700, height: 600 });
    expect(
      resizeViewportFromRail({ width: 800, height: 600 }, { x: -50, y: 0 }, { width: 1200, height: 800 }, 1, "west"),
    ).toEqual({ width: 900, height: 600 });
  });

  it("stays within the limits", () => {
    expect(resizeFreeformViewport({ width: 300, height: 300 }, { x: -500, y: -500 })).toEqual({
      width: 240,
      height: 240,
    });
    expect(resizeFreeformViewport({ width: 3000, height: 2000 }, { x: 5000, y: 0 }, 1, "east")).toEqual({
      width: 3840,
      height: 2000,
    });
    const widest = resizeFreeformViewport({ width: 3840, height: 2000 }, { x: 0, y: 5000 }, 1, "south");
    expect(widest.width * widest.height).toBeLessThanOrEqual(VIEWPORT_MAX_AREA);
    expect(widest).toEqual({ width: 3840, height: 2160 });
  });

  it("keeps a locked shape", () => {
    expect(resizeFreeformViewport({ width: 800, height: 600 }, { x: 100, y: 0 }, 1, "east", 4 / 3)).toEqual({
      width: 900,
      height: 675,
    });
    expect(resizeFreeformViewport({ width: 800, height: 600 }, { x: 0, y: -150 }, 1, "south", 4 / 3)).toEqual({
      width: 600,
      height: 450,
    });
    // Not narrower than the limit lets the shorter side be.
    expect(resizeFreeformViewport({ width: 800, height: 600 }, { x: -5000, y: 0 }, 1, "east", 4 / 3)).toEqual({
      width: 320,
      height: 240,
    });
  });

  it("counts a pixel of the screen as less of the page when the page is zoomed", () => {
    expect(resizeFreeformViewport({ width: 800, height: 600 }, { x: 100, y: 50 }, 2)).toEqual({
      width: 850,
      height: 625,
    });
  });
});

describe("the device toolbar's first viewport", () => {
  it("is the default from Settings when that is a size", () => {
    const preset = presetViewport("ipad-mini");
    expect(viewportForToggle({ defaultViewport: preset, panel: { width: 900, height: 700 }, zoom: 1 })).toEqual(preset);
  });

  it("is otherwise the size the toolbar leaves of the tab, within the limits", () => {
    expect(viewportForToggle({ defaultViewport: FILL_VIEWPORT, panel: { width: 900, height: 700 }, zoom: 1 })).toEqual({
      kind: "freeform",
      width: 880,
      height: 652,
    });
    expect(responsiveViewportSize({ width: 900, height: 700 }, 2)).toEqual({ width: 440, height: 326 });
    expect(responsiveViewportSize({ width: 100, height: 100 })).toEqual({ width: 240, height: 240 });
    expect(viewportForToggle({ defaultViewport: FILL_VIEWPORT, panel: null, zoom: 1 })).toEqual({
      kind: "freeform",
      width: 1024,
      height: 768,
    });
  });
});

describe("a locked shape", () => {
  it("stays while the viewport still rounds to it, and follows a viewport changed some other way", () => {
    const ratio = 375 / 667;
    expect(lockedAspectRatio(ratio, presetViewport("iphone-se"))).toBe(ratio);
    expect(lockedAspectRatio(ratio, { kind: "freeform", width: 300, height: 534 })).toBe(ratio);
    expect(lockedAspectRatio(ratio, { kind: "freeform", width: 800, height: 600 })).toBe(800 / 600);
    expect(lockedAspectRatio(null, { kind: "freeform", width: 800, height: 600 })).toBeNull();
    expect(lockedAspectRatio(ratio, FILL_VIEWPORT)).toBeNull();
  });
});
