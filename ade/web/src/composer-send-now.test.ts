import { expect, test } from "vitest";
import { dispatchQueue, queueOf } from "./composer-queue-store";
import { sendAllWaiting } from "./composer-send-now";

const waits = (id: string, ...texts: string[]) => {
  for (const text of texts) dispatchQueue(id, { type: "enqueue", entry: { id: text, text, files: [] } });
};
const texts = (id: string) => queueOf(id).entries.map((entry) => entry.text);
const any = () => true;

test("KEY-43: everything waiting goes into the turn in order, then the draft", async () => {
  waits("order", "pears", "plums");
  const calls: string[] = [];
  await sendAllWaiting("order", "draft", async (action, text) => void calls.push(`${action} ${text}`), any);
  expect(calls).toEqual(["steer pears", "steer plums", "send_now draft"]);
  expect(texts("order")).toEqual([]);
});

test("KEY-43: a message removed, sent alone or opened while an earlier one is on its way does not go too", async () => {
  waits("race", "first", "removed", "alone", "open", "last");
  const alone = new Set<string>();
  const calls: string[] = [];
  await sendAllWaiting(
    "race",
    "",
    async (action, text) => {
      calls.push(`${action} ${text}`);
      // On its way it is in no queue, so nothing else can send it either.
      expect(texts("race")).not.toContain(text || "first");
      if (text !== "first") return;
      dispatchQueue("race", { type: "remove", id: "removed" });
      alone.add("alone");
      dispatchQueue("race", { type: "edit", id: "open", held: { text: "", files: [] } });
      waits("race", "written later");
    },
    (entry) => !alone.has(entry.id),
  );
  expect(calls).toEqual(["steer first", "steer last", "send_now "]);
  expect(texts("race")).toEqual(["alone", "open", "written later"]);
});

test("KEY-43: a refused message is back at the front, and nothing after it goes", async () => {
  waits("refused", "one", "two");
  const calls: string[] = [];
  const send = async (_: string, text: string) => {
    calls.push(text);
    throw "The connection closed.";
  };
  await expect(sendAllWaiting("refused", "draft", send, any)).rejects.toBe("The connection closed.");
  expect(calls).toEqual(["one"]);
  expect(texts("refused")).toEqual(["one", "two"]);
  expect(queueOf("refused")).toMatchObject({ paused: true, entries: [{ error: "The connection closed." }, {}] });
});

test("KEY-43: a message waiting at the server keeps the later ones behind it", async () => {
  waits("behind", "pears");
  const calls: string[] = [];
  const send = async (action: string, text: string) => {
    calls.push(`${action} ${text}`);
    if (action === "steer") throw "A message is already waiting. Queue this one to keep them in order.";
  };
  await sendAllWaiting("behind", "draft", send, any);
  expect(calls).toEqual(["steer pears", "queue pears", "send_now draft"]);
});

test("KEY-43: an older Agent CLI without send_now is steered instead", async () => {
  const older = (calls: string[]) => async (action: string, text: string) => {
    calls.push(`${action} ${text}`);
    if (action === "send_now") throw "Unknown session control. Reconnect with a compatible Agent version.";
  };
  waits("older", "pears");
  let calls: string[] = [];
  await sendAllWaiting("older", "draft", older(calls), any);
  expect(calls).toEqual(["steer pears", "send_now draft", "steer draft"]);
  waits("older", "plums");
  calls = [];
  await sendAllWaiting("older", "", older(calls), any);
  expect(calls).toEqual(["steer plums", "send_now "]);
  // With nothing to steer the user learns that this Agent cannot do it.
  await expect(sendAllWaiting("older", "", older([]), any)).rejects.toContain("Unknown session control");
});
