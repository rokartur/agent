import { expect, test } from "vitest";
import { REJECT_WITH_NOTE } from "./approval-options";
import { ownApproval, refusal } from "./permission-feedback";

const allow = { id: "once", kind: "allow_once", name: "Allow once" };
const reject = { id: "no", kind: "reject_once", name: "Reject" };
const noted = { id: REJECT_WITH_NOTE, kind: "reject_once", name: "Reject and say why" };

test("words go with the refusal only where an option takes them", () => {
  expect(refusal([allow, reject, noted], "use pnpm")).toEqual({
    told: true,
    value: { outcome: { outcome: "selected", optionId: REJECT_WITH_NOTE }, _meta: { agent: { note: "use pnpm" } } },
  });
  expect(refusal([allow, reject], "use pnpm")).toEqual({
    told: false,
    value: { outcome: { outcome: "selected", optionId: "no" } },
  });
});

test("a refusal without words is the plain one, and no refusal is never an approval", () => {
  expect(refusal([allow, noted, reject], "")?.value.outcome.optionId).toBe("no");
  expect(refusal([allow], "stop")).toBeNull();
});

test("only the session's own request of the same title takes its words", () => {
  const item = { child: "s", feedback: true, title: "Run tests", token: "t", name: "", command: null, options: [] };
  const open = { title: "Run tests" } as Parameters<typeof ownApproval>[1];
  expect(ownApproval("s", open, [item])).toBe(item);
  expect(ownApproval("s", { ...open, title: "Other" }, [item])).toBeUndefined();
  expect(ownApproval("s", { ...open, subagent: "Scout" }, [item])).toBeUndefined();
  expect(ownApproval("s", open, [{ ...item, feedback: false }])).toBeUndefined();
  expect(ownApproval("s", open, [{ ...item, child: "other" }])).toBeUndefined();
});
