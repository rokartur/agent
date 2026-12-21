import { describe, expect, test } from "vitest";
import type { SessionRecord } from "./ipc";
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
  test("attachments follow only editable questions and a reconnect invalidates tickets without losing the file", () => {
    let update: (records: SessionRecord[]) => void = () => {};
    const saved = new QuestionDrafts(
      () => {},
      (_, listener) => {
        update = listener;
        return () => {};
      },
    );
    const editable = ask("Choose", {
      properties: {
        q0: { type: "string", enum: ["Apples", "Pears"] },
        q0_typed: { type: "string" },
        q1: { type: "string", writeOnly: true },
        q2: { type: "string", enum: ["Yes", "No"] },
      },
    }).questions;
    const file = new File(["pear"], "pear.txt");
    const attachments = [0, 1, 2, 3].map((question) => ({
      id: String(question),
      question,
      file,
      state: "done" as const,
      ticket: "local",
    }));
    saved.save(address, editable, { index: 0, drafts: {}, collapsed: false, attachments });
    expect(saved.read(address)?.attachments).toEqual([attachments[0]]);
    update([{ at: 0, seq: 0, event: { type: "link", up: false } }]);
    expect(saved.read(address)?.attachments).toEqual([
      { id: "0", file, question: 0, state: "error", error: expect.stringMatching(/upload again/i) },
    ]);
    update([{ at: 0, seq: 1, event: { type: "turn_start" } }]);
    expect(saved.read(address)).toBeUndefined();
  });

  test("a session owns its request id and a replacement schema invalidates earlier answers", () => {
    const saved = new QuestionDrafts();
    saved.save(address, questions, state);
    expect(saved.read({ ...address, owner: "another" })).toBeUndefined();
    expect(saved.read({ ...address, requestKey: '"1"' })).toBeUndefined();
    const newer = { ...address, signature: "something else" };
    expect(saved.read(newer)).toBeUndefined();
    const stop = saved.subscribe(newer, () => {});
    expect(saved.read(address)).toBeUndefined();
    saved.save(newer, questions, { ...state, index: 0 });
    saved.forget(address);
    expect(saved.read(newer)?.index).toBe(0);
    stop();
  });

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

  test("a second view of a request receives only safe answers and ignores a late copy of a replaced form", () => {
    const saved = new QuestionDrafts();
    const seen: unknown[] = [];
    const original = saved.subscribe(address, () => {
      throw new Error("the editor received its own answer");
    });
    const other = saved.subscribe({ ...address }, (progress) => seen.push(progress));
    saved.save(address, questions, state);
    expect(seen).toEqual([{ index: 1, collapsed: false, drafts: { choice } }]);
    original();
    other();

    const progress = saved.read(address)!;
    const current = { ...address, signature: "replacement" };
    const stop = saved.subscribe(current, () => {
      throw new Error("an old schema reached the new form");
    });
    saved.receive({ kind: "save", address, progress });
    expect(saved.read(address)).toBeUndefined();
    expect(saved.read(current)).toBeUndefined();
    stop();
  });

  test("a remote answer, turn reset or cancellation releases only the right request", () => {
    const saved = new QuestionDrafts();
    const peer = { ...address, owner: "peer" };
    const next = { ...address, requestKey: "2" };
    for (const id of [address, peer, next]) saved.save(id, questions, state);
    saved.reconcile(address.owner, [{ kind: "question", request: 2, answer: null }]);
    expect(saved.read(address)).toBeUndefined();
    expect(saved.read(next)).toBeDefined();
    saved.reconcile(address.owner, []);
    expect(saved.read(next)).toBeUndefined();
    expect(saved.read(peer)).toBeDefined();
    saved.reconcile(peer.owner, [{ kind: "question", request: 1, answer: "answered" }]);
    expect(saved.read(peer)).toBeUndefined();
  });
});
