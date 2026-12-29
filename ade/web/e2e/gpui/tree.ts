// A window of the native app as elements with roles, names and texts, and the queries of a page over them.
import { appendFileSync } from "node:fs";
import type { Raw, Shown } from "./app";

/** Roles whose accessible name comes from what is written in them when they have no label. */
const NAMED_BY_CONTENT = new Set(
  "button cell checkbox columnheader gridcell heading link menuitem menuitemcheckbox menuitemradio option radio row rowheader switch tab tooltip treeitem".split(
    " ",
  ),
);

/** AccessKit's roles by ARIA's names, where lower case is not enough. */
const ARIA: Record<string, string> = {
  DefaultButton: "button",
  TextInput: "textbox",
  MultilineTextInput: "textbox",
  PasswordInput: "textbox",
  EmailInput: "textbox",
  UrlInput: "textbox",
  NumberInput: "spinbutton",
  SearchInput: "searchbox",
  RadioButton: "radio",
  EditableComboBox: "combobox",
  ListBoxOption: "option",
  MenuListOption: "option",
  ListItem: "listitem",
  MenuItemCheckBox: "menuitemcheckbox",
  MenuItemRadio: "menuitemradio",
  Image: "img",
  ProgressIndicator: "progressbar",
  Splitter: "separator",
  ContentInfo: "contentinfo",
  AlertDialog: "alertdialog",
  Window: "window",
  Label: "text",
  Unknown: "generic",
};

const FIELDS = new Set(["textbox", "combobox", "searchbox", "spinbutton"]);

const plain = (text: string) => text.replace(/[\s\u200b]+/g, " ").trim();

export type Match = string | RegExp;

export function matches(text: string, wanted: Match, exact = false) {
  if (typeof wanted !== "string") return new RegExp(wanted.source, wanted.flags.replace("g", "")).test(text);
  const [given, asked] = [plain(text), plain(wanted)];
  return exact ? given === asked : given.toLowerCase().includes(asked.toLowerCase());
}

/** Whether `node` or something it stands in is so. */
const upward = (node: Node | null, is: (node: Node) => boolean): boolean =>
  !!node && (is(node) || upward(node.parent, is));

export class Node {
  readonly children: Node[] = [];
  parent: Node | null = null;

  constructor(
    readonly raw: Raw,
    readonly index: number,
    readonly shown: Shown,
  ) {}

  /** A choice of a closed select, which is not drawn: the select tells its name, as a page's has its options. */
  get choice(): string | undefined {
    const { data, role } = this.raw;
    return role === undefined && data?.tag === "option" ? (data.label ?? "") : undefined;
  }

  get role() {
    if (this.choice !== undefined) return "option";
    const role = this.raw.role;
    return role === undefined ? "" : (ARIA[role] ?? role.toLowerCase());
  }

  /** The texts in it, joined as the page's `textContent` was, and with spaces between separate ones. */
  get texts(): string[] {
    if (this.raw.text !== undefined) return [this.raw.text];
    // An editor and a terminal draw their lines themselves: their text is their value, as the page's was its content.
    if (this.raw.role === "MultilineTextInput" || this.raw.role === "Terminal") return [this.raw.value ?? ""];
    // `.data("again", "")` holds the parts of a text that another element there says as a whole.
    return this.children.flatMap((child) => (child.raw.data?.again === undefined ? child.texts : []));
  }

  get text() {
    return this.choice ?? this.texts.join("");
  }

  /** The text with a space where two texts do not touch, as `innerText` and an accessible name have it. */
  get spaced(): string {
    const parts = this.leaves();
    return plain(
      parts
        .map((leaf, at) => {
          const before = parts[at - 1]?.raw.box;
          const [x, y] = leaf.raw.box;
          const touches = before && Math.abs(before[1] - y) < 4 && Math.abs(before[0] + before[2] - x) < 0.6;
          return (before && !touches ? " " : "") + leaf.raw.text;
        })
        .join(""),
    );
  }

