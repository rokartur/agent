import { describe, expect, test, vi } from "vitest";
import { copiedFile, copiedFiles } from "./ipc";
import {
  answerFilePolicy,
  clipboardFiles,
  copiedForMessage,
  fileProblem,
  hidesFiles,
  uploadAnswerFile,
  type QuestionAttachment,
} from "./question-files";

vi.mock("./ipc", () => ({ copiedFile: vi.fn(), copiedFiles: vi.fn() }));

const MiB = 1024 ** 2;
const limit = { private: false, maxTotalBytes: 256 * MiB };
const item = (name: string, size: number, type = "text/plain") => ({ name, size, type }) as File;
const stored = (file: File, question = 0): QuestionAttachment => ({
  id: file.name,
  file,
  question,
  state: "done",
  ticket: "test",
});

describe("attachments shared by the questions in one CLI request", () => {
  test("only the negotiated schema is trusted and the desktop caps cannot be raised by the host", () => {
    expect(answerFilePolicy({})).toBeNull();
    expect(answerFilePolicy({ _meta: { agent: { questionAttachments: true } } })).toBeNull();
    expect(
      answerFilePolicy({ _meta: { agent: { questionAttachments: { private: true, maxTotalBytes: -1 } } } }),
    ).toBeNull();
    expect(answerFilePolicy({ _meta: { agent: { questionAttachments: limit } } })).toEqual(limit);
    expect(
      answerFilePolicy({ _meta: { agent: { questionAttachments: { private: true, maxTotalBytes: 1024 * MiB } } } }),
    ).toEqual({ private: true, maxTotalBytes: 64 * MiB });
  });
  test("limits count all questions and apply to name, type, one file, one image and the set", () => {
    const active = Array.from({ length: 99 }, (_, i) => stored(item(i + ".txt", 2), i % 2));
    const last = item("Żółta gruszka.txt", 50 * MiB);
    expect(fileProblem(last, active, limit)).toBeNull();
    expect(fileProblem(last, [...active, stored(last)], limit)).toMatch(/100/);
    expect(fileProblem(item("huge", 50 * MiB + 1), [], limit)).toMatch(/50 MiB/);
    expect(fileProblem(item("one.png", 10 * MiB, "image/png"), [], limit)).toBeNull();
    expect(fileProblem(item("one.PNG", 10 * MiB + 1), [], limit)).toMatch(/10 MiB/);
    expect(fileProblem(item("unnamed", 10 * MiB + 1, "image/png"), [], limit)).toMatch(/10 MiB/);
    expect(
      fileProblem(
        last,
        Array.from({ length: 5 }, () => stored(last)),
        limit,
      ),
    ).toMatch(/256 MiB/);
    for (const name of ["", ".", "..", "a/b", "a\\b", "a:b", "a\nb", "a\u202eb", "a\0b"]) {
      expect(fileProblem(item(name, 10), [], limit), name).toMatch(/name/);
    }
  });
  test("sends one chunk at a time and requires the host to confirm the same ticket and exact byte count", async () => {
    const size = 256 * 1024;
    const file = new File([new Uint8Array(size + 10)], "settings.txt", { type: "text/plain" });
    const send = vi
      .fn()
      .mockResolvedValueOnce({ ticket: "p2", offset: size })
      .mockResolvedValueOnce({ ticket: "p2", offset: size + 10 });
    const changed = vi.fn();
    const ok = await uploadAnswerFile(file, send, changed, () => true);
    expect(ok).toBe("p2");
    expect(send.mock.calls).toHaveLength(2);
    expect(send.mock.calls[0][0]).toMatchObject({
      name: "settings.txt",
      size: size + 10,
      offset: 0,
      kind: "file",
      mimeType: "text/plain",
    });
    expect(atob(send.mock.calls[0][0].data)).toHaveLength(size);
    expect(send.mock.calls[1][0]).toMatchObject({ ticket: "p2", offset: size });
    expect(atob(send.mock.calls[1][0].data)).toHaveLength(10);
    expect(changed).toHaveBeenLastCalledWith("p2", 100);
    for (const invalid of [
      { ticket: "p3", offset: size + 10 },
      { ticket: "p2", offset: 1 },
      { ticket: "", offset: size + 10 },
    ]) {
      const bad = vi.fn().mockResolvedValueOnce({ ticket: "p2", offset: size }).mockResolvedValueOnce(invalid);
      await expect(uploadAnswerFile(file, bad, changed, () => true)).rejects.toThrow("confirm");
    }
  });
});

describe("files on the clipboard", () => {
  const picture = { types: ["text/html", "image/png"], getType: async () => new Blob(["png"], { type: "image/png" }) };
  const text = { types: ["text/plain"], getType: async () => new Blob(["text"]) };
  const clipboard = (...items: object[]) => vi.stubGlobal("navigator", { clipboard: { read: async () => items } });

  test("copied files come without their icon, and without what cannot be read", async () => {
    clipboard(picture);
    vi.mocked(copiedFiles).mockResolvedValue(["/tmp/folder", "/tmp/notes.txt"]);
    vi.mocked(copiedFile)
      .mockRejectedValueOnce("folder")
      .mockResolvedValueOnce(new Uint8Array([97, 98]).buffer);
    const files = await clipboardFiles();
    expect(files.map((file) => [file.name, file.size])).toEqual([["notes.txt", 2]]);
    expect(await files[0].text()).toBe("ab");
  });

  test("without copied files its pictures are taken, and text is none", async () => {
    vi.mocked(copiedFiles).mockResolvedValue([]);
    clipboard(text, picture);
    expect((await clipboardFiles()).map((file) => [file.name, file.type])).toEqual([["clipboard.png", "image/png"]]);
    clipboard(text);
    expect(await clipboardFiles()).toEqual([]);
    vi.mocked(copiedFiles).mockRejectedValue("refused");
    clipboard(picture);
    expect(await clipboardFiles()).toHaveLength(1);
  });
});

describe("files copied in a file manager on Linux", () => {
  const data = (types: string[], texts: Record<string, string>) =>
    ({ files: [], types, getData: (type: string) => texts[type] ?? "" }) as unknown as DataTransfer;
  test("a list without an address is asked of the host, a copied link or text is not", () => {
    expect(hidesFiles(data(["text/uri-list"], {}))).toBe(true);
    expect(hidesFiles(data(["text/uri-list"], { "text/uri-list": "https://example.com" }))).toBe(false);
    expect(hidesFiles(data(["text/plain"], { "text/plain": "words" }))).toBe(false);
  });
  test("a folder and a file over the limit come as their paths, never cut short", async () => {
    vi.mocked(copiedFiles).mockResolvedValue(["/a/note.txt", "/a/folder", "/a/film.mov"]);
    vi.mocked(copiedFile).mockImplementation(async (path) => {
      if (path === "/a/folder") throw new Error("a folder");
      return new ArrayBuffer(path === "/a/film.mov" ? 50 * MiB + 1 : 3);
    });
    const { files, paths } = await copiedForMessage();
    expect(files.map((file) => file.name)).toEqual(["note.txt"]);
    expect(paths).toEqual(["/a/folder", "/a/film.mov"]);
  });
});
