import { expect, test } from "vitest";
import {
  EDITORS,
  editorError,
  fileMenuItems,
  openInOptions,
  preferredEditor,
  revealLabel,
  remoteEditors,
  setPreferredEditor,
} from "./external-editor";

function memory() {
  const data = new Map<string, string>();
  return {
    getItem: (key: string) => data.get(key) ?? null,
    setItem: (key: string, value: string) => void data.set(key, value),
  };
}

test("the same twenty-two editors as T3, with T3's labels", () => {
  expect(EDITORS.map((editor) => editor.id)).toHaveLength(22);
  expect(EDITORS.find((editor) => editor.id === "vscode")?.label).toBe("VS Code");
  expect(EDITORS.find((editor) => editor.id === "file-manager")?.label).toBe("File Manager");
});

test("the remote picker offers only the 17 SSH link handlers and never the local file manager", () => {
  const all = EDITORS.map(({ id }) => id);
  const remote = remoteEditors({ editors: all, platform: "macos", reveal: "finder" });
  expect(remote.reveal).toBeNull();
  expect(remote.editors).toHaveLength(17);
  expect(all.filter((id) => !remote.editors.includes(id))).toEqual([
    "trae",
    "kiro",
    "antigravity",
    "file-manager",
    "devin",
  ]);
  expect(fileMenuItems(remote).every((item) => item.id.startsWith("editor:"))).toBe(true);
});

test("the picker lists only installed editors, the file manager named for the system", () => {
  const options = openInOptions({ editors: ["zed", "vscode", "file-manager"], reveal: "finder", platform: "macos" });
  expect(options.map((option) => [option.id, option.label])).toEqual([
    ["vscode", "VS Code"],
    ["zed", "Zed"],
    ["file-manager", "Finder"],
  ]);
  expect(revealLabel("file-explorer")).toBe("Reveal in File Explorer");
  expect(revealLabel("finder")).toBe("Reveal in Finder");
  expect(revealLabel("files")).toBe("Reveal in Files");
});

test("the favorite editor is remembered and falls back to the first installed one", () => {
  const storage = memory();
  expect(preferredEditor(["zed", "vscode"], storage)).toBe("vscode");
  setPreferredEditor("zed", storage);
  expect(preferredEditor(["zed", "vscode"], storage)).toBe("zed");
  expect(preferredEditor(["vscode"], storage)).toBe("vscode");
  expect(preferredEditor([], storage)).toBeNull();
});

test("a file's menu offers Open, Reveal and Open with like T3's fileContextMenu", () => {
  const items = fileMenuItems({ editors: ["vscode", "file-manager", "zed"], reveal: "finder", platform: "macos" });
  expect(items.map((item) => item.id)).toEqual(["open", "reveal-in-folder", "editor:vscode", "editor:zed"]);
  expect(items.map((item) => item.label)).toEqual(["Open", "Reveal in Finder", "VS Code", "Zed"]);
  expect(fileMenuItems({ editors: [], reveal: null, platform: "linux" })).toEqual([]);
});

test("launcher errors read as T3's messages", () => {
  expect(editorError("command-not-found: code")).toEqual({ code: "command-not-found", message: "code" });
  expect(editorError("plain failure")).toEqual({ code: "spawn-failed", message: "plain failure" });
});
