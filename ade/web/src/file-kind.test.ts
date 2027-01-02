import { expect, it } from "vitest";
import { fileMark } from "./file-kind";

it("knows a file by its whole name before its extension", () => {
  expect(fileMark(".gitignore")).toMatchObject({ icon: "brand-git" });
  expect(fileMark("package.json")).toMatchObject({ icon: "brand-npm" });
  expect(fileMark("other.json")).toMatchObject({ label: "{}" });
  expect(fileMark("Dockerfile")).toMatchObject({ icon: "brand-docker" });
  expect(fileMark("docker-compose.yml")).toMatchObject({ icon: "brand-docker" });
  expect(fileMark("ci.yml")).toMatchObject({ icon: "workflow" });
});

it("takes the longest extension it knows", () => {
  const source = fileMark("app.ts");
  const test = fileMark("app.test.ts");
  expect(source).toMatchObject({ label: "TS" });
  expect(test).toMatchObject({ label: "TS" });
  expect(test!.color).not.toBe(source!.color);
  expect(fileMark("archive.tar.gz")).toMatchObject({ icon: "file-archive" });
  expect(fileMark("types.d.ts")).toEqual(source);
});

it("reads the extension in any case and knows no mark for the rest", () => {
  expect(fileMark("PHOTO.JPG")).toMatchObject({ icon: "image" });
  expect(fileMark("LICENSE")).toBeUndefined();
  expect(fileMark("notes.txt")).toBeUndefined();
});
