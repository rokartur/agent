// What the bots' scenarios share: a home whose bots run on `fixtures/bot-agent.cjs`, the panel, and a repository whose
// host is a recorded gh that keeps its calls.
import type { Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { chmodSync, copyFileSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { delimiter, join, resolve } from "node:path";
import { expect, invoke, newHome, seedIndex } from "./app";

export const NOW = Date.now();
export const HOUR = 3_600_000;
const SHOTS = process.env.ADE_SHOTS;

export type Bot = { id: string } & Record<string, unknown>;
export type View = {
  read_only: boolean;
  bots: (Bot & { name: string; state: string })[];
  jobs: ({
    id: string;
    bot: string;
    about: string;
    state: string;
    session: string;
    report: string;
    parent: string;
  } & Bot)[];
  sessions: { id: string; bot: string }[];
  memories: ({ kind: string; versions: { text: string }[] } & Bot)[];
  approvals: { id: string; verdict: string; outcome: string }[];
  rooms: { id: string; messages: { author: string; text: string }[] }[];
};

/** A home with bots, whose agent is the scripted one: `agent`, the default command, on the app's PATH. */
export function botsHome(file: Record<string, unknown> = {}, sessions: Record<string, unknown>[] = []) {
  const home = newHome();
  const bin = join(home, "bin");
  mkdirSync(bin, { recursive: true });
  const agent = join(bin, "agent");
  writeFileSync(agent, `#!/bin/sh\nexec "${process.execPath}" "${resolve("e2e/fixtures/bot-agent.cjs")}" "$@"\n`);
  chmodSync(agent, 0o755);
  const root = join(home, ".agents", "app");
  mkdirSync(join(root, "bots"), { recursive: true });
  writeFileSync(join(root, "bots", "bots.json"), JSON.stringify(file));
  seedIndex(home, [
    { id: "a", title: "My own thread", cwd: home, updated: NOW, command: [process.env.ADE_APP!, "--fake-agent"] },
    ...sessions,
  ]);
  const log = join(home, "agent-log");
  const env = { PATH: `${bin}${delimiter}${process.env.PATH}`, BOT_AGENT_LOG: log };
  const said = () =>
    existsSync(log)
      ? readFileSync(log, "utf8")
          .trim()
          .split("\n")
          .map((line) => JSON.parse(line) as Record<string, string>)
      : [];
  return { home, bin, env, said };
}

export const view = (page: Page) => invoke(page, "bots_view") as Promise<View>;
export const panelOf = (page: Page) => page.getByRole("group", { name: "Bots", exact: true });

/** The panel is there without a visit to the settings. */
export const showBots = (page: Page) => expect(panelOf(page)).toBeVisible();

/** The menu behind the plus beside "Bots", which makes a bot, a group conversation or an import. */
export async function add(page: Page, name: string) {
  await panelOf(page).getByRole("button", { name: "Add a bot or a conversation" }).click();
  await page.getByRole("menuitem", { name }).click();
}

export async function shot(page: Page, name: string) {
  if (SHOTS) await page.screenshot({ path: join(SHOTS, `${name}.png`) });
}

let compiledGh: string | undefined;
/** The recorded gh beside the scripted agent, for a repository with one issue and one pull request. */
export function forge(bin: string, answers: [string, unknown][]) {
  if (!compiledGh) {
    compiledGh = join(newHome(), "gh");
    execFileSync("rustc", ["e2e/fixtures/forge-gh.rs", "-o", compiledGh]);
  }
  copyFileSync(compiledGh, join(bin, "gh"));
  writeFileSync(join(bin, "commands"), answers.map(([prefix]) => prefix).join("\n"));
  for (const [index, [, reply]] of answers.entries())
    writeFileSync(join(bin, `answer-${index}`), typeof reply === "string" ? reply : JSON.stringify(reply));
  return () => (existsSync(join(bin, "calls")) ? readFileSync(join(bin, "calls"), "utf8").trim().split("\n") : []);
}
export const PR = (head: string) => ({
  number: 7,
  title: "Add notes",
  body: "Closes #12",
  url: "https://github.com/acme/lighthouse/pull/7",
  author: { login: "ann" },
  headRefName: "notes",
  headRefOid: head,
  baseRefName: "main",
  state: "OPEN",
  mergeStateStatus: "CLEAN",
  reviewDecision: "",
  isDraft: false,
  statusCheckRollup: [{ name: "build", conclusion: "SUCCESS" }],
  files: [{ path: "NOTES.md", additions: 1, deletions: 0 }],
  comments: [],
  reviews: [],
});
export const ISSUE = {
  number: 12,
  title: "Write the 2.4 notes",
  body: "Three parts.",
  url: "https://github.com/acme/lighthouse/issues/12",
  author: { login: "sam" },
  state: "OPEN",
  labels: [],
  assignees: [],
  comments: [],
};
export const FORGE: [string, unknown][] = [
  ["issue list", [ISSUE]],
  ["issue view 12", ISSUE],
  ["issue comment", "https://github.com/acme/lighthouse/issues/12#issuecomment-1"],
  ["pr list", [PR("a".repeat(40))]],
  ["pr view 7", PR("a".repeat(40))],
  ["pr diff", "diff --git a/NOTES.md b/NOTES.md\n--- a/NOTES.md\n+++ b/NOTES.md\n@@ -1 +1,2 @@\n # Notes\n+2.4\n"],
  ["pr comment", "https://github.com/acme/lighthouse/pull/7#issuecomment-2"],
  ["pr review", ""],
  ["pr merge", ""],
  ["api graphql", { data: { repository: { pullRequest: { reviewThreads: { nodes: [] }, files: { nodes: [] } } } } }],
  ["api user", "me"],
  ["pr create", "https://github.com/acme/lighthouse/pull/7"],
];
/** What the recorded gh says from now on to one of `FORGE`'s questions; with null it cannot reach the host. */
export function answer(bin: string, question: string, reply: unknown) {
  const file = join(bin, `answer-${FORGE.findIndex(([prefix]) => prefix === question)}`);
  if (reply === null) rmSync(file, { force: true });
  else writeFileSync(file, typeof reply === "string" ? reply : JSON.stringify(reply));
}
export function repo(home: string, name: string) {
  const folder = join(home, name);
  mkdirSync(folder);
  const git = (...args: string[]) => execFileSync("git", ["-C", folder, ...args], { stdio: "pipe" });
  git("init", "-q", "-b", "main");
  git("remote", "add", "origin", `https://github.com/acme/${name}.git`);
  writeFileSync(join(folder, "NOTES.md"), "# Notes\n");
  git("add", ".");
  git("-c", "user.name=t", "-c", "user.email=t@example.com", "commit", "-qm", "Start");
  return folder;
}
