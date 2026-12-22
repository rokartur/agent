import { expect, test } from "vitest";
import { goalAdapter, goalMenu, parseGoal } from "./provider-goals";
import { argumentMenu } from "./composer-menu-items";

test("provider goals require a native protocol or the current ACP command and compatible version", () => {
  const commands = [{ name: "goal" }];
  for (const name of ["antigravity", "agy", "claude-agent-acp", "C:\\Tools\\claude-code-acp.exe"]) {
    expect(goalAdapter([name], false, undefined, commands)).toBe("acp");
    expect(goalAdapter([name], false, undefined, [])).toBe("unsupported");
  }
  for (const version of ["2.2.4", "2.1.40", undefined, "2.2.5-preview"])
    expect(goalAdapter(["opencode", "acp"], false, version, commands)).toBe("unsupported");
  for (const version of ["2.2.5", "2.12.0", "3.0.0"])
    expect(goalAdapter(["opencode", "acp"], false, version, commands)).toBe("acp");
  expect(goalAdapter(["codex", "app-server"], false, undefined, [])).toBe("codex");
  expect(goalAdapter(["agent", "serve"], true, undefined, commands)).toBeUndefined();
  expect(goalAdapter(["terminal", "codex"], false, undefined, commands)).toBeUndefined();
});
test("provider goal commands keep multiline objectives and only named actions have control semantics", () => {
  expect(parseGoal("/goals")).toBeNull();
  expect(parseGoal("/goal ")).toEqual({ action: "status", objective: "" });
  expect(parseGoal("/goal pause ")).toEqual({ action: "pause", objective: "" });
  expect(parseGoal("/goal pause the queue\nthen check")).toEqual({
    action: "set",
    objective: "pause the queue\nthen check",
  });
  expect(argumentMenu("/goal ", goalMenu("codex", []), []).map((x) => x.value)).toEqual(["pause", "resume", "clear"]);
});