  /** It has the keyboard, or is the row a focused list says it is at. */
  get focused(): boolean {
    if (this.raw.focused) return true;
    return this.raw.data?.["active-descendant"] !== undefined && upward(this.parent, (node) => !!node.raw.focused);
  }

  /** What `innerText` was: a `pre` keeps its lines and tabs. */
  get inner(): string {
    return this.raw.data?.tag === "pre" ? this.texts.join("") : this.spaced;
  }

  private leaves(): Node[] {
    if (this.raw.text !== undefined) return [this];
    return this.children.flatMap((child) => (child.raw.data?.again === undefined ? child.leaves() : []));
  }

  get name(): string {
    if (this.choice !== undefined) return plain(this.choice);
    if (this.raw.label) return plain(this.raw.label);
    return NAMED_BY_CONTENT.has(this.role) ? this.contentName() : "";
  }

  private contentName(): string {
    if (this.raw.text !== undefined) return this.raw.text;
    return plain(
      this.children
        .map((child) => (child.raw.label ? child.raw.label : child.contentName()))
        .filter(Boolean)
        .join(" "),
    );
  }

  /** What of it shows in the window, if anything. */
  get visibleBox(): [number, number, number, number] | null {
    const { box, clip } = this.raw;
    const [width, height] = this.shown.size;
    const left = Math.max(box[0], clip[0], 0);
    const top = Math.max(box[1], clip[1], 0);
    const right = Math.min(box[0] + box[2], clip[0] + clip[2], width);
    const bottom = Math.min(box[1] + box[3], clip[1] + clip[3], height);
    return right - left > 0.5 && bottom - top > 0.5 ? [left, top, right - left, bottom - top] : null;
  }

  /** As the page's: an element is visible with a size, also where it is scrolled away. */
  get visible(): boolean {
    if (this.choice !== undefined) return !!this.parent?.visible;
    // The kit's field may have no width beside its icon, which stands in the box of the page's field.
    const [, , width, height] = (this.fieldBox ?? this.raw).box;
    return !upward(this, (node) => !!node.raw.hidden) && width > 0 && height > 0;
  }

  get disabled(): boolean {
    return (
      (this.fieldBox ?? this.raw).data?.["aria-disabled"] === "true" || upward(this, (node) => !!node.raw.disabled)
    );
  }

  /** Whether its text can only be read. */
  get readonly() {
    return !!this.raw.readonly || this.fieldBox?.data?.["aria-readonly"] === "true";
  }

  get checked() {
    return this.raw.toggled ?? (this.raw.selected === undefined ? undefined : String(this.raw.selected));
  }

  /** The box around a text field that says what the kit's own field has no way to: `.data("field", "")`. */
  private get fieldBox(): Raw | undefined {
    if (!FIELDS.has(this.role)) return undefined;
    for (let node = this.parent; node; node = node.parent) if (node.raw.data?.field !== undefined) return node.raw;
    return undefined;
  }

  /** How far it is scrolled and can be, `[left, top, most left, most top]`; a field's box tells it for the field. */
  get scroll() {
    return this.raw.scroll ?? this.fieldBox?.scroll;
  }

  get description() {
    const box = this.fieldBox;
    return this.raw.description ?? (box?.description || box?.data?.description);
  }

  /** The words of an empty field, which the page's field kept while it had a text. */
  get placeholder(): string | undefined {
    // One that wraps is told with the ends of its lines.
    return (this.raw.placeholder ?? (this.fieldBox?.data?.placeholder || undefined))?.replaceAll("\n", " ");
  }

  /** What a field holds: the value of a choice, which is not what it shows, or its text. */
  get value(): string {
    // A hidden field keeps its value from a screen reader; its box tells it to the tests.
    return this.raw.data?.value ?? this.raw.value ?? this.fieldBox?.data?.value ?? "";
  }

