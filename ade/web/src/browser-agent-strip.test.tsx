import { renderToStaticMarkup } from "react-dom/server";
import { expect, test } from "vitest";
import type { AgentBrowser } from "./agent-browsers";
import { AgentStrip } from "./browser-agent-strip";

const agent: AgentBrowser = {
  tab: "5f0c",
  session: "a",
  byUser: false,
  profile: "default",
  human: false,
  generation: 0,
  dialog: null,
  viewport: { kind: "fill" },
};
const strip = (change: Partial<AgentBrowser>) =>
  renderToStaticMarkup(<AgentStrip agent={{ ...agent, ...change }} act={() => undefined} />);

test("WEB-11: the strip says who has the tab and offers the other", () => {
  expect(strip({})).toMatch(/Agent has control.*Take control/s);
  expect(strip({ human: true })).toMatch(/You have control.*Release control/s);
  expect(strip({})).not.toContain("Browser dialog");
});

test("WEB-11: only who has the tab answers its dialog", () => {
  const dialog = { type: "prompt", message: "Who <b>are</b> you?", defaultValue: "Ana" };
  const watched = strip({ dialog });
  expect(watched).toContain("Who &lt;b&gt;are&lt;/b&gt; you?");
  expect(watched).toContain("Take control to respond.");
  expect(watched).not.toContain("Accept");
  const mine = strip({ dialog, human: true });
  expect(mine).toContain('value="Ana"');
  expect(mine).toMatch(/Dismiss.*Accept/s);
  // An alert has one answer.
  expect(strip({ dialog: { ...dialog, type: "alert" }, human: true })).not.toContain("Dismiss");
});
