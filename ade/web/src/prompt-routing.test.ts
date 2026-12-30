import { expect, test } from "vitest";
import { requiresConfirmation } from "./prompt-routing";
test("confirmation applies only to actual permission modes, including the CLI aliases", () => {
  for (const sample of ["full-access", "bypassPermissions", "full access", "full", "yolo", "FULL"]) {
    expect(requiresConfirmation("mode", sample)).toBe(true);
    expect(requiresConfirmation("model", sample)).toBe(false);
  }
  expect(requiresConfirmation("mode", "ask")).toBe(false);
});