  /**
   * The attributes the page's elements had for what the accessibility node says. A bare text has none and tells those of
   * the element it alone fills, as the page's locators found that one.
   */
  attribute(name: string): string | null {
    const bare = this.raw.text !== undefined && this.raw.id === undefined && this.raw.role === undefined;
    const whole = bare && this.parent?.children.length === 1 ? this.parent : null;
    return this.given(name) ?? whole?.given(name) ?? null;
  }

  private given(name: string): string | null {
    const { raw } = this;
    const text = (value: unknown) => (value === undefined ? null : String(value));
    const given = raw.data?.[name.replace(/^data-/, "")];
    if (given !== undefined) return given;
    if (this.index < 0)
      return this.shown.look?.attributes[name] ?? (name === "data-theme" ? (this.shown.theme ?? null) : null);
    const box = this.fieldBox?.data;
    if (name.startsWith("aria-") && box && box[name] !== undefined) return box[name];
    if (name === "data-slot" && box?.slot !== undefined) return box.slot;
    switch (name) {
      case "id":
      case "data-testid":
        return text(raw.id);
      case "role":
        return this.role || null;
      case "aria-multiline":
        return raw.role === "MultilineTextInput" ? "true" : null;
      case "contenteditable":
        return this.role === "textbox" && !this.readonly ? "true" : null;
      case "aria-label":
        // What its heading names had no label of its own in the page.
        return raw.data?.["aria-labelledby"] === undefined ? text(raw.label) : null;
      case "title":
        return text(raw.label);
      case "aria-description":
        return text(this.description);
      case "aria-expanded":
        return text(raw.expanded);
      case "aria-selected":
        return text(raw.selected);
      case "aria-pressed":
      case "aria-checked":
        return text(raw.toggled);
      case "aria-disabled":
      case "disabled":
        return this.disabled ? "true" : name === "disabled" ? null : "false";
      case "aria-current":
        return text(raw.current);
      case "aria-busy":
        return text(raw.busy);
      case "aria-modal":
        return text(raw.modal);
      case "aria-live":
        return text(raw.live);
      case "aria-haspopup":
        return text(raw.popup);
      case "aria-level":
        return text(raw.level);
      case "aria-posinset":
        return text(raw.place);
      case "aria-setsize":
        return text(raw.of);
      case "aria-rowcount":
        return text(raw.rows);
      case "aria-valuenow":
        return text(raw.now);
      case "aria-valuemin":
        return text(raw.min);
      case "aria-valuemax":
        return text(raw.max);
      case "aria-valuetext":
      case "value":
        return text(raw.value);
      case "aria-orientation":
        return text(raw.orientation);
      case "aria-keyshortcuts":
        return text(raw.shortcut);
      case "placeholder":
        return this.placeholder ?? null;
      case "type":
        return raw.role === "PasswordInput" ? "password" : this.role === "textbox" ? "text" : null;
      case "readonly":
      case "aria-readonly":
        return this.readonly ? "true" : null;
      case "aria-required":
        return text(raw.required);
      default:
        return null;
    }
  }

  *within(): Generator<Node> {
    for (const child of this.children) {
      yield child;
      yield* child.within();
    }
  }
}

