import { describe, expect, it } from "vitest";
import { previewMemory, memoryText, openMemory, getMemoryEditor, closeMemory } from "./memory-document";

describe("private memory documents", () => {
  it("preserves byte order marks and the file's line endings across a textarea edit", () => {
    const source = "\uFEFF# Scope\r\nOne\r\n";
    expect(previewMemory(source)).toBe("# Scope\nOne\n");
    expect(memoryText(source, "# Scope\nOne\nTwo\n")).toBe(source + "Two\r\n");
    expect(memoryText("a\r\nb\nc", "a\nb\nc")).toBe("a\r\nb\nc");
    expect(memoryText("a\nb", "a\nb\n")).toBe("a\nb\n");
  });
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
