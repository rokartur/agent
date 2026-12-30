// The map of linked environments, rendered to a string: each computer once, as a button named for what it is to this
// one, a line for each link, thicker for more access and dashed when it does not answer, the selection, and what a
// map that cannot link withholds. Zoom, pan, the rectangle and the arrow keys are the model's (`linked-hosts-model`),
// and e2e/linked-hosts.e2e.ts drives them in the page.
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import { link, linked } from "./linked-hosts-fixtures";
import { LinkedMap } from "./linked-hosts-map";

const noop = () => {};
const decode = (markup: string) =>
  markup
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/&quot;/g, '"')
    .replace(/&#x27;/g, "'")
    .replace(/&amp;/g, "&");
const drawn = (
  view = linked(),
  { locked = false, selected = [] as string[], focus = null as string | null, details = null as string | null } = {},
) =>
  renderToStaticMarkup(
    <LinkedMap
      view={view}
      locked={locked}
      selected={new Set(selected)}
      focus={focus}
      onFocus={noop}
      onSelect={noop}
      onLink={noop}
      onLinkSeveral={noop}
      details={details && <p>{details}</p>}
    />,
  );
const nodes = (markup: string) =>
  [...markup.matchAll(/<button[^>]*data-node="([^"]*)"[^>]*>/g)].map(([tag, id]) => ({
    id,
    label: decode(tag.match(/aria-label="([^"]*)"/)?.[1] ?? ""),
    pressed: tag.match(/aria-pressed="([^"]*)"/)?.[1] ?? null,
    current: /aria-current="true"/.test(tag),
  }));

describe("the map", () => {
  test("what a computer calls itself is text, even in its name", () => {
    const markup = drawn(linked({ links: [link({ label: "<b onmouseover=alert(1)>Box</b>" })] }));
    expect(markup).not.toContain("<b onmouseover");
    expect(nodes(markup)[1].label).toBe("<b onmouseover=alert(1)>Box</b>. Linked from this computer. Reachable");
  });
});
