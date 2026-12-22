import { expect, test } from "vitest";
import { pushHooks } from "./push-hooks";

test("only a request of Agent's own names push hooks", () => {
  const asked = { branch: "topic", files: ["pre-push"], commands: [{ name: "audit", command: "check" }] };
  expect(pushHooks({ title: "Push", _meta: { ade: { pushHooks: asked } } })).toEqual(asked);
  expect(pushHooks({ _meta: { ade: { pushHooks: { branch: "topic" } } } })).toEqual({
    branch: "topic",
    files: [],
    commands: [],
  });
  for (const tool of [
    null,
    undefined,
    "x",
    {},
    { _meta: { ade: {} } },
    { _meta: { ade: { pushHooks: { files: [] } } } },
  ])
    expect(pushHooks(tool)).toBeNull();
});
