import { expect, test } from "vitest";
import type { Row } from "./thread";
import { SessionPrompts } from "./session-prompts";

const prompt = (id: number, text: string): Row => ({ id, kind: "user", attachments: ["not part of recall"], text });

test("the composer reads another page of sent prompts across a verified clear boundary", async () => {
  const history = new SessionPrompts(2);
  const rows: Row[] = [
    prompt(-4, "Read @src/file.ts"),
    { kind: "text", text: "unrelated answer", id: -3 },
    prompt(-2, "Earlier user"),
    { kind: "divider", id: -1, text: "New session" },
    prompt(1, "  Earlier user  "),
    prompt(3, ""),
    prompt(5, "Newest"),
  ];
  const current = history.read("current", rows);
  expect(current.entries).toEqual([
    { id: "1", text: "Earlier user" },
    { id: "5", text: "Newest" },
  ]);
  expect(current.earlier).toBeTypeOf("function");
  await current.earlier!();
  const all = history.read("current", rows);
  expect(all.earlier).toBeNull();
  expect(all.entries).toEqual([{ id: "-4", text: "Read @src/file.ts" }, ...current.entries]);
  expect(history.read("current", [...rows, { kind: "text", id: 6, text: "agent output" }]).entries).toEqual(
    all.entries,
  );
});

test("a rewind or thread switch invalidates the previous cursor and a stale page cannot put messages back", async () => {
  const history = new SessionPrompts(1);
  const saved = history.read("source", [prompt(0, "older"), prompt(1, "first"), prompt(2, "retired")]);
  const stale = saved.earlier!;
  const rewound = [prompt(1, "first")];
  expect(history.read("source", rewound).entries).toEqual([{ id: "1", text: "first" }]);
  const other = [prompt(0, "other"), prompt(1, "private")];
  expect(history.read("other", other).entries).toEqual([{ id: "1", text: "private" }]);
  await stale();
  expect(history.read("other", other).entries).toEqual([{ id: "1", text: "private" }]);
});
