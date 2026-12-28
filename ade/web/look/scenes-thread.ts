// The thread's own scenes: every kind of row, what a reply can hold, the activity page.
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { seedIndex, seedSession } from "../e2e/app";
import { png, silentWav, storeBlob } from "../e2e/media-fixtures";
import { prompt, records, session, turn, type Scene } from "./scenes";

/** One thread of these events, open in the window. */
const thread = (events: unknown[], size: [number, number], more: Partial<Scene> = {}): Scene => ({
  seed: (home) => {
    seedIndex(home, [session(home, "t", "Every kind of row", 1)]);
    seedSession(home, "t", records(events));
  },
  size,
  ...more,
});

const call = (id: string, title: string, kind: string, input: object, content: unknown[] = [], more: object = {}) => ({
  type: "tool_call",
  id,
  title,
  kind,
  status: "completed",
  input,
  content,
  locations: [],
  ...more,
});
const said = (text: string) => ({ type: "content", content: { type: "text", text } });

const rows = () => [
  prompt("Look at @src/main.ts with $review, then tell me:\n\n1. what it does\n2. what is wrong"),
  { type: "thought", text: "The file exports a number.\nThe test expects another one.\nA third line that shows only when it is open." },
  call("a", "cargo build", "execute", { command: "cargo build" }, [said("Finished dev profile")]),
  call("b", "src/main.ts", "edit", { file_path: "src/main.ts" }, [
    { type: "diff", path: "src/main.ts", oldText: "export const answer = 41;\n", newText: "export const answer = 42;\n" },
  ]),
  { type: "agent_text", text: "I changed the number, since `answer` was **one** short." },
  {
    type: "plan",
    entries: [
      { content: "Read the file", status: "completed", priority: "medium" },
      { content: "Change the number", status: "in_progress", priority: "medium" },
      { content: "Run the tests", status: "pending", priority: "medium" },
    ],
  },
  {
    type: "permission",
    request: 1,
    title: "rm -rf build",
    options: [
      { id: "allow", name: "Allow", kind: "allow_once" },
      { id: "reject", name: "Reject", kind: "reject_once" },
    ],
    tool: { rawInput: { command: "rm -rf build" } },
  },
  { type: "answered", request: 1, answer: "allow" },
  { type: "notice", text: "The agent switched to a faster model." },
  { type: "compacted" },
  { type: "error", text: "The connection to the model was lost." },
];

const UI = [
  "A block of numbers:",
  "",
  "```ui",
  JSON.stringify([
    {
      row: [
        { stat: 42, label: "Requests", delta: "+3" },
        { stat: "1.2 s", label: "Slowest", delta: "-2" },
      ],
    },
    { progress: 0.6, label: "Done" },
    { spark: [1, 9, 5.5, 3], label: "Load" },
    { title: "Steps", timeline: [["Build", 0, 3], ["Test", 3, 5]] },
  ]),
  "```",
  "",
  "```ui",
  JSON.stringify({ chart: [["Day", "Requests", "Errors"], ["Mon", 12, 3], ["Tue", 8, -2], ["Wednesday", 15, 6]] }),
  "```",
  "",
  "```ui",
  JSON.stringify({ chart: [["Day", "Requests", "Errors"], ["Mon", 12, 3], ["Tue", 8, -2]], form: "bars" }),
  "```",
  "",
  "```ui",
  JSON.stringify({ chart: [["Day", "Requests", "Errors"], ["Mon", 12, 3], ["Tue", 8, 2]], form: "heatmap" }),
  "```",
].join("\n");

const BLOCKS = [
  "```ui",
  JSON.stringify({ chart: [["Day", "Requests", "Errors"], ["Mon", 12, 3], ["Tue", 8, -2], ["Wed", 15, 6]], form: "line" }),
  "```",
  "",
  "```ui",
  JSON.stringify({ stat: true }),
  "```",
  "",
  "```mermaid",
  "graph TD; A-->B",
  "```",
  "",
  "```mermaid",
  "not a diagram at all",
  "```",
].join("\n");

