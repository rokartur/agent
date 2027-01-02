import { expect, test } from "vitest";
import { actionEntries, entryOfForm, formFromScript, scriptOfEntry } from "./project-settings-model";

test("a default action keeps every option through the form", () => {
  const entry = {
    id: "dev",
    name: "Dev",
    command: "bun dev",
    icon: "build",
    runOnWorktreeCreate: true,
    async: false,
    previewUrl: "http://localhost:5173",
    autoOpenPreview: true,
  };
  expect(entryOfForm(formFromScript(scriptOfEntry(entry, 0)), entry)).toEqual(entry);
});

test("switching an option off removes its key", () => {
  const entry = { name: "Dev", command: "bun dev", icon: "play", runOnWorktreeCreate: true, async: false };
  const form = { ...formFromScript(scriptOfEntry(entry, 0)), runOnWorktreeCreate: false };
  expect(entryOfForm(form, entry)).toEqual({ name: "Dev", command: "bun dev", icon: "play" });
});

test("text that is not a list of actions is not read as one", () => {
  expect(actionEntries("")).toEqual([]);
  expect(actionEntries("[]")).toEqual([]);
  expect(actionEntries('{"name":"Dev"}')).toBeNull();
  expect(actionEntries('[{"name":"Dev"}]')).toBeNull();
  expect(actionEntries("[")).toBeNull();
});
