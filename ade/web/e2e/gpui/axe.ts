// What axe asked of a page that a native window can answer: names, states and structure for a screen reader. Contrast
// belongs to the pieces and scenes, which compare every color with the web's.
import { Page } from "./page";
import { type Node, select } from "./tree";

/** Roles a person acts on or a screen reader stops at, which say nothing without a name. */
const NAMED = new Set(
  "button checkbox combobox dialog alertdialog img link listbox menuitem menuitemcheckbox menuitemradio option radio radiogroup searchbox slider spinbutton switch tab textbox treeitem".split(
    " ",
  ),
);

const PRESSED = new Set(
  "button checkbox link menuitem menuitemcheckbox menuitemradio option radio slider spinbutton switch tab textbox searchbox".split(
    " ",
  ),
);

/** Roles that stand only in others. */
const WITHIN: Record<string, string[]> = {
  listitem: ["list"],
  tab: ["tablist"],
  option: ["listbox", "combobox", "group"],
  menuitem: ["menu", "menubar", "group"],
  menuitemcheckbox: ["menu", "menubar", "group"],
  menuitemradio: ["menu", "menubar", "group"],
  cell: ["row"],
  gridcell: ["row"],
  columnheader: ["row"],
  row: ["table", "grid", "treegrid", "rowgroup"],
};

const over = (node: Node): Node | null => {
  let parent = node.parent;
  while (parent && (!parent.role || parent.role === "generic" || parent.role === "genericcontainer"))
    parent = parent.parent;
  return parent;
};

const RULES: Record<string, (node: Node) => boolean> = {
  "has a name": (node) => !NAMED.has(node.role) || node.name !== "",
  "says whether it is on": (node) => !["checkbox", "radio", "switch"].includes(node.role) || node.checked !== undefined,
  "stands where its role belongs": (node) =>
    !WITHIN[node.role] || WITHIN[node.role].includes(over(node)?.role ?? "document"),
  "holds nothing else to press": (node) =>
    !["button", "checkbox", "link", "radio", "switch", "tab"].includes(node.role) ||
    ![...node.within()].some((inner) => inner.visible && PRESSED.has(inner.role)),
  "is a heading with words": (node) => node.role !== "heading" || node.name !== "" || node.text.trim() !== "",
};

export default class AxeBuilder {
  private readonly scopes: string[] = [];
  private readonly without: string[] = [];
  private readonly page: Page;

  /** The tests know the window as Playwright's page. */
  constructor({ page }: { page: unknown }) {
    this.page = page as Page;
  }

  include(selector: string) {
    this.scopes.push(selector);
    return this;
  }

  exclude(selector: string) {
    this.without.push(selector);
    return this;
  }

  setLegacyMode() {
    return this;
  }

  async analyze() {
    const root = await this.page.tree();
    const scopes = this.scopes.length ? this.scopes.flatMap((selector) => select(root, selector)) : [root];
    if (!scopes.length) throw new Error(`nothing in the window is ${this.scopes.join(", ")}`);
    const out = new Set(
      this.without.flatMap((selector) => select(root, selector)).flatMap((one) => [one, ...one.within()]),
    );
    const nodes = scopes
      .flatMap((scope) => [scope, ...scope.within()])
      .filter((node) => node.visible && !out.has(node));
    const violations = Object.entries(RULES).flatMap(([id, passes]) => {
      const failing = nodes.filter((node) => !passes(node));
      return failing.length
        ? // Each of the rules is one axe called serious or critical, which some tests ask for alone.
          [
            {
              id,
              impact: "serious",
              nodes: failing.map(
                (node) => `${node.role} ${node.raw.id ?? ""} "${node.name}" ${node.text.slice(0, 60)}`,
              ),
            },
          ]
        : [];
    });
    return { violations };
  }
}
