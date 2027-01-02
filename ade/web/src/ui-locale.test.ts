import { en } from "@rokartur/ui/locale";
import { expect, test } from "vitest";
import { translateWith } from "./internationalization";
import { uiMessages } from "./ui-locale";

const arguments_: Record<string, unknown[]> = {
  "promptInput.notAdded": ["a.txt", "Upload failed"],
  "promptInput.overLimit": [12000],
  "promptInput.lines": [1200],
  "promptInput.uploading": [40],
};

function readEveryText(from: object, other: object, path: string, visit: (path: string, a: string, b: string) => void) {
  for (const [key, value] of Object.entries(from)) {
    const at = path ? `${path}.${key}` : key;
    const twin = (other as Record<string, unknown>)[key];
    if (typeof value === "string") visit(at, value, String(twin));
    else if (typeof value === "object") readEveryText(value, twin as object, at, visit);
    else if (value !== twin) {
      const given = arguments_[at] ?? [3, 4];
      visit(at, value(...given), (twin as (...given: unknown[]) => string)(...given));
    }
  }
}

test("the kit's text in English stays what the kit itself says", () => {
  const ours = uiMessages((source, values) => translateWith(null, source, values));
  readEveryText(en, ours, "", (path, kit, text) => expect(text, path).toBe(kit));
});

test("the kit's text follows the window's language", () => {
  const ours = uiMessages((source, values) =>
    translateWith({ "Close dialog": "Zamknij okno", "Remove {name}": "Usuń {name}" }, source, values),
  );
  expect(ours.dialog.close).toBe("Zamknij okno");
  expect(ours.promptInput.remove("a.txt")).toBe("Usuń a.txt");
});
