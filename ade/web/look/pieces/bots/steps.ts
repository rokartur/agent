import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { Steps } from "../../steps";
import { kept } from "./kept";

/** The bots of the pieces in the home the native interface starts on. */
export const bots = (steps: Steps = {}): Steps => ({
  size: [900, 760],
  seed: (home) => {
    const folder = join(home, ".agents", "app", "bots");
    mkdirSync(folder, { recursive: true });
    writeFileSync(join(folder, "bots.json"), JSON.stringify(kept(Date.now())));
  },
  ...steps,
});
