import { describe, expect, test } from "vitest";
import { SCOPES } from "./client-access-fixtures";
import { presetScopes } from "./client-access-model";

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
