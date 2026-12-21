// The map of linked environments, rendered to a string: each computer once, as a button named for what it is to this
// one, a line for each link, thicker for more access and dashed when it does not answer, the selection, and what a
// map that cannot link withholds. Zoom, pan, the rectangle and the arrow keys are the model's (`linked-hosts-model`),
// and e2e/linked-hosts.e2e.ts drives them in the page.
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import { inbound, link, linked } from "./linked-hosts-fixtures";
import { LinkedMap } from "./linked-hosts-map";

const noop = () => {};
const decode = (markup: string) =>
  markup
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/&quot;/g, '"')
    .replace(/&#x27;/g, "'")
    .replace(/&amp;/g, "&");
const text = (markup: string) =>
  decode(markup.replace(/<[^>]+>/g, " "))
    .replace(/\s+/g, " ")
    .trim();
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
/** The names of the buttons, as their labels or their text. */
const buttonNames = (markup: string) =>
  [...markup.matchAll(/<button([^>]*)>([\s\S]*?)<\/button>/g)].map(
    ([, attributes = "", inner = ""]) => decode(attributes.match(/\saria-label="([^"]*)"/)?.[1] ?? "") || text(inner),
  );
const edges = (markup: string) =>
  [...markup.matchAll(/<g data-edge="([^"]*)"[^>]*>\s*<path([^>]*)>/g)].map(([, id, path = ""]) => ({
    id,
    width: Number(path.match(/stroke-width="([^"]*)"/)?.[1]),
    dashed: /stroke-dasharray=/.test(path),
  }));

describe("the map", () => {
  test("with nothing linked, it says how a computer gets on it", () => {
    const empty = drawn(linked({ links: [], inbound: [] }));
    expect(text(empty)).toContain("No linked environments");
    expect(buttonNames(empty)).toEqual(["Link a computer"]);
    expect(buttonNames(drawn(linked({ links: [], inbound: [] }), { locked: true }))).toEqual([]);
  });

  test("each computer is a button named for what it is to this one", () => {
    expect(nodes(drawn()).map((node) => [node.id, node.label])).toEqual([
      ["local", "Desk. This computer. This computer"],
      ["l1", "Studio. Linked from this computer. Reachable"],
      ["in:i1", "Laptop. Links to this computer. Supervised · Linked 1 day ago · ends in 29 days unless used"],
    ]);
    const both = drawn(linked({ inbound: [inbound({ environment: "env-studio", label: "Studio" })] }));
    expect(nodes(both).map((node) => node.label)).toEqual([
      "Desk. This computer. This computer",
      "Studio. Linked both ways. Reachable",
    ]);
    expect(
      edges(both).map((edge) => edge.id),
      "two lines for two links",
    ).toEqual(["out:l1", "in:i1"]);
  });

  test("a line is as thick as the access, and dashed while its computer does not answer", () => {
    const view = linked({
      links: [
        link({ access: "full-access" }),
        link({ id: "l2", environment: "env-old", label: "Old", status: "unreachable" }),
      ],
      inbound: [inbound({ access: "read-only" })],
    });
    const lines = edges(drawn(view));
    expect(lines.map((line) => [line.id, line.dashed])).toEqual([
      ["out:l1", false],
      ["out:l2", true],
      ["in:i1", false],
    ]);
    expect(lines[0].width).toBeGreaterThan(lines[1].width);
    expect(lines[1].width).toBeGreaterThan(lines[2].width);
    expect(drawn(view)).toContain("<title>Full access</title>");
  });

  test("what a computer calls itself is text, even in its name", () => {
    const markup = drawn(linked({ links: [link({ label: "<b onmouseover=alert(1)>Box</b>" })] }));
    expect(markup).not.toContain("<b onmouseover");
    expect(nodes(markup)[1].label).toBe("<b onmouseover=alert(1)>Box</b>. Linked from this computer. Reachable");
  });

  test("the selection is counted and pressed, and the details of the computer in focus show under the map", () => {
    const markup = drawn(linked(), { selected: ["l1"], focus: "in:i1", details: "Details of Laptop" });
    expect(text(markup)).toContain("1 selected");
    expect(nodes(markup).map((node) => [node.id, node.pressed, node.current])).toEqual([
      ["local", null, false],
      ["l1", "true", false],
      ["in:i1", "false", true],
    ]);
    expect(text(markup)).toContain("Details of Laptop");
  });

  test("it fits itself until moved, and a map that cannot link offers neither the plus nor Link several…", () => {
    const markup = drawn();
    expect(markup).toMatch(
      /aria-label="Fit the map to view"[^>]*disabled=""|disabled=""[^>]*aria-label="Fit the map to view"/,
    );
    expect(markup).toContain('aria-label="Link a computer to this one"');
    expect(text(markup)).toContain("Link several…");
    const locked = drawn(linked({ enabled: false }), { locked: true });
    expect(locked).not.toContain('aria-label="Link a computer to this one"');
    expect(text(locked)).not.toContain("Link several…");
    expect(nodes(locked)).toHaveLength(3);
  });
});
