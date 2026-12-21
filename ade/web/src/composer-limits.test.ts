import { describe, expect, test } from "vitest";
import { ATTACHMENT_LIMITS } from "./media";
import {
  MAX_ATTACHMENTS,
  MAX_PROMPT_CHARS,
  PASTE_ATTACHMENT_BYTES,
  lengthProblem,
  pasteDisposition,
  pastedFileName,
} from "./composer-limits";

describe("lengthProblem", () => {
  test("a prompt within the limit has no problem", () => {
    expect(MAX_PROMPT_CHARS).toBe(120_000);
    expect(lengthProblem("")).toBeNull();
    expect(lengthProblem("a".repeat(120_000))).toBeNull();
  });

  test("says by how much a prompt is over, in T3 Code's words", () => {
    expect(lengthProblem("a".repeat(120_001))).toBe(
      "Prompt is 1 character over the 120,000-character limit. Shorten or split it before sending.",
    );
    expect(lengthProblem("a".repeat(121_500))).toBe(
      "Prompt is 1,500 characters over the 120,000-character limit. Shorten or split it before sending.",
    );
  });

  test("counts the prompt as it is sent, without the space around it", () => {
    expect(lengthProblem(` ${"a".repeat(120_000)}\n\n`)).toBeNull();
  });
});

describe("pasteDisposition", () => {
  const paste = (text: string, more: Partial<Parameters<typeof pasteDisposition>[0]> = {}) =>
    pasteDisposition({ text, valueLength: 0, selection: { start: 0, end: 0 }, attachments: 0, ...more });

  test("a small paste goes into the field", () => {
    expect(PASTE_ATTACHMENT_BYTES).toBe(32 * 1024);
    expect(paste("hello")).toBe("inline");
    expect(paste("a".repeat(32 * 1024 - 1))).toBe("inline");
    expect(paste("")).toBe("inline");
  });

  test("32 KiB of text becomes an attachment, counted in bytes too", () => {
    expect(paste("a".repeat(32 * 1024))).toBe("attachment");
    // 11 000 three-byte characters are 33 000 bytes in 11 000 characters.
    expect(paste("語".repeat(11_000))).toBe("attachment");
  });

  test("a paste that would push the prompt over its limit becomes an attachment", () => {
    expect(paste("a".repeat(100), { valueLength: 119_950 })).toBe("attachment");
    // The selection it replaces makes room.
    expect(paste("a".repeat(100), { valueLength: 119_950, selection: { start: 0, end: 60 } })).toBe("inline");
  });

  test("paste as text always goes into the field", () => {
    expect(paste("a".repeat(64 * 1024), { inline: true })).toBe("inline");
    expect(paste("a".repeat(100), { valueLength: 119_950, inline: true })).toBe("inline");
  });

  test("with no room for another attachment a big paste stays text and one over the limit is refused", () => {
    expect(MAX_ATTACHMENTS).toBe(100);
    expect(paste("a".repeat(40 * 1024), { attachments: 100 })).toBe("inline");
    expect(paste("a".repeat(100), { valueLength: 119_950, attachments: 100 })).toBe("reject");
  });

  test("the composer and the attachment rules count files by one limit", () => {
    expect(MAX_ATTACHMENTS).toBe(ATTACHMENT_LIMITS.files);
  });

  test("a paste larger than a file of a message may be is refused, not attached", () => {
    expect(paste("a".repeat(ATTACHMENT_LIMITS.other))).toBe("attachment");
    expect(paste("a".repeat(ATTACHMENT_LIMITS.other + 1))).toBe("reject");
    // Counted in bytes: a third as many three-byte characters are as large.
    expect(paste("語".repeat(Math.floor(ATTACHMENT_LIMITS.other / 3) + 1))).toBe("reject");
  });
});

describe("pastedFileName", () => {
  test("numbers the files of one message", () => {
    expect(pastedFileName([])).toBe("pasted-text.txt");
    expect(pastedFileName(["Pasted-Text.txt"])).toBe("pasted-text-2.txt");
    expect(pastedFileName(["pasted-text.txt", "pasted-text-2.txt", "a.png"])).toBe("pasted-text-3.txt");
  });
});
