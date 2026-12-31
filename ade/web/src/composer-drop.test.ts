import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { onComposerAttach } from "./composer-attachments";
import { attachDropped, takesFiles } from "./composer-drop";

vi.mock("@tauri-apps/api/core", () => ({ isTauri: () => true, invoke: vi.fn() }));
vi.mock("./ipc", () => ({ droppedFiles: async () => ["/tmp/a.txt", "/tmp/src"] }));
vi.mock("./project-sources-ipc", () => ({
  browse: async (path: string) => {
    if (path.endsWith(".txt")) throw new Error("not a folder");
    return { missing: false };
  },
}));

class Fake {
  constructor(readonly inside: Record<string, unknown>) {}
  closest(selector: string) {
    return this.inside[selector] ?? null;
  }
}
beforeEach(() => vi.stubGlobal("Element", Fake));
afterEach(() => vi.unstubAllGlobals());

const front = new Fake({ '[data-tab-content^="chat"]': {} });
const away = new Fake({ '[data-tab-content^="chat"]': {}, "[hidden][inert]": {} });
const lane = new Fake({});
const takes = (chat: Fake, over: Fake | null, defaultPrevented = false) =>
  takesFiles(
    {
      dataTransfer: { types: ["Files"] },
      defaultPrevented,
      target: new Fake({ ".chat-body": over }),
    } as unknown as DragEvent,
    chat as unknown as Element,
  );

test("each conversation takes only what is dropped on it", () => {
  expect(takes(lane, lane)).toBe(true);
  expect(takes(front, lane)).toBe(false);
  expect(takes(lane, front)).toBe(false);
});

test("the thread in front takes what nothing else takes", () => {
  expect(takes(front, null)).toBe(true);
  expect(takes(lane, null)).toBe(false);
  expect(takes(away, null)).toBe(false);
  expect(takes(front, null, true)).toBe(false);
  expect(takes(front, front, true)).toBe(false);
});

test("a drop hands over its files, and the paths of its folders", async () => {
  const got: [string[], string[]][] = [];
  const stop = onComposerAttach("drop", (files, folders) => got.push([files.map((file) => file.name), folders]));
  const item = (name: string, isDirectory: boolean) => ({
    webkitGetAsEntry: () => ({ name, isDirectory }),
    getAsFile: () => new File([], name),
  });
  const items = [item("a.txt", false), item("src", true)];
  await attachDropped("drop", { dataTransfer: { items } } as unknown as DragEvent);
  expect(got).toEqual([
    [["a.txt"], []],
    [[], ["/tmp/src"]],
  ]);
  stop();
});
