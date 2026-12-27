// The thread's own scenes: every kind of row, what a reply can hold, the activity page.
import { seedIndex, seedSession } from "../e2e/app";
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

const usual: [number, number] = [1100, 780];
/** A function, since scenes.ts reads this file before it has made what this one takes from it. */
export const threadScenes = (): Record<string, Scene> => ({
  thread_rows: thread(rows(), [1100, 1300]),
  thread_ui: thread([prompt("Show the numbers"), ...turn({ type: "agent_text", text: UI })], [1100, 1300]),
  thread_blocks: thread([prompt("Show the rest"), ...turn({ type: "agent_text", text: BLOCKS })], [1100, 1000]),
  thread_blank: thread([], usual),
  thread_long: thread(Array.from({ length: 60 }, (_, n) => [prompt(`Prompt ${n}`), ...turn({ type: "agent_text", text: `Reply ${n}` })]).flat(), usual),
});
