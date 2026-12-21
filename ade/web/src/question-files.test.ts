import { describe, expect, test, vi } from "vitest";
import { answerFilePolicy, fileProblem, uploadAnswerFile, type QuestionAttachment } from "./question-files";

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
  test("the set of images has its own cap and private answers have tighter limits", () => {
    const picture = item("fruit.jpg", 10 * MiB, "image/jpeg");
    const seven = Array.from({ length: 7 }, (_, i) => stored(picture, i % 2));
    expect(fileProblem(picture, seven, limit)).toBeNull();
    expect(fileProblem(item("tiny.png", 1), [...seven, stored(picture)], limit)).toMatch(/80 MiB/);
    expect(fileProblem(item("tiny.txt", 1), [...seven, stored(picture)], limit)).toBeNull();
    const hidden = { private: true, maxTotalBytes: 64 * MiB };
    expect(fileProblem(picture, seven.slice(0, 6), hidden)).toMatch(/64 MiB/);
    expect(fileProblem(item("tiny.txt", 1), [stored(item("first.txt", MiB), 1)], hidden)).toMatch(/1 MiB/);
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
  test("empty files receive an explicit acknowledgement and removing a file stops the next chunk", async () => {
    const send = vi.fn().mockResolvedValueOnce({ ticket: "empty", offset: 0 });
    expect(
      await uploadAnswerFile(
        new File([], "empty.txt"),
        send,
        () => {},
        () => true,
      ),
    ).toBe("empty");
    expect(send).toHaveBeenCalledExactlyOnceWith(expect.objectContaining({ offset: 0, size: 0, data: "" }));
    const chunk = vi.fn().mockResolvedValueOnce({ ticket: "one", offset: 256 * 1024 });
    const file = new File([new Uint8Array(512 * 1024)], "two.bin");
    let active = true;
    await expect(
      uploadAnswerFile(
        file,
        chunk,
        () => {
          active = false;
        },
        () => active,
      ),
    ).rejects.toThrow("removed");
    expect(chunk).toHaveBeenCalledTimes(1);
  });
});
