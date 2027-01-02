import { expect, test } from "vitest";
import { groupAttachments } from "./attachment-groups";

test("pictures and videos make one block, other files are cards, and a picture keeps its number", () => {
  expect(groupAttachments(["/a/one.png", "/a/notes.pdf", "/a/clip.mp4", "/a/photo.heic", "/a/two.jpg"])).toEqual({
    media: [{ path: "/a/one.png", number: 1 }, { path: "/a/clip.mp4" }, { path: "/a/two.jpg", number: 3 }],
    files: [
      { path: "/a/notes.pdf", name: "notes.pdf" },
      { path: "/a/photo.heic", name: "photo.heic" },
    ],
  });
});

test("an image pasted in a terminal sets the count", () => {
  expect(groupAttachments(["Image 4", "C:\\a\\five.png"])).toEqual({
    media: [{ path: "C:\\a\\five.png", number: 5 }],
    files: [{ name: "Image 4" }],
  });
});
