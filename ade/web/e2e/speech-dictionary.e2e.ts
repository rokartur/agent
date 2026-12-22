import { expect, newHome, seedIndex, test } from "./app";

test("VOX-06: project spelling takes priority in dictation and the personal entry survives deletion", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [
    {
      id: "words",
      title: "Vocabulary",
      cwd: home,
      project: home,
      updated: 1,
      command: [process.env.ADE_APP!, "--fake-agent"],
    },
  ]);
  const { page, quit } = await launch(home, { ADE_FAKE_DICTATION: "The orchard app works." });
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "words");
  const settings = page.getByRole("region", { name: "Settings" });
  const show = async () => {
    await page.keyboard.press("ControlOrMeta+Comma");
    await settings
      .getByRole("navigation", { name: "Settings pages" })
      .getByRole("button", { name: "Voice", exact: true })
      .click();
  };
  const draft = page.getByRole("textbox", { name: "Message", exact: true });
  const dictate = async (expected: string) => {
    await settings.getByRole("button", { name: "Done", exact: true }).click();
    await draft.fill("");
    await page.getByRole("button", { name: "Start voice input", exact: true }).click();
    await page.getByRole("button", { name: "Stop voice input", exact: true }).click();
    await expect(draft).toHaveValue(expected);
  };
  await show();
  const project = settings.getByRole("region", { name: "Project dictionary" });
  for (const [panel, term] of [
    [settings.getByRole("region", { name: "Your dictionary" }), "Orchard"],
    [project, "OrchardKit"],
  ] as const) {
    await panel.getByLabel("Preferred spelling").fill(term);
    await panel.getByLabel("Aliases, separated by commas").fill("orchard app");
    await panel.getByRole("button", { name: "Add", exact: true }).click();
    await expect(panel.getByRole("button", { name: "Edit spelling " + term })).toBeVisible();
  }
  await dictate("The OrchardKit works.");
  await show();
  await project.getByRole("button", { name: "Remove spelling OrchardKit" }).click();
  await dictate("The Orchard works.");
  await quit();
});
