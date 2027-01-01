import { Button } from "@rokartur/ui/button";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import { Icon, IconButton } from "./icon";

it("keeps toolbar icons square and lets a labelled action fit its content", () => {
  const close = renderToStaticMarkup(<IconButton label="Close" icon="close" onClick={() => {}} />);
  expect(close).toContain('aria-label="Close"');
  expect(close).toContain("size-control-sm");
  const action = renderToStaticMarkup(
    <Button aria-label="Close the tab" size="sm">
      <Icon name="close" /> Close
    </Button>,
  );
  expect(action).toContain("min-h-control-sm");
  expect(action).not.toContain("size-control-sm");
});
