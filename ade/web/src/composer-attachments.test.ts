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

test("files sent before the composer mounts wait for it, once", () => {
  attachToComposer("bus-late", [file("early.txt")]);
  attachToComposer("bus-late", [file("second.txt")]);
  const got: string[][] = [];
  const stop = onComposerAttach("bus-late", (files) => got.push(names(files)));
  expect(got).toEqual([["early.txt", "second.txt"]]);
  stop();
  const again: string[][] = [];
  onComposerAttach("bus-late", (files) => again.push(names(files)))();
  expect(again).toEqual([]);
});

test("an unmounted composer stops listening and the newest mount gets the files", () => {
  const first: string[][] = [];
  const second: string[][] = [];
  const stopFirst = onComposerAttach("bus-c", (files) => first.push(names(files)));
  const stopSecond = onComposerAttach("bus-c", (files) => second.push(names(files)));
  attachToComposer("bus-c", [file("a.txt")]);
  expect(first).toEqual([]);
  expect(second).toEqual([["a.txt"]]);
  stopSecond();
  attachToComposer("bus-c", [file("b.txt")]);
  expect(first).toEqual([["b.txt"]]);
  stopFirst();
});

test("nothing to attach is not an event, and waiting files are capped", () => {
  const got: string[][] = [];
  const stop = onComposerAttach("bus-d", (files) => got.push(names(files)));
  attachToComposer("bus-d", []);
  expect(got).toEqual([]);
  stop();
  attachToComposer(
    "bus-e",
    Array.from({ length: 150 }, (_, ix) => file(`f-${ix}.txt`)),
  );
  const late: string[][] = [];
  onComposerAttach("bus-e", (files) => late.push(names(files)))();
  expect(late[0]).toHaveLength(100);
  expect(late[0][0]).toBe("f-50.txt");
});
