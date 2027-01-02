import { expect, test } from "vitest";
import { draftFromSpec, emptyDraft, saveInput } from "./tool-settings-model";

test("a command server keeps its start with every session, a URL server sends none", () => {
  const added = { ...emptyDraft("global"), name: "watch", command: "npx", eager: true };
  expect(saveInput(added, undefined, null).eager).toBe(true);
  expect(saveInput({ ...added, transport: "http", url: "https://mcp.example" }, undefined, null).eager).toBe(false);

  const spec = {
    transport: "stdio" as const,
    command: "npx",
    args: [],
    cwd: "",
    env: [],
    url: "",
    url_hidden: false,
    headers: [],
    enabled: true,
    eager: true,
    extra_keys: [],
  };
  expect(draftFromSpec("watch", "global", spec).eager).toBe(true);
  expect(emptyDraft("global").eager).toBe(false);
});