export function read(shown: Shown): Node {
  const root = new Node(
    { parent: null, box: [0, 0, ...shown.size], clip: [0, 0, ...shown.size], role: "Document" },
    -1,
    shown,
  );
  const nodes = shown.nodes.map((raw, index) => new Node(raw, index, shown));
  // A popup is drawn over the window. Where the page had it inside of what opened it, `.data("owner", id)` in the popup
  // names the element with `.data("owns", id)`.
  const owned = new Map<Node, Node>();
  for (const node of nodes) {
    const owner = node.raw.data?.owner;
    const stands = owner && nodes.find((other) => other.raw.data?.owns === owner);
    if (!stands) continue;
    let popup = node;
    while (popup.raw.role !== "Dialog" && popup.raw.parent !== null) popup = nodes[popup.raw.parent];
    owned.set(popup.raw.role === "Dialog" ? popup : node, stands);
  }
  for (const node of nodes) {
    // The kit's dialog is the layer over the whole window; to a page it is the panel in it.
    const layer = node.raw.id === "dialog" && node.raw.parent !== null ? nodes[node.raw.parent] : undefined;
    if (process.env.ADE_OVERFLOW && (node.raw.id === "dialog" || node.raw.data?.class === "page-modal"))
      note(node.raw, layer?.raw.label ?? node.raw.label, shown.size);
    if (layer?.raw.role === "Dialog") [layer.raw.box, layer.raw.clip] = [node.raw.box, node.raw.clip];
    node.parent = owned.get(node) ?? (node.raw.parent === null ? root : nodes[node.raw.parent]);
    // What the kit's button cannot say of itself, a child says for it.
    if (node.raw.data?.["of-parent"] !== undefined) {
      const { "of-parent": _, ...data } = node.raw.data;
      node.parent.raw.data = { ...node.parent.raw.data, ...data };
      continue;
    }
    // A tooltip's words are the title of what it is on.
    if (node.raw.id === "tooltip" && node.raw.data?.title !== undefined) {
      const { title, ...data } = node.raw.data;
      node.raw.data = data;
      node.parent.raw.data = { title, ...node.parent.raw.data };
    }
    // What is drawn over everything stands at the end of the tree; `.data("in", "chat")` says where it belongs.
    const home = node.raw.data?.in;
    const belongs = home && nodes.find((other) => other.raw.data?.testid === home);
    if (belongs) node.parent = belongs;
    node.parent.children.push(node);
  }
  // The rows next to a thread's view are told after those that are drawn; the page had them all in their order.
  for (const log of nodes.filter((node) => node.raw.data?.["thread-scroll"] !== undefined)) {
    const place = (node: Node) => (node.raw.data?.row === undefined ? Infinity : Number(node.raw.data.index));
    const placed = log.children.map((node) => [place(node), node] as const);
    placed.sort(([a], [b]) => (a === b ? 0 : a - b));
    log.children.splice(0, placed.length, ...placed.map(([, node]) => node));
  }
  return root;
}

// Selectors: as much of CSS as the tests use of the page, over ids, roles and ARIA attributes. The app has no tags: a
// tag stands for roles, or for what `.data("tag", "summary")` says. Its classes and `data-` attributes are what an element was given with `.data("class", "sb-title")` or `.data("thread", id)`.

type Simple = (node: Node) => boolean;
type Step = { combinator: " " | ">" | "+" | "~"; test: Simple };

// No role is only theirs: the app names them, `.data("tag", "summary")`, as it can any other element.
const NAMED = ["canvas", "mark", "summary", "details", "dl", "dt", "dd", "time", "bdi", "iframe", "rect", "polyline"];

const TAGS: Record<string, string[]> = {
  a: ["link"],
  article: ["article"],
  aside: ["complementary"],
  button: ["button", "switch", "checkbox", "radio", "tab", "menuitem", "combobox", "option"],
  dialog: ["dialog", "alertdialog"],
  fieldset: ["group"],
  figure: ["figure"],
  footer: ["contentinfo"],
  form: ["form"],
  header: ["banner"],
  img: ["img"],
  input: ["textbox", "searchbox", "checkbox", "radio", "slider", "spinbutton", "combobox"],
  li: ["listitem"],
  main: ["main"],
  nav: ["navigation"],
  ol: ["list"],
  option: ["option"],
  output: ["status"],
  section: ["region"],
  select: ["combobox"],
  table: ["table"],
  td: ["cell"],
  textarea: ["textbox"],
  th: ["columnheader", "rowheader"],
  tr: ["row"],
  ul: ["list"],
};

