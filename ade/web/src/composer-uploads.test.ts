import { describe, expect, test } from "vitest";
import { createAdmissions } from "./composer-uploads";

const MIB = 1024 * 1024;
type Entry = { file: object; name: string; size: number; type: string; state: "uploading" | "done" | "error" };
const image = (name: string, mib: number): Entry => ({
  file: { name },
  name,
  size: mib * MIB,
  type: "image/png",
  state: "uploading",
});
const note = (name: string, mib = 0.001): Entry => ({
  file: { name },
  name,
  size: Math.round(mib * MIB),
  type: "text/markdown",
  state: "uploading",
});
/** The uploads of one batch, in order, as the form starts them before it draws the batch. */
const upload = (admissions: ReturnType<typeof createAdmissions<object>>, entries: Entry[]) =>
  entries.map((entry) => admissions.admit(entry.file, entry));

describe("the limits of one message at upload (CHAT-30 in the composer)", () => {
  test("files within the limits are let in", () => {
    const admissions = createAdmissions<object>();
    expect(upload(admissions, [image("a.png", 9), note("a.md"), image("b.png", 10)])).toEqual([null, null, null]);
  });

  test("an image over 10 MB and a file over 50 MB are refused, with the reason the add menu gives", () => {
    const admissions = createAdmissions<object>();
    expect(upload(admissions, [image("big.png", 11), note("big.zip", 51), note("fits.zip", 50)])).toEqual([
      "big.png is 11.0 MB. Images can be up to 10 MB.",
      "big.zip is 51.0 MB. Files can be up to 50 MB.",
      null,
    ]);
  });

  test("the images of one batch are weighed together, first come first: 80 MB in all", () => {
    const admissions = createAdmissions<object>();
    const batch = [...Array.from({ length: 9 }, (_, n) => image(`${n}.png`, 9)), image("small.png", 5)];
    // Eight of nine megabytes fit; the ninth does not; a smaller one after it still does.
    expect(upload(admissions, batch)).toEqual([
      ...Array.from({ length: 8 }, () => null),
      "8.png would take the images in this message over 80 MB.",
      null,
    ]);
    // Other files do not count towards the images.
    expect(admissions.admit({}, note("b.zip", 40))).toBeNull();
  });

  test("a later batch is weighed against the files the message holds", () => {
    const admissions = createAdmissions<object>();
    const first = Array.from({ length: 8 }, (_, n) => image(`${n}.png`, 9));
    upload(admissions, first);
    admissions.sync(first.map((entry) => ({ ...entry, state: "done" as const })));
    expect(admissions.admit({}, image("late.png", 9))).toBe(
      "late.png would take the images in this message over 80 MB.",
    );
  });

  test("a refused file is weighed again when its upload is retried, once there is room", () => {
    const admissions = createAdmissions<object>();
    const first = Array.from({ length: 8 }, (_, n) => image(`${n}.png`, 9));
    const ninth = image("ninth.png", 9);
    upload(admissions, [...first, ninth]);
    // Drawn: the refused one stays in the message as a failed upload.
    admissions.sync([...first, { ...ninth, state: "error" }]);
    expect(admissions.admit(ninth.file, ninth)).toBe("ninth.png would take the images in this message over 80 MB.");
    // One image leaves the message.
    admissions.sync([...first.slice(1), { ...ninth, state: "error" }]);
    expect(admissions.admit(ninth.file, ninth)).toBeNull();
    // And it counts from then on.
    admissions.sync([...first.slice(1), ninth]);
    expect(admissions.admit({}, image("tenth.png", 9))).toBe(
      "tenth.png would take the images in this message over 80 MB.",
    );
  });

  test("a refused file does not count while it waits in the message, whatever state it is drawn in", () => {
    const admissions = createAdmissions<object>();
    const first = Array.from({ length: 8 }, (_, n) => image(`${n}.png`, 9));
    const ninth = image("ninth.png", 9);
    upload(admissions, [...first, ninth]);
    // The form may draw the batch before it marks the refused upload as failed.
    admissions.sync([...first, ninth]);
    expect(admissions.admit({}, image("small.png", 8))).toBeNull();
  });

  test("an upload that failed for another reason does not count either", () => {
    const admissions = createAdmissions<object>();
    const first = Array.from({ length: 8 }, (_, n) => image(`${n}.png`, 9));
    upload(admissions, first);
    admissions.sync([{ ...first[0]!, state: "error" }, ...first.slice(1)]);
    expect(admissions.admit({}, image("other.png", 9))).toBeNull();
  });

  test("the files of a message that was sent no longer count", () => {
    const admissions = createAdmissions<object>();
    upload(
      admissions,
      Array.from({ length: 8 }, (_, n) => image(`${n}.png`, 9)),
    );
    admissions.sync([]);
    expect(admissions.admit({}, image("next.png", 9))).toBeNull();
  });

  test("files that come back, after a send that was refused or with a restored draft, count as they are drawn", () => {
    const admissions = createAdmissions<object>();
    const back = Array.from({ length: 8 }, (_, n) => ({ ...image(`${n}.png`, 9), state: "done" as const }));
    admissions.sync(back);
    expect(admissions.admit({}, image("more.png", 9))).toBe(
      "more.png would take the images in this message over 80 MB.",
    );
  });

  test("the hundred and first file is refused", () => {
    const admissions = createAdmissions<object>();
    const hundred = Array.from({ length: 100 }, (_, n) => note(`${n}.md`));
    expect(upload(admissions, hundred).every((reason) => reason === null)).toBe(true);
    expect(admissions.admit({}, note("one-more.md"))).toBe(
      "Only 100 files fit in one message. one-more.md was left out.",
    );
  });
});
