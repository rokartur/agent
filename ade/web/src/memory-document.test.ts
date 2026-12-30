import { describe, expect, it } from "vitest";
import { openMemory, getMemoryEditor, closeMemory } from "./memory-document";

describe("private memory documents", () => {
  it("does not replace the first editor with a late reply from another session", () => {
    const doc = { ticket: 1, path: "/first", content: "notes", title: null };
    openMemory("one", doc);
    const first = getMemoryEditor()!;
    expect(() => openMemory("two", { ...doc, ticket: 2, path: "/second" })).toThrow(/already open/);
    expect(getMemoryEditor()?.id).toBe("one");
    closeMemory(first);
    openMemory("two", { ...doc, ticket: 2 });
    const second = getMemoryEditor()!;
    closeMemory(first);
    expect(getMemoryEditor()).toBe(second);
    closeMemory(second);
    expect(getMemoryEditor()).toBeNull();
  });
});
