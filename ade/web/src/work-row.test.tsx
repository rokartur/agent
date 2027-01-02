import { renderToStaticMarkup } from "react-dom/server";
import { expect, test, vi } from "vitest";
import { CHEVRON, WorkRow } from "./work-row";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

test("a row that opens shows its chevron without a hover, and no other row has one", () => {
  const closed = renderToStaticMarkup(<WorkRow icon="brain" label="Thinking" open={false} onClick={() => undefined} />);
  expect(closed).toContain(CHEVRON);
  expect(closed).not.toContain("opacity-0");
  expect(renderToStaticMarkup(<WorkRow icon="brain" label="Thinking" />)).not.toContain(CHEVRON);
});
