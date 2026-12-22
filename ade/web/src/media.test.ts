import { describe, expect, test } from "vitest";
import {
  ATTACHMENT_LIMITS,
  MIB,
  attachmentActions,
  attachmentProblem,
  largeAttachmentsAllowed,
  baseName,
  checkAttachments,
  dataUrlParts,
  decodable,
  extension,
  filesFromBase64,
  formatDuration,
  formatSize,
  mediaKind,
  mimeFor,
  nextZoom,
  relativeMediaPath,
  stem,
  uniqueName,
} from "./media";

const file = (name: string, size: number, type = "") => ({ name, size, type });

describe("the kind of an attachment (AT-01)", () => {
  test("comes from the MIME type first", () => {
    expect(mediaKind("clip", "video/mp4")).toBe("video");
    expect(mediaKind("voice.bin", "audio/wav")).toBe("audio");
    expect(mediaKind("x.dat", "image/png")).toBe("image");
    expect(mediaKind("notes", "text/markdown")).toBe("text");
  });

  test("falls back to the extension when the type is empty or generic", () => {
    expect(mediaKind("voice-1.WAV")).toBe("audio");
    expect(mediaKind("screen.MOV", "application/octet-stream")).toBe("video");
    expect(mediaKind("shot.jpeg", "")).toBe("image");
    expect(mediaKind("snapshot.md")).toBe("text");
    expect(mediaKind("archive.zip")).toBe("file");
    expect(mediaKind("Makefile")).toBe("file");
    expect(mediaKind(".gitignore")).toBe("file");
  });

  test("a HEIC photo is an image the webview cannot draw", () => {
    expect(mediaKind("IMG_0001.HEIC")).toBe("image");
    expect(decodable("IMG_0001.HEIC")).toBe(false);
    expect(decodable("a.png")).toBe(true);
    expect(decodable("a.bin", "image/webp")).toBe(true);
    expect(decodable("clip.mp4")).toBe(false);
  });

  test("names and types", () => {
    expect(extension("a/b/c.TaR.Gz")).toBe("gz");
    expect(extension("noext")).toBe("");
    expect(extension(".env")).toBe("");
    expect(baseName("/blobs/id/voice.wav")).toBe("voice.wav");
    expect(baseName("C:\\blobs\\id\\shot.png")).toBe("shot.png");
    expect(stem("photo.final.jpg")).toBe("photo.final");
    expect(stem(".env")).toBe(".env");
    expect(mimeFor("a.wav")).toBe("audio/wav");
    expect(mimeFor("a.mov")).toBe("video/quicktime");
    expect(mimeFor("a.unknown")).toBe("application/octet-stream");
    expect(mimeFor("a.unknown", "audio/ogg")).toBe("audio/ogg");
    expect(mimeFor("a.png", "application/octet-stream")).toBe("image/png");
  });
});

describe("the limits of one message (AT-02)", () => {
  test("a file exactly at its limit passes and one byte more does not", () => {
    const { accepted, rejected } = checkAttachments(
      [],
      [
        file("ok.png", ATTACHMENT_LIMITS.image),
        file("big.png", ATTACHMENT_LIMITS.image + 1),
        file("ok.zip", ATTACHMENT_LIMITS.other),
        file("big.mov", ATTACHMENT_LIMITS.other + 1),
      ],
    );
    expect(accepted.map((entry) => entry.name)).toEqual(["ok.png", "ok.zip"]);
    expect(rejected.map((entry) => [entry.file.name, entry.reason])).toEqual([
      ["big.png", "big.png is 10.0 MB. Images can be up to 10 MB."],
      ["big.mov", "big.mov is 50.0 MB. Files can be up to 50 MB."],
    ]);
  });

  test("images together stay within 80 MiB, counting the ones already attached", () => {
    const attached = Array.from({ length: 7 }, (_, ix) => file(`old-${ix}.png`, 10 * MIB));
    const { accepted, rejected } = checkAttachments(attached, [
      file("fits.png", 10 * MIB),
      file("over.png", 1),
      file("notes.txt", 20 * MIB),
    ]);
    expect(accepted.map((entry) => entry.name)).toEqual(["fits.png", "notes.txt"]);
    expect(rejected).toEqual([
      { file: file("over.png", 1), reason: "over.png would take the images in this message over 80 MB." },
    ]);
  });

  test("at most 100 files, the rest named with the reason", () => {
    const attached = Array.from({ length: 99 }, (_, ix) => file(`f-${ix}.txt`, 1));
    const { accepted, rejected } = checkAttachments(attached, [file("a.txt", 1), file("b.txt", 1)]);
    expect(accepted.map((entry) => entry.name)).toEqual(["a.txt"]);
    expect(rejected[0].reason).toBe("Only 100 files fit in one message. b.txt was left out.");
  });

  test("one file against the others, for an upload hook", () => {
    expect(attachmentProblem(file("a.png", 1), [])).toBeNull();
    expect(attachmentProblem(file("a.png", 11 * MIB), [])).toBe("a.png is 11.0 MB. Images can be up to 10 MB.");
  });

  test("a second file of the same name gets a number", () => {
    expect(uniqueName("shot.png", [])).toBe("shot.png");
    expect(uniqueName("shot.png", ["shot.png"])).toBe("shot-2.png");
    expect(uniqueName("shot.png", ["shot.png", "shot-2.png"])).toBe("shot-3.png");
    expect(uniqueName("README", ["README"])).toBe("README-2");
  });
});

