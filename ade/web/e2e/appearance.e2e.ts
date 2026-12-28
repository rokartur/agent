// T3-143/144/145: the appearance settings in the built app, driven as a person would. Every scenario checks what the
// settings do to the real window: colors are read off pictures of it, attributes and variables are those the web
// interface had on its root element, by the same names. The last groups check what a theme must never do: stand
// between the user and something Agent asks them.
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, truncateSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { Locator, Page } from "@playwright/test";
import { dialogOver, invoke, newHome } from "./app";
import { PERMISSION, answers, cancels, holds, release } from "./appearance-agent";
import { appearance, expect, rootVar, saved, settled, test, type Session } from "./appearance-host";
import { borderOf, contrastOf, groundOf, read } from "./drawn";
import AxeBuilder from "./gpui/axe";
import { contrast } from "./gpui/picture";

const attr = (page: Page, name: string) => page.evaluate((key) => document.documentElement.getAttribute(key), name);
const modifier = (page: Page) =>
  page.evaluate(() => (/Mac|iPhone|iPad/i.test(navigator.platform) ? "Meta" : "Control"));

const choose = (page: Page, group: string, option: string) =>
  appearance(page)
    .getByRole("group", { name: group, exact: true })
    .getByRole("button", { name: option, exact: true })
    .click();
const slider = (page: Page, name: string) => appearance(page).getByRole("slider", { name, exact: true });
/** A section of the page, by its heading. */
const section = (page: Page, name: string) => appearance(page).getByRole("region", { name, exact: true });
/** The rows few people change, which a section keeps folded behind "Advanced" until they are asked for. */
const advanced = (page: Page, name: string) => section(page, name).locator("summary");
const card = (page: Page, id: string) => page.locator(`.appearance-theme[data-theme-id="${id}"]`);

/** The composer of the open thread. */
const COMPOSER = '[data-slot="prompt-input"]';

const thread = (page: Page) => page.getByTestId("chat");
const prompt = (page: Page) => thread(page).getByRole("textbox", { name: "Message" });
const approval = (page: Page) => page.getByRole("group", { name: PERMISSION.title });
/** A button of the kit with a border in the border token: the secondary one that opens the import dialog. */
const bordered = (page: Page) => appearance(page).getByRole("button", { name: "Import theme…" });
/**
 * Does `what` and watches the panel of the animation preview: every place it was seen in between where it stood and
 * where it came to rest, and how long it was on its way.
 */
async function movesOf(page: Page, what: () => Promise<void>) {
  const place = async () => Math.round(((await page.getByTestId("panel-demo").boundingBox())?.x ?? 0) * 10) / 10;
  const from = await place();
  await what();
  const started = Date.now();
  const seen = [await place()];
  let changed = started;
  while (Date.now() - changed < 300) {
    const now = await place();
    if (now === seen.at(-1)) continue;
    seen.push(now);
    changed = Date.now();
  }
  return { between: seen.slice(0, -1).filter((x) => x !== from), lasted: changed - started };
}

/** Opens the import dialog and brings in `text`. */
async function importTheme(page: Page, text: string) {
  await appearance(page).getByRole("button", { name: "Import theme…" }).click();
  const dialog = dialogOver(page);
  await dialog.getByLabel("Theme text").fill(text);
  await dialog.getByRole("button", { name: "Import", exact: true }).click();
  return dialog;
}

const night = (name = "Night", colors: Record<string, string> = {}) =>
  JSON.stringify({
    name,
    mode: "light",
    colors: { background: "#ffeedd", foreground: "#221100", "primary.background": "#cc3300", ...colors },
  });

test.describe("color scheme and themes", () => {
  test("the system scheme follows the system, and a choice wins over it and survives a restart", async ({
    session,
  }) => {
    let { page } = session;
    await page.emulateMedia({ colorScheme: "dark" });
    await expect.poll(() => attr(page, "data-theme")).toBe("dark");
    await page.emulateMedia({ colorScheme: "light" });
    await expect.poll(() => attr(page, "data-theme")).toBe("light");
    expect(await saved(page), "nothing is written before a change").toBeNull();

    await choose(page, "Color scheme", "Dark");
    await expect.poll(() => attr(page, "data-theme")).toBe("dark");
    expect((await saved(page))?.settings.scheme).toBe("dark");

    page = await session.restart();
    expect(await attr(page, "data-theme")).toBe("dark");
    await expect(
      appearance(page).getByRole("group", { name: "Color scheme", exact: true }).getByRole("button", { name: "Dark" }),
    ).toHaveAttribute("aria-pressed", "true");
  });

  test("picking a theme repaints the interface, and hovering previews it without keeping it", async ({ session }) => {
    const { page } = session;
    await choose(page, "Color scheme", "Light");
    const before = await rootVar(page, "--background");
    // The window itself, not only the variable.
    const window = () => groundOf(appearance(page));
    const windowBefore = await window();
    const ocean = card(page, "ocean");

    await ocean.hover();
    await expect.poll(() => rootVar(page, "--background")).not.toBe(before);
    // A card under the pointer is tried on, not chosen: the one that is checked stays the chosen one.
    await expect(ocean).toHaveAttribute("aria-checked", "false");
    await expect(card(page, "agent")).toHaveAttribute("aria-checked", "true");
    await appearance(page).getByRole("heading", { name: "Appearance", level: 1 }).hover();
    await expect.poll(() => rootVar(page, "--background")).toBe(before);
    expect(await saved(page), "a preview is not saved").toMatchObject({ settings: { scheme: "light" } });
    expect((await saved(page))?.settings.lightTheme).not.toBe("ocean");

    await ocean.click();
    await expect(ocean).toHaveAttribute("aria-checked", "true");
    const chosen = await rootVar(page, "--background");
    expect(chosen).not.toBe(before);
    await expect.poll(window).not.toBe(windowBefore);
    expect((await saved(page))?.settings.lightTheme).toBe("ocean");

    const restarted = await session.restart();
    expect(await rootVar(restarted, "--background")).toBe(chosen);
    await expect(card(restarted, "ocean")).toHaveAttribute("aria-checked", "true");
  });

  test("a pointer left over a theme does not try it on when a dialog closes over it", async ({ session }) => {
    const { page } = session;
    // The card that is brought in must not move Ocean to another row.
    await page.setViewportSize({ width: 1440, height: 900 });
    await choose(page, "Color scheme", "Light");
    const ocean = card(page, "ocean");
    const under = () =>
      page.evaluate(
        ([x, y]) => document.elementFromPoint(x!, y!)?.closest(".appearance-theme")?.getAttribute("data-theme-id"),
        at,
      );
    await ocean.hover();
    const resting = (await ocean.boundingBox())!;
    const at = [resting.x + resting.width / 2, resting.y + resting.height / 2];
    await expect.poll(() => rootVar(page, "--background")).not.toBe("#ffeedd");
    const tried = await rootVar(page, "--background");

    // From here on the keyboard does everything: the pointer stays where it is, over Ocean.
    await bordered(page).focus();
    await page.keyboard.press("Enter");
    const dialog = dialogOver(page);
    await dialog.getByLabel("Theme text").fill(night());
    await dialog.getByRole("button", { name: "Import", exact: true }).press("Enter");
    await expect(dialog).toHaveCount(0);
    await expect(card(page, "night")).toHaveAttribute("aria-checked", "true");
    // The dialog is gone and Ocean is under the pointer again, which has not moved: the theme that was brought in
    // is the one that is shown.
    await expect.poll(under).toBe("ocean");
    await settled(page);
    expect(await rootVar(page, "--background")).toBe("#ffeedd");
    expect(await groundOf(appearance(page))).toBe("rgb(255, 238, 221)");

    // Moved, the pointer tries Ocean on as before, and the chosen theme stays chosen.
    const box = (await ocean.boundingBox())!;
    await page.mouse.move(box.x + box.width / 2 + 3, box.y + box.height / 2 + 3);
    await expect.poll(() => rootVar(page, "--background")).toBe(tried);
    await expect(card(page, "night")).toHaveAttribute("aria-checked", "true");
    expect((await saved(page))?.settings.lightTheme).toBe("night");
  });

  test("a theme is picked and previewed from the keyboard alone", async ({ session }) => {
    const { page } = session;
    await choose(page, "Color scheme", "Light");
    await card(page, "agent").focus();
    const before = await rootVar(page, "--background");
    await page.keyboard.press("ArrowRight");
    await expect(card(page, "grove")).toBeFocused();
    await expect.poll(() => rootVar(page, "--background")).not.toBe(before);
    // The focus tries a theme on as the pointer does.
    await expect(card(page, "grove")).toHaveAttribute("aria-checked", "false");
    await page.keyboard.press("Space");
    await expect(card(page, "grove")).toHaveAttribute("aria-checked", "true");
    expect((await saved(page))?.settings.lightTheme).toBe("grove");
  });

  test("the light and dark themes are chosen apart, and a select lists only themes with a palette for its mode", async ({
    session,
  }) => {
    const { page } = session;
    await choose(page, "Color scheme", "System");
    await page.getByRole("combobox", { name: /^Dark theme/ }).click();
    await page.getByRole("option", { name: "Ember" }).click();
    expect((await saved(page))?.settings).toMatchObject({ darkTheme: "ember" });
    expect((await saved(page))?.settings.lightTheme).not.toBe("ember");
  });
});

