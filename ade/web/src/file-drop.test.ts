import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { droppedPaths, sortDropped, watchFileDrops } from "./file-drop";

beforeEach(() => vi.stubGlobal("Element", class {}));
afterEach(() => vi.unstubAllGlobals());

const drag = (name: string, types: string[]) =>
  Object.assign(new Event(name, { cancelable: true }), { dataTransfer: { types, dropEffect: "copy" } });

test("each drop asks the app for its paths once", async () => {
  const ask = vi.fn(async () => ["/tmp/a"]);
  const drop = drag("drop", ["Files"]);
  expect(await droppedPaths(drop, ask)).toEqual(["/tmp/a"]);
  expect(await droppedPaths(drop, ask)).toEqual(["/tmp/a"]);
  expect(ask).toHaveBeenCalledTimes(1);
  await droppedPaths(drag("drop", ["Files"]), ask);
  expect(ask).toHaveBeenCalledTimes(2);
});

test("files and links are refused where nothing takes them, and other drags are left alone", () => {
  const target = new EventTarget();
  watchFileDrops(target);
  const files = drag("dragover", ["Files"]);
  target.dispatchEvent(files);
  expect(files.defaultPrevented).toBe(true);
  expect(files.dataTransfer.dropEffect).toBe("none");
  const link = drag("drop", ["text/uri-list", "text/plain"]);
  target.dispatchEvent(link);
  expect(link.defaultPrevented).toBe(true);
  const text = drag("dragover", ["text/plain"]);
  target.dispatchEvent(text);
  expect(text.defaultPrevented).toBe(false);
});

test("a dropped folder is told from the files beside it", () => {
  const item = (name: string, isDirectory: boolean) => ({
    webkitGetAsEntry: () => ({ name, isDirectory }),
    getAsFile: () => new File([], name),
  });
  const items = [item("a.txt", false), item("src", true)] as unknown as DataTransferItemList;
  const { files, folders } = sortDropped({ items });
  expect(files.map((file) => file.name)).toEqual(["a.txt"]);
  expect(folders).toEqual(["src"]);
});