const MATH = [
  "The sum $\\sum_{i=1}^{n} i = \\frac{n(n+1)}{2}$ stands in a line, and alone:",
  "",
  "$$",
  "\\int_0^1 x^2\\,dx = \\frac{1}{3}, \\qquad \\begin{pmatrix} a & b \\\\ c & d \\end{pmatrix}",
  "$$",
  "",
  "| Name | Meaning | Count |",
  "| - | - | -: |",
  "| `n` | how many | 12 |",
  "| `x` | a [place](https://example.com) | 3 |",
  "",
  "- [x] done",
  "- [ ] not yet",
  "",
  "<details><summary>More</summary>",
  "",
  "Hidden words.",
  "",
  "</details>",
  "",
  "---",
  "",
  "##### A small heading",
  "",
  "> [!NOTE]",
  "> A note with **weight**.",
].join("\n");

/** What the terminal's settings open by themselves. */
const EXPANDED = {
  type: "commands",
  commands: [],
  transcript: { expand_tools: true, expand_thinking: true, inline_diffs: true, scroll_lines: 3, copy_on_select: false },
};
const agent = (id: string, label: string, status: string, more: object = {}) => ({ id, label, status, model: "small", ...more });
const agents = () => [
  prompt("Send two agents"),
  { type: "turn_start" },
  { type: "agent_text", text: "They are on their way." },
  call("group", "Two agents", "other", {}, [], { status: "in_progress" }),
  {
    type: "agents",
    id: "group",
    name: "",
    task: "",
    status: "running",
    phases: [],
    agents: [agent("one", "Reads the code", "completed", { steps: 4, result: "It adds two numbers." }), agent("two", "Writes the tests", "running")],
  },
];
/** The turns of `rows`, without what still waits for an answer, and with work that failed. */
const work = () => [
  EXPANDED,
  prompt("Do the work"),
  ...turn(
    ...rows().slice(1, 5),
    call("c", "cargo test", "execute", { command: "cargo test --all" }, [said("test result: FAILED. 1 passed; 1 failed")], { status: "failed" }),
    call("d", "Read src/lib.rs", "read", { file_path: "src/lib.rs" }, [said("1\tpub mod a;\n2\tpub mod b;")]),
    { type: "agent_text", text: "One test still fails." },
  ),
];
const asked = () => [prompt("Clean up"), { type: "turn_start" }, ...rows().slice(6, 7)];

/** The cards of an agent's reports about Agent: one that waits, a saved and a declined one. */
const feedback: Scene = {
  seed: (home) => {
    seedIndex(home, [session(home, "t", "Every kind of row", 1)]);
    seedSession(home, "t", records([prompt("Report it"), ...turn({ type: "agent_text", text: "I filed a report." })]));
    const trace = (text?: string) => ({
      turns: 1,
      text_turns: text ? 1 : 0,
      truncated: false,
      entries: [
        { turn: 1, type: "user", length: 9, ...(text && { text }) },
        { turn: 1, type: "tool", tool: "search", outcome: "error", duration_ms: 1200 },
        { turn: 1, type: "assistant", length: 17 },
      ],
    });
    const card = (id: string, status: string, more: object = {}) => ({
      id,
      thread: "t",
      turn: 0,
      created_at: `2026-01-02T10:00:0${id}.000Z`,
      status,
      preview: {
        kind: "bug",
        subject: "general",
        expected: "The list of files that changed",
        actual: "An empty list, although two files changed since the last commit of the branch that was checked out",
        workaround: "Asked git",
        trace: trace(),
      },
      conversation_trace: null,
      answered_at: status === "pending" ? null : "2026-01-02T10:01:00.000Z",
      ...more,
    });
    const requests = [
      card("1", "pending", { conversation_trace: trace("Report it") }),
      card("2", "saved"),
      card("3", "declined"),
    ];
    const dir = join(home, ".agents", "app", "feedback");
    mkdirSync(dir, { recursive: true, mode: 0o700 });
    writeFileSync(join(dir, "reports.json"), JSON.stringify({ version: 1, reports: [], requests }), { mode: 0o600 });
  },
  size: [1100, 1000],
};

