import { describe, expect, test } from "vitest";
import { interpolate, type Translate } from "./internationalization";
import { applyRecords, emptyThread, type Call, type Row } from "./thread";
import {
  callLabel,
  commandProgram,
  entryLabel,
  groupIcon,
  groupLabel,
  liveCall,
  plainText,
  thoughtLabel,
  thoughtLine,
} from "./tool-summary";
import { shownRows } from "./transcript-model";

const t: Translate = interpolate;
const call = (kind: string, input: unknown, status = "completed"): Call => ({
  id: JSON.stringify(input),
  title: "the title",
  kind,
  status,
  input: input as Call["input"],
  content: [],
  output: null,
});

test.each([
  ["npm test", "npm"],
  ["cd ade/web && CI=1 /usr/bin/git status", "git"],
  ["sudo env A=1 node x.js", "node"],
  ["$(which bun) run", null],
  ["cd /tmp", null],
])("the program of %s is %s", (command, program) => {
  expect(commandProgram(command)).toBe(program);
});

test("a call reads in the tense of its status", () => {
  expect(callLabel(call("execute", { command: "npm test" }, "in_progress"), t)).toBe("Running npm");
  expect(callLabel(call("execute", { command: "npm test" }), t)).toBe("Ran npm");
  expect(callLabel(call("execute", { command: "npm test", description: "Run the tests" }), t)).toBe("Run the tests");
  expect(callLabel(call("read", { file_path: "/repo/src/a.ts" }), t, "/repo")).toBe("Read src/a.ts");
  expect(callLabel(call("edit", { path: "/other/a.ts" }, "failed"), t, "/repo")).toBe("Failed to edit /other/a.ts");
  expect(callLabel(call("other", {}), t)).toBe("the title");
  expect(entryLabel(call("execute", { command: "npm  test\n" }), t)).toBe("npm test");
  expect(entryLabel(call("read", { path: "a.ts" }), t)).toBe("Read a.ts");
});

test("a call the user refused, a new file and a search say so", () => {
  const diff = (oldText: string | null) => [{ type: "diff", path: "/repo/a.ts", oldText, newText: "x" }];
  expect(callLabel({ ...call("execute", { command: "npm test" }, "failed"), declined: true }, t)).toBe("Declined npm");
  expect(callLabel({ ...call("edit", { path: "a.ts" }, "failed"), declined: true }, t)).toBe("Declined · a.ts");
  expect(callLabel({ ...call("edit", {}), content: diff(null) }, t, "/repo")).toBe("Created a.ts");
  expect(callLabel({ ...call("edit", {}), content: diff("") }, t, "/repo")).toBe("Edited a.ts");
  expect(callLabel({ ...call("search", { pattern: "**/*.ts", path: "/repo/src" }), title: "Glob {}" }, t)).toBe(
    "Searched files **/*.ts in src",
  );
  expect(callLabel(call("search", { pattern: "TODO", glob: "*.rs" }), t)).toBe("Searched TODO in *.rs");
});

test("a thought shows as its latest heading or its first sentence", () => {
  expect(thoughtLine("**Reading the tests**\n\nThey pass.\n\n**Fixing `a.ts`**\n\nIt")).toBe("Fixing a.ts");
  expect(thoughtLine("The version is 1.2 now. So [the docs](http://x) lie.")).toBe("The version is 1.2 now.");
  expect(plainText("- one\n- **two**")).toBe("one two");
  expect([thoughtLabel(1, t), thoughtLabel(3, t)]).toEqual(["Thought", "Thought (×3)"]);
});

test("a running turn shows the command it runs before the file it reads, and no failed call", () => {
  const run = call("execute", {}, "in_progress");
  const read = call("read", {}, "in_progress");
  expect(liveCall([run, read])).toBe(run);
  expect(liveCall([call("execute", {}), read])).toBe(read);
  expect(liveCall([call("execute", {}, "failed")])).toBeUndefined();
});

test("a group says what it did", () => {
  const read = (path: string) => call("read", { path });
  expect(groupLabel([read("a"), read("b"), read("a"), call("execute", {})], t, "en")).toBe(
    "Read 2 files and ran 1 command",
  );
  expect(groupLabel([call("edit", { path: "a" }, "failed")], t, "en")).toBe("Tried to change 1 file");
  expect(groupLabel([read("a"), call("search", {}), call("execute", {}), call("edit", { path: "a" })], t, "en")).toBe(
    "Ran 1 command, changed 1 file, and performed 2 other actions",
  );
  expect(groupIcon([read("a"), read("b")])).toBe("eye");
  expect(groupIcon([read("a"), call("execute", {})])).toBe("hammer");
});

describe("the last row of a running turn", () => {
  const running = applyRecords(emptyThread, [
    { at: 0, event: { type: "user", text: "Go", attachments: [] } },
    { at: 0, event: { type: "turn_start" } },
  ]).rows;
  const footer = running.at(-1)!;
  const shown = (rows: Row[], asking = false) =>
    shownRows([running[0], ...rows, footer], { toolCalls: "all", streaming: "live", finding: false, asking });
  const tools = (status: string): Row => ({ kind: "tools", id: 50, calls: [call("execute", {}, status)] });

  test("says Thinking until something else shows the work", () => {
    expect(shown([]).rows.map((row) => row.kind)).toEqual(["user", "footer", "thinking"]);
    // These rows then say Thinking themselves: a click on them opens the thought, or the failed call.
    expect(shown([{ kind: "thought", id: 50, text: "Hm" }]).live?.kind).toBe("thought");
    expect(shown([tools("failed")]).live?.kind).toBe("tools");
  });

  test("is the call that runs or just ended well", () => {
    for (const status of ["in_progress", "completed"]) {
      const { rows, live } = shown([tools(status)]);
      expect(rows.map((row) => row.kind)).toEqual(["user", "footer", "tools"]);
      expect(live?.kind).toBe("tools");
    }
  });

  test("gives way to the reply, to a question and to the turn's end", () => {
    expect(shown([{ kind: "text", id: 50, text: "Done" }]).live).toBeNull();
    expect(shown([tools("in_progress")], true).live).toBeNull();
    expect(shown([], true).rows.map((row) => row.kind)).toEqual(["user", "footer"]);
  });
});
