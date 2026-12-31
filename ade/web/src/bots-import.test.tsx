import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, test } from "vitest";
import { bot, NOW, view } from "./bots-fixture";
import { ImportPage } from "./bots-import";
import type { Import, PlanView } from "./bots-ipc";

const read: Import = {
  id: "i1",
  bot: "",
  source: "",
  name: "Scout",
  role: "Scouts",
  instructions: "",
  memories: [],
  skills: [],
  routines: [],
  edited: {},
  skipped: [],
  formats: [],
  conversations: [
    {
      id: "c1",
      title: "Talk",
      source: "",
      messages: 1,
      first: null,
      last: null,
      attachments: 0,
      completeness: "complete",
      gaps: [],
    },
  ],
  analysis: {
    phase: "done",
    read: {},
    partial: {},
    findings: [],
    routines: [],
    summaries: {},
    summary: "",
    next_step: "",
    rejected: [],
    tries: 0,
    stopped: "",
    batches: 1,
  },
  running: false,
  command: [],
  applied: null,
  kept: [],
  created: NOW,
  updated: NOW,
};
const plan: PlanView = {
  items: [
    {
      id: "role",
      section: "profile",
      change: "add",
      title: "Role",
      old: "",
      new: "Scouts",
      source: { session: "", conversation: "", message: "", quote: "" },
      why: "",
      chosen: true,
    },
  ],
  routines: [],
};
const applied: Import["applied"] = {
  at: NOW,
  made: true,
  role: ["", ""],
  instructions: ["", ""],
  tasks: {},
  undone: false,
};

const drawn = (one: Import, id = "") => {
  const client = new QueryClient();
  client.setQueryData(["bots-plan", one.id, one.bot, 1], plan);
  const acts = { busy: "", error: "", note: "", dismiss: () => {}, change: async () => null, run: async () => null };
  return renderToStaticMarkup(
    <QueryClientProvider client={client}>
      <ImportPage
        view={view({ imports: [one], bots: [bot("b1", { name: "Scout" })] })}
        now={NOW}
        go={() => {}}
        close={() => {}}
        openSession={() => {}}
        acts={acts}
        id={id}
      />
    </QueryClientProvider>,
  );
};

test("the list says that an import that was only read is in no bot", () => {
  expect(drawn(read)).toContain("Read, not in a bot yet");
  expect(drawn({ ...read, bot: "b1", applied: { ...applied, undone: true } })).toContain("Read, not in a bot yet");
  expect(drawn({ ...read, bot: "b1", applied })).toContain("In Scout");
  expect(drawn({ ...read, analysis: { ...read.analysis, stopped: "No answer" } })).toContain("Stopped");
  expect(drawn({ ...read, analysis: { ...read.analysis, phase: "reading" } })).toContain("Reading the conversations");
});

test("the button that makes the bot stands before the long lists", () => {
  const page = drawn(read, "i1");
  const button = page.indexOf("Import 1 of 1");
  expect(button).toBeGreaterThan(0);
  expect(button).toBeLessThan(page.indexOf('aria-label="Profile"'));
  expect(button).toBeLessThan(page.indexOf('aria-label="Conversations"'));
});
