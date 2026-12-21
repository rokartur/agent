// The browser tab rendered to a string before it has a page, and what it tells its panel of where it is. The native
// page, its placement, its sound and its keys exist only in the app, where browser.e2e.ts and browser-tabs.e2e.ts drive
// them. Rows: plans/ade-t3-evidence/browser-tabs.md.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import { browserPreferences, withProfileAdded } from "./browser-prefs";
import { BrowserTab, findCount, pagePlacement, tabLocation } from "./browser-tab.tsx";
import { DEVICE_TOOLBAR_HEIGHT, presetViewport, RESIZE_RAIL_SIZE } from "./browser-viewport";

const labels = (markup: string) => [...markup.matchAll(/aria-label="([^"]*)"/g)].map((found) => found[1]);
const attributes = (markup: string, name: string) =>
  [...markup.matchAll(new RegExp(` ${name}="([^"]*)"`, "g"))].map((found) => found[1]);
const render = (tabs: ReactNode) =>
  renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}>{tabs}</QueryClientProvider>);
const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;

describe("the tab in the dock", () => {
  test("adds no landmark of its own: the dock's pane already carries the tab's name", () => {
    const markup = renderToStaticMarkup(
      <QueryClientProvider client={new QueryClient()}>
        <BrowserTab covered={false} />
      </QueryClientProvider>,
    );
    expect(markup).toContain("Search, or type an address or a file path");
    expect(markup).not.toMatch(/^<(section|main|nav|aside)\b/);
    expect(labels(markup)).not.toContain("Browser");
  });

  test("the find bar counts as the app's other find bars do", () => {
    expect(findCount("", { matches: 3, active: 1 })).toBe("");
    expect(findCount("word", null)).toBe("");
    expect(findCount("word", { matches: 0, active: 0 })).toBe("No matches");
    expect(findCount("word", { matches: 3, active: 2 })).toBe("2 of 3");
  });
});

describe("several tabs in one panel (BTAB-04, BTAB-05, BTAB-06)", () => {
  test("each tab names a native view of its own, for the window's keys and the tests to find", () => {
    const markup = render(
      <>
        <BrowserTab covered={false} />
        <BrowserTab covered={false} active={false} />
        <BrowserTab covered={false} session="s1" />
      </>,
    );
    const views = attributes(markup, "data-browser-tab");
    expect(views).toHaveLength(3);
    for (const view of views) expect(view).toMatch(UUID);
    expect(new Set(views).size).toBe(3);
    // The address bar, the menu and the start page are inside what the selector `[data-browser-tab]` holds.
    expect(markup.indexOf("data-browser-tab=")).toBeLessThan(markup.indexOf("Search, or type an address"));
  });

  test("no id repeats in the document when two tabs show their start pages", () => {
    const recent = new QueryClient();
    recent.setQueryData(["browser-recent"], [{ url: "https://example.com/", title: "Example", visited: 1 }]);
    const markup = renderToStaticMarkup(
      <QueryClientProvider client={recent}>
        <BrowserTab covered={false} />
        <BrowserTab covered={false} />
      </QueryClientProvider>,
    );
    expect(markup.match(/Recently visited/g)).toHaveLength(2);
    const ids = attributes(markup, "id");
    expect(ids.length).toBeGreaterThanOrEqual(4);
    expect(new Set(ids).size).toBe(ids.length);
    // Each section is still named by its own heading.
    for (const labelled of attributes(markup, "aria-labelledby")) expect(ids).toContain(labelled);
  });

  test("a tab without a page reports nothing of a native view, whatever its panel asks of it", () => {
    const markup = render(
      <BrowserTab
        covered={false}
        active={false}
        muted
        initialLocation="https://example.com/kept"
        onLocation={() => {
          throw new Error("a tab that has not started says nothing of where it is");
        }}
        onMutedChange={() => {
          throw new Error("nothing refused the sound");
        }}
      />,
    );
    expect(markup).toContain("Open a page");
    for (const name of ["data-browser-location", "data-browser-muted", "data-browser-audible", "data-browser-viewport"])
      expect(attributes(markup, name)).toEqual([]);
    // Where it is to start is not shown as where it is.
    expect(markup).not.toContain("example.com/kept");
  });
});

