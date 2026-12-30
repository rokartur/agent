import { describe, expect, test } from "vitest";
import { ask } from "./question";
import { QuestionDrafts, type Address, type DraftMessage } from "./question-drafts";

const address: Address = { owner: "q", requestKey: "1", signature: "choose" };
const questions = ask("Choose", {
  type: "object",
  properties: {
    choice: { type: "string", enum: ["A", "B"] },
    pin: { type: "string", writeOnly: true },
    token: { type: "string", format: "password" },
  },
}).questions;
const choice = { text: "", picked: ["B"], aside: "an earlier answer" };
const secret = { text: "private example", picked: ["private selection"], aside: "private history" };
const state = { index: 2, collapsed: true, drafts: { choice, pin: secret, token: secret } };

describe("a pending question's draft", () => {
  test("the previous step, selection and text stay, and no secret enters memory shared with another window", () => {
    const messages: DraftMessage[] = [];
    const saved = new QuestionDrafts((message) => messages.push(message));
    saved.save(address, questions, state);
    expect(saved.read(address)).toEqual({ index: 1, collapsed: false, drafts: { choice } });
    expect(JSON.stringify(messages)).not.toContain("private");
    const popup = new QuestionDrafts((message) => saved.receive(message));
    let restored = -1;
    const stop = popup.subscribe(address, ({ index }) => (restored = index));
    expect(messages.at(-1)?.kind).toBe("copy");
    popup.receive(messages.at(-1)!);
    expect(restored).toBe(1);
    expect(popup.read(address)?.drafts).toEqual({ choice });
    popup.save(address, questions, { index: 0, collapsed: false, drafts: {} });
    popup.receive(messages.at(-1)!);
    expect(popup.read(address)?.index).toBe(0);
    expect(saved.read(address)?.index).toBe(0);
    popup.forget(address);
    expect(saved.read(address)).toBeUndefined();
    stop();
  });
});
