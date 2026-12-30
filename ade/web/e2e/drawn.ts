// What a test reads off a picture of the native window, where a page answered with computed styles.
import type { Page } from "@playwright/test";
import type { Page as Window } from "./gpui/page";

/** The window as it is drawn now, to read its colors off. */
export const picture = (page: Page) => (page as unknown as Window).picture();