describe("where the tab says it is (BTAB-01)", () => {
  const idle = { opened: false, arriving: false, begun: false, initial: null, state: null };

  test("the start page is nowhere", () => {
    expect(tabLocation(idle)).toBeNull();
    // After the user went back to it, too.
    expect(tabLocation({ ...idle, begun: true, initial: "https://example.com/" })).toBeNull();
  });

  test("a tab that has yet to start where it was told to keeps quiet, so its panel keeps that address", () => {
    expect(tabLocation({ ...idle, initial: "https://example.com/" })).toBeUndefined();
    // Its first page is on its way to a view that does not exist yet.
    expect(tabLocation({ ...idle, initial: "https://example.com/", begun: true, arriving: true })).toBeUndefined();
    expect(tabLocation({ ...idle, begun: true, arriving: true })).toBeUndefined();
    // The view exists and has not reported.
    expect(tabLocation({ ...idle, begun: true, opened: true })).toBeUndefined();
  });

  test("a page that did not open leaves the tab on its start page", () => {
    expect(tabLocation({ ...idle, initial: "file:///gone.html", begun: true })).toBeNull();
  });

  test("an open tab says what the native view says, a Page server's null included", () => {
    const open = { ...idle, begun: true, opened: true };
    expect(tabLocation({ ...open, state: { location: "https://example.com/a#b" } })).toBe("https://example.com/a#b");
    expect(tabLocation({ ...open, state: { location: "file:///tmp/site/index.html" } })).toBe(
      "file:///tmp/site/index.html",
    );
    expect(tabLocation({ ...open, initial: "https://example.com/", state: { location: null } })).toBeNull();
  });
});

describe("where the page goes in the tab (WEB-06)", () => {
  const place = { x: 300, y: 80, width: 1000, height: 700 };

  test("a page of the tab's own size takes all of the tab's place, and is told nothing of its size", () => {
    expect(pagePlacement(place, null, 1)).toEqual({ bounds: place, emulation: null });
    expect(pagePlacement(place, null, 1.5)).toEqual({ bounds: place, emulation: null });
  });

  test("a page with a size of its own sits centred under the device toolbar and between the rails", () => {
    const phone = presetViewport("iphone-se");
    const tall = { ...place, height: 800 };
    const { bounds, emulation } = pagePlacement(tall, phone, 1);
    // It fits: drawn at its size, laid out at its size.
    expect(bounds).toMatchObject({ width: 375, height: 667 });
    expect(emulation).toEqual({ width: 375, height: 667, scale: 1 });
    const room = {
      width: tall.width - RESIZE_RAIL_SIZE * 2,
      height: tall.height - DEVICE_TOOLBAR_HEIGHT - RESIZE_RAIL_SIZE,
    };
    expect(bounds.x).toBe(tall.x + RESIZE_RAIL_SIZE + Math.round((room.width - 375) / 2));
    expect(bounds.y).toBe(tall.y + DEVICE_TOOLBAR_HEIGHT + Math.round((room.height - 667) / 2));
    // Nothing of it is under the toolbar or outside the tab's place.
    expect(bounds.y).toBeGreaterThanOrEqual(tall.y + DEVICE_TOOLBAR_HEIGHT);
    expect(bounds.x + bounds.width).toBeLessThanOrEqual(tall.x + tall.width - RESIZE_RAIL_SIZE);
    expect(bounds.y + bounds.height).toBeLessThanOrEqual(tall.y + tall.height - RESIZE_RAIL_SIZE);
  });

  test("a page larger than its room is drawn smaller and still laid out at its size", () => {
    const wide = { kind: "freeform", width: 1960, height: 1304 } as const;
    const { bounds, emulation } = pagePlacement(place, wide, 1);
    // 980 × 652 of room: half size.
    expect(emulation).toEqual({ width: 1960, height: 1304, scale: 0.5 });
    expect(bounds).toEqual({
      x: place.x + RESIZE_RAIL_SIZE,
      y: place.y + DEVICE_TOOLBAR_HEIGHT,
      width: 980,
      height: 652,
    });
  });

  test("the page's zoom makes its view larger, not its layout smaller", () => {
    const phone = presetViewport("iphone-se");
    const { bounds, emulation } = pagePlacement(place, phone, 1.5);
    // The view is 1.5 times the size, which zoomed pages lay out in as 375 × 667 of their own pixels.
    expect(emulation).toMatchObject({ width: 563, height: 1001 });
    expect(emulation!.scale).toBeCloseTo(652 / (667 * 1.5), 10);
    expect(bounds.height).toBeCloseTo(652, 10);
    expect(bounds.width).toBeCloseTo(375 * 1.5 * emulation!.scale, 10);
  });
});

describe("the profile a tab opens in (WEB-06)", () => {
  test("a tab without a page says nothing of a profile or a device, whichever it was given", () => {
    const added = withProfileAdded(browserPreferences.get(), "Work", "profile-work")!;
    browserPreferences.set({ profiles: added.profiles, defaultViewport: presetViewport("pixel-7") });
    try {
      const markup = render(
        <>
          <BrowserTab covered={false} />
          <BrowserTab covered={false} profile="profile-work" />
          <BrowserTab covered={false} profile="incognito" />
          <BrowserTab covered={false} profile="profile-gone" />
        </>,
      );
      expect(attributes(markup, "data-browser-tab")).toHaveLength(4);
      expect(attributes(markup, "data-browser-profile")).toEqual([]);
      expect(attributes(markup, "data-browser-device")).toEqual([]);
      // The device toolbar is the page's, and there is no page.
      expect(markup).not.toContain("data-browser-device-toolbar");
    } finally {
      browserPreferences.reset();
      browserPreferences.set({ profiles: [] });
    }
  });
});
