// The message field's own scenes: what it holds, its pickers and menus, what stands over it, and the Voice page.
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { seedIndex, seedSession } from "../e2e/app";
import { png } from "../e2e/media-fixtures";
import { questionAgent } from "../e2e/question-agent";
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

type Seeds = { draft?: string; files?: Record<string, Buffer | string>; asks?: boolean };
type Act = (page: Page) => Promise<unknown>;

/** One thread with a reply and the agent's pickers, its field holding `draft` and `files`. Its agent runs only if it `asks`. */
const field = ({ draft = "", files = {}, asks = false }: Seeds, size: [number, number] = [1100, 780], ...acts: Act[]): Scene => ({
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
    seedIndex(home, [session(home, "t", "Pears", 1, { draft, draft_attachments: paths, command: asks ? questionAgent(home, { ask: QUESTION }) : [] })]);
    seedSession(home, "t", records([CONFIG, COMMANDS, prompt("Sort"), ...turn({ type: "agent_text", text: "Sorted." })]));
  },
  size,
  web: async (page) => {
    for (const act of acts) {
      await act(page);
      await page.waitForTimeout(600);
    }
  },
});

const types =
  (text: string): Act =>
  async (page) => {
    await page.getByRole("textbox", { name: "Message", exact: true }).click();
    await page.keyboard.type(text);
  };
const opens =
  (name: string): Act =>
  (page) =>
    page.getByRole("button", { name, exact: true }).first().click();

export const composerScenes = (): Record<string, Scene> => ({
  composer_idle: field({}),
  composer_narrow: field({ draft: "Sort the pears by weight, then by color, and say how many there are." }, [480, 780], opens("Right panel")),
  composer_draft: field({ draft: DRAFT }),
  composer_files: field({ draft: "Look at these", files: { "orchard.png": png(320, 200, [40, 120, 60]), "notes.md": "# Notes\n\nPears.\n", "data.csv": "a,b\n1,2\n" } }),
  composer_commands: field({}, [1100, 780], types("/")),
  composer_mentions: field({}, [1100, 780], types("@main.t")),
  composer_add: field({}, [1100, 780], opens("Add files and more")),
  composer_question: field({ asks: true }, [1100, 900], async (page) => {
    await types("ask")(page);
    await page.keyboard.press("Enter");
    await page.locator("[data-question-form]").waitFor();
  }),
  composer_voice: { ...field({}, [1100, 780], opens("Start voice input")), env: { ADE_FAKE_DICTATION: "hello from the microphone" } },
  settings_voice: {
    ...field({}, [1100, 1650]),
    web: async (page) => {
      await page.keyboard.press("Meta+Comma");
      await page.getByRole("navigation", { name: "Settings pages" }).getByRole("button", { name: "Voice", exact: true }).click();
      await page.waitForTimeout(1500);
    },
  },
});