/** What a prompt carries and an agent sends: a picture, a recording, a video nobody played, a photo the page cannot draw. */
const media: Scene = {
  seed: (home) => {
    const fields = readFileSync(join(import.meta.dirname, "../../tests/fixtures/fields.avif")).toString("base64");
    const attachments = [
      storeBlob(home, "pixel.png", png(96, 64, [32, 96, 160])),
      storeBlob(home, "silence.wav", silentWav(30)),
      storeBlob(home, "clip.mp4", readFileSync(join(import.meta.dirname, "../e2e/fixtures/clip.mp4"))),
      storeBlob(home, "phone.heic", "no picture"),
    ];
    seedIndex(home, [session(home, "t", "Every kind of row", 1)]);
    seedSession(
      home,
      "t",
      records([
        { type: "user", text: "Look at these", attachments },
        { type: "agent_image", mime: "image/avif", data: fields },
        ...turn({ type: "agent_text", text: `Four fields:\n\n![fields](data:image/avif;base64,${fields})` }),
      ]),
    );
  },
  size: [1100, 1000],
};

const usual: [number, number] = [1100, 780];
/** A function, since scenes.ts reads this file before it has made what this one takes from it. */
export const threadScenes = (): Record<string, Scene> => ({
  thread_rows: thread(rows(), [1100, 1300]),
  thread_ui: thread([prompt("Show the numbers"), ...turn({ type: "agent_text", text: UI })], [1100, 1300]),
  thread_blocks: thread([prompt("Show the rest"), ...turn({ type: "agent_text", text: BLOCKS })], [1100, 1000]),
  thread_blank: thread([], usual),
  thread_long: thread(Array.from({ length: 60 }, (_, n) => [prompt(`Prompt ${n}`), ...turn({ type: "agent_text", text: `Reply ${n}` })]).flat(), usual),
  thread_math: thread([prompt("Show the formulas"), ...turn({ type: "agent_text", text: MATH })], [1100, 1000]),
  thread_work: thread(work(), [1100, 1100]),
  thread_agents: thread(agents(), usual),
  thread_feedback: feedback,
  thread_media: media,
  thread_asks: thread(asked(), usual),
  thread_wide: thread(work(), [1800, 1000]),
  thread_narrow: thread(work(), [560, 900]),
  thread_find: thread(work(), usual, {
    web: async (page) => {
      await page.getByRole("log", { name: "Thread" }).click({ position: { x: 30, y: 8 } });
      await page.keyboard.press("Meta+f");
      await page.keyboard.type("test");
      await page.waitForTimeout(800);
    },
  }),
  /** A file of the system held over the window. */
  thread_drop: thread(work(), usual, {
    web: async (page) => {
      const native = page as unknown as { dragFiles?: (at: object, paths: string[]) => Promise<void> };
      if (native.dragFiles) return native.dragFiles({ x: 600, y: 300 }, ["/etc/hosts"]);
      await page.evaluate(() => {
        const dataTransfer = new DataTransfer();
        dataTransfer.items.add(new File(["a"], "a.txt"));
        document.body.dispatchEvent(new DragEvent("dragenter", { bubbles: true, dataTransfer }));
      });
      await page.waitForTimeout(500);
    },
  }),
  thread_activity: {
    seed: (home) => {
      seedIndex(home, [
        session(home, "t", "Every kind of row", 1),
        session(home, "u", "Finished elsewhere", 3, { unread: true }),
        session(home, "v", "Another one", 60, { unread: true }),
      ]);
      seedSession(home, "t", records(rows()));
      for (const id of ["u", "v"])
        seedSession(home, id, records([prompt("Go"), ...turn({ type: "agent_text", text: `Done with ${id}.` })]));
    },
    web: async (page) => {
      await page.getByRole("button", { name: /^Notifications/ }).click();
      await page.getByRole("button", { name: "Show activity" }).click();
      await page.waitForTimeout(800);
    },
  },
});
