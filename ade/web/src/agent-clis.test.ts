import { expect, test } from "vitest";
import { isOffered, manualText, skipWith, sourceText, type AgentCli } from "./agent-clis";

const t = (source: string, values: Record<string, string | number> = {}) =>
  source.replace(/\{(\w+)\}/g, (_, name: string) => String(values[name]));
const cli = (fields: Partial<AgentCli>): AgentCli => ({
  id: "gemini",
  name: "Gemini CLI",
  package: "@google/gemini-cli",
  current: "1.0.0",
  source: "npm",
  installs: true,
  checked: 1,
  command: "",
  ...fields,
});

test("only an update the app can install is offered", () => {
  expect(isOffered(cli({ latest: "1.1.0" }))).toBe(true);
  expect(isOffered(cli({}))).toBe(false);
  expect(isOffered(cli({ latest: "1.1.0", error: "npm failed." }))).toBe(false);
  expect(isOffered(cli({ newer: "1.1.0", installs: false }))).toBe(false);
});

test("a CLI the app does not update says how the user does", () => {
  expect(manualText(cli({ latest: "1.1.0" }), t)).toBe("");
  const scoop = { source: "Scoop", installs: false, command: "scoop update gemini" };
  expect(manualText(cli({ ...scoop, newer: "1.1.0" }), t)).toBe("1.1.0 is out. Update it with: scoop update gemini");
  expect(manualText(cli(scoop), t)).toBe("Agent does not update it. Use: scoop update gemini");
  expect(manualText(cli({ source: "unknown", installs: false }), t)).toContain("where you installed it");
  expect(sourceText("unknown", t)).toBe("Unknown source");
  expect(sourceText("Homebrew", t)).toBe("Homebrew");
});

test("each agent's automatic updates turn on and off by themselves", () => {
  expect(skipWith(["pi"], "gemini", false)).toEqual(["pi", "gemini"]);
  expect(skipWith(["pi", "gemini"], "pi", true)).toEqual(["gemini"]);
  expect(skipWith(["pi"], "pi", false)).toEqual(["pi"]);
});
