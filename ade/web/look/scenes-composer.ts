// The message field's own scenes: what it holds, its pickers and menus, what stands over it, and the Voice page.
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { seedIndex, seedSession } from "../e2e/app";
import { png } from "../e2e/media-fixtures";
import { prompt, records, session, turn, type Scene } from "./scenes";

const choice = (value: string, name: string, description = "") => ({ value, name, description });
const CONFIG = {
  type: "config",
  options: [
    {
      id: "model",
      name: "Model",
      category: "model",
      current: "openai/gpt-5",
      choices: [
        choice("openai/gpt-5", "GPT-5", "The large one"),
        choice("openai/gpt-5-mini", "GPT-5 mini", "The small one"),
        choice("anthropic/claude-opus-4-5", "Claude Opus 4.5"),
      ],
    },
    {
      id: "effort",
      name: "Effort",
      category: "thought_level",
      current: "high",
      choices: [choice("low", "Low"), choice("medium", "Medium"), choice("high", "High")],
    },
    {
      id: "mode",
      name: "Permissions",
      category: "mode",
      current: "ask",
      choices: [choice("ask", "Ask", "Asks before it changes anything"), choice("plan", "Plan", "Only reads"), choice("full", "Full access", "Never asks")],
    },
  ],
};
const COMMANDS = {
  type: "commands",
  commands: [
    { name: "compact", description: "Compact the conversation", hint: "" },
    { name: "review", description: "Review the changes", hint: "[branch]" },
    { name: "usage", description: "Show the usage", hint: "" },
  ],
};
const DRAFT = `# Sort the pears

Read @src/main.ts and \`answer\`, then **fix** the _count_:

- one
- two

\`\`\`ts
const answer = 42;
\`\`\``;
const QUESTION = {
  type: "question",
  request: 1,
  message: "Which store should the service use?\nWhich parts change?",
  schema: {
    type: "object",
    properties: {
      q0: {
        type: "string",
        title: "Storage",
        description: "Which store should the service use?",
        oneOf: [
          { const: "Postgres", title: "Postgres", description: "Runs as its own server" },
          { const: "SQLite", title: "SQLite", description: "One file next to the app" },
        ],
      },
      q0_typed: { type: "string", title: "Type something." },
      q1: {
        type: "array",
        title: "Parts",
        description: "Which parts change?",
        items: { anyOf: [{ const: "api", title: "api", description: "HTTP handlers" }, { const: "web", title: "web", description: "The client" }] },
      },
      q1_typed: { type: "string", title: "Type something." },
    },
  },
};

type Seeds = { draft?: string; files?: Record<string, Buffer | string>; events?: unknown[] };
type Act = { web: (page: Page) => Promise<unknown>; gpui: string[] };

/** One thread with a reply and the agent's pickers, its field holding `draft` and `files`. */
const field = ({ draft = "", files = {}, events = [] }: Seeds, size: [number, number] = [1100, 780], ...acts: Act[]): Scene => ({
  seed: (home) => {
    mkdirSync(join(home, "src"), { recursive: true });
    writeFileSync(join(home, "src", "main.ts"), "export const answer = 41;\n");
    const folder = join(home, ".agents", "app", "attachments");
    mkdirSync(folder, { recursive: true });
    const paths = Object.entries(files).map(([name, bytes]) => {
      const path = join(folder, name);
      writeFileSync(path, bytes);
      return path;
    });
    seedIndex(home, [session(home, "t", "Pears", 1, { draft, draft_attachments: paths })]);
    seedSession(home, "t", records([CONFIG, COMMANDS, prompt("Sort"), ...turn({ type: "agent_text", text: "Sorted." }), ...events]));
  },
  size,
  web: async (page) => {
    for (const act of acts) {
      await act.web(page);
      await page.waitForTimeout(600);
    }
  },
  gpui: acts.flatMap((act) => [...act.gpui, "wait 600"]),
});

const MESSAGE = 'label:"Message"';
const types = (text: string): Act => ({
  web: async (page) => {
    await page.getByRole("textbox", { name: "Message", exact: true }).click();
    await page.keyboard.type(text);
  },
  gpui: [`click ${MESSAGE}`, `type ${text}`],
});
const opens = (name: string, exact = true): Act => ({
  web: (page) => page.getByRole("button", { name, exact }).first().click(),
  gpui: [`click role:button label:"${name}" nth=0`],
});

export const composerScenes = (): Record<string, Scene> => ({
  composer_idle: field({}),
  composer_narrow: field({ draft: "Sort the pears by weight, then by color, and say how many there are." }, [480, 780]),
  composer_draft: field({ draft: DRAFT }),
  composer_files: field({ draft: "Look at these", files: { "orchard.png": png(320, 200, [40, 120, 60]), "notes.md": "# Notes\n\nPears.\n", "data.csv": "a,b\n1,2\n" } }),
  composer_commands: field({}, [1100, 780], types("/")),
  composer_mentions: field({}, [1100, 780], types("@ma")),
  composer_add: field({}, [1100, 780], opens("Add files and more")),
  composer_question: field({ events: [prompt("Ask me"), { type: "turn_start" }, QUESTION] }, [1100, 900]),
  settings_voice: {
    ...field({}, [1100, 2600]),
    web: async (page) => {
      await page.keyboard.press("Meta+Comma");
      await page.getByRole("navigation", { name: "Settings pages" }).getByRole("button", { name: "Voice", exact: true }).click();
      await page.waitForTimeout(1500);
    },
    gpui: ["key cmd-,", "wait 800", 'click role:button label:"Voice" nth=0', "wait 1500"],
  },
});