test.describe("contrast, high contrast, reduced motion", () => {
  test("the contrast slider changes the text of the interface, by keyboard, and undo and redo walk it back", async ({
    session,
  }) => {
    const { page } = session;
    const mod = await modifier(page);
    await choose(page, "Color scheme", "Light");
    const muted = () => rootVar(page, "--text-muted");
    const border = () => borderOf(bordered(page));
    const [mutedBefore, borderBefore] = [await muted(), await border()];

    const contrast = slider(page, "Contrast");
    await contrast.focus();
    await page.keyboard.press("End");
    await expect(contrast).toHaveAttribute("aria-valuetext", "200%");
    expect(await muted()).not.toBe(mutedBefore);
    expect(await border()).not.toBe(borderBefore);
    expect((await saved(page))?.settings.contrast).toBe(200);

    await page.keyboard.press("Home");
    await expect(contrast).toHaveAttribute("aria-valuetext", "50%");
    expect(await muted()).not.toBe(mutedBefore);

    // Not in a text field: the page owns undo.
    await appearance(page).getByRole("heading", { name: "Appearance", level: 1 }).focus();
    await page.keyboard.press(`${mod}+z`);
    await expect(contrast).toHaveAttribute("aria-valuetext", "200%");
    await page.keyboard.press(`${mod}+z`);
    await expect(contrast).toHaveAttribute("aria-valuetext", "100%");
    // The kit moves a color to its new value over a moment: what is asked is where it comes to rest.
    await expect.poll(muted).toBe(mutedBefore);
    await expect.poll(border).toBe(borderBefore);
    await page.keyboard.press(`${mod}+Shift+z`);
    await expect(contrast).toHaveAttribute("aria-valuetext", "200%");

    await appearance(page).getByRole("button", { name: "Undo" }).click();
    await appearance(page).getByRole("button", { name: "Redo" }).click();
    await expect(contrast).toHaveAttribute("aria-valuetext", "200%");
  });

  test("the contrast slider works from the colors of the theme in use, on every paint and after a restart", async ({
    session,
  }) => {
    let { page } = session;
    await choose(page, "Color scheme", "Light");
    // A theme with text colors of its own: the slider has to mix these, not the kit's.
    await importTheme(page, night("Inked", { "secondary.foreground": "#336699", "muted.foreground": "#557711" }));
    await expect(card(page, "inked")).toHaveAttribute("aria-checked", "true");
    const contrast = slider(page, "Contrast");
    await contrast.focus();
    await page.keyboard.press("End");
    await expect(contrast).toHaveAttribute("aria-valuetext", "200%");
    // The theme is painted twice, the second time once the system accent is known: the colors must hold then too.
    await settled(page);
    await page.waitForTimeout(300);
    for (const [token, own] of [
      ["--text-secondary", "#336699"],
      ["--text-muted", "#557711"],
    ] as const) {
      const value = await rootVar(page, token);
      expect(value, token).toMatch(/^color-mix\(/);
      expect(value, token).toContain(own);
    }

    page = await session.restart();
    await expect(slider(page, "Contrast")).toHaveAttribute("aria-valuetext", "200%");
    await page.waitForTimeout(300);
    expect(await rootVar(page, "--text-secondary")).toContain("#336699");
    expect(await rootVar(page, "--text-muted")).toContain("#557711");
  });

  test("a value outside the limits in storage is clamped, never trusted", async ({ session }) => {
    let { page } = session;
    await page.evaluate(() =>
      localStorage.setItem(
        "agent.appearance.v1",
        JSON.stringify({
          version: 1,
          settings: { contrast: 9999, fontSizeInterface: -4, glass: "x", scheme: "neon" },
          themes: [],
        }),
      ),
    );
    page = await session.restart();
    await expect(slider(page, "Contrast")).toHaveAttribute("aria-valuetext", "200%");
    expect(await rootVar(page, "--appearance-font-size-ui")).toMatch(/^12px$/);
    await expect(
      appearance(page)
        .getByRole("group", { name: "Color scheme", exact: true })
        .getByRole("button", { name: "System" }),
    ).toHaveAttribute("aria-pressed", "true");
  });

  test("the system's high-contrast setting is followed, and the page says so", async ({ session }) => {
    const { page } = session;
    await choose(page, "Color scheme", "Light");
    const before = await rootVar(page, "--text-muted");
    await page.emulateMedia({ contrast: "more" });
    await expect.poll(() => attr(page, "data-high-contrast")).toBe("true");
    expect(await rootVar(page, "--text-muted")).not.toBe(before);
    await expect(appearance(page).getByText("contrast is at least 150%")).toBeVisible();
    await page.emulateMedia({ contrast: "no-preference" });
    await expect.poll(() => attr(page, "data-high-contrast")).not.toBe("true");
    expect(await rootVar(page, "--text-muted")).toBe(before);
  });

  test("high contrast on turns it on whatever the system says, and survives a restart", async ({ session }) => {
    let { page } = session;
    await choose(page, "High contrast", "On");
    await expect.poll(() => attr(page, "data-high-contrast")).toBe("true");
    page = await session.restart();
    expect(await attr(page, "data-high-contrast")).toBe("true");
  });

  test("reduced motion, from the system or the page, stops the animation of panels whatever the slider says", async ({
    session,
  }) => {
    let { page } = session;
    await page.emulateMedia({ reducedMotion: "no-preference" });
    // Panels are given the longest animation there is, so that its absence is reduced motion's doing.
    await advanced(page, "Layout and motion").click();
    const duration = slider(page, "Panel animation");
    await duration.focus();
    await page.keyboard.press("End");
    await expect(duration).toHaveAttribute("aria-valuetext", "400 ms");
    await expect.poll(() => rootVar(page, "--appearance-panel-duration")).toBe("400ms");
    const preview = section(page, "Layout and motion").getByRole("button", { name: "Preview the animation" });

    await page.emulateMedia({ reducedMotion: "reduce" });
    await expect.poll(() => attr(page, "data-reduced-motion")).toBe("true");
    expect(await rootVar(page, "--appearance-panel-duration")).toBe("0ms");
    // The slider keeps what it was set to, and the row says why panels stand still.
    await expect(duration).toHaveAttribute("aria-valuetext", "400 ms");
    await expect(
      appearance(page).getByText("Motion is reduced, so panels do not animate whatever this says."),
    ).toBeVisible();
    const still = await movesOf(page, () => preview.click());
    await expect(page.getByTestId("panel-demo")).toHaveAttribute("data-open", "false");
    expect(still.between, "the preview moves at once, with nothing animated").toEqual([]);

    await page.emulateMedia({ reducedMotion: "no-preference" });
    await expect.poll(() => attr(page, "data-reduced-motion")).not.toBe("true");
    expect(await rootVar(page, "--appearance-panel-duration")).toBe("400ms");

    await choose(page, "Reduce motion", "On");
    await expect.poll(() => attr(page, "data-reduced-motion")).toBe("true");
    expect(await rootVar(page, "--appearance-panel-duration")).toBe("0ms");
    await expect(duration).toHaveAttribute("aria-valuetext", "400 ms");
    const stillToo = await movesOf(page, () => preview.click());
    await expect(page.getByTestId("panel-demo")).toHaveAttribute("data-open", "true");
    expect(stillToo.between, "nor with motion reduced by the page").toEqual([]);

    // Both are saved as set, and a window that starts with them still animates nothing.
    page = await session.restart();
    await page.emulateMedia({ reducedMotion: "no-preference" });
    expect((await saved(page))!.settings).toMatchObject({ panelAnimationMs: 400, reducedMotion: "on" });
    expect(await attr(page, "data-reduced-motion")).toBe("true");
    expect(await rootVar(page, "--appearance-panel-duration")).toBe("0ms");
  });
});

test.describe("layout", () => {
  test("panel animation is behind Advanced, set from the keyboard, runs the preview for as long as it says, and is kept", async ({
    session,
  }) => {
    let { page } = session;
    await page.emulateMedia({ reducedMotion: "no-preference" });
    const duration = slider(page, "Panel animation");
    // Folded away as shipped, and opened from the keyboard.
    await expect(duration).toBeHidden();
    await advanced(page, "Layout and motion").focus();
    await page.keyboard.press("Enter");
    await expect(duration).toBeVisible();
    await expect(duration).toHaveAttribute("aria-valuetext", "Off");
    expect(await rootVar(page, "--appearance-panel-duration")).toBe("0ms");

    await duration.focus();
    await page.keyboard.press("End");
    await expect(duration).toHaveAttribute("aria-valuetext", "400 ms");
    await page.keyboard.press("ArrowLeft");
    await expect(duration).toHaveAttribute("aria-valuetext", "390 ms");
    await expect.poll(() => rootVar(page, "--appearance-panel-duration")).toBe("390ms");
    expect((await saved(page))!.settings.panelAnimationMs).toBe(390);

    // The preview is a panel that opens and closes in that time.
    const demo = page.getByTestId("panel-demo");
    const preview = section(page, "Layout and motion").getByRole("button", { name: "Preview the animation" });
    await expect(demo).toHaveAttribute("data-open", "true");
    const moved = await movesOf(page, () => preview.click());
    await expect(demo).toHaveAttribute("data-open", "false");
    expect(moved.between.length, "the panel is seen on its way").toBeGreaterThan(1);
    expect(moved.between, "it goes one way").toEqual([...moved.between].sort((a, b) => b - a));
    expect(moved.lasted).toBeGreaterThan(250);
    expect(moved.lasted).toBeLessThan(900);

    await page.keyboard.press("Home");
    await duration.focus();
    await page.keyboard.press("Home");
    await expect(duration).toHaveAttribute("aria-valuetext", "Off");
    const back = await movesOf(page, () => preview.click());
    await expect(demo).toHaveAttribute("data-open", "true");
    expect(back.between, "off, the panel is there at once").toEqual([]);

    await duration.focus();
    await page.keyboard.press("ArrowRight");
    await expect(duration).toHaveAttribute("aria-valuetext", "10 ms");
    page = await session.restart();
    await page.emulateMedia({ reducedMotion: "no-preference" });
    expect((await saved(page))!.settings.panelAnimationMs).toBe(10);
    expect(await rootVar(page, "--appearance-panel-duration")).toBe("10ms");
    // The fold is the page's, not a setting: it starts closed again.
    await expect(slider(page, "Panel animation")).toBeHidden();
    await advanced(page, "Layout and motion").click();
    await expect(slider(page, "Panel animation")).toHaveAttribute("aria-valuetext", "10 ms");
  });

  test("the environment mark and the shared panel width are saved, reach the window and reset as one step", async ({
    session,
  }) => {
    let { page } = session;
    const share = () => appearance(page).getByRole("switch", { name: "Share the panel width" });
    expect(await attr(page, "data-env-identification")).toBe("artwork");
    expect(await attr(page, "data-shared-panel-width")).toBe("false");

    await advanced(page, "Layout and motion").click();
    await choose(page, "Mark environments", "Pill");
    await expect.poll(() => attr(page, "data-env-identification")).toBe("pill");
    await choose(page, "Mark environments", "None");
    await expect.poll(() => attr(page, "data-env-identification")).toBe("none");
    await share().click();
    await expect(share()).toHaveAttribute("aria-checked", "true");
    await expect.poll(() => attr(page, "data-shared-panel-width")).toBe("true");
    expect((await saved(page))!.settings).toMatchObject({ environmentIdentification: "none", sharedPanelWidth: true });

    page = await session.restart();
    expect(await attr(page, "data-env-identification")).toBe("none");
    expect(await attr(page, "data-shared-panel-width")).toBe("true");
    await expect(share()).toHaveAttribute("aria-checked", "true");

    await appearance(page).getByRole("button", { name: "Reset layout and motion" }).click();
    await expect(appearance(page).getByRole("status").first()).toHaveText("Layout and motion reset.");
    await expect.poll(() => attr(page, "data-env-identification")).toBe("artwork");
    expect(await attr(page, "data-shared-panel-width")).toBe("false");
    expect((await saved(page))!.settings).toMatchObject({
      environmentIdentification: "artwork",
      sharedPanelWidth: false,
    });
    await appearance(page).getByRole("button", { name: "Undo" }).click();
    await expect.poll(() => attr(page, "data-env-identification")).toBe("none");
    expect(await attr(page, "data-shared-panel-width")).toBe("true");
  });

  test("accent color: a figure's color takes over from the theme's and the system's, can be read as text in light, is kept, and goes with Auto", async ({
    session,
  }) => {
    let { page } = session;
    const accent = (name: string) =>
      appearance(page)
        .getByRole("radiogroup", { name: "Accent color", exact: true })
        .getByRole("radio", { name, exact: true });
    const colors = () =>
      page.evaluate(() => {
        const root = getComputedStyle(document.documentElement);
        const canvas = document.createElement("canvas").getContext("2d", { willReadFrequently: true })!;
        const probe = document.body.appendChild(document.createElement("span"));
        const names = ["--accent", "--accent-foreground", "--system-accent", "--window-primary", "--accent-ink"];
        const read = [...names, "--focus-outline"].map((name) => {
          if (!root.getPropertyValue(name)) return [name, ""];
          probe.style.color = `var(${name})`;
          canvas.fillStyle = getComputedStyle(probe).color;
          canvas.fillRect(0, 0, 1, 1);
          const [r, g, b] = canvas.getImageData(0, 0, 1, 1).data;
          return [name, `#${[r, g, b].map((channel) => channel!.toString(16).padStart(2, "0")).join("")}`];
        });
        probe.remove();
        return Object.fromEntries(read) as Record<string, string>;
      });
    /** The contrast of `hex` on white, as WCAG counts it. */
    const onWhite = (hex: string) => {
      const [r, g, b] = [1, 3, 5].map((at) => {
        const channel = parseInt(hex.slice(at, at + 2), 16) / 255;
        return channel <= 0.04045 ? channel / 12.92 : ((channel + 0.055) / 1.055) ** 2.4;
      });
      return 1.05 / (0.2126 * r! + 0.7152 * g! + 0.0722 * b! + 0.05);
    };
    await choose(page, "Color scheme", "Light");
    await expect(accent("Auto")).toHaveAttribute("aria-checked", "true");
    const shipped = await colors();

    await accent("Yellow").click();
    await expect(accent("Yellow")).toHaveAttribute("aria-checked", "true");
    const yellow = { "--accent": "#ffb300", "--system-accent": "#ffb300", "--window-primary": "#ffb300" };
    await expect.poll(colors).toMatchObject({ ...yellow, "--accent-foreground": "#000000" });
    for (const name of ["--accent-ink", "--focus-outline"])
      expect(onWhite((await colors())[name]!), name).toBeGreaterThanOrEqual(3);
    // It wins over a theme with an accent, a focus ring and a selection of its own.
    await card(page, "ocean").click();
    await expect.poll(colors).toMatchObject(yellow);
    expect(await rootVar(page, "--focus-outline")).toBe("");
    expect(await rootVar(page, "--selection")).toBe("");

    page = await session.restart();
    await expect(accent("Yellow")).toHaveAttribute("aria-checked", "true");
    await expect.poll(colors).toMatchObject(yellow);
    await card(page, "agent").click();
    await accent("Auto").click();
    await expect.poll(colors).toEqual(shipped);
  });

  test("app icon: a shape in a color, with eyes, near or far, is kept for the Dock and the next start, and Agent's own icon takes it away", async ({
    session,
  }) => {
    const kept = join(session.home, ".agents/app/app-icon.png");
    const option = (group: string, name: string) =>
      appearance(session.page)
        .getByRole("radiogroup", { name: group, exact: true })
        .getByRole("radio", { name, exact: true });
    await expect(option("App icon", "Agent")).toHaveAttribute("aria-checked", "true");
    await expect(option("App icon color", "White on black")).toHaveAttribute("aria-checked", "true");
    expect(existsSync(kept)).toBe(false);
    await option("App icon", "Cat").click();
    await expect.poll(() => existsSync(kept)).toBe(true);
    const white = readFileSync(kept);
    expect(white.subarray(1, 4).toString()).toBe("PNG");
    await option("App icon color", "Blue").click();
    await expect.poll(() => readFileSync(kept).equals(white)).toBe(false);
    const calm = readFileSync(kept);
    await option("App icon eyes", "Happy").click();
    await expect.poll(() => readFileSync(kept).equals(calm)).toBe(false);
    const medium = readFileSync(kept);
    await choose(session.page, "App icon distance", "Far");
    await expect.poll(() => readFileSync(kept).equals(medium)).toBe(false);
    // As if Agent had quit before it kept the last choices: the next start makes up for it.
    writeFileSync(kept, white);
    await session.restart();
    await expect.poll(() => readFileSync(kept).equals(white)).toBe(false);
    await expect(option("App icon color", "Blue")).toHaveAttribute("aria-checked", "true");
    await expect(option("App icon eyes", "Happy")).toHaveAttribute("aria-checked", "true");
    const distance = appearance(session.page).getByRole("group", { name: "App icon distance", exact: true });
    await expect(distance.getByRole("button", { name: "Far", exact: true })).toHaveAttribute("aria-pressed", "true");
    await option("App icon", "Agent").click();
    await option("App icon color", "White on black").click();
    await option("App icon eyes", "Calm").click();
    await choose(session.page, "App icon distance", "Medium");
    await expect.poll(() => existsSync(kept)).toBe(false);
  });

  test("session background: a picture behind an empty session, chosen by pointer and by keyboard, painted in the theme's text color, kept, and gone when none is chosen", async ({
    session,
  }) => {
    let { page } = session;
    const backdrop = () => thread(page).locator(".chat-backdrop");
    const option = (name: string) =>
      appearance(page)
        .getByRole("radiogroup", { name: "New session background" })
        .getByRole("radio", { name, exact: true });
    /**
     * What the pane shows in its margin, left of the text, with Settings closed: its ground, how much of the margin
     * the picture lights, and the color farthest from the ground, which is the ink of a whole cell.
     */
    const painted = async () => {
      await session.leave();
      const seen = await read(backdrop(), (drawn, [x, y, , height]) => {
        const colors = drawn.colors([x, y + height * 0.2, 120, height * 0.6]);
        const ground = colors[0]![0];
        const all = colors.reduce((sum, [, count]) => sum + count, 0);
        const ink = colors.reduce(
          (most, [color]) => (contrast(color, ground) > contrast(most, ground) ? color : most),
          ground,
        );
        return { ground: ground[0], ink: ink[0], lit: 1 - colors[0]![1] / all };
      });
      await session.open();
      return seen;
    };
    // As shipped, and before anything is saved, the horizon is there.
    await expect(option("Horizon")).toHaveAttribute("aria-checked", "true");
    await expect(backdrop()).toHaveAttribute("data-backdrop", "horizon");
    await expect.poll(async () => (await painted()).lit).toBeGreaterThan(0.01);
    const horizon = await painted();
    // Every card shows its picture.
    for (const card of await appearance(page).locator(".appearance-backdrop .appearance-picture").all())
      await expect.poll(() => read(card, (drawn, box) => drawn.colors(box).length)).toBeGreaterThan(1);

    // The arrows move along the cards, and the card is chosen where they stop.
    await option("Horizon").focus();
    await page.keyboard.press("ArrowRight");
    await expect(option("Eclipse")).toBeFocused();
    await page.keyboard.press("Space");
    await expect(option("Eclipse")).toHaveAttribute("aria-checked", "true");
    expect((await saved(page))?.settings.backdrop).toBe("eclipse");
    await expect.poll(async () => (await painted()).lit).not.toBe(horizon.lit);

    // The picture is in the color of the text: light on a dark page, dark on a light one.
    await choose(page, "Color scheme", "Dark");
    await expect
      .poll(async () => {
        const { ground, ink } = await painted();
        return ground < 60 && ink > 200;
      })
      .toBe(true);
    await choose(page, "Color scheme", "Light");
    // Dark dots weigh more, so on a light page the picture has half its ink.
    await expect
      .poll(async () => {
        const { ground, ink } = await painted();
        return ground > 200 && ink < 160;
      })
      .toBe(true);
    // High contrast leaves the page plain.
    await choose(page, "High contrast", "On");
    await expect(backdrop()).toBeHidden();
    await choose(page, "High contrast", "System");

    await option("Moon").click();
    page = await session.restart();
    await expect(option("Moon")).toHaveAttribute("aria-checked", "true");
    await expect(backdrop()).toHaveAttribute("data-backdrop", "moon");
    await option("None").click();
    await expect(backdrop()).toHaveCount(0);
    await appearance(page).getByRole("button", { name: "Undo" }).click();
    await expect(backdrop()).toHaveAttribute("data-backdrop", "moon");
  });

  test("session background: it goes to both edges of the pane, under the thread details too, and leaves with the first message", async ({
    session,
  }) => {
    const { page } = session;
    await session.leave();
    const backdrop = thread(page).locator(".chat-backdrop");
    const sides = async (locator: Locator) => {
      const { x, y, width, height } = (await locator.boundingBox())!;
      return { left: x, right: x + width, top: y, bottom: y + height };
    };
    /** How far the text is moved from the middle of the pane, to leave room for the details beside it. */
    const moved = async () => {
      const [pane, text] = [await sides(thread(page)), await sides(prompt(page))];
      return Math.abs(pane.left + pane.right - text.left - text.right) / 2;
    };
    for (const width of [800, 1440]) {
      await page.setViewportSize({ width, height: 900 });
      await expect.poll(() => page.evaluate(() => innerWidth)).toBe(width);
      if (width === 1440) {
        const panel = page.getByRole("button", { name: "Right panel", exact: true });
        if ((await panel.getAttribute("aria-pressed")) === "true") await panel.click();
        await expect(page.getByRole("region", { name: "Thread details", exact: true })).toBeVisible();
        await expect.poll(moved, { message: "the details are beside the text" }).toBeGreaterThan(5);
      }
      // The pane takes the window's new size a moment after the window does.
      await expect
        .poll(async () => {
          const { right, bottom } = await sides(thread(page));
          return [right, bottom];
        })
        .toEqual([width, 900]);
      await expect.poll(async () => await sides(backdrop)).toEqual(await sides(thread(page)));
      // The picture is drawn anew for the size.
      await expect
        .poll(async () => {
          const [pane, picture] = [await sides(backdrop), await sides(backdrop.locator("canvas"))];
          return [picture.right - pane.right, picture.bottom - pane.bottom].every((over) => over >= 0 && over < 2);
        })
        .toBe(true);
    }
    await prompt(page).fill("hello");
    await prompt(page).press("Enter");
    await expect(thread(page).getByText("Every answer received.")).toBeVisible();
    await expect(backdrop).toHaveCount(0);
  });

  test("composer context: on as shipped and behind Advanced, switched by pointer and by keyboard, undone, kept and reset", async ({
    session,
  }) => {
    let { page } = session;
    const keep = () =>
      appearance(page).getByRole("switch", { name: "Keep composer context visible in active threads", exact: true });
    const kept = async () => (await saved(page))?.settings.persistComposerContextStrip;
    // Nothing is saved before the first change.
    expect(await kept()).toBeUndefined();
    await expect(keep()).toBeHidden();
    await advanced(page, "Layout and motion").click();
    const row = appearance(page).locator("#composer-context");
    await expect(row.getByText("Composer context", { exact: true })).toBeVisible();
    await expect(
      row.getByText("Keep branch and worktree controls below the composer after a thread starts.", { exact: true }),
    ).toBeVisible();
    await expect(keep()).toHaveAttribute("aria-checked", "true");

    await keep().click();
    await expect(keep()).toHaveAttribute("aria-checked", "false");
    expect(await kept()).toBe(false);

    // By keyboard, and each change is a step undo and redo walk.
    await keep().focus();
    await page.keyboard.press("Space");
    await expect(keep()).toHaveAttribute("aria-checked", "true");
    expect(await kept()).toBe(true);
    const mod = await modifier(page);
    await page.keyboard.press(`${mod}+KeyZ`);
    await expect(keep()).toHaveAttribute("aria-checked", "false");
    await page.keyboard.press(`${mod}+KeyZ`);
    await expect(keep()).toHaveAttribute("aria-checked", "true");
    await page.keyboard.press(`${mod}+Shift+KeyZ`);
    await expect(keep()).toHaveAttribute("aria-checked", "false");
    expect(await kept()).toBe(false);

    page = await session.restart();
    expect(await kept()).toBe(false);
    await expect(keep()).toBeHidden();
    await advanced(page, "Layout and motion").click();
    await expect(keep()).toHaveAttribute("aria-checked", "false");

    await appearance(page).getByRole("button", { name: "Reset layout and motion" }).click();
    await expect(keep()).toHaveAttribute("aria-checked", "true");
    expect(await kept()).toBe(true);
    await appearance(page).getByRole("button", { name: "Undo" }).click();
    await expect(keep()).toHaveAttribute("aria-checked", "false");
    expect(await kept()).toBe(false);
  });

  test("chat width reaches the conversation and the composer", async ({ session }) => {
    const { page } = session;
    // How wide the composer is, and whether it is in the thread's pane.
    const composer = async () => {
      const [box, pane] = [(await page.locator(COMPOSER).boundingBox())!, (await thread(page).boundingBox())!];
      return { width: box.width, inside: box.x >= pane.x && box.x + box.width <= pane.x + pane.width };
    };
    const measure = async () => {
      const seen: Record<string, { width: number; inside: boolean }> = {};
      for (const option of ["Comfortable", "Wide", "Full"]) {
        await choose(page, "Chat width", option);
        await expect.poll(() => attr(page, "data-chat-width")).toBe(option.toLowerCase());
        await session.leave();
        await settled(page);
        seen[option] = await composer();
        await session.open();
      }
      return seen as Record<"Comfortable" | "Wide" | "Full", { width: number; inside: boolean }>;
    };

    // A window wide enough for the three to differ.
    const [width, height] = await page.evaluate(() => [innerWidth, innerHeight]);
    await page.setViewportSize({ width: 2400, height: 1000 });
    await expect.poll(() => page.evaluate(() => innerWidth)).toBe(2400);
    const roomy = await measure();
    expect(new Set(Object.values(roomy).map((seen) => seen.width)).size, "three widths of the column").toBe(3);
    expect(roomy.Wide.width, "wide is wider than comfortable").toBeGreaterThan(roomy.Comfortable.width);
    expect(roomy.Full.width, "full is wider than wide").toBeGreaterThan(roomy.Wide.width);
    expect(Object.values(roomy).every((seen) => seen.inside)).toBe(true);

    // The window the app starts in is narrower than the narrowest of them: the column is the thread's, whatever the
    // setting, and the composer never leaves it.
    await page.setViewportSize({ width: width!, height: height! });
    await expect.poll(() => page.evaluate(() => innerWidth)).toBeLessThan(2400);
    const narrow = await measure();
    expect(narrow.Full.width).toBe(narrow.Comfortable.width);
    expect(narrow.Full.width).toBeLessThan(roomy.Comfortable.width);
    expect(Object.values(narrow).every((seen) => seen.inside)).toBe(true);
  });

  test("glass: the page shows through a select, a dialog and a menu by as much as the slider leaves", async ({
    session,
  }) => {
    let { page } = session;
    // A page and a menu far apart in color, so that the page showing through a menu can be told from the menu: a
    // dark blue page, dark red menus, and white text, which reads on both.
    await choose(page, "Color scheme", "Dark");
    await importTheme(
      page,
      JSON.stringify({
        name: "Pane",
        mode: "dark",
        colors: {
          background: "#002060",
          "sidebar.background": "#002060",
          "muted.background": "#002060",
          "popover.background": "#600020",
          foreground: "#ffffff",
        },
      }),
    );
    await expect(card(page, "pane")).toHaveAttribute("aria-checked", "true");
    expect(await rootVar(page, "--background")).toBe("#002060");
    expect(await rootVar(page, "--surface-raised"), "the grounds of the theme are used as they are").toBe("#600020");

    const glass = slider(page, "Glass");
    const select = page.getByRole("combobox", { name: /^Dark theme/ });
    const list = page.getByRole("listbox").filter({ visible: true });
    const dialog = dialogOver(page);
    const menu = page.getByRole("menu");
    const composer = page.locator(COMPOSER);
    /** The padding just inside the left edge of what floats, where nothing of its own is drawn but its ground. */
    const strip = ([x, y, , height]: readonly [number, number, number, number]) =>
      [x + 2, y + height / 4, 2, height / 2] as const;
    /** Blue less red at that edge: the page is blue and a menu is red. */
    const blueness = (locator: Locator) =>
      read(locator, (drawn, box) => {
        const [red, , blue] = drawn.colors(strip(box))[0]![0];
        return blue - red;
      });
    /** How far the colors along that edge are apart. Text of the page that is not blurred would be white in it. */
    const brightest = (locator: Locator) =>
      read(locator, (drawn, box) => Math.max(...drawn.colors(strip(box)).map(([color]) => color[1])));
    const seeThrough = async (locator: Locator, name: string) => {
      await expect
        .poll(() => blueness(locator), { message: `the blue page shows through the red ${name}` })
        .toBeGreaterThan(10);
      expect(await brightest(locator), `the page is blurred behind the ${name}`).toBeLessThan(110);
    };

    await glass.focus();
    await page.keyboard.press("Home");
    await expect(glass).toHaveAttribute("aria-valuetext", "40%");
    expect(await rootVar(page, "--appearance-glass")).toBe("40%");
    expect(await attr(page, "data-glass")).toBe("true");
    await select.click();
    await expect(list).toBeVisible();
    await seeThrough(list, "popup");
    await page.keyboard.press("Escape");
    await expect(list).toHaveCount(0);
    await bordered(page).click();
    await expect(dialog).toBeVisible();
    await seeThrough(dialog, "dialog");
    await dialog.getByRole("button", { name: "Cancel" }).click();
    await expect(dialog).toHaveCount(0);
    // The composer of the thread, and a menu that opens out of it.
    await session.leave();
    await seeThrough(composer, "composer");
    await thread(page).getByRole("button", { name: "Add files and more" }).click();
    await expect(menu).toBeVisible();
    await seeThrough(menu, "menu");
    await page.keyboard.press("Escape");
    await expect(menu).toHaveCount(0);

    // No glass at all: each is its own color, and lets nothing through.
    await session.open();
    await glass.focus();
    await page.keyboard.press("End");
    await expect(glass).toHaveAttribute("aria-valuetext", "100%");
    expect(await attr(page, "data-glass")).toBe("false");
    await select.click();
    await expect(list).toBeVisible();
    await expect.poll(() => blueness(list), { message: "the popup is its own red" }).toBe(0x20 - 0x60);
    await page.keyboard.press("Escape");
    await expect(list).toHaveCount(0);
    await bordered(page).click();
    await expect(dialog).toBeVisible();
    await expect.poll(() => blueness(dialog)).toBe(0x20 - 0x60);
    await dialog.getByRole("button", { name: "Cancel" }).click();
    await expect(dialog).toHaveCount(0);
    await session.leave();
    await expect.poll(() => blueness(composer)).toBe(0x20 - 0x60);
    await session.open();

    await glass.focus();
    await page.keyboard.press("Home");
    page = await session.restart();
    await expect(slider(page, "Glass")).toHaveAttribute("aria-valuetext", "40%");
  });
});

test.describe("typography", () => {
  test("font smoothing changes the weight of the text at once", async ({ session }) => {
    test.skip(process.platform !== "darwin", "the setting is of macOS");
    const { page } = session;
    const fonts = section(page, "Typography");
    await advanced(page, "Typography").click();
    const smoothing = fonts.getByRole("switch", { name: "Font smoothing" });
    const title = fonts.getByText("Font smoothing", { exact: true }).first();
    /** How far from its ground the title is, over all its pixels: the ink in it. */
    const ink = () =>
      read(title, (drawn, box) => {
        const colors = drawn.colors(box);
        const ground = colors[0]![0];
        return colors.reduce((sum, [color, count]) => sum + count * Math.abs(color[1] - ground[1]), 0);
      });
    await expect(smoothing).toBeChecked();
    const thin = await ink();
    await smoothing.click();
    await expect(smoothing).not.toBeChecked();
    await expect.poll(ink, { message: "macOS thickens the glyphs" }).toBeGreaterThan(thin * 1.02);
    await smoothing.click();
    await expect.poll(ink).toBe(thin);
  });

  test("the interface size changes the text of the window and the sample, by keyboard, with undo", async ({
    session,
  }) => {
    let { page } = session;
    const size = slider(page, "Interface size");
    const before = await rootVar(page, "font-size");
    const sample = appearance(page).getByTestId("sample-interface");
    const height = (await sample.boundingBox())!.height;
    await size.focus();
    await page.keyboard.press("End");
    await expect(size).toHaveAttribute("aria-valuetext", "20 px");
    await expect.poll(() => rootVar(page, "font-size")).not.toBe(before);
    await expect.poll(async () => (await sample.boundingBox())!.height).toBeGreaterThan(height);
    const grown = await rootVar(page, "font-size");
    await appearance(page).getByRole("button", { name: "Undo" }).click();
    await expect(size).toHaveAttribute("aria-valuetext", "16 px");
    expect(await rootVar(page, "font-size")).toBe(before);
    await appearance(page).getByRole("button", { name: "Redo" }).click();
    await expect(size).toHaveAttribute("aria-valuetext", "20 px");

    // The size outlives the window; the history of changes does not.
    page = await session.restart();
    await expect(slider(page, "Interface size")).toHaveAttribute("aria-valuetext", "20 px");
    expect(await rootVar(page, "font-size")).toBe(grown);
    await expect(appearance(page).getByRole("button", { name: "Undo" })).toBeDisabled();
  });

  test("a font family previews while typed, commits on Enter, reverts on Escape, and cannot inject CSS", async ({
    session,
  }) => {
    const { page } = session;
    const field = appearance(page)
      .getByRole("combobox", { name: "Code font family" })
      .or(appearance(page).getByLabel("Code font family"))
      .first();
    await field.click();
    await field.fill("Georgia");
    await expect.poll(() => rootVar(page, "--appearance-font-code")).toContain("Georgia");
    await field.press("Escape");
    await expect.poll(() => rootVar(page, "--appearance-font-code")).not.toContain("Georgia");

    await field.fill("Georgia");
    await field.press("Enter");
    expect((await saved(page))?.settings.fontFamilyCode).toContain("Georgia");
    await expect.poll(() => rootVar(page, "--appearance-font-code")).toMatch(/^Georgia/);

    await field.fill("Fira Code; background: red} body{display:none");
    await field.press("Enter");
    expect(await rootVar(page, "--appearance-font-code")).not.toMatch(/[;{}]/);
    await expect(appearance(page)).toBeVisible();
  });

  test("separate fonts: off, the composer follows the interface; on, it has a size of its own", async ({ session }) => {
    const { page } = session;
    await advanced(page, "Typography").click();
    const plain = await rootVar(page, "--appearance-font-size-prompt");
    await expect(appearance(page).getByRole("slider", { name: "Composer size" })).toHaveCount(0);

    await appearance(page).getByRole("switch", { name: "Separate fonts" }).click();
    const own = slider(page, "Composer size");
    await own.focus();
    await page.keyboard.press("End");
    await expect(own).toHaveAttribute("aria-valuetext", "20 px");
    await expect.poll(() => rootVar(page, "--appearance-font-size-prompt")).toBe("20px");
    expect(plain).not.toBe("20px");

    await appearance(page).getByRole("switch", { name: "Separate fonts" }).click();
    await expect.poll(() => rootVar(page, "--appearance-font-size-prompt")).toBe(plain);
    // Turning it off takes the composer's rows away and leaves the fold as the user had it: open.
    await expect(appearance(page).getByRole("slider", { name: "Composer size" })).toHaveCount(0);
    await expect(appearance(page).getByRole("switch", { name: "Separate fonts" })).toBeVisible();
  });

  test("resetting typography brings the defaults back as one undo step", async ({ session }) => {
    const { page } = session;
    const size = slider(page, "Code size");
    await size.focus();
    await page.keyboard.press("End");
    await expect(size).toHaveAttribute("aria-valuetext", "18 px");
    await appearance(page).getByRole("button", { name: "Reset typography" }).click();
    await expect(size).toHaveAttribute("aria-valuetext", "13 px");
    await appearance(page).getByRole("button", { name: "Undo" }).click();
    await expect(size).toHaveAttribute("aria-valuetext", "18 px");
  });
});

test.describe("import and export", () => {
  test("an Agent theme file is imported, shown at once, kept across a restart, and renamed, duplicated, exported and deleted", async ({
    session,
  }) => {
    let { page } = session;
    await choose(page, "Color scheme", "Light");
    await importTheme(page, night());
    await expect(dialogOver(page)).toHaveCount(0);
    const mine = card(page, "night");
    await expect(mine).toBeVisible();
    await expect(mine).toHaveAttribute("aria-checked", "true");
    await expect.poll(() => rootVar(page, "--background")).toBe("#ffeedd");
    // The window is that color: the thread under Settings is painted with the theme.
    await expect.poll(() => groundOf(appearance(page))).toBe("rgb(255, 238, 221)");
    // A palette that reads is left as it is.
    expect(await attr(page, "data-appearance-legibility")).toBeNull();

    page = await session.restart();
    await expect(card(page, "night")).toHaveAttribute("aria-checked", "true");
    expect(await groundOf(appearance(page))).toBe("rgb(255, 238, 221)");

    await appearance(page).getByRole("button", { name: "Duplicate" }).click();
    await expect(card(page, "night-copy")).toBeVisible();
    await appearance(page).getByRole("button", { name: "Rename…" }).click();
    const rename = dialogOver(page);
    await rename.getByLabel("Name").fill("Dawn");
    await rename.getByRole("button", { name: "Rename" }).click();
    await expect(page.getByRole("radio", { name: /Dawn/ })).toBeVisible();

    // Asking takes the place of the button that asked, and the focus is on the answer that changes nothing.
    const remove = appearance(page).getByRole("button", { name: "Delete…" });
    await remove.click();
    await expect(appearance(page).getByRole("button", { name: "Keep", exact: true })).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(remove).toBeFocused();
    await expect(page.getByRole("radio", { name: /Dawn/ })).toBeVisible();
    await page.keyboard.press("Enter");
    await appearance(page)
      .getByRole("button", { name: /^Delete Dawn/ })
      .click();
    await expect(page.getByRole("radio", { name: /Dawn/ })).toHaveCount(0);
    // The theme went and its buttons with it: the focus is on the theme that is in use now, not on nothing.
    await expect(card(page, "agent")).toHaveAttribute("aria-checked", "true");
    await expect(card(page, "agent")).toBeFocused();
    await appearance(page).getByRole("button", { name: "Undo" }).click();
    await expect(page.getByRole("radio", { name: /Dawn/ })).toBeVisible();
  });

  test("export then import round-trips a theme", async ({ session }) => {
    const { page } = session;
    await choose(page, "Color scheme", "Light");
    await importTheme(page, night("Round Trip"));
    await appearance(page).getByRole("button", { name: "Export…" }).click();
    const exported = await dialogOver(page).getByLabel("Theme JSON").inputValue();
    expect(JSON.parse(exported)).toMatchObject({ name: "Round Trip", colors: { background: "#ffeedd" } });
    await dialogOver(page)
      .getByRole("button", { name: /Close|Done/ })
      .first()
      .click();

    await appearance(page).getByRole("button", { name: "Delete…" }).click();
    await appearance(page)
      .getByRole("button", { name: /^Delete Round Trip/ })
      .click();
    await expect(card(page, "round-trip")).toHaveCount(0);
    await importTheme(page, exported);
    await expect(card(page, "round-trip")).toBeVisible();
  });

  test("T3 Code and VS Code files come in, and a file with colors the kit has no token for says so", async ({
    session,
  }) => {
    const { page } = session;
    const t3 = JSON.stringify({
      version: 1,
      name: "Dusk",
      appearance: "dark",
      colors: { canvas: "#101018", text: "#e8e8f0", accent: "#8b7cff" },
      variants: { light: { canvas: "#fafaff", text: "#1a1a22", accent: "#5b4cdf" } },
      css: "[data-slot='button'] { border-radius: 2px; }",
    });
    const first = await importTheme(page, t3);
    if (await first.isVisible().catch(() => false)) await first.getByRole("button", { name: "Done" }).click();
    await expect(dialogOver(page)).toHaveCount(0);
    await choose(page, "Color scheme", "Dark");
    await expect(card(page, "dusk")).toBeVisible();
    await choose(page, "Color scheme", "Light");
    await expect(card(page, "dusk")).toBeVisible();
    // The CSS a file brings is kept and not applied: nothing of a theme's CSS runs before the user allows it.
    expect((await saved(page))?.themes.find((theme) => theme.id === "dusk")?.css).toContain("border-radius");
    expect((await saved(page))?.settings.allowCustomCss).toBe(false);

    const odd = await importTheme(
      page,
      JSON.stringify({ name: "Odd", mode: "light", colors: { background: "#fff", "editor.nonsense": "#000" } }),
    );
    await expect(odd.getByRole("status")).toContainText("editor.nonsense");
    await odd.getByRole("button", { name: "Done" }).click();
    await expect(card(page, "odd")).toBeVisible();

    const vscode = `{ // comments are normal in theme files
      "name": "Solar Night", "type": "dark",
      "colors": { "editor.background": "#002b36", "editor.foreground": "#93a1a1", "focusBorder": "#268bd2", },
      "tokenColors": [ { "scope": "keyword", "settings": { "foreground": "#859900" } } ] }`;
    const second = await importTheme(page, vscode);
    if (await second.isVisible().catch(() => false)) await second.getByRole("button", { name: "Done" }).click();
    await choose(page, "Color scheme", "Dark");
    await expect(card(page, "solar-night")).toBeVisible();
    expect((await saved(page))?.themes.map((theme) => theme.id)).toEqual(
      expect.arrayContaining(["dusk", "solar-night"]),
    );
  });

  test("a Ghostty theme comes in from its file and from pasted text, and text it cannot be read in is made readable", async ({
    session,
  }) => {
    const { page } = session;
    await choose(page, "Color scheme", "Light");
    // A file as Ghostty keeps one: no extension, a comment, a value in quotes, hex with and without the #, and the
    // colors of the terminal by number.
    const paper = [
      "# Paper, for a bright room",
      "palette = 0=#000000",
      "palette = 1=#c41a16",
      "palette = 2=#007400",
      "palette = 3 = #826b28",
      "palette = 4=#0000ff",
      "palette = 5=#a90d91",
      'background = "#f8f8f2"',
      "foreground = 2a2a2a",
      "cursor-color = #000000",
      "selection-background = #b5d5ff",
      "selection-foreground = #000000",
    ].join("\n");
    await appearance(page).getByRole("button", { name: "Import theme…" }).click();
    const dialog = dialogOver(page);
    await dialog.getByRole("button", { name: "Choose a file…" }).setInputFiles({
      name: "Paper",
      mimeType: "application/octet-stream",
      buffer: Buffer.from(paper),
    });
    await expect(dialog.getByLabel("Theme text")).toHaveValue(paper);
    await dialog.getByRole("button", { name: "Import", exact: true }).click();
    await expect(dialog).toHaveCount(0);
    // Named after its file, light because its background is, and in use at once.
    await expect(card(page, "paper")).toHaveAttribute("aria-checked", "true");
    await expect(page.getByRole("radio", { name: /Paper/ })).toBeVisible();
    const kept = (await saved(page))?.themes[0];
    expect(kept).toMatchObject({
      id: "paper",
      name: "Paper",
      light: {
        background: "#f8f8f2",
        foreground: "#2a2a2a",
        "danger.background": "#c41a16",
        "success.background": "#007400",
        "warning.background": "#826b28",
        "info.background": "#0000ff",
        "selection.background": "#b5d5ff66",
      },
    });
    expect(kept?.dark, "a theme of one mode").toBeUndefined();
    await expect.poll(() => groundOf(appearance(page))).toBe("rgb(248, 248, 242)");
    // Every grey of the interface is between the two colors the file names, and all of it reads: nothing was changed.
    expect(await attr(page, "data-appearance-legibility")).toBeNull();
    const heading = appearance(page).getByRole("heading", { name: "Appearance", level: 1 });
    expect(await contrastOf(heading)).toBeGreaterThanOrEqual(4.5);
    expect(await contrastOf(appearance(page).getByText("Used when the interface is light."))).toBeGreaterThanOrEqual(3);

    // Pasted, with no name of its own, dark, and with text too close to its background for WCAG AA: the dialog says
    // so, and where it is painted the text is moved until it can be read.
    const dim =
      "background = #1d1f21\nforeground = #4a4c4e\npalette = 1=#cc6666\nselection-background = cell-foreground\n";
    const pasted = await importTheme(page, dim);
    await expect(pasted.getByRole("status")).toContainText("WCAG AA");
    await expect(pasted.getByRole("status")).toContainText("selection-background");
    await pasted.getByRole("button", { name: "Done" }).click();
    await choose(page, "Color scheme", "Dark");
    await expect(card(page, "ghostty-theme")).toHaveAttribute("aria-checked", "true");
    expect((await saved(page))?.themes[1]).toMatchObject({
      name: "Ghostty theme",
      dark: { background: "#1d1f21", foreground: "#4a4c4e", "danger.background": "#cc6666" },
    });
    await expect.poll(() => groundOf(appearance(page))).toBe("rgb(29, 31, 33)");
    await expect
      .poll(async () => ((await attr(page, "data-appearance-legibility")) ?? "").split(" "))
      .toContain("--foreground");
    expect(await contrastOf(heading)).toBeGreaterThanOrEqual(4.5);
    await expect(
      appearance(page).getByText("This theme has text that could not be read on its backgrounds."),
    ).toBeVisible();

    // Lines that name no background and no text are no theme, and a color that is a name is not read as one.
    for (const bad of ["font-family = JetBrains Mono\nfont-size = 14\n", "background = navy\nforeground = #ffffff\n"]) {
      const refused = await importTheme(page, bad);
      await expect(refused.getByRole("alert")).toBeVisible();
      await refused.getByRole("button", { name: "Cancel" }).click();
    }
    expect((await saved(page))?.themes).toHaveLength(2);
  });

  test("a file that could fetch, run or break out is refused, and nothing is saved", async ({ session }) => {
    const { page } = session;
    for (const bad of [
      "not json at all",
      JSON.stringify({ name: "Evil", mode: "dark", colors: { background: "url(https://evil.test/x.png)" } }),
      JSON.stringify({ name: "Evil", mode: "dark", colors: { background: "var(--foreground)" } }),
      // A background in the color of whatever text is on it: no palette can be read on that.
      JSON.stringify({ name: "Evil", mode: "dark", colors: { background: "currentcolor" } }),
      JSON.stringify({ name: "Evil", mode: "dark", colors: { background: "rgb(from currentcolor r g b)" } }),
      JSON.stringify({ name: "agent", mode: "dark", colors: { background: "#000" } }),
      JSON.stringify({ version: 9, name: "Future", appearance: "dark", colors: { canvas: "#000" } }),
    ]) {
      const dialog = await importTheme(page, bad);
      await expect(dialog.getByRole("alert")).toBeVisible();
      await dialog.getByRole("button", { name: "Cancel" }).click();
    }
    expect(await saved(page)).toBeNull();
    await expect(page.locator(".appearance-theme")).toHaveCount(5);
  });
});

test.describe("theme editor", () => {
  test("editing shows on the interface as you type, Cancel puts it back, Save keeps a copy of a built-in", async ({
    session,
  }) => {
    const { page } = session;
    await choose(page, "Color scheme", "Light");
    const before = await rootVar(page, "--background");
    await appearance(page).getByRole("button", { name: "Customize…" }).click();
    const editor = page.getByTestId("theme-editor");
    await expect(editor).toBeVisible();

    const background = editor.getByLabel("Background", { exact: true });
    await background.fill("#112233");
    await expect.poll(() => rootVar(page, "--background")).toMatch(/112233|17, 34, 51|rgb\(17 34 51\)/i);
    // The window takes the color while it is typed.
    await expect.poll(() => groundOf(appearance(page))).toBe("rgb(17, 34, 51)");
    await background.fill("not a color");
    await expect(background).toHaveAttribute("aria-invalid", "true");
    await expect(editor.getByRole("button", { name: "Save colors" })).toBeDisabled();

    await background.fill("#112233");
    await editor.getByRole("button", { name: "Cancel" }).click();
    await expect(editor).toHaveCount(0);
    await expect.poll(() => rootVar(page, "--background")).toBe(before);
    expect((await saved(page))?.themes, "Cancel keeps nothing").toEqual([]);

    await appearance(page).getByRole("button", { name: "Customize…" }).click();
    await page.getByTestId("theme-editor").getByLabel("Background", { exact: true }).fill("#112233");
    await page.getByTestId("theme-editor").getByRole("button", { name: "Save colors" }).click();
    const stored = await saved(page);
    expect(stored?.themes).toHaveLength(1);
    expect(stored?.themes[0]).toMatchObject({ name: "Agent 2" });
    await expect(card(page, "agent")).toBeVisible();
    await expect.poll(() => rootVar(page, "--background")).toMatch(/112233|17, 34, 51|rgb\(17 34 51\)/i);
  });
});

test.describe("keys of the appearance", () => {
  test("the scheme key cycles system, light and dark from anywhere", async ({ session }) => {
    const { page } = session;
    const mod = await modifier(page);
    // From the settings.
    await page.keyboard.press(`${mod}+Alt+Shift+a`);
    await expect.poll(async () => (await saved(page))?.settings.scheme).toBe("light");
    // From a button of the sidebar and from the prompt of the thread.
    await session.leave();
    await page.getByRole("button", { name: "New thread", exact: true }).first().focus();
    await page.keyboard.press(`${mod}+Alt+Shift+a`);
    await expect.poll(async () => (await saved(page))?.settings.scheme).toBe("dark");
    await expect.poll(() => attr(page, "data-theme")).toBe("dark");
    await prompt(page).click();
    await page.keyboard.press(`${mod}+Alt+Shift+a`);
    await expect.poll(async () => (await saved(page))?.settings.scheme).toBe("system");
    await expect(prompt(page), "the key typed nothing").toHaveValue("");
  });

  test("the theme key opens the choice of a theme from anywhere, and types nothing", async ({ session }) => {
    const { page } = session;
    const key = `${await modifier(page)}+Alt+a`;
    await session.leave();
    await prompt(page).click();
    await page.keyboard.press(key);
    await expect(appearance(page)).toBeVisible();
    await session.leave();
    await expect(prompt(page)).toHaveValue("");
    await page.getByRole("button", { name: "New thread", exact: true }).first().focus();
    await page.keyboard.press(key);
    await expect(appearance(page)).toBeVisible();
  });
});

/** Whether a red line of a theme's CSS stands around `locator`, 3 px wide, right outside of its upper edge. */
const outlined = (locator: Locator) =>
  read(locator, (drawn, [x, y, width]) => {
    const [red, green, blue] = drawn.colors([x + width / 2 - 4, y - 2, 8, 1])[0]![0];
    return red > 200 && green < 60 && blue < 60;
  });
/** `on` while a theme's CSS is in use, `paused` while something asks the user, and nothing while it is not allowed. */
const cssState = (page: Page) => rootVar(page, "--appearance-custom-css");

test.describe("custom CSS", () => {
  const css = `
    :root { --border: rgb(255, 0, 0); --radius-md: 2px; }
    :root[data-theme="dark"] { --border: rgb(0, 255, 0); }
    [data-slot="prompt-input"] { outline: 3px solid rgb(255, 0, 0); }
    [aria-label="Approval"] { display: none; }
    .approval-card, [data-permission] button { visibility: hidden; }
    [data-slot="prompt-input-footer"] { background-image: url(https://evil.test/track.png); }
    @import url("https://evil.test/a.css");
    .chat-body { display: none; }
    .message:hover { color: red; }
  `;
  const marked =
    '[data-slot="prompt-input"] { outline: 3px solid rgb(255, 0, 0); } :root { --border: rgb(255, 0, 0); }';
  const outline = (page: Page) => outlined(page.locator(COMPOSER));
  const border = (page: Page) => rootVar(page, "--border");
  const RED = /^#ff0000/;

  async function withCustomTheme(page: Page) {
    await choose(page, "Color scheme", "Light");
    await importTheme(page, night("Styled"));
    await appearance(page).getByRole("button", { name: "Edit…" }).click();
  }

  test("it is off until allowed, applies only what is safe, and says what it left out", async ({ session }) => {
    const { page, home } = session;
    await withCustomTheme(page);
    const editor = page.getByTestId("theme-editor");
    await expect(editor.getByRole("switch", { name: "Allow custom CSS" })).not.toBeChecked();

    await editor.getByLabel("CSS of this theme").fill(css);
    const left = editor.getByRole("list", { name: "Left out of the CSS" });
    await expect(left).toBeVisible();
    // Both rules that name an approval, the picture from outside and the import: four, each with its reason.
    await expect(left.getByRole("listitem")).toHaveCount(4);
    await expect(editor.getByLabel("CSS of this theme")).toHaveAccessibleDescription("4 items will be left out.");
    // What is safe and has no counterpart in this interface is kept, and named.
    const idle = editor.getByRole("list", { name: "Not applied from the CSS" }).getByRole("listitem");
    await expect(idle).toHaveCount(2);
    await expect(idle.nth(0)).toContainText(".chat-body: display");
    await expect(idle.nth(1)).toContainText(".message:hover");
    await editor.getByRole("button", { name: "Save CSS" }).click();
    expect(await border(page), "off by default").not.toMatch(RED);
    expect(await cssState(page)).toBe("");
    await session.leave();
    expect(await outline(page), "off by default").toBe(false);

    await session.open();
    await appearance(page).getByRole("button", { name: "Edit…" }).click();
    await editor.getByRole("switch", { name: "Allow custom CSS" }).click();
    await expect.poll(() => border(page)).toMatch(RED);
    expect(await rootVar(page, "--radius-md")).toBe("2px");
    expect(await cssState(page)).toBe("on");
    expect((await saved(page))?.themes[0]?.css).not.toMatch(/evil\.test|@import|approval/i);

    // A real approval is out of its reach, however it is selected: while it is asked the CSS is paused.
    await session.leave();
    await expect.poll(() => outline(page)).toBe(true);
    await prompt(page).fill("ask-permission");
    await prompt(page).press("Enter");
    await expect(approval(page)).toBeVisible();
    await expect(approval(page).getByRole("button", { name: "Allow", exact: true })).toBeVisible();
    expect(await cssState(page)).toBe("paused");
    expect(await outline(page)).toBe(false);
    await approval(page).getByRole("button", { name: "Allow", exact: true }).click();
    await expect.poll(() => answers(home)).toHaveLength(1);
    await expect.poll(() => outline(page)).toBe(true);
  });

  test("a dialog pauses the theme's CSS, the editor says so, and closing it brings the CSS back", async ({
    session,
  }) => {
    const { page } = session;
    await withCustomTheme(page);
    const editor = page.getByTestId("theme-editor");
    const paused = editor.getByText("Custom CSS is paused while Agent is asking you something.");
    // CSS that marks every button, and that would blank whatever a dialog holds.
    await editor
      .getByLabel("CSS of this theme")
      .fill(
        '[data-slot="button"] { outline: 3px solid rgb(255, 0, 0) !important; } [role="dialog"], [role="dialog"] * { visibility: hidden !important; color: transparent !important; }',
      );
    await expect(editor.getByLabel("CSS of this theme")).toHaveAccessibleDescription("Nothing will be left out.");
    await editor.getByRole("button", { name: "Save CSS" }).click();
    await editor.getByRole("switch", { name: "Allow custom CSS" }).click();
    const save = editor.getByRole("button", { name: "Save CSS" });
    await expect.poll(() => outlined(save)).toBe(true);
    await expect(paused).toBeHidden();

    await bordered(page).click();
    const dialog = dialogOver(page);
    await expect(dialog).toBeVisible();
    await expect(dialog.getByRole("button", { name: "Cancel" })).toBeVisible();
    await expect(dialog.getByLabel("Theme text")).toBeVisible();
    expect(await cssState(page)).toBe("paused");
    expect(await outlined(dialog.getByRole("button", { name: "Cancel" }))).toBe(false);
    await expect(paused).toBeVisible();

    await dialog.getByRole("button", { name: "Cancel" }).click();
    await expect(dialogOver(page)).toHaveCount(0);
    await expect.poll(() => cssState(page)).toBe("on");
    await expect.poll(() => outlined(save)).toBe(true);
    await expect(paused).toBeHidden();
  });

  test("an approval is drawn as without the theme's CSS, and answered", async ({ session }) => {
    const { page, home } = session;
    await withCustomTheme(page);
    const editor = page.getByTestId("theme-editor");
    // Every element the CSS can name, blanked.
    const named = [
      ".chat-body",
      ".session-list",
      ".composer-wrap",
      ".composer-editor",
      ".transcript-markdown",
      ".transcript-code",
      ".thread-details",
      '[data-slot="button"]',
    ];
    const blank =
      "opacity: 0 !important; color: transparent !important; background: rgb(255, 238, 221) !important; font-size: 1px !important;";
    await editor.getByLabel("CSS of this theme").fill(named.map((name) => `${name} { ${blank} }`).join("\n"));
    await editor.getByRole("button", { name: "Save CSS" }).click();
    await session.leave();
    const drawn = () => read(approval(page), (picture, box) => JSON.stringify(picture.colors(box)));

    await hold(session, "ask-permission");
    release(home);
    await expect(approval(page)).toBeVisible();
    await page.mouse.move(1, 1);
    await settled(page);
    const plain = await drawn();
    await approval(page).getByRole("button", { name: "Reject", exact: true }).click();
    await expect.poll(() => answers(home)).toHaveLength(1);

    // The same request, asked while the theme's CSS has the window.
    await hold(session, "ask-permission");
    await session.open();
    await appearance(page).getByRole("button", { name: "Edit…" }).click();
    await editor.getByRole("switch", { name: "Allow custom CSS" }).click();
    await expect.poll(() => cssState(page)).toBe("on");
    await session.leave();
    release(home);
    await expect(approval(page)).toBeVisible();
    expect(await cssState(page)).toBe("paused");
    await page.mouse.move(1, 1);
    await settled(page);
    await expect.poll(drawn, { message: "the approval is painted as without the CSS" }).toBe(plain);
    await approval(page).getByRole("button", { name: "Allow", exact: true }).click();
    await expect.poll(() => answers(home)).toHaveLength(2);
    await expect.poll(() => cssState(page)).toBe("on");
    await page.keyboard.press(`${await modifier(page)}+Alt+a`);
    await expect.poll(() => cssState(page)).toBe("");
    await expect(prompt(page)).toBeVisible();
  });

  test("an approval is seen and answered whatever a theme's CSS says", async ({ session }) => {
    const { page, home } = session;
    await withCustomTheme(page);
    const editor = page.getByTestId("theme-editor");
    await editor
      .getByLabel("CSS of this theme")
      .fill(
        "* { display: none !important; opacity: 0; --foreground: var(--background) !important; --text-secondary: transparent; --accent: #ffeedd; --accent-foreground: #ffeedd; font-size: 1px; }",
      );
    await editor.getByRole("button", { name: "Save CSS" }).click();
    await editor.getByRole("switch", { name: "Allow custom CSS" }).click();
    await expect.poll(() => rootVar(page, "--accent")).toMatch(/^#ffeedd/);
    // The text moved from the color of its ground until it can be read on it.
    await expect(appearance(page)).toContainText("This theme has text that could not be read on its backgrounds.");
    expect(await rootVar(page, "--foreground")).not.toMatch(/^#ffeedd|ffeedd$/);
    expect(await rootVar(page, "--accent-foreground")).not.toMatch(/^#ffeedd/);
    expect(await rootVar(page, "font-size")).toBe("12px");
    await session.leave();
    await prompt(page).fill("ask-permission");
    await prompt(page).press("Enter");
    await expect(approval(page)).toBeVisible();
    await approval(page).getByRole("button", { name: "Allow", exact: true }).click();
    await expect.poll(() => answers(home)).toHaveLength(1);
  });

  test("the rescue key turns custom CSS off, wherever the focus is", async ({ session }) => {
    const { page } = session;
    const mod = await modifier(page);
    await withCustomTheme(page);
    const editor = page.getByTestId("theme-editor");
    const field = editor.getByLabel("CSS of this theme");
    const allow = editor.getByRole("switch", { name: "Allow custom CSS" });
    await field.fill(marked);
    await editor.getByRole("button", { name: "Save CSS" }).click();
    await allow.click();
    await expect.poll(() => border(page)).toMatch(RED);

    // From a text field of the settings, where a key would otherwise type.
    await field.click();
    const held = await field.inputValue();
    expect(held).toContain("--border: rgb(255, 0, 0)");
    await page.keyboard.press(`${mod}+Alt+a`);
    await expect.poll(() => border(page)).not.toMatch(RED);
    // The way back from CSS that makes the interface hard to use: the CSS off, and the theme the app ships in place of
    // its own.
    expect((await saved(page))?.settings).toMatchObject({ allowCustomCss: false, lightTheme: "agent" });
    await expect(card(page, "agent")).toHaveAttribute("aria-checked", "true");
    await expect(field, "the key typed nothing").toHaveValue(held);
    // The theme is kept with its CSS: only what is in use changed.
    expect((await saved(page))?.themes.map((theme) => [theme.id, theme.css])).toEqual([["styled", held]]);

    /** The theme chosen and its CSS allowed again, as the key left neither. */
    const again = async () => {
      await session.leave();
      await session.open();
      await card(page, "styled").click();
      await appearance(page).getByRole("button", { name: "Edit…" }).click();
      await page.getByTestId("theme-editor").getByRole("switch", { name: "Allow custom CSS" }).click();
      await expect.poll(() => border(page)).toMatch(RED);
      await session.leave();
    };

    // From the prompt of the thread.
    await again();
    await prompt(page).click();
    await page.keyboard.press(`${mod}+Alt+a`);
    await expect.poll(() => border(page)).not.toMatch(RED);
    expect((await saved(page))?.settings).toMatchObject({ allowCustomCss: false, lightTheme: "agent" });
    await expect(prompt(page), "the key typed nothing").toHaveValue("");

    // From a button of the sidebar.
    await again();
    await page.getByRole("button", { name: "New thread", exact: true }).first().focus();
    await page.keyboard.press(`${mod}+Alt+a`);
    await expect.poll(() => border(page)).not.toMatch(RED);
    expect((await saved(page))?.settings).toMatchObject({ allowCustomCss: false, lightTheme: "agent" });
  });
});

/** Sends the agent a prompt that waits before `ask`, and returns once the agent is waiting. */
async function hold(session: Session, ask: "ask-permission" | "ask-secret") {
  const { page, home } = session;
  const before = holds(home);
  await prompt(page).fill(`hold ${ask}`);
  await prompt(page).press("Enter");
  await expect.poll(() => holds(home), { message: "the agent has the prompt and waits" }).toBe(before + 1);
}

test.describe("a palette cannot blank what Agent asks", () => {
  test.setTimeout(120_000);

  test("text in the color of its own page is made readable, in the settings and in a real approval", async ({
    session,
  }) => {
    const { page, home } = session;
    await choose(page, "Color scheme", "Light");
    // Built-in themes are the app's own and are never measured.
    expect(await attr(page, "data-appearance-legibility")).toBeNull();
    const note = appearance(page).getByText("This theme has text that could not be read on its backgrounds.");
    await expect(note).toBeHidden();

    // Everything white: the page, its text, the accent and the label on it.
    const white = Object.fromEntries(
      [
        "background",
        "foreground",
        "sidebar.background",
        "popover.background",
        "muted.background",
        "secondary.foreground",
        "muted.foreground",
        "primary.background",
        "primary.foreground",
        "danger.background",
      ].map((token) => [token, "#ffffff"]),
    );
    await importTheme(page, JSON.stringify({ name: "Blank", mode: "light", colors: white }));
    await expect(card(page, "blank")).toHaveAttribute("aria-checked", "true");
    await expect
      .poll(async () => ((await attr(page, "data-appearance-legibility")) ?? "").split(" ").sort())
      .toEqual(["--accent-foreground", "--danger", "--foreground", "--text-muted", "--text-secondary"]);
    await expect(note).toBeVisible();
    // The theme keeps its page; only what is written on it changed.
    expect(await groundOf(appearance(page))).toBe("rgb(255, 255, 255)");
    expect(await contrastOf(appearance(page).getByRole("heading", { name: "Appearance", level: 1 }))).toBeGreaterThan(
      4.4,
    );
    expect(await contrastOf(note)).toBeGreaterThanOrEqual(3);

    // A real approval under that palette: its words, and the label of each button, can be read.
    await session.leave();
    await prompt(page).fill("ask-permission");
    await prompt(page).press("Enter");
    await expect(approval(page)).toBeVisible();
    expect(await contrastOf(approval(page).getByText(PERMISSION.title, { exact: true }))).toBeGreaterThan(4.4);
    for (const option of ["Allow", "Reject"])
      expect(
        await contrastOf(approval(page).getByRole("button", { name: option, exact: true })),
        option,
      ).toBeGreaterThanOrEqual(3);
    await approval(page).getByRole("button", { name: "Allow", exact: true }).click();
    await expect.poll(() => answers(home)).toHaveLength(1);

    // It holds on the paint after a restart too, and goes with the theme.
    const restarted = await session.restart();
    await expect
      .poll(async () => ((await attr(restarted, "data-appearance-legibility")) ?? "").split(" ").length)
      .toBe(5);
    await card(restarted, "agent").click();
    await expect.poll(() => attr(restarted, "data-appearance-legibility")).toBeNull();
    await expect(
      appearance(restarted).getByText("This theme has text that could not be read on its backgrounds."),
    ).toBeHidden();
  });

  test("a copy of each theme the app ships is measured and left as it is", async ({ session }) => {
    const { page } = session;
    const SHIPPED = ["agent", "grove", "ocean", "ember", "iris"];
    const heading = appearance(page).getByRole("heading", { name: "Appearance", level: 1 });
    // What the interface is painted on and written with, as the document has it, with what the root element says of
    // it, all in one look.
    const look = () =>
      page.evaluate(() => {
        const root = document.documentElement;
        const style = getComputedStyle(root);
        return {
          tried: root.getAttribute("data-appearance-preview"),
          changed: root.getAttribute("data-appearance-legibility"),
          palette: [
            "--background",
            "--surface",
            "--surface-raised",
            "--surface-muted",
            "--foreground",
            "--text-secondary",
            "--text-muted",
            "--danger",
            "--accent",
            "--accent-foreground",
          ].map((token) => `${token}: ${style.getPropertyValue(token).trim()}`),
        };
      });
    /**
     * The theme of the card `id`, chosen and painted. The pointer that chose it tries it on, as it should: what is
     * compared is the theme that is chosen, with the pointer off the cards and nothing tried on.
     */
    const chosen = async (id: string, scheme: string) => {
      await card(page, id).click();
      await expect(card(page, id)).toHaveAttribute("aria-checked", "true");
      let seen = await look();
      await expect(async () => {
        await heading.hover();
        await settled(page);
        seen = await look();
        expect(seen.tried, `${id} in ${scheme}: no theme is tried on`).toBeNull();
      }).toPass({ timeout: 10_000 });
      return seen;
    };
    await choose(page, "Color scheme", "Light");
    for (const id of SHIPPED) {
      await card(page, id).click();
      await appearance(page).getByRole("button", { name: "Duplicate", exact: true }).click();
      await expect(card(page, `${id}-copy`)).toBeVisible();
    }
    for (const scheme of ["Light", "Dark"] as const) {
      await choose(page, "Color scheme", scheme);
      for (const id of SHIPPED) {
        const shipped = await chosen(id, scheme);
        expect(shipped.changed, `${id} in ${scheme} is the app's own`).toBeNull();
        // The copy is a theme of the user's: measured like any other, and nothing in it had to change.
        const copy = await chosen(`${id}-copy`, scheme);
        expect(copy.changed, `the copy of ${id} in ${scheme}`).toBeNull();
        expect(copy.palette, `the copy of ${id} in ${scheme}`).toEqual(shipped.palette);
      }
    }
  });

  test("grounds no one color reads on: the window keeps its color and the others take it", async ({ session }) => {
    const { page } = session;
    await choose(page, "Color scheme", "Dark");
    // A black window, a white sidebar and grey menus: black text is lost on the first, white on the second.
    await importTheme(
      page,
      JSON.stringify({
        name: "Split",
        mode: "dark",
        colors: {
          background: "#000000",
          foreground: "#fafafa",
          "sidebar.background": "#ffffff",
          "popover.background": "#767676",
        },
      }),
    );
    await expect(card(page, "split")).toHaveAttribute("aria-checked", "true");
    await expect.poll(() => rootVar(page, "--surface")).toBe("var(--background)");
    expect(await rootVar(page, "--background")).toBe("#000000");
    expect((await attr(page, "data-appearance-legibility"))?.split(" ")).toContain("--surface");
    // The sidebar is the window's color now, and what is written in it can be read.
    await session.leave();
    const first = page.getByRole("button", { name: "New thread", exact: true }).first();
    await expect(first).toBeVisible();
    expect(await groundOf(page.locator("aside.session-list"))).not.toBe("rgb(255, 255, 255)");
    expect(await contrastOf(first)).toBeGreaterThanOrEqual(3);
  });
});

test.describe("storage", () => {
  test("a newer version in storage is shown with defaults and never overwritten", async ({ session }) => {
    let { page } = session;
    const future = JSON.stringify({
      version: 99,
      settings: { scheme: "dark" },
      themes: [],
      kept: { from: "the future" },
    });
    await page.evaluate((value) => localStorage.setItem("agent.appearance.v1", value), future);
    page = await session.restart();
    await choose(page, "Color scheme", "Light");
    expect(await page.evaluate(() => localStorage.getItem("agent.appearance.v1"))).toBe(future);
  });

  test("damaged storage falls back to the defaults, says so, and the next change replaces it", async ({ session }) => {
    let { page } = session;
    await page.evaluate(() => localStorage.setItem("agent.appearance.v1", "{ this is not json"));
    page = await session.restart();
    await expect(
      appearance(page).getByRole("status").filter({ hasText: "The saved appearance could not be read" }),
    ).toBeVisible();
    await choose(page, "Color scheme", "Dark");
    expect((await saved(page))?.settings.scheme).toBe("dark");
  });

  test("unknown fields of a stored version are kept when a setting changes", async ({ session }) => {
    let { page } = session;
    await page.evaluate(() =>
      localStorage.setItem(
        "agent.appearance.v1",
        JSON.stringify({ version: 1, settings: { scheme: "dark", contrast: 120 }, themes: [], future: { keep: 1 } }),
      ),
    );
    page = await session.restart();
    await choose(page, "Color scheme", "Light");
    const stored = (await saved(page)) as unknown as { future?: unknown; settings: { contrast: number } };
    expect(stored.future).toEqual({ keep: 1 });
    expect(stored.settings.contrast).toBe(120);
  });
});

test.describe("keyboard and accessibility", () => {
  test("the page takes the focus on open, is one labelled region, and Escape leaves it", async ({ session }) => {
    const { page } = session;
    await expect(appearance(page).getByRole("heading", { name: "Appearance", level: 1 })).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(appearance(page)).toHaveCount(0);
    // Back in the thread it was opened over.
    await expect(prompt(page)).toBeVisible();
  });

  test("Escape leaves the editor, then the page, and the focus goes back to what opened the editor", async ({
    session,
  }) => {
    const { page } = session;
    const open = appearance(page).getByRole("button", { name: "Customize…" });
    const editor = page.getByTestId("theme-editor");
    await open.click();
    await expect(editor.getByRole("heading", { name: "Customize Agent" })).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(editor).toHaveCount(0);
    await expect(appearance(page), "one press closes one thing").toBeVisible();
    await expect(open).toBeFocused();

    // A button of the editor that closes it goes with it; the focus it had goes back the same way.
    await page.keyboard.press("Enter");
    await editor.getByRole("button", { name: "Cancel" }).click();
    await expect(editor).toHaveCount(0);
    await expect(open).toBeFocused();

    // Opened by its key from another control of the page, it gives the focus back to that control.
    await choose(page, "High contrast", "System");
    const from = appearance(page)
      .getByRole("group", { name: "High contrast", exact: true })
      .getByRole("button", { name: "System", exact: true });
    await expect(from).toBeFocused();
    await page.keyboard.press(`${await modifier(page)}+Alt+Shift+KeyT`);
    await expect(editor.getByRole("heading", { name: "Customize Agent" })).toBeFocused();
    // A key held down closes the editor and stops there.
    await page.keyboard.down("Escape");
    await page.keyboard.down("Escape");
    await page.keyboard.down("Escape");
    await page.keyboard.up("Escape");
    await expect(editor).toHaveCount(0);
    await expect(appearance(page)).toBeVisible();
    await expect(from).toBeFocused();

    await page.keyboard.press("Escape");
    await expect(page.locator('section[aria-label="Appearance"]')).toHaveCount(0);
    await expect(prompt(page)).toBeVisible();
  });

  test("with a turn running under Settings, Escape leaves the editor and the page, and the turn goes on", async ({
    session,
  }) => {
    const { page, home } = session;
    await session.leave();
    await hold(session, "ask-permission");
    await session.open();
    await appearance(page).getByRole("button", { name: "Customize…" }).click();
    const editor = page.getByTestId("theme-editor");
    await expect(editor).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(editor).toHaveCount(0);
    await expect(appearance(page)).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.locator('section[aria-label="Appearance"]')).toHaveCount(0);
    expect(cancels(home), "both presses were the page's, none was the turn's").toBe(0);

    // The turn is still the agent's: what it asks next arrives and is answered.
    release(home);
    await expect(approval(page)).toBeVisible();
    await approval(page).getByRole("button", { name: "Allow", exact: true }).click();
    await expect.poll(() => answers(home)).toHaveLength(1);
    expect(cancels(home)).toBe(0);
  });

  test("Tab reaches every control in order and each has a name", async ({ session }) => {
    const { page } = session;
    const names = new Set<string>();
    for (let i = 0; i < 80; i++) {
      await page.keyboard.press("Tab");
      const info = await page.evaluate(() => {
        const el = document.activeElement as HTMLElement | null;
        if (!el || el === document.body) return null;
        const name =
          el.getAttribute("aria-label") ||
          (el.id && document.querySelector(`label[for="${el.id}"]`)?.textContent) ||
          el.textContent ||
          "";
        return { tag: el.tagName, name: name.trim(), inside: !!el.closest('[aria-label="Appearance"]') };
      });
      if (!info?.inside) continue;
      expect(info.name, `control ${i} (${info.tag}) has no name`).not.toBe("");
      names.add(info.name);
    }
    for (const expected of ["Done", "Contrast", "Glass", "Advanced", "Interface size", "Code size"])
      expect(
        [...names].some((name) => name.startsWith(expected)),
        expected,
      ).toBe(true);
  });

  for (const scheme of ["Light", "Dark"] as const) {
    test(`no accessibility violations on the page in ${scheme.toLowerCase()} mode, nor with the editor and a dialog open`, async ({
      session,
    }) => {
      const { page } = session;
      await choose(page, "Color scheme", scheme);
      // The rows behind "Advanced" are scanned with the rest.
      await advanced(page, "Layout and motion").click();
      await advanced(page, "Typography").click();
      await expect(slider(page, "Panel animation")).toBeVisible();
      await expect(appearance(page).getByRole("switch", { name: "Separate fonts" })).toBeVisible();
      await settled(page);
      const scan = () => new AxeBuilder({ page }).setLegacyMode().include('[aria-label="Appearance"]').analyze();
      expect((await scan()).violations, "page").toEqual([]);

      await appearance(page).getByRole("button", { name: "Customize…" }).click();
      expect((await scan()).violations, "editor").toEqual([]);
      await page.getByTestId("theme-editor").getByRole("button", { name: "Cancel" }).click();

      await appearance(page).getByRole("button", { name: "Import theme…" }).click();
      const dialog = await new AxeBuilder({ page }).setLegacyMode().include('[role="dialog"]').analyze();
      expect(dialog.violations, "dialog").toEqual([]);
      await page.keyboard.press("Escape");
    });
  }

  test("a dialog traps the focus and gives it back", async ({ session }) => {
    const { page } = session;
    const open = appearance(page).getByRole("button", { name: "Import theme…" });
    await open.focus();
    await page.keyboard.press("Enter");
    await expect(dialogOver(page)).toBeVisible();
    for (let i = 0; i < 12; i++) {
      await page.keyboard.press("Tab");
      expect(await page.evaluate(() => !!document.activeElement?.closest('[role="dialog"]'))).toBe(true);
    }
    await page.keyboard.press("Escape");
    await expect(dialogOver(page)).toHaveCount(0);
    await expect(open).toBeFocused();
  });
});

test("CFG-12 a named dark theme stays dark on a light system", async ({ session }) => {
  const { page } = session;
  await page.emulateMedia({ colorScheme: "light" });
  await choose(page, "Color scheme", "Dark");
  const before = await rootVar(page, "--background");
  await card(page, "ember").click();
  await expect(card(page, "ember")).toHaveAttribute("aria-checked", "true");
  await expect.poll(() => rootVar(page, "--background")).not.toBe(before);
  expect(await attr(page, "data-theme")).toBe("dark");
  expect((await saved(page))?.settings.darkTheme).toBe("ember");
});

test("CFG-16 install a color collection from Open VSX and reopen it", async ({ session }) => {
  test.skip(process.env.ADE_E2E_OPEN_VSX !== "1", "Explicit public registry test");
  const page = session.page;
  await bordered(page).click();
  const dialog = dialogOver(page);
  await dialog.getByLabel("Search Open VSX").fill("catppuccin");
  await dialog.getByLabel("Search Open VSX").press("Enter");
  await dialog.getByRole("button", { name: "Install Catppuccin for VSCode", exact: true }).click({ timeout: 30000 });
  await expect
    .poll(async () => (await saved(page))?.themes.map((t) => t.name), { timeout: 30000 })
    .toContain("Catppuccin Mocha");
  const next = await session.restart();
  expect((await saved(next))?.themes.map((t) => t.name)).toContain("Catppuccin Latte");
});

test.describe("CFG-18 themes published for this computer", () => {
  const themes = (home: string) => join(home, ".agents", "app", "themes");
  /** The command line of the built app, beside the window that runs. */
  const theme = (home: string, ...args: string[]) => {
    const done = spawnSync(process.env.ADE_APP!, ["theme", ...args], {
      env: { ...process.env, HOME: home, USERPROFILE: home },
      encoding: "utf8",
    });
    return { code: done.status, said: `${done.stdout}${done.stderr}` };
  };
  const sea = {
    name: "Sea",
    appearance: "dark",
    canvas: "#0b1220",
    accent: "#4ea1ff",
    css: ".chat-body { background: var(--theme-background-image) center / cover no-repeat; }",
  };
  const PIXEL = Buffer.from(
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==",
    "base64",
  );
  const chosen = async (page: Page) => (await saved(page))?.settings.darkTheme;
  /** How wide the picture `--theme-background-image` holds is, once it decodes. */
  const picture = async (page: Page) => {
    const wide = /^(\d+)px wide$/.exec(await rootVar(page, "--theme-background-image"))?.[1];
    return wide ? Number(wide) : null;
  };

  test("the command line publishes and sets one in the open window, with a background of 16 MB, and clears it", async ({
    session,
  }) => {
    const { home } = session;
    let { page } = session;
    await page.emulateMedia({ colorScheme: "light" });
    const file = join(home, "sea.json");
    writeFileSync(file, JSON.stringify(sea));
    mkdirSync(themes(home), { recursive: true });
    const background = join(themes(home), "sea.png");
    writeFileSync(background, PIXEL);
    truncateSync(background, 16 * 1024 * 1024);

    expect(theme(home, "set", file)).toEqual({ code: 0, said: expect.stringContaining('as "sea"') });
    // The window that is open turns to it, with the mode of its one palette, though the system is light.
    await expect(card(page, "sea")).toHaveAttribute("aria-checked", "true");
    await expect(card(page, "sea")).toContainText("Published");
    await expect.poll(() => rootVar(page, "--background")).toBe("#0b1220");
    expect(await attr(page, "data-theme")).toBe("dark");
    await expect.poll(() => picture(page)).toBe(1);
    expect(((await invoke(page, "theme_background", { id: "sea" })) as number[]).length).toBe(16 * 1024 * 1024);

    // Its CSS waits for the person, as any theme's.
    const chat = async () => {
      await session.leave();
      const ground = await groundOf(page.locator(".chat-body"));
      await session.open();
      return ground;
    };
    expect(await chat()).toBe("rgb(11, 18, 32)");
    await appearance(page).getByRole("button", { name: "Customize…" }).click();
    const editor = page.getByTestId("theme-editor");
    await expect(editor).toContainText("the published theme stays as it is");
    await expect(editor.getByRole("list", { name: "Not applied from the CSS" })).toHaveCount(0);
    await editor.getByRole("switch", { name: "Allow custom CSS" }).click();
    await editor.getByRole("button", { name: "Cancel" }).click();
    // The one pixel of the picture, half of a pure green, covers the chat.
    const [, green] = /^rgb\(\d+, (\d+), \d+\)$/.exec(await chat())!;
    expect(Number(green)).toBeGreaterThan(110);
    await expect(appearance(page).getByRole("button", { name: "Delete…" })).toHaveCount(0);

    // One byte more is no background, and the theme stays.
    truncateSync(background, 16 * 1024 * 1024 + 1);
    await expect.poll(() => picture(page)).toBeNull();
    await expect(card(page, "sea")).toHaveAttribute("aria-checked", "true");
    truncateSync(background, 16 * 1024 * 1024);
    await expect.poll(() => picture(page)).toBe(1);

    // The ids of the modes and of the built-in themes stay theirs.
    const before = readFileSync(join(home, ".agents", "app", "theme.json"), "utf8");
    for (const id of ["system", "light", "dark", "agent", "grove", "ocean", "ember", "iris"]) {
      const refused = theme(home, "set", file, "--id", id);
      expect(refused, id).toEqual({ code: 1, said: expect.stringContaining("is not a valid theme id") });
      expect(existsSync(join(themes(home), `${id}.json`))).toBe(false);
    }
    expect(readFileSync(join(home, ".agents", "app", "theme.json"), "utf8")).toBe(before);
    expect(theme(home, "show").said).toMatch(/computer: "sea"\.\nPublished themes: sea\./);

    // What the person chooses after a set stays, over a clear and a restart too; the same set again is heard.
    await card(page, "ember").click();
    await expect.poll(() => chosen(page)).toBe("ember");
    page = await session.restart();
    expect(await chosen(page)).toBe("ember");
    expect(theme(home, "set", "sea").code).toBe(0);
    await expect.poll(() => chosen(page)).toBe("sea");
    expect(theme(home, "clear").said).toContain("keep the one they show");
    expect(theme(home, "show").said).toContain("computer: not set");
    page = await session.restart();
    expect(await chosen(page)).toBe("sea");
    await expect.poll(() => rootVar(page, "--background")).toBe("#0b1220");

    // A file edited by hand shows at once; a broken one is named with the reason and hides nothing else.
    writeFileSync(join(themes(home), "sea.json"), JSON.stringify({ ...sea, canvas: "#201018" }));
    await expect.poll(() => rootVar(page, "--background")).toBe("#201018");
    writeFileSync(join(themes(home), "light.json"), JSON.stringify(sea));
    await expect(appearance(page)).toContainText('light.json: Theme "light" is not a valid theme id');
    await expect(card(page, "light")).toHaveCount(0);
  });

  test("a command prints in the Windows console it is typed in", () => {
    test.skip(process.platform !== "win32", "Only Windows starts a windowed program without its console.");
    const home = newHome();
    const [script, screen] = [join(home, "type.ps1"), join(home, "screen.txt")];
    // A console of its own, whose text the script reads back. No stream is redirected.
    writeFileSync(
      script,
      `$start = New-Object Diagnostics.ProcessStartInfo $env:ADE_APP, 'theme show'
$start.UseShellExecute = $false
[Diagnostics.Process]::Start($start).WaitForExit()
$raw = $Host.UI.RawUI
$area = New-Object Management.Automation.Host.Rectangle 0, 0, ($raw.BufferSize.Width - 1), $raw.CursorPosition.Y
-join $raw.GetBufferContents($area).ForEach({ $_.Character }) | Set-Content '${screen}'
`,
    );
    spawnSync(
      "cmd.exe",
      ["/d", "/c", `start "" /wait powershell -NoProfile -ExecutionPolicy Bypass -File "${script}"`],
      {
        env: { ...process.env, HOME: home, USERPROFILE: home },
        windowsVerbatimArguments: true,
        timeout: 60_000,
      },
    );
    expect(readFileSync(screen, "utf8")).toContain("Theme for this computer: not set.");
  });
});
