import { describe, expect, test } from "vitest";
import { SCOPES } from "./client-access-fixtures";
import { clientIcon, presetScopes } from "./client-access-model";

describe("the scopes of a pairing", () => {
  test("Standard is what Agent suggests and Read only is everything that changes nothing", () => {
    expect(presetScopes(SCOPES, "standard")).toEqual([
      "orchestration:read",
      "orchestration:operate",
      "source-control:write",
      "diagnostics:read",
    ]);
    expect(presetScopes(SCOPES, "read")).toEqual(["orchestration:read", "diagnostics:read", "filesystem:read"]);
  });
});

test("a client's icon is the kind of device it says it is", () => {
  const icons = (...devices: string[]) => devices.map((device) => clientIcon({ kind: "", device }));
  expect(icons("iPhone · Safari", "Android phone · Chrome", "Android")).toEqual(Array(3).fill("smartphone"));
  expect(icons("iPad · Safari", "Android tablet · Chrome")).toEqual(Array(2).fill("tablet"));
  expect(icons("Mac · Safari", "Windows PC", "Linux · Firefox", "Chromebook · Chrome")).toEqual(
    Array(4).fill("monitor"),
  );
  expect(icons("Living room", "")).toEqual(["globe", "globe"]);
  expect([clientIcon({ kind: "agent", device: "Mac" }), clientIcon({ kind: "link", device: "" })]).toEqual([
    "bot",
    "monitor",
  ]);
});
