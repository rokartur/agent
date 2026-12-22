import { expect, invoke, newHome, seedIndex, test } from "./app";
import { answers, appearanceAgent, release } from "./appearance-agent";

for (const proactive of [false, true])
  test("AUTO-02 AUTO-03 native subagents and proactive panels " + proactive, async ({ launch }) => {
    const home = newHome();
    seedIndex(home, [{ id: "a", title: "Parent", cwd: home, updated: 1, command: appearanceAgent(home) }]);
    const { page, quit } = await launch(home);
    try {
      const chat = page.getByTestId("chat");
      await expect(chat).toHaveAttribute("data-thread", "a");
      if (proactive) {
        await page.keyboard.press("ControlOrMeta+Comma");
        const settings = page.getByRole("region", { name: "Settings" });
        await settings
          .getByRole("navigation", { name: "Settings pages" })
          .getByRole("button", { name: "Labs", exact: true })
          .click();
        await settings.getByRole("button", { name: "I understand" }).click();
        const toggle = settings.getByRole("switch", { name: "Open the Subagents panel automatically" });
        await expect(toggle).not.toBeChecked();
        await toggle.click();
        await expect(toggle).toBeChecked();
        await page.keyboard.press("Escape");
        await expect(settings).toBeHidden();
      }
      const turn = invoke(page, "send_prompt", { id: "a", text: "native-team", attachments: [] });
      void turn.catch(() => {});
      const bar = chat.getByRole("region", { name: "Active subagents" });
      const tab = page.locator('[data-tab="subagents:a"]');
      const panel = page.locator('[data-tab-content="subagents:a"]').getByRole("region", { name: "Subagents" });
      await expect(bar.getByRole("button", { name: /^Reviewer/ })).toHaveCount(3);
      await bar.getByRole("button", { name: "Show more" }).click();
      await expect(bar.getByRole("button", { name: /^Reviewer/ })).toHaveCount(4);
      if (!proactive) {
        await expect(tab).toHaveCount(0);
        await bar.getByRole("button", { name: "Reviewer 4" }).click();
      }
      await expect(panel.getByText(/Read file 4/)).toBeVisible();
      await expect(panel.getByRole("textbox")).toHaveCount(0);
      await bar.getByRole("button", { name: "Show less" }).click();
      await expect(bar.getByRole("button", { name: /^Reviewer/ })).toHaveCount(3);
      await tab.click();
      await page.keyboard.press("ControlOrMeta+w");
      await expect(tab).toHaveCount(0);
      await chat.locator(".transcript").getByRole("button", { name: "Reviewer 2", exact: true }).click();
      await expect(panel.getByText(/Read file 2/)).toBeVisible();
      await tab.click();
      await page.keyboard.press("ControlOrMeta+w");
      await expect(tab).toHaveCount(0);
      release(home);
      const approval = chat.getByRole("group", { name: /Reviewer 2 .* Run/ });
      await approval.getByRole("button", { name: "Reject", exact: true }).click();
      await turn;
      await expect(bar).toHaveCount(0);
      await expect(tab).toHaveCount(0);
      expect(answers(home)).toEqual([
        { ask: "native-team", result: { outcome: { outcome: "selected", optionId: "reject" } } },
      ]);
    } finally {
      await quit();
    }
  });
