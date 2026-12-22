// Settings → Browser rendered to a string (WEB-02, WEB-06): the rows T3 Code has, under its words and ids.
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, test } from "vitest";
import { browserPreferences, PROFILE_MAX_COUNT, SEARCH_ENGINE_IDS, withProfileAdded } from "./browser-prefs";
import {
  BROWSER_SECTION,
  BrowserSettings,
  browserSettingsSection,
  chooseViewport,
  CUSTOM_SEARCH_URL_ROW,
  DEFAULT_APPEARANCE_ROW,
  DEFAULT_VIEWPORT_ROW,
  DEFAULT_ZOOM_ROW,
  PROFILES_ROW,
  SEARCH_ENGINE_ROW,
  searchEngineLabel,
  viewportChoice,
  withViewportDimension,
} from "./browser-settings";
import { FILL_VIEWPORT, presetViewport, VIEWPORT_PRESETS } from "./browser-viewport";
import { SettingsHashContext } from "./settings-layout";
import { mergeSections, builtInSections, settingsNavGroups } from "./settings-sections";

const ENTITIES: Record<string, string> = { "&#x27;": "'", "&quot;": '"', "&lt;": "<", "&gt;": ">", "&amp;": "&" };
const text = (markup: string) =>
  markup
    .replace(/<[^>]+>/g, " ")
    .replace(/&#x27;|&quot;|&lt;|&gt;|&amp;/g, (entity) => ENTITIES[entity] ?? entity)
    .replace(/\s+/g, " ");
const labels = (markup: string) => [...markup.matchAll(/aria-label="([^"]*)"/g)].map((found) => found[1]);
const row = (markup: string, id: string) => markup.includes(`id="${id}"`);
/** The profiles the list shows, by id and in its order. */
const listed = (markup: string) => [...markup.matchAll(/data-browser-profile="([^"]*)"/g)].map((found) => found[1]);
/** One profile's line of the list, without the tag that opens it. */
const line = (markup: string, id: string) => {
  const from = markup.indexOf(`data-browser-profile="${id}"`);
  return markup.slice(markup.indexOf(">", from) + 1).split("</li>")[0]!;
};
/** Whether the last `tag` of `markup` takes no input. */
const lastDisabled = (markup: string, tag: "button" | "input") =>
  / disabled=""/.test(markup.split(`<${tag}`).pop()!.split(">")[0]!);
/** The page with the fold at its foot opened, as a link or a search result for row `id` opens it. */
const landedOn = (id: string, readOnly = false) =>
  renderToStaticMarkup(
    <SettingsHashContext value={id}>
      <BrowserSettings readOnly={readOnly} />
    </SettingsHashContext>,
  );

afterEach(() => {
  browserPreferences.reset();
  // "Restore device defaults" keeps the profiles; a test starts without them.
  browserPreferences.set({ profiles: [] });
});

describe("Settings → Browser", () => {
  test("the section sits after Threads among Agents, under T3 Code's path and icon", () => {
    const section = browserSettingsSection();
    expect(section).toMatchObject({
      id: "browser",
      title: "Browser",
      group: "agents",
      icon: "globe",
      after: "threads",
    });
    expect(BROWSER_SECTION).toBe("browser");
    // Its scope is picked like any other section's; a "device" section would hide the scope a project row needs.
    expect(section.scope).toBeUndefined();
    expect(section.search).toEqual([
      { id: "browser-profiles", title: "Browser profiles", searchTerms: ["Browsing"] },
      {
        id: "browser-floating-preview",
        title: "Floating browser preview",
        searchTerms: ["Picture-in-Picture agent pages"],
      },
      {
        id: "browser-recording",
        title: "Tab recording",
        searchTerms: ["Frames per second", "Clicks", "Browser shortcuts", "Cursor"],
      },
      { id: "browser-open-links", title: "Open links in", searchTerms: ["terminal system built-in"] },
      { id: "browser-default-profile", title: "Default browser profile", targetId: "browser-profiles" },
      {
        id: "browser-search-engine",
        title: "Search engine",
        searchTerms: ["address bar duckduckgo google bing brave kagi ecosia custom url"],
      },
      {
        id: "browser-default-viewport",
        title: "Default browser viewport",
        searchTerms: ["preview size width height device desktop mobile rotate"],
      },
      {
        id: "browser-default-zoom",
        title: "Default browser zoom",
        searchTerms: ["preview page scale tabs percent"],
      },
      {
        id: "browser-default-appearance",
        title: "Default browser appearance",
        searchTerms: ["preview color scheme light dark system os"],
      },
    ]);
    const merged = mergeSections(builtInSections({ project: false }), [section]);
    const agents = settingsNavGroups(merged).find((group) => group.heading === "Agents")!;
    const order = agents.sections.map((entry) => entry.id);
    expect(order.indexOf("browser")).toBe(order.indexOf("threads") + 1);
  });

  test("the search engine row offers T3 Code's engines and says what it changes", () => {
    const markup = renderToStaticMarkup(<BrowserSettings readOnly={false} />);
    expect(row(markup, SEARCH_ENGINE_ROW)).toBe(true);
    expect(text(markup)).toContain("Browsing");
    expect(text(markup)).toContain("Search engine");
    expect(text(markup)).toContain("What the address bar searches when you type something that isn't a URL.");
    expect(text(markup)).toContain("DuckDuckGo");
    // Nothing to reset and no custom URL to type while the default engine is chosen.
    expect(labels(markup)).not.toContain("Reset search engine to default");
    expect(row(markup, CUSTOM_SEARCH_URL_ROW)).toBe(false);
    expect(markup).not.toContain("inert");
    expect(SEARCH_ENGINE_IDS.map(searchEngineLabel)).toEqual([
      "DuckDuckGo",
      "Google",
      "Bing",
      "Brave Search",
      "Kagi",
      "Ecosia",
      "Custom",
    ]);
  });

  test("a custom engine asks for its URL and says what happens until the URL can be used", () => {
    browserPreferences.set({ searchEngine: "custom" });
    const empty = renderToStaticMarkup(<BrowserSettings readOnly={false} />);
    expect(row(empty, CUSTOM_SEARCH_URL_ROW)).toBe(true);
    expect(text(empty)).toContain("Custom search URL");
    expect(text(empty)).toContain("Use %s where the search terms go.");
    expect(text(empty)).toContain("Enter an http or https URL containing %s. Searches use DuckDuckGo until then.");
    expect(empty).toContain('placeholder="https://example.com/search?q=%s"');
    expect(empty).toContain('maxLength="2048"');
    expect(labels(empty)).toContain("Reset search engine to default");

    browserPreferences.set({ customSearchUrl: "https://search.example/?q=%s" });
    const usable = renderToStaticMarkup(<BrowserSettings readOnly={false} />);
    expect(usable).toContain('value="https://search.example/?q=%s"');
    expect(text(usable)).not.toContain("Searches use DuckDuckGo until then.");

    // Another engine keeps the URL out of sight, and the reset stays: the stored URL is still not the default.
    browserPreferences.set({ searchEngine: "google" });
    const named = renderToStaticMarkup(<BrowserSettings readOnly={false} />);
    expect(row(named, CUSTOM_SEARCH_URL_ROW)).toBe(false);
    expect(named).not.toContain("search.example");
    expect(labels(named)).toContain("Reset search engine to default");
  });

  test("the profiles row comes first and lists the profiles that keep something, the default one marked", () => {
    const markup = renderToStaticMarkup(<BrowserSettings readOnly={false} />);
    expect(row(markup, PROFILES_ROW)).toBe(true);
    expect(markup.indexOf(`id="${PROFILES_ROW}"`)).toBeLessThan(markup.indexOf(`id="${SEARCH_ENGINE_ROW}"`));
    expect(text(markup)).toContain("Browser profiles");
    expect(text(markup)).toContain(
      "Profiles separate cookies and logins. An incognito tab keeps nothing once it is closed.",
    );
    expect(text(markup)).toContain("Add profile");
    // Incognito keeps nothing, so there is nothing of it to name, clear or remove.
    expect(listed(markup)).toEqual(["default"]);
    expect(labels(markup)).toContain("Default options");
    // The built-in profile is named, not renamed; its name and its mark are the same word.
    expect(text(markup)).not.toContain("Rename ");
    expect(text(line(markup, "default")).match(/Default/g)).toHaveLength(2);

    const added = withProfileAdded(browserPreferences.get(), "New profile", "profile-work")!;
    browserPreferences.set({ profiles: added.profiles, defaultProfileId: "profile-work" });
    const two = renderToStaticMarkup(<BrowserSettings readOnly={false} />);
    expect(listed(two)).toEqual(["default", "profile-work"]);
    expect(text(line(two, "profile-work"))).toContain("Rename New profile");
    expect(labels(two)).toContain("New profile options");
    expect(line(two, "profile-work")).toContain('value="New profile"');
    expect(line(two, "profile-work")).toContain('maxLength="48"');
    // The mark went with the default.
    expect(text(line(two, "profile-work"))).toContain("Default");
    expect(text(line(two, "default")).match(/Default/g)).toHaveLength(1);
  });

  test("no profile is added past the limit, and the button says why", () => {
    let preferences = browserPreferences.get();
    for (let index = 0; index < PROFILE_MAX_COUNT; index += 1) {
      const added = withProfileAdded(preferences, "Work", `profile-${index}`)!;
      preferences = { ...preferences, profiles: added.profiles };
    }
    browserPreferences.set({ profiles: preferences.profiles });
    expect(withProfileAdded(browserPreferences.get(), "Work")).toBeNull();
    const markup = renderToStaticMarkup(<BrowserSettings readOnly={false} />);
    expect(listed(markup)).toHaveLength(PROFILE_MAX_COUNT + 1);
    const add = markup.split("Add profile")[0]!;
    expect(lastDisabled(add, "button")).toBe(true);
    expect(add.split("<button").pop()).toContain('title="You’ve reached the profile limit"');
    // With room for more it takes a click and says nothing.
    browserPreferences.set({ profiles: preferences.profiles.slice(1) });
    const room = renderToStaticMarkup(<BrowserSettings readOnly={false} />).split("Add profile")[0]!;
    expect(lastDisabled(room, "button")).toBe(false);
    expect(room.split("<button").pop()).not.toContain("title=");
  });

  test("the fold holds a new tab's viewport, zoom and appearance, each with T3 Code's words", () => {
    // Closed until a link or a search result lands in it.
    const closed = renderToStaticMarkup(<BrowserSettings readOnly={false} />);
    expect(text(closed)).toContain("Advanced");
    expect(closed).toContain('aria-expanded="false"');
    for (const id of [DEFAULT_VIEWPORT_ROW, DEFAULT_ZOOM_ROW, DEFAULT_APPEARANCE_ROW])
      expect(row(closed, id)).toBe(false);

    for (const id of [DEFAULT_VIEWPORT_ROW, DEFAULT_ZOOM_ROW, DEFAULT_APPEARANCE_ROW]) {
      const open = landedOn(id);
      expect(open).toContain('aria-expanded="true"');
      expect(row(open, DEFAULT_VIEWPORT_ROW) && row(open, DEFAULT_ZOOM_ROW) && row(open, DEFAULT_APPEARANCE_ROW)).toBe(
        true,
      );
    }
    const open = landedOn(DEFAULT_VIEWPORT_ROW);
    expect(open.indexOf(`id="${DEFAULT_VIEWPORT_ROW}"`)).toBeLessThan(open.indexOf(`id="${DEFAULT_ZOOM_ROW}"`));
    expect(open.indexOf(`id="${DEFAULT_ZOOM_ROW}"`)).toBeLessThan(open.indexOf(`id="${DEFAULT_APPEARANCE_ROW}"`));
    for (const words of [
      "Default browser viewport",
      "Tab size for you and agents. Fill fits the panel; other sizes show the device toolbar.",
      "Fill panel",
      "Default browser zoom",
      "Page zoom applied to new browser tabs.",
      "100%",
      "Default browser appearance",
      "The color scheme pages are told to prefer. System follows your OS setting.",
      "System",
    ]) {
      expect(text(open)).toContain(words);
    }
    // The defaults are what the rows start at: nothing to reset, and no size to type for a tab that fills its panel.
    expect(labels(open).filter((label) => label?.startsWith("Reset default browser"))).toEqual([]);
    expect(text(open)).not.toContain("Default viewport width");

    browserPreferences.set({
      defaultViewport: { kind: "freeform", width: 390, height: 844 },
      defaultZoom: 1.25,
      defaultAppearance: "dark",
    });
    const changed = landedOn(DEFAULT_ZOOM_ROW);
    expect(labels(changed)).toEqual(
      expect.arrayContaining([
        "Reset default browser viewport to default",
        "Reset default browser zoom to default",
        "Reset default browser appearance to default",
        "Rotate to landscape",
      ]),
    );
    expect(text(changed)).toContain("Default viewport width");
    expect(text(changed)).toContain("Default viewport height");
    expect(changed).toContain('value="390"');
    expect(changed).toContain('value="844"');
    expect(text(changed)).toContain("Responsive");
    expect(text(changed)).toContain("125%");
    expect(text(changed)).toContain("Dark");
    browserPreferences.set({ defaultViewport: { kind: "freeform", width: 844, height: 390 } });
    expect(labels(landedOn(DEFAULT_VIEWPORT_ROW))).toContain("Rotate to portrait");
  });

  test("a default viewport is the panel's own, a named size or one typed in", () => {
    const [first] = VIEWPORT_PRESETS;
    expect(viewportChoice(FILL_VIEWPORT)).toBe("fill");
    expect(viewportChoice({ kind: "freeform", width: 500, height: 400 })).toBe("responsive");
    expect(viewportChoice(presetViewport(first!.id))).toBe(first!.id);

    // "Responsive" starts from the size there was, and from T3 Code's 1280 × 800 when there was none.
    expect(chooseViewport(FILL_VIEWPORT, "responsive")).toEqual({ kind: "freeform", width: 1280, height: 800 });
    const named = presetViewport(first!.id);
    expect(chooseViewport(named, "responsive")).toEqual({ kind: "freeform", width: named.width, height: named.height });
    expect(chooseViewport(named, "fill")).toEqual(FILL_VIEWPORT);
    expect(chooseViewport(FILL_VIEWPORT, first!.id)).toEqual(named);
    // A choice the list does not have changes nothing.
    expect(chooseViewport(named, "elsewhere")).toBe(named);

    const typed = { kind: "freeform", width: 500, height: 400 } as const;
    expect(withViewportDimension(typed, "width", "640")).toEqual({ kind: "freeform", width: 640, height: 400 });
    expect(withViewportDimension(typed, "height", " 900 ")).toEqual({ kind: "freeform", width: 500, height: 900 });
    // A named size with one side typed over is a size of its own.
    expect(withViewportDimension(named, "width", String(named.width + 1))).toEqual({
      kind: "freeform",
      width: named.width + 1,
      height: named.height,
    });
    // What is not a size, and what is already the size, leave the setting as it was.
    for (const refused of ["", "  ", "wide", "0", "-5", "12.5", "100000", "500"]) {
      expect(withViewportDimension(typed, "width", refused)).toBe(typed);
    }
    expect(withViewportDimension(FILL_VIEWPORT, "width", "640")).toBe(FILL_VIEWPORT);
  });

  test("at a project's scope the rows show this device's choice and take no input", () => {
    const added = withProfileAdded(browserPreferences.get(), "Work", "profile-work")!;
    browserPreferences.set({
      searchEngine: "custom",
      customSearchUrl: "https://search.example/?q=%s",
      profiles: added.profiles,
    });
    const markup = renderToStaticMarkup(<BrowserSettings readOnly />);
    // Floating preview, recording, link destination, engine and URL with the fold closed.
    expect(markup.match(/ inert=""/g)).toHaveLength(5);
    expect(row(markup, "browser-recording")).toBe(true);
    expect(markup).toContain("Saved on this device. Select This device to change it.");
    expect(markup).toContain('value="https://search.example/?q=%s"');
    expect(labels(markup)).not.toContain("Reset search engine to default");
    // The profiles are shown, and none can be added, renamed or acted on.
    expect(listed(markup)).toEqual(["default", "profile-work"]);
    expect(lastDisabled(markup.split("Add profile")[0]!, "button")).toBe(true);
    for (const id of ["default", "profile-work"]) expect(lastDisabled(line(markup, id), "button")).toBe(true);
    expect(lastDisabled(line(markup, "profile-work"), "input")).toBe(true);
    // At this device's scope the same controls take input.
    const device = renderToStaticMarkup(<BrowserSettings readOnly={false} />);
    for (const id of ["default", "profile-work"]) expect(lastDisabled(line(device, id), "button")).toBe(false);
    expect(lastDisabled(line(device, "profile-work"), "input")).toBe(false);

    // With the fold open its three rows are as inert, and offer no reset.
    browserPreferences.set({ defaultZoom: 1.5 });
    const open = landedOn(DEFAULT_ZOOM_ROW, true);
    expect(open.match(/ inert=""/g)).toHaveLength(8);
    expect(labels(open).filter((label) => label?.startsWith("Reset default browser"))).toEqual([]);
  });
});
