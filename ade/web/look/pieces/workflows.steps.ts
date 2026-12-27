import type { Page } from "@playwright/test";
import type { Steps } from "../steps";

const click = (x: number, y: number) => ({ web: (page: Page) => page.mouse.click(x, y), gpui: [`click ${x} ${y}`] });

export default { size: [1100, 780], then: { definitions: click(220, 101) } } satisfies Steps;
