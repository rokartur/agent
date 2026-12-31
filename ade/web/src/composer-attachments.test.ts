import { expect, test } from "vitest";
import { attachToComposer, onComposerAttach } from "./composer-attachments";

const file = (name: string) => new File(["x"], name, { type: "text/plain" });
const names = (files: File[]) => files.map((entry) => entry.name);

test("files reach the composer of their session only (AT-07)", () => {
  const got: string[][] = [];
  const stop = onComposerAttach("bus-a", (files) => got.push(names(files)));
  const other: string[][] = [];
  const stopOther = onComposerAttach("bus-b", (files) => other.push(names(files)));
  attachToComposer("bus-a", [file("one.txt"), file("two.txt")]);
  expect(got).toEqual([["one.txt", "two.txt"]]);
  expect(other).toEqual([]);
  stop();
  stopOther();
});

test("files wait for a composer, folders need one that is mounted", () => {
  attachToComposer("bus-c", [file("one.txt")]);
  attachToComposer("bus-c", [], ["/tmp/early"]);
  const got: [string[], string[]][] = [];
  const stop = onComposerAttach("bus-c", (files, folders) => got.push([names(files), folders]));
  attachToComposer("bus-c", [], ["/tmp/late"]);
  expect(got).toEqual([
    [["one.txt"], []],
    [[], ["/tmp/late"]],
  ]);
  stop();
});
