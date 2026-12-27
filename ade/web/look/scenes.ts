// The states both interfaces are shown in. `web` drives the web interface to it over CDP; `gpui` is lines for the kit's
// driver (docs/driver.md in rokartur/gpui-kit). Both start on the same home, at 1100×780 and 2x.
import { execFileSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { seedIndex, seedSession } from "../e2e/app";

export type Scene = {
  seed: (home: string) => void;
  web?: (page: Page) => Promise<void>;
  gpui?: string[];
  size?: [width: number, height: number];
  /** What `localStorage` holds before the interface reads it. */
  storage?: Record<string, string>;
};

const NOW = 1_800_000_000_000;
export const session = (cwd: string, id: string, title: string, updated: number, more: object = {}) => ({
  id,
  title,
  cwd,
  updated: NOW - updated * 60_000,
  command: [],
  ...more,
});
export const records = (events: unknown[]) => events.map((event, seq) => ({ seq, at: NOW + 1_000 * seq, event }));
export const prompt = (text: string) => ({ type: "user", text, attachments: [] });
export const turn = (...events: unknown[]) => [
  { type: "turn_start" },
  ...events,
  { type: "turn_end", stop_reason: "end_turn", tokens: null },
];

export const RICH = `Here is the **fix**, with \`inline code\` and a [link](https://example.com/docs):

\`\`\`ts
const answer = 42;
function add(a: number, b: number) {
  return a + b; // the sum
}
\`\`\`

## A heading

1. First step
2. Second step
   - nested *item*

> A quote of two lines,
> as Markdown has it.

| step | result |
| - | -: |
| build | ok |
| test | 12 |
`;

/** Two projects under git, the first with a change on a branch, and threads with a rich reply. */
export function work(home: string) {
  const [app, site] = [join(home, "work", "app"), join(home, "work", "site")];
  for (const dir of [app, site]) {
    mkdirSync(join(dir, "src"), { recursive: true });
    writeFileSync(join(dir, "README.md"), "# Read me\n\nA project.\n");
    writeFileSync(join(dir, "src", "main.ts"), "export const answer = 41;\n\nexport function main() {\n  return answer;\n}\n");
    const git = (...args: string[]) =>
      execFileSync("git", ["-C", dir, "-c", "user.name=T", "-c", "user.email=t@t.t", ...args], {
        stdio: "ignore",
        env: { ...process.env, GIT_AUTHOR_DATE: "2027-01-01T00:00:00Z", GIT_COMMITTER_DATE: "2027-01-01T00:00:00Z" },
      });
    git("init", "-b", "main");
    git("add", ".");
    git("commit", "-m", "Start");
  }
  writeFileSync(join(app, "src", "main.ts"), "export const answer = 42;\n\nexport function main() {\n  return answer + 1;\n}\n");
  seedIndex(home, [
    session(app, "t1", "Fix the answer", 1),
    session(app, "t2", "Add a second page to the settings, with a very long title that does not fit", 60),
    session(site, "t3", "Site colors", 60 * 26),
    session(site, "t4", "Deploy", 60 * 24 * 9),
  ]);
  seedSession(home, "t1", records([prompt("The answer is wrong. Fix it."), ...turn({ type: "agent_text", text: RICH })]));
  for (const id of ["t2", "t3", "t4"])
    seedSession(home, id, records([prompt(`Work on ${id}`), ...turn({ type: "agent_text", text: "Done." })]));
}

export const SCENES: Record<string, Scene> = {
  empty: { seed: () => {} },
  thread: { seed: work },
};
