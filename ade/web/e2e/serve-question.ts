import { expect, type Locator, type Page } from "@playwright/test";
import { writeFileSync } from "node:fs";
import { join } from "node:path";

/** CSS-pixel bounds from T3 Code Nightly 6517 with the same question, selection and typed text. */
export async function checkQuestionLayout(page: Page, form: Locator, folder: string, scheme: string) {
  const { width, height, geometry } = await form.evaluate((node) => {
    const bounds = (element: Element | null) => {
      if (!element) return null;
      const { x, y, width, height } = element.getBoundingClientRect();
      return [x, y, width, height];
    };
    const group = node.querySelector('[role="group"]');
    const controls = [...node.querySelectorAll("button")];
    const named = (label: string) =>
      controls.find((button) => (button.getAttribute("aria-label") ?? button.textContent).trim() === label) ?? null;
    return {
      width: innerWidth,
      height: innerHeight,
      geometry: {
        form: bounds(node),
        header: bounds(node.querySelector("button[aria-expanded]")),
        group: bounds(group),
        options: [...(group?.querySelectorAll("button[aria-pressed]") ?? [])].map(bounds),
        field: bounds(node.querySelector("textarea")),
        submit: bounds(named("Submit answer")),
        stop: bounds(named("Stop")),
      },
    };
  });
  writeFileSync(join(folder, "question-" + width + "-" + scheme + ".json"), JSON.stringify(geometry, null, 2));
  const lane = width === 720 ? 624 : 736;
  const left = width === 720 ? 48 : width === 1100 ? 310.5 : 380;
  const right = left + lane;
  const expected = {
    form: [left, height - 364.75, lane, 344.75],
    header: [left + 26, height - 360.75, lane - 52, 36],
    group: [left + 42, height - 294, lane - 84, 150],
    options: [0, 1, 2].map((index) => [left + 42, height - 294 + index * 50, lane - 84, 50]),
    field: [left + 13, height - 123, lane - 26, 54],
    submit: [right - 113.77, height - 57, 70.77, 28],
    stop: [right - 37, height - 57, 28, 28],
  };
  for (const [part, goal] of Object.entries(expected)) {
    const actual = geometry[part as keyof typeof geometry]?.flat() ?? [];
    expect.soft(actual.length, part + " coordinate count at " + width).toBe(goal.flat().length);
    if (actual.length === goal.flat().length) {
      const delta = Math.max(...goal.flat().map((n, index) => Math.abs(n - Number(actual[index]))));
      expect.soft(delta, part + " largest displacement at " + width + " in " + scheme).toBeLessThan(0.5);
    }
  }
  await expect
    .soft(page.getByTestId("chat").getByRole("textbox", { name: "Message", exact: true }))
    .toHaveCount(0, { timeout: 250 });
}
