import type { Listing_Serialize, ProjectEntry } from "../src/bindings";
import { morePage } from "./sidebar-helpers";
import { readFileSync, mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, newHome, seedIndex, test } from "./app";

test("BAR-08: archiving a project hides it from pickers and retains session archive states across restart", async ({
  launch,
}) => {
  const home = newHome(),
    cwd = join(home, "kept");
  mkdirSync(cwd);
  writeFileSync(join(cwd, "guide.txt"), "kept");
  seedIndex(home, [
    { id: "active", title: "Active session", cwd, updated: 5, command: [] },
    { id: "prior", title: "Archived session", cwd, updated: 3, command: [], archived: true },
  ]);
  for (const archived of [false, true]) {
    const { page, quit } = await launch(home);
    try {
      await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "active");
      await morePage(page, "Projects");
      const pane = page.getByRole("region", { name: "Projects" });
      const action = (restore: boolean) =>
        pane.getByRole("button", { name: restore ? "Unarchive project" : "Archive project", exact: true });
      await action(archived).click();
      await expect(action(!archived)).toBeVisible();
      const paths = async (archive: boolean) =>
        ((await invoke(page, "projects", { archived: archive })) as ProjectEntry[]).map((p) => p.path);
      expect(await paths(!archived)).toContain(cwd);
      expect(await paths(archived)).not.toContain(cwd);
      const listing = (await invoke(page, "sidebar", {
        view: { by_project: false, folded: [], crew_shown: [], query: "", show_archived: true, show_hidden: true },
      })) as Listing_Serialize;
      const rows = listing.groups.flatMap((group) => group.rows);
      expect(rows.find((r) => r.id === "prior")?.archived).toBe(true);
      expect(rows.find((r) => r.id === "active")?.archived).toBe(false);
      expect(readFileSync(join(cwd, "guide.txt"), "utf8")).toBe("kept");
    } finally {
      await quit();
    }
  }
});