/** A class the element was given, or its id: the app's ids carry the page's class names where they stand for one thing. */
const classed = (node: Node, name: string) => node.raw.id === name || !!node.raw.data?.class?.split(" ").includes(name);

export class Unsupported extends Error {}

function compound(text: string): Simple {
  // The app has no input for files: what opens the system's chooser stands for it, as `.data("chooser", "")` says.
  if (/^input\[type=["']?file["']?\]$/.test(text))
    return (node) => node.raw.data?.chooser !== undefined && node.raw.text === undefined;
  const tests: Simple[] = [];
  let rest = text;
  const take = (pattern: RegExp) => {
    const found = pattern.exec(rest);
    if (found) rest = rest.slice(found[0].length);
    return found;
  };
  while (rest) {
    let found: RegExpExecArray | null;
    if (take(/^\*/)) continue;
    if ((found = take(/^[a-z][a-z0-9]*/i))) {
      const tag = found[0].toLowerCase();
      if (/^h[1-6]$/.test(tag))
        tests.push((node) => node.role === "heading" && (node.raw.level ?? Number(tag[1])) === Number(tag[1]));
      else if (["div", "span", "p", "small", "strong", "em", "code", "label", "body", "kbd", "b", "i"].includes(tag))
        continue;
      // A drawing has no role: it says what it is with `.data("tag", "svg")`.
      else if (tag === "svg" || tag === "pre") tests.push((node) => node.raw.data?.tag === tag);
      else {
        const roles = TAGS[tag] ?? (NAMED.includes(tag) ? [] : null);
        if (!roles) throw new Unsupported(`the app has no <${tag}> (${text})`);
        tests.push((node) => (node.raw.data?.tag ? node.raw.data.tag === tag : roles.includes(node.role)));
      }
    } else if ((found = take(/^[.#]((?:\\.|[\w-])+)/))) {
      const hash = found[0][0] === "#";
      const name = found[1].replace(/\\(.)/g, "$1");
      tests.push(hash ? (node) => node.raw.id === name : (node) => classed(node, name));
    } else if ((found = take(/^\[([\w-]+)(?:([~^$*|]?=)(?:"((?:[^"\\]|\\.)*)"|'([^']*)'|([^\]\s]+))\s*(i)?)?\]/))) {
      const [, name, operator, double, single, bare] = found;
      const wanted = (double ?? single ?? bare ?? "").replace(/\\(.)/g, "$1");
      tests.push((node) => {
        const value = node.attribute(name);
        if (value === null) return false;
        if (operator === undefined) return true;
        if (operator === "^=") return value.startsWith(wanted);
        if (operator === "$=") return value.endsWith(wanted);
        if (operator === "*=") return value.includes(wanted);
        if (operator === "~=") return value.split(/\s+/).includes(wanted);
        return value === wanted;
      });
    } else if ((found = take(/^:(not|has|is|where|has-text|text|text-is)\(/))) {
      let depth = 1;
      let end = 0;
      for (let quote = ""; depth; end++) {
        const char = rest[end];
        if (char === undefined) throw new Unsupported(`cannot read ${text}`);
        if (quote) quote = char === quote ? "" : quote;
        else if (char === '"' || char === "'") quote = char;
        else depth += char === "(" ? 1 : char === ")" ? -1 : 0;
      }
      const inner = rest.slice(0, end - 1);
      rest = rest.slice(end);
      const kind = found[1];
      const words = inner.replace(/^["']|["']$/g, "");
      if (kind === "has-text") tests.push((node) => containsText(node, words));
      // The text of an element is a node of its own, which no selector names.
      else if (kind === "text" || kind === "text-is")
        tests.push((node) => ownText(node, words, kind === "text-is", true));
      else if (kind === "has") tests.push((node) => select(node, inner).length > 0);
      else {
        const any = inner.split(/,(?![^(]*\))/).map((part) => compound(part.trim()));
        tests.push((node) => any.some((test) => test(node)) !== (kind === "not"));
      }
    } else if ((found = take(/^:([a-z-]+)(?:\((\d+)\))?/))) {
      const [, kind, number] = found;
      const place = (node: Node) => node.parent?.children.indexOf(node) ?? -1;
      if (kind === "visible") tests.push((node) => node.visible);
      else if (kind === "focus" || kind === "focus-visible") tests.push((node) => !!node.raw.focused);
      else if (kind === "focus-within")
        tests.push((node) => !!node.raw.focused || [...node.within()].some((inner) => inner.raw.focused));
      else if (kind === "disabled") tests.push((node) => node.disabled);
      else if (kind === "enabled") tests.push((node) => !node.disabled);
      else if (kind === "checked") tests.push((node) => node.checked === "true");
      else if (kind === "first-child") tests.push((node) => place(node) === 0);
      else if (kind === "last-child") tests.push((node) => place(node) === (node.parent?.children.length ?? 0) - 1);
      else if (kind === "nth-child") tests.push((node) => place(node) === Number(number) - 1);
      else throw new Unsupported(`the app has no :${kind} (${text})`);
    } else throw new Unsupported(`cannot read ${rest} of ${text}`);
  }
  return (node) => node.raw.text === undefined && tests.every((test) => test(node));
}

/** Splits at the top level: outside brackets, parentheses and quotes. */
function split(text: string, separator: (char: string) => boolean) {
  const parts: string[] = [];
  let depth = 0;
  let quote = "";
  let part = "";
  for (const char of text) {
    if (quote) quote = char === quote ? "" : quote;
    else if (char === '"' || char === "'") quote = char;
    else if (char === "(" || char === "[") depth++;
    else if (char === ")" || char === "]") depth--;
    else if (!depth && separator(char)) {
      parts.push(part, char);
      part = "";
      continue;
    }
    part += char;
  }
  parts.push(part);
  return parts;
}

function steps(selector: string): Step[] {
  const parts = split(selector.trim().replace(/\s*([>+~])\s*(?![^[]*\])/g, "$1"), (char) => " >+~".includes(char));
  const found: Step[] = [];
  let combinator: Step["combinator"] = " ";
  parts.forEach((part, at) => {
    if (at % 2) combinator = part as Step["combinator"];
    else if (part && part !== ":scope") found.push({ combinator, test: compound(part) });
  });
  return found;
}

export function select(scope: Node, selector: string): Node[] {
  const text = selector.startsWith("css=") ? selector.slice(4) : selector;
  if (text === "html" || text === "body") return [scope];
  if (text === "..") return scope.parent ? [scope.parent] : [];
  if (/^(xpath=|\/\/|\.\.)/.test(text)) throw new Unsupported(`the app has no XPath (${selector})`);
  const all = [...scope.within()];
  const found = new Set<Node>();
  for (const one of split(text, (char) => char === ",").filter((_, at) => at % 2 === 0)) {
    let from = new Set([scope]);
    for (const { combinator, test } of steps(one)) {
      const next = new Set<Node>();
      for (const node of from === undefined ? [] : from) {
        const siblings = node.parent?.children ?? [];
        const reached =
          combinator === " "
            ? node === scope
              ? all
              : node.within()
            : combinator === ">"
              ? node.children
              : combinator === "+"
                ? siblings.slice(siblings.indexOf(node) + 1, siblings.indexOf(node) + 2)
                : siblings.slice(siblings.indexOf(node) + 1);
        for (const candidate of reached) if (test(candidate)) next.add(candidate);
      }
      from = next;
    }
    // A <pre> has no role either. Where the app says which it draws, `.data("tag", "pre")`, only those are meant.
    if (/(^|[\s>+~])pre$/.test(one.trim())) {
      const said = [...from].filter((node) => node.raw.data?.tag === "pre");
      if (said.length) from = new Set(said);
    }
    for (const node of from) if (node !== scope) found.add(node);
  }
  return all.filter((node) => found.has(node));
}

/** A terminal breaks a long line where its last column is, so its text is also looked at without the breaks. */
export const containsText = (node: Node, wanted: Match) =>
  matches(node.text, wanted) ||
  matches(node.spaced, wanted) ||
  ([...node.within()].some((inner) => inner.raw.role === "Terminal") &&
    matches(node.text.replaceAll("\n", ""), wanted));

/** The innermost element with that text, as `getByText` finds it. */
function ownText(node: Node, wanted: Match, exact: boolean, elements = false): boolean {
  const has = (one: Node) => matches(one.text, wanted, exact) || matches(one.spaced, wanted, exact);
  return has(node) && !node.children.some((child) => (!elements || child.raw.text === undefined) && has(child));
}

export const byText = (scope: Node, wanted: Match, exact = false) =>
  [...scope.within()].filter((node) => node.raw.data?.tag !== "option" && ownText(node, wanted, exact));

export type RoleOptions = {
  name?: Match;
  exact?: boolean;
  checked?: boolean;
  disabled?: boolean;
  expanded?: boolean;
  pressed?: boolean;
  selected?: boolean;
  level?: number;
  includeHidden?: boolean;
};

export function byRole(scope: Node, role: string, options: RoleOptions = {}) {
  const state = (wanted: boolean | undefined, value: unknown) =>
    wanted === undefined || String(value ?? false) === String(wanted);
  return [...scope.within()].filter(
    (node) =>
      node.role === role &&
      // The page's own selects had no options in it until they opened, so only a question to the select finds these.
      (node.choice === undefined || node.parent === scope || node.parent?.parent === scope) &&
      (options.includeHidden || node.visible || [...node.within()].some((inside) => inside.visible)) &&
      (options.name === undefined || matches(node.name, options.name, options.exact)) &&
      state(options.checked, node.checked) &&
      state(options.pressed, node.raw.toggled) &&
      state(options.expanded, node.raw.expanded) &&
      state(options.selected, node.raw.selected) &&
      state(options.disabled, node.disabled) &&
      (options.level === undefined || node.raw.level === options.level),
  );
}

/** What the window shows, for a failure's report. */
export function outline(node: Node, depth = 0): string {
  const { raw } = node;
  const line =
    raw.text !== undefined
      ? JSON.stringify(raw.text)
      : [
          node.role || "-",
          raw.id && `#${raw.id}`,
          raw.data &&
            Object.entries(raw.data)
              // What is typed in a field is in no page's markup either.
              .filter(([name]) => name !== "value" || raw.data?.field === undefined)
              .map(([name, value]) => `[${name}=${value}]`)
              .join(""),
          node.raw.label && JSON.stringify(node.raw.label),
          raw.value && `= ${JSON.stringify(raw.value)}`,
          raw.focused && "(focused)",
          node.raw.disabled && "(disabled)",
          raw.role && !node.visible && `(invisible: ${raw.box[2]}×${raw.box[3]})`,
        ]
          .filter(Boolean)
          .join(" ");
  return `${"  ".repeat(depth)}${line}\n${node.children.map((child) => outline(child, depth + 1)).join("")}`;
}

/** The dialogs seen with ADE_OVERFLOW, which `Page.tree` takes a picture of. */
export const dialogs = new Set<string>();

/** For ADE_OVERFLOW: a line in that file for each dialog that is not inside its window. */
function note(raw: Raw, name: unknown, [wide, high]: [number, number]) {
  const [x, y, width, height] = raw.box;
  dialogs.add(String(name ?? "unnamed"));
  if (x >= -1 && y >= -1 && x + width <= wide + 1 && y + height <= high + 1) return;
  appendFileSync(
    process.env.ADE_OVERFLOW!,
    `${JSON.stringify({ name, box: raw.box.map(Math.round), window: [wide, high] })}\n`,
  );
}
