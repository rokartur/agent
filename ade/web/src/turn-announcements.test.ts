import { expect, test } from "vitest";
import type { SessionRecord } from "./ipc";
import { detailSpeech } from "./turn-announcements";

const records = (...events: SessionRecord["event"][]): SessionRecord[] =>
  events.map((event, seq) => ({ seq, at: 1, event }));
test("reading never includes hidden reasoning, tool input or replay and waits for chunks", () => {
  const pending = { text: "" };
  const chunks = records(
    { type: "agent_text", text: "Public " },
    { type: "thought", text: "Private" },
    { type: "agent_text", text: "answer" },
  );
  const tool = records({
    type: "tool_call",
    title: "Read",
    kind: "read",
    id: "a",
    input: "secret",
    content: [],
    locations: [],
    status: "pending",
  });
  for (const level of ["status", "messages", "everything"] as const) {
    expect(detailSpeech(chunks, level, pending)).toBe("");
    expect(detailSpeech(tool, level, pending)).toBe(
      level === "everything" ? "Public answer. Read" : level === "messages" ? "Public answer" : "",
    );
  }
  detailSpeech(chunks, "messages", pending);
  expect(detailSpeech(records({ type: "replay" }, ...tool.map((row) => row.event)), "messages", pending)).toBe("");
});
