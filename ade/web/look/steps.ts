import { existsSync, readdirSync } from "node:fs";
import { join } from "node:path";
import type { Page } from "@playwright/test";

/** What a piece needs beyond its component: `pieces/<name>.steps.ts` exports it as `default`. */
export type Steps = {
  /** 640×480 without it. */
  size?: [width: number, height: number];
  /** Fills the home the native interface starts on. */
  seed?: (home: string) => void;
  /** Pictures after the resting one, by a short name: what is done in each interface before it, one after the other. */
  then?: Record<string, { web: (page: Page) => Promise<unknown>; gpui: string[] }>;
  /** What is filmed in place of `then`: each step ends where its movement is about to begin. */
  moves?: Steps["then"];
};

const folder = join(import.meta.dirname, "pieces");
const only = process.env.LOOK_SCENES?.split(",");
export const PIECES = readdirSync(folder)
  .filter((file) => file.endsWith(".tsx"))
  .map((file) => file.slice(0, -4))
  .filter((name) => !only || only.includes(name));

export async function steps(name: string): Promise<Steps> {
  const file = join(folder, `${name}.steps.ts`);
  return existsSync(file) ? (await import(file)).default : {};
}
