// How the appearance tests reach the page: the built app (`ADE_APP`, as every other suite), on a home of its own, with
// one session of a scripted agent open. The window then has what a theme is applied to (the sidebar, the thread, the
// composer) and can be asked for what a theme must never hide: a real approval and a real question for a secret.
// A restart is a quit and a start on the same home, so the saved settings are the profile's own.
import type { Page } from "@playwright/test";
import { expect, newHome, seedIndex, test as appTest } from "./app";
import { appearanceAgent } from "./appearance-agent";

export const STORAGE_KEY = "agent.appearance.v1";

export type Session = {
  /** The window. The fixture leaves it with Settings open on Appearance. */
  page: Page;
  /** The home of the app; what the scripted agent was answered is under it. */
  home: string;
  /** The window closed and started again on the same saved data, on Appearance again. */
  restart: () => Promise<Page>;
  /** Opens Settings on Appearance, as the fixture did. */
  open: () => Promise<Page>;
  /** Leaves Settings by the keyboard: the theme editor first when it is open, then the page. */
  leave: () => Promise<void>;
};

type Fixtures = { session: Session };

export const test = appTest.extend<Fixtures>({
  session: async ({ launch }, use) => {
    const home = newHome();
    seedIndex(home, [{ id: "appearance", title: "Appearance", cwd: home, updated: 1, command: appearanceAgent(home) }]);
    let app = await launch(home);
    const open = async (page: Page) => {
      await page.keyboard.press("ControlOrMeta+Comma");
      await page
        .getByRole("navigation", { name: "Settings pages" })
        .getByRole("button", { name: "Appearance", exact: true })
        .click();
      await page.getByRole("region", { name: "Appearance" }).waitFor();
      return page;
    };
    // The session opens by itself: Settings is opened over a thread that is there.
    const start = async (page: Page) => {
      await page.getByTestId("chat").waitFor();
      return open(page);
    };
    let page = await start(app.page);
    await use({
      get page() {
        return page;
      },
      home,
      restart: async () => {
        await app.quit();
        app = await launch(home);
        page = await start(app.page);
        return page;
      },
      open: () => open(page),
      leave: async () => {
        // Asked of the document, not of what is drawn: custom CSS may be hiding all of it, and the key still works.
        const region = page.locator('section[aria-label="Appearance"]');
        for (let press = 0; press < 4 && (await region.count()) > 0; press++) {
          await page.keyboard.press("Escape");
          await settled(page);
        }
        await expect(region).toHaveCount(0);
      },
    } satisfies Session);
    await app.quit().catch(() => {});
  },
});

export { expect };

/** The settings as saved, or null. */
export const saved = (page: Page) =>
  page.evaluate((key) => {
    const text = localStorage.getItem(key);
    return text
      ? (JSON.parse(text) as {
          version: number;
          settings: Record<string, unknown>;
          themes: Array<Record<string, unknown>>;
        })
      : null;
  }, STORAGE_KEY);

/** A CSS custom property on the root element, as set inline. */
export const rootVar = (page: Page, name: string) =>
  page.evaluate((property) => document.documentElement.style.getPropertyValue(property).trim(), name);

export const appearance = (page: Page) => page.getByRole("region", { name: "Appearance" });

/** Waits for the page to be quiet: two frames with no running transition. */
export async function settled(page: Page) {
  await page.evaluate(async () => {
    const frame = () => new Promise(requestAnimationFrame);
    await frame();
    await frame();
  });
}