test("durations and sizes read like a player's", () => {
  expect(formatDuration(0)).toBe("0:00");
  expect(formatDuration(5.4)).toBe("0:05");
  expect(formatDuration(754)).toBe("12:34");
  expect(formatDuration(3723)).toBe("1:02:03");
  expect(formatDuration(Number.NaN)).toBe("0:00");
  expect(formatDuration(-3)).toBe("0:00");
  expect(formatSize(0)).toBe("0 B");
  expect(formatSize(900)).toBe("900 B");
  expect(formatSize(1536)).toBe("1.5 KB");
  expect(formatSize(12.44 * MIB)).toBe("12.4 MB");
});

test("files from a command keep their name, type and bytes", async () => {
  const [png, note] = filesFromBase64([
    { name: "shot.png", mime: "image/png", data: btoa("\x89PNG") },
    { name: "shot.md", mime: "text/markdown", data: btoa("Snap shot") },
  ]);
  expect([png.name, png.type, png.size]).toEqual(["shot.png", "image/png", 4]);
  expect(await note.text()).toBe("Snap shot");
});

test("the context menu of an attachment (AT-06)", () => {
  expect(attachmentActions("shot.png").map((action) => action.label)).toEqual([
    "Copy image",
    "Copy full path",
    "Open",
    "Save to Downloads",
  ]);
  expect(attachmentActions("voice.wav").map((action) => action.id)).toEqual(["copy-full-path", "open-file", "save"]);
  expect(attachmentActions("IMG_1.HEIC").map((action) => action.id)).toEqual(["copy-full-path", "open-file", "save"]);
});

test("a data URL gives its type and bytes back, anything else does not (AT-06)", () => {
  expect(dataUrlParts(`data:image/png;base64,${btoa("\x89PNG")}`)).toEqual({
    mime: "image/png",
    bytes: new Uint8Array([0x89, 0x50, 0x4e, 0x47]),
  });
  expect(dataUrlParts("data:image/png;base64,***")).toBeNull();
  expect(dataUrlParts("blob:app/1")).toBeNull();
  expect(dataUrlParts("data:text/plain,hello")).toBeNull();
});

test("the viewer zooms from fit to eight times and stops at the ends (AT-03)", () => {
  expect(nextZoom(1, 1)).toBe(1.5);
  expect(nextZoom(1.5, 1)).toBe(2);
  expect(nextZoom(8, 1)).toBe(8);
  expect(nextZoom(8, -1)).toBe(6);
  expect(nextZoom(1, -1)).toBe(1);
  expect(nextZoom(2.5, -1)).toBe(2);
});

test("a relative media path stays under its own workspace", () => {
  expect(relativeMediaPath("/work/project/a.png", "/work/project/")).toBe("a.png");
  expect(relativeMediaPath("C:\\work\\project\\a.png", "c:\\WORK")).toBe("project/a.png");
  for (const path of ["/work-other/a.png", "/work/../x.png", "/work//x.png", "/work/", "x.png"])
    expect(relativeMediaPath(path, "/work")).toBeUndefined();
  expect(attachmentActions("a.png", undefined, "a.png").map((item) => item.id)).toEqual([
    "copy-image",
    "copy-full-path",
    "copy-relative-path",
    "open-file",
    "save",
  ]);
});

test("CHAT-30: only local and Tailscale routes offer large files, never larger images", () => {
  for (const origin of [
    "tauri://localhost",
    "http://127.0.0.1:8000",
    "https://tauri.localhost",
    "https://name.net.ts.net",
    "http://100.64.0.1",
    "https://100.127.255.255",
    "https://[fd7a:115c:a1e0::3]",
  ]) {
    expect(largeAttachmentsAllowed(new URL(origin)), origin).toBe(true);
  }
  for (const origin of [
    "https://100.63.255.255",
    "https://100.128.0.1",
    "https://host.ts.net.example.org",
    "https://my.domain",
  ]) {
    expect(largeAttachmentsAllowed(new URL(origin)), origin).toBe(false);
  }
  const file = { name: "archive.bin", size: 2048 * MIB };
  expect(attachmentProblem(file, [], true)).toBeNull();
  expect(attachmentProblem({ ...file, size: file.size + 1 }, [], true)).toContain("2 GB");
  expect(attachmentProblem({ ...file, name: "image.JPEG" }, [], true)).toContain("10 MB");
  expect(attachmentProblem({ ...file, size: 50 * MIB + 1 }, [], false)).toContain("50 MB");
});
