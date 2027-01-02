import { expect, test } from "vitest";
import { resolve } from "./keys";
import { accelerator, menuKeyTable } from "./menu-keys";

test("a stroke is spelled as the menu reads it", () => {
  expect(accelerator({ key: "r", ctrl: false, alt: false, shift: true, meta: true })).toBe("Shift+Cmd+KeyR");
  expect(accelerator({ key: "=", ctrl: true, alt: false, shift: false, meta: false })).toBe("Ctrl+Equal");
  expect(accelerator({ key: "~", ctrl: true, alt: false, shift: false, meta: false })).toBeNull();
});

test("every item the page has a command for gets its key, and none when it is unassigned", () => {
  const table = menuKeyTable(resolve({ "desktop::Reload": null, "ade::OpenSettings": "ctrl-f2" }));
  expect(table["reload"]).toBeNull();
  expect(table["settings"]).toBe("Ctrl+F2");
  expect(table["zoom-in"]).toMatch(/\+Equal$/);
});

test("a key saved for a command that is gone changes nothing", () => {
  expect(menuKeyTable(resolve({ "desktop::CustomFrontend": "ctrl-f3" }))).toEqual(menuKeyTable(resolve({})));
});
