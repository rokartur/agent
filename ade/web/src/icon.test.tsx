import { Button } from "@rokartur/ui/button";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import { Icon } from "./icon";

// The kit gets this from patches/@rokartur%2Fui, which an upgrade of the kit can drop.
it("makes a kit button square only when an icon is all it shows", () => {
  const square = (button: React.ReactElement) => renderToStaticMarkup(button).includes("aspect-square");
  expect(
    square(
      <Button aria-label="Close">
        <Icon name="close" />
      </Button>,
    ),
  ).toBe(true);
  expect(
    square(
      <Button aria-label="Close the tab">
        <Icon name="close" /> Close
      </Button>,
    ),
  ).toBe(false);
});
