import { expect, test } from "vitest";
import type { Row } from "./thread";
import { SessionPrompts } from "./session-prompts";

const prompt = (id: number, text: string): Row => ({ id, kind: "user", attachments: ["not part of recall"], text });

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
