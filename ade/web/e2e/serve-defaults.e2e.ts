import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { dialog, openSource, submit } from "./serve-command-fixture";
import { expect, test } from "./serve-fixture";

for (const pin of ["none", "model", "thinking"]) {
  const pinned = pin === "model";
  test(
    "SET-02: /model " +
      (pinned
        ? "respects default_model"
        : pin === "thinking"
          ? "saves model independently of default_thinking"
          : "saves the next session model"),
    async ({ shared }) => {
      const path = join(shared.home, ".agents", "settings.json");
      const read = () => JSON.parse(readFileSync(path, "utf8"));
      if (pinned) writeFileSync(path, JSON.stringify({ ...read(), default_model: "fixture/first" }));
      if (pin === "thinking")
        writeFileSync(path, JSON.stringify({ ...read(), default_thinking: "high", thinking: "high" }));
      const { page } = await openSource(shared);
      await submit(page, "/model ");
      const panel = dialog(page, "/model");
      const search = panel.getByRole("combobox", { name: "Filter models" });
      await search.fill("second");
      await expect(panel.getByRole("option")).toHaveCount(1);
      if (pin === "thinking") await search.press("ArrowLeft");
      await search.press("Enter");
      await expect(panel).toContainText("Model set to fixture/second");
      await expect.poll(() => read().model).toBe(pinned ? "fixture/first" : "fixture/second");
      if (pin === "thinking") {
        await expect(panel).toContainText("Effort: medium");
        expect(read().thinking).toBe("high");
      }
      expect(read().default_model ?? "").toBe(pinned ? "fixture/first" : "");
    },
  );
}
