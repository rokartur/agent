import { describe, expect, it } from "vitest";
import { runnableCommand } from "./run-command";

describe("runnableCommand", () => {
  it("takes one line of a shell fence", () => {
    expect(runnableCommand("bash", " cargo test ")).toBe("cargo test");
    expect(runnableCommand("PowerShell", "Get-ChildItem")).toBe("Get-ChildItem");
  });
  it.each([
    ["ts", "cargo test"],
    ["", "cargo test"],
    ["sh", "  "],
    ["sh", "cargo test \\"],
    ["sh", "cd a\nrm -rf b"],
    ["sh", "echo \u202Ehidden"],
    ["sh", "echo a\u200Bb"],
    ["sh", "echo \u001B[2J"],
  ])("refuses %s: %j", (language, code) => {
    expect(runnableCommand(language, code)).toBeNull();
  });
});
