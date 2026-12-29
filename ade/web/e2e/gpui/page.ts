// A window of the native app with the part of Playwright's Page and Locator the tests use.
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import type { App, Shown } from "./app";
import { run } from "./dom";
import { Picture } from "./picture";
import {
  byRole,
  byText,
  containsText,
  dialogs,
  type Match,
  matches,
  Node,
  outline,
  read,
  type RoleOptions,
  select,
  Unsupported,
} from "./tree";

const MAC = process.platform === "darwin";
const PATIENCE = 30_000;
const pause = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

type Timeout = { timeout?: number };
type Click = Timeout & {
  button?: "left" | "right" | "middle";
  modifiers?: string[];
  position?: { x: number; y: number };
  clickCount?: number;
  force?: boolean;
  noWaitAfter?: boolean;
  delay?: number;
  trial?: boolean;
};
type Filter = { hasText?: Match; hasNotText?: Match; has?: Locator; hasNot?: Locator; visible?: boolean };

const KEYS: Record<string, string> = {
  arrowup: "up",
  arrowdown: "down",
  arrowleft: "left",
  arrowright: "right",
  " ": "space",
  esc: "escape",
  return: "enter",
  comma: ",",
  period: ".",
  slash: "/",
  equal: "=",
  minus: "-",
  numpadadd: "+",
  numpadsubtract: "-",
  numpad0: "0",
};
/** The keys Playwright names by their place, as an American keyboard has them. */
const PLACES: Record<string, string> = {
  Backquote: "`",
  Backslash: "\\",
  BracketLeft: "[",
  BracketRight: "]",
  Comma: ",",
  Equal: "=",
  Minus: "-",
  Period: ".",
  Quote: "'",
  Semicolon: ";",
  Slash: "/",
};
const MODIFIERS: Record<string, string> = {
  control: "ctrl",
  ctrl: "ctrl",
  alt: "alt",
  option: "alt",
  shift: "shift",
  meta: MAC ? "cmd" : "win",
  controlormeta: MAC ? "cmd" : "ctrl",
};

/** `Shift+ArrowDown` as gpui writes it, `shift-down`. */
function keystroke(key: string) {
  const parts = key === "+" ? ["+"] : key.split(/\+(?=.)/);
  const last = parts.pop()!;
  const modifiers = parts.map((part) => {
    const known = MODIFIERS[part.toLowerCase()];
    if (!known) throw new Error(`no modifier ${part}`);
    return known;
  });
  // A capital letter is the letter with Shift, as the page's keyboard has it. In a shortcut it is only the key's name:
  // `Control+A` of a browser's test held no Shift.
  if (/^[A-Z]$/.test(last) && modifiers.length === 0) modifiers.push("shift");
  const code = /^(?:Key([A-Z])|Digit(\d))$/.exec(last);
  const name = (code?.[1] ?? code?.[2] ?? PLACES[last] ?? last).toLowerCase();
  return [...modifiers, KEYS[name] ?? name].join("-");
}

const line = (text: string) => JSON.stringify(text);

type Press = {
  key?: string;
  code?: string;
  isComposing?: boolean;
  repeat?: boolean;
  ctrlKey?: boolean;
  altKey?: boolean;
  shiftKey?: boolean;
  metaKey?: boolean;
};

type Upload = string | { name: string; mimeType?: string; buffer: Buffer };

/** The rows of a list or menu that chooses a value. */
const CHOICES = ["option", "menuitem", "menuitemcheckbox", "menuitemradio"];

/** The window an element is in. */
function top(node: Node) {
  let root = node;
  while (root.parent) root = root.parent;
  return root;
}

export class Keyboard {
  private readonly held = new Set<string>();
  private readonly places = new Set<string>();
  /** The other keys that are down: one pressed again repeats. */
  private readonly pressed = new Set<string>();

  constructor(private readonly page: Page) {}

  /** The modifiers that are down now, as the app hears of each change, with the places of those named by one. */
  private modifiers() {
    return this.page.request("modifiers", { held: this.mods, places: [...this.places] });
  }

  /** `ShiftLeft` is a modifier with a place. */
  private modifier(key: string, down: boolean) {
    const place = /^(Control|Shift|Alt|Meta)(?:Left|Right)$/.exec(key);
    if (place) this.places[down ? "add" : "delete"](key);
    return MODIFIERS[(place?.[1] ?? key).toLowerCase()];
  }

  async press(key: string, options: { delay?: number } = {}) {
    if (MODIFIERS[key.toLowerCase()]) {
      await this.down(key);
      return this.up(key);
    }
    const stroke = keystroke(key);
    const held = [...this.held].filter((modifier) => !stroke.split("-").slice(0, -1).includes(modifier));
    const whole = [...held, stroke].join("-");
    // The kit's driver sends Enter without its character, which a view takes for a key of an input method.
    if (/(^|-)enter$/.test(whole)) {
      await this.page.request("key", { key: whole });
      if (options.delay) await pause(options.delay);
      return this.page.request("key", { key: whole, up: true });
    }
    await this.page.input(`key ${whole}`);
    if (options.delay) await pause(options.delay);
  }

  async type(text: string, options: { delay?: number } = {}) {
    for (const char of text) {
      await this.page.input(`type ${line(char)}`);
      if (options.delay) await pause(options.delay);
    }
  }

  async insertText(text: string) {
    await this.page.request("insert", { text });
  }

  async down(key: string) {
    const modifier = this.modifier(key, true);
    if (modifier) {
      this.held.add(modifier);
      return this.modifiers();
    }
    await this.page.request("holding", { key: true });
    await this.page.request("key", { key: this.stroke(key), held: this.pressed.has(key) });
    this.pressed.add(key);
  }

  async up(key: string) {
    const modifier = this.modifier(key, false);
    if (modifier) {
      this.held.delete(modifier);
      return this.modifiers();
    }
    this.pressed.delete(key);
    await this.page.request("holding", { key: false });
    await this.page.request("key", { key: this.stroke(key), up: true });
  }

  private stroke(key: string) {
    return [...this.held, keystroke(key)].join("-");
  }

  /** What an input method shows of a text it has not committed, or with `commit` what it writes. */
  async compose(text: string, commit = false) {
    await this.page.request("compose", { text, commit });
  }

  get mods() {
    return [...this.held];
  }
}

/** What the driver says of a pointer past the window's edge. */
const PAST = /is outside the window/;

export class Mouse {
  private at = { x: 0, y: 0 };
  private held = false;
  private fingers: { lifted: boolean; rest: NodeJS.Timeout } | undefined;

  constructor(private readonly page: Page) {}

  private names(more: string[] = []) {
    return [...new Set([...this.page.keyboard.mods, ...more.map((one) => MODIFIERS[one.toLowerCase()])])];
  }

  private mods(more: string[] = []) {
    const mods = this.names(more);
    return mods.length ? ` mods=${mods.join(",")}` : "";
  }

  async move(x: number, y: number, options: { steps?: number } = {}) {
    const steps = options.steps ?? 1;
    const from = this.at;
    for (let step = 1; step <= steps; step++)
      await this.go(from.x + ((x - from.x) * step) / steps, from.y + ((y - from.y) * step) / steps);
    this.at = { x, y };
  }

  private async go(x: number, y: number) {
    try {
      await this.page.input(`move ${x} ${y}`);
    } catch (error) {
      if (!PAST.test(String(error))) throw error;
      // The system tells a window of the pointer past its edge only while a button is held.
      if (this.held) await this.page.request("outside", { at: [x, y], held: true });
    }
  }

  async down(options: { button?: string } = {}) {
    this.held = true;
    await this.page.input(`down ${this.at.x} ${this.at.y} ${options.button ?? "left"}${this.mods()}`);
  }

  async up(options: { button?: string } = {}) {
    this.held = false;
    const lift = (x: number, y: number) => this.page.input(`up ${x} ${y} ${options.button ?? "left"}${this.mods()}`);
    try {
      await lift(this.at.x, this.at.y);
    } catch (error) {
      if (!PAST.test(String(error))) throw error;
      await this.page.request("outside", { at: [this.at.x, this.at.y] });
      // The driver of the kit forgets the button where it can be.
      await lift(1, 1);
    }
  }

  async click(x: number, y: number, options: Click = {}, on?: { id?: unknown; box: unknown }) {
    this.at = { x, y };
    const rest = `${x} ${y} ${options.button ?? "left"}${this.mods(options.modifiers)}`;
    if ((options.clickCount ?? 1) < 2) return void (await this.page.input(`click ${rest}`, on));
    // Each press on its own, as Playwright sent them: the app draws what the first click opened before the second comes.
    await this.page.input(`move ${x} ${y}`, on);
    const held = this.names(options.modifiers);
    for (let count = 1; count <= options.clickCount!; count++)
      for (const down of [true, false])
        await this.page.request("press", { at: [x, y], button: options.button, held, count, down });
  }

  async dblclick(x: number, y: number) {
    await this.click(x, y, { clickCount: 2 });
  }

  /**
   * One event of two fingers on a trackpad. The first begins a gesture, one without a distance lifts the fingers, and so
   * does a rest; what comes between the two is what the scrolling had left.
   */
  async gesture(at: { x: number; y: number }, { deltaX = 0, deltaY = 0, deltaMode = 0, ...given }: Wheel) {
    const [x, y] = [given.clientX ?? at.x, given.clientY ?? at.y];
    const send = (phase: string, dx: number, dy: number) =>
      this.page.request("wheel", {
        x,
        y,
        dx,
        dy,
        phase,
        lines: deltaMode !== 0,
        ctrl: given.ctrlKey,
        shift: given.shiftKey,
      });
    const before = this.fingers;
    clearInterval(before?.rest);
    const lifts = !deltaX && !deltaY;
    const lifted = before?.lifted || lifts;
    // Only what the test lets pass is a rest: on a busy computer the window takes longer than that to tell its tree.
    let rested = 0;
    const rest = setInterval(() => {
      if (!this.page.app.busy) rested += 20;
      if (rested < 180) return;
      clearInterval(rest);
      this.fingers = undefined;
      if (!lifted) void send("ended", 0, 0).catch(() => {});
    }, 20);
    this.fingers = { lifted, rest };
    await send(lifts ? (before?.lifted ? "moved" : "ended") : before ? "moved" : "started", -deltaX, -deltaY);
  }

  /** The page's wheel: down is positive. */
  async wheel(dx: number, dy: number) {
    await this.page.input(`scroll ${this.at.x} ${this.at.y} ${-dx} ${-dy}`);
  }
}

type Wheel = {
  deltaX?: number;
  deltaY?: number;
  deltaMode?: number;
  ctrlKey?: boolean;
  shiftKey?: boolean;
  clientX?: number;
  clientY?: number;
};

type Find = (root: Node) => Node[];

abstract class Queries {
  protected abstract from(find: (scope: Node) => Node[], what: string): Locator;

  getByRole(role: string, options: RoleOptions = {}) {
    const { name, ...rest } = options;
    const told = Object.entries(rest).map(([key, value]) => `, ${key}: ${String(value)}`);
    return this.from(
      (scope) => byRole(scope, role, options),
      `getByRole(${line(role)}${name === undefined ? "" : `, name: ${String(name)}`}${told.join("")})`,
    );
  }

  getByText(text: Match, options: { exact?: boolean } = {}) {
    return this.from((scope) => byText(scope, text, options.exact), `getByText(${String(text)})`);
  }

  getByLabel(text: Match, options: { exact?: boolean } = {}) {
    return this.from(
      (scope) => {
        const named = [...scope.within()].filter(
          (node) => node.raw.label !== undefined && matches(node.raw.label, text, options.exact),
        );
        // The app names a button by the words on it, which are no label to a page.
        const labelled = named.filter((node) => node.text.trim() !== node.raw.label!.trim());
        return labelled.length ? labelled : named;
      },
      `getByLabel(${String(text)})`,
    );
  }

  getByPlaceholder(text: Match, options: { exact?: boolean } = {}) {
    return this.from(
      (scope) =>
        [...scope.within()].filter(
          (node) => node.placeholder !== undefined && matches(node.placeholder, text, options.exact),
        ),
      `getByPlaceholder(${String(text)})`,
    );
  }

  getByTitle(text: Match, options: { exact?: boolean } = {}) {
    // A title is what an element says beside its name, or its name when it has no other.
    return this.from(
      (scope) =>
        [...scope.within()].filter(({ raw }) =>
          [raw.label, raw.description, raw.data?.title].some(
            (said) => said !== undefined && matches(said, text, options.exact),
          ),
        ),
      `getByTitle(${String(text)})`,
    );
  }

  getByAltText(text: Match, options: { exact?: boolean } = {}) {
    return this.from(
      (scope) => byRole(scope, "img", { name: text, exact: options.exact }),
      `getByAltText(${String(text)})`,
    );
  }

  getByTestId(id: Match) {
    return this.from(
      (scope) =>
        typeof id === "string"
          ? select(scope, `[data-testid=${line(id)}]`)
          : [...scope.within()].filter((node) => matches(node.attribute("data-testid") ?? "", id)),
      `getByTestId(${String(id)})`,
    );
  }

  locator(selector: string | Locator, options: Filter = {}): Locator {
    const found =
      typeof selector === "string"
        ? this.from((scope) => select(scope, selector), `locator(${line(selector)})`)
        : this.from((scope) => selector.find(scope), selector.what);
    return Object.keys(options).length ? found.filter(options) : found;
  }

  frameLocator(selector: string): Locator {
    throw new Unsupported(`a frame of the page (${selector}) is a system web view in the app`);
  }
}

export class Locator extends Queries {
  constructor(
    readonly owner: Page,
    readonly find: Find,
    readonly what: string,
  ) {
    super();
  }

  toString() {
    return this.what;
  }

  page() {
    return this.owner;
  }

  protected from(find: Find, what: string) {
    return new Locator(
      this.owner,
      (root) => {
        const scopes = this.find(root);
        const found = new Set(scopes.flatMap(find));
        return scopes.length > 1 ? [...root.within()].filter((node) => found.has(node)) : [...found];
      },
      `${this.what}.${what}`,
    );
  }

  private also(change: (nodes: Node[], root: Node) => Node[], what: string) {
    return new Locator(this.owner, (root) => change(this.find(root), root), `${this.what}.${what}`);
  }

  filter(options: Filter) {
    return this.also(
      (nodes) =>
        nodes.filter(
          (node) =>
            (options.hasText === undefined || containsText(node, options.hasText)) &&
            (options.hasNotText === undefined || !containsText(node, options.hasNotText)) &&
            (options.has === undefined || options.has.find(node).length > 0) &&
            (options.hasNot === undefined || options.hasNot.find(node).length === 0) &&
            (options.visible === undefined || node.visible === options.visible),
        ),
      `filter(${JSON.stringify({ ...options, has: options.has?.what, hasNot: options.hasNot?.what, hasText: options.hasText && String(options.hasText) })})`,
    );
  }

  first() {
    return this.also((nodes) => nodes.slice(0, 1), "first()");
  }

  last() {
    return this.also((nodes) => nodes.slice(-1), "last()");
  }

  nth(at: number) {
    return this.also((nodes) => (at < 0 ? nodes.slice(at).slice(0, 1) : nodes.slice(at, at + 1)), `nth(${at})`);
  }

  and(other: Locator) {
    return this.also((nodes, root) => {
      const others = new Set(other.find(root));
      return nodes.filter((node) => others.has(node));
    }, `and(${other.what})`);
  }

  or(other: Locator) {
    return this.also((nodes, root) => {
      const both = new Set([...nodes, ...other.find(root)]);
      return [...root.within()].filter((node) => both.has(node));
    }, `or(${other.what})`);
  }

  async nodes(): Promise<Node[]> {
    return this.find(await this.owner.tree());
  }

  /** The one element it names; several are an error, as Playwright has it. */
  async one(): Promise<Node | null> {
    const nodes = await this.nodes();
    if (nodes.length > 1) throw new Error(`strict mode violation: ${this.what} resolved to ${nodes.length} elements`);
    return nodes[0] ?? null;
  }

  private async ready(options: Timeout, wanted: (node: Node) => string | null): Promise<Node> {
    const until = Date.now() + (options.timeout ?? this.owner.patience);
    for (let last = "no such element"; ;) {
      const node = await this.one();
      const missing = node ? wanted(node) : "no such element";
      if (node && missing === null) return node;
      last = missing ?? last;
      if (Date.now() > until) throw new Error(`${this.what}: ${last}\n\n${await this.owner.outline()}`);
      await pause(60);
    }
  }

  /** The point of it to press, scrolled into view and at rest. */
  private async point(options: Click): Promise<{ x: number; y: number; on: Node["raw"] }> {
    const until = Date.now() + (options.timeout ?? this.owner.patience);
    let before = "";
    for (;;) {
      const node = await this.ready({ timeout: Math.max(0, until - Date.now()) }, (node) =>
        // A closed select's choice is not drawn, so there is nothing to press until the list is open. A plain text is
        // not disabled with what it stands in, only an element with a role is, as Playwright has it.
        !node.visible || node.choice !== undefined
          ? "it is not visible"
          : options.force || !node.disabled || !node.role
            ? null
            : "it is disabled",
      );
      const shows = node.visibleBox;
      const box = String(node.raw.box);
      // A dialog on its way out still takes the clicks: Playwright waited until nothing lay over the element.
      if (!options.force && [...top(node).within()].some((other) => other.raw.data?.closing !== undefined)) {
        if (Date.now() > until) throw new Error(`${this.what}: a closing dialog lies over it`);
        await pause(30);
        continue;
      }
      if (!shows) {
        if (Date.now() > until)
          throw new Error(`${this.what}: it cannot be scrolled into view\n\n${await this.owner.outline()}`);
        // A menu's first frame may not have its place yet: only what rests out of view is scrolled to.
        if (box === before) await this.owner.reveal(node);
      } else if (box === before || options.force) {
        if (options.position)
          return { x: node.raw.box[0] + options.position.x, y: node.raw.box[1] + options.position.y, on: node.raw };
        return { x: shows[0] + shows[2] / 2, y: shows[1] + shows[3] / 2, on: node.raw };
      }
      before = box;
      // At rest over two frames, as Playwright asks: two looks right after one another see the same frame.
      await pause(40);
    }
  }

  async click(options: Click = {}) {
    for (const until = Date.now() + (options.timeout ?? this.owner.patience); ;) {
      const { x, y, on } = await this.point(options);
      if (options.trial) return;
      try {
        // A list may take its new order between the look and the press; Playwright pressed again then too.
        return await this.owner.mouse.click(x, y, options, options.force ? undefined : on);
      } catch (error) {
        if (!/it moved/.test(String(error)) || Date.now() > until) throw error;
      }
    }
  }

  async dblclick(options: Click = {}) {
    await this.click({ ...options, clickCount: 2 });
  }

  async hover(options: Click = {}) {
    for (const until = Date.now() + (options.timeout ?? this.owner.patience); ;) {
      const { x, y, on } = await this.point({ ...options, force: true });
      await this.owner.mouse.move(x, y);
      // It may have moved between the look and the pointer, as a menu's entries do when one more comes: Playwright saw
      // that the pointer was over something else, and tried again.
      const now = (await this.nodes().catch(() => []))[0];
      if (!now || String(now.raw.box) === String(on.box) || Date.now() > until) return;
      const [left, top, width, height] = now.raw.box;
      if (x >= left && x < left + width && y >= top && y < top + height) return;
    }
  }

  async focus(options: Timeout = {}) {
    await this.give(options, (node) => node);
  }

  /** Gives the focus to what `taking` finds in it. A frame between the look and the request may renumber the elements. */
  private async give(options: Timeout, taking: (node: Node) => Node | undefined) {
    const until = Date.now() + (options.timeout ?? this.owner.patience);
    for (;;) {
      const node = taking(await this.ready(options, () => null));
      if (!node) throw new Error(`${this.what} does not take the focus`);
      try {
        return await this.owner.request("focus", { node: node.index });
      } catch (error) {
        if (!node.raw.focusable || Date.now() > until || !/does not take the focus/.test(String(error))) throw error;
        await pause(30);
      }
    }
  }

  /** Escape would do more than that: it closes the page or the dialog the field is in. */
  async blur(options: Timeout = {}) {
    const node = await this.ready(options, () => null);
    if (node.raw.focused || [...node.within()].some((inner) => inner.raw.focused)) await this.owner.request("blur");
  }

  async press(key: string, options: Timeout & { delay?: number } = {}) {
    const node = await this.ready(options, () => null);
    if (!node.raw.focused && ![...node.within()].some((inner) => inner.raw.focused)) await this.focusIn(options);
    await this.owner.keyboard.press(key, options);
  }

  private async focusIn(options: Timeout) {
    await this.give(options, (node) =>
      node.raw.focusable ? node : [...node.within()].find((inner) => inner.raw.focusable),
    );
  }

  async pressSequentially(text: string, options: Timeout & { delay?: number } = {}) {
    await this.focusIn(options);
    await this.owner.keyboard.type(text, options);
  }

  async type(text: string, options: Timeout & { delay?: number } = {}) {
    await this.pressSequentially(text, options);
  }

  async fill(text: string, options: Timeout = {}) {
    await this.ready(options, (node) =>
      !node.visible ? "it is not visible" : node.disabled ? "it is disabled" : null,
    );
    await this.focusIn(options);
    await this.owner.keyboard.press("ControlOrMeta+a");
    if (text) await this.owner.request("insert", { text });
    else await this.owner.keyboard.press("Backspace");
  }

  async selectText(options: Timeout = {}) {
    await this.focusIn(options);
    await this.owner.keyboard.press("ControlOrMeta+a");
  }

  async clear(options: Timeout = {}) {
    await this.fill("", options);
  }

  async check(options: Click = {}) {
    await this.setChecked(true, options);
  }

  async uncheck(options: Click = {}) {
    await this.setChecked(false, options);
  }

  async setChecked(on: boolean, options: Click = {}) {
    const node = await this.ready(options, () => null);
    if ((node.checked === "true") !== on) await this.click(options);
  }

  /** Opens the select and presses the option of that value or name, as a person does. */
  async selectOption(
    wanted: string | { value?: string; label?: string; index?: number } | null,
    options: Timeout = {},
  ) {
    const { value, label, index } = typeof wanted === "string" ? { value: wanted, label: wanted } : (wanted ?? {});
    const open = async () => (await this.ready(options, () => null)).raw.expanded;
    const choices = new Locator(
      this.owner,
      (root) => {
        const all = [...root.within()].filter((node) => node.raw.role && CHOICES.includes(node.role) && node.visible);
        if (index !== undefined) return all.slice(index, index + 1);
        const same = all.filter((node) => value !== undefined && node.raw.data?.value === value);
        return same.length ? same : all.filter((node) => label !== undefined && node.name === label);
      },
      `${this.what} option ${JSON.stringify(wanted)}`,
    );
    const until = Date.now() + (options.timeout ?? this.owner.patience);
    for (;;) {
      if (!(await open())) await this.click(options);
      const left = until - Date.now();
      try {
        await choices.click({ ...options, timeout: Math.max(0, Math.min(left, 3000)) });
        break;
      } catch (error) {
        // What came above the control meanwhile may have pushed it out of the window with its list, which a page's own
        // `select` never needed open: it is opened again where it stands now.
        if (left <= 0 || !/cannot be scrolled into view/.test(String(error))) throw error;
        await this.owner.keyboard.press("Escape");
      }
    }
    while ((await this.one())?.raw.expanded) {
      if (Date.now() > until) throw new Error(`${this.what} stayed open\n\n${await this.owner.outline()}`);
      await pause(30);
    }
    return [value ?? ""];
  }

  async dragTo(target: Locator) {
    const from = await this.point({});
    const to = await target.point({});
    await this.owner.input(`drag ${from.x} ${from.y} to ${to.x} ${to.y}`);
  }

  async scrollIntoViewIfNeeded(options: Timeout = {}) {
    await this.point({ ...options, force: true });
  }

  async count() {
    return (await this.nodes()).length;
  }

  async all() {
    return (await this.nodes()).map((_, at) => this.nth(at));
  }

  async isVisible() {
    return (await this.one())?.visible ?? false;
  }

  async isHidden() {
    return !(await this.isVisible());
  }

  async isEnabled(options: Timeout = {}) {
    return !(await this.ready(options, () => null)).disabled;
  }

  async isDisabled(options: Timeout = {}) {
    return !(await this.isEnabled(options));
  }

  async isChecked(options: Timeout = {}) {
    return (await this.ready(options, () => null)).checked === "true";
  }

  async textContent(options: Timeout = {}) {
    return (await this.ready(options, () => null)).text;
  }

  async innerText(options: Timeout = {}) {
    return (await this.ready(options, () => null)).inner;
  }

  async allTextContents() {
    return (await this.nodes()).map((node) => node.text);
  }

  async allInnerTexts() {
    return (await this.nodes()).map((node) => node.inner);
  }

  async inputValue(options: Timeout = {}) {
    return (await this.ready(options, () => null)).value;
  }

  async getAttribute(name: string, options: Timeout = {}) {
    return (await this.ready(options, () => null)).attribute(name);
  }

  async boundingBox(options: Timeout = {}) {
    const [x, y, width, height] = (await this.ready(options, () => null)).raw.box;
    return { x, y, width, height };
  }

  /** Everything it is made of, for a test that looks for what must not be there. */
  innerHTML() {
    return this.ariaSnapshot();
  }

  async ariaSnapshot() {
    return outline(await this.ready({}, () => null));
  }

  async screenshot(options: { path?: string } = {}) {
    return this.owner.screenshot(options);
  }

  async waitFor(options: Timeout & { state?: "visible" | "hidden" | "attached" | "detached" } = {}) {
    const state = options.state ?? "visible";
    const until = Date.now() + (options.timeout ?? this.owner.patience);
    for (;;) {
      const node = await this.one();
      if (
        state === "visible" ? node?.visible : state === "attached" ? node : state === "hidden" ? !node?.visible : !node
      )
        return;
      if (Date.now() > until) throw new Error(`${this.what} did not become ${state}\n\n${await this.owner.outline()}`);
      await pause(60);
    }
  }

  async evaluate(script: unknown, arg?: unknown) {
    const { index } = await this.ready({}, () => null);
    return run(
      this.owner,
      script,
      (root) => this.find(root).find((node) => node.index === index) ?? this.find(root)[0],
      arg,
    );
  }

  /** What to ask later whether it is still there. The view that draws it is what lives on in the app: an id of its own. */
  async elementHandle(options: Timeout = {}) {
    let node: Node | null = await this.ready(options, () => null);
    while (node && !/^view-\d+$/.test(node.raw.id ?? "")) node = node.parent;
    if (!node) throw new Unsupported(`${this.what}.elementHandle: no view draws it`);
    const id = node.raw.id!;
    return {
      evaluate: async (script: (element: { isConnected: boolean }) => unknown) => {
        const tree = await this.owner.tree();
        return script({ isConnected: [...tree.within()].some((other) => other.raw.id === id) });
      },
    };
  }

  evaluateAll(script: unknown, arg?: unknown) {
    return run(this.owner, script, (root) => this.find(root), arg);
  }

  async dispatchEvent(type: string, init: Wheel & Press = {}) {
    if (type === "click") return this.click();
    if (type === "contextmenu") return this.click({ button: "right" });
    if (type === "wheel") {
      const node = await this.ready({}, () => null);
      const [x, y, width, height] = node.visibleBox ?? node.raw.box;
      // The page's event went to its element wherever it said the pointer was.
      const inside = (at: number | undefined, from: number, size: number) =>
        at !== undefined && at >= from && at < from + size ? at : from + size / 2;
      const at = { clientX: inside(init.clientX, x, width), clientY: inside(init.clientY, y, height) };
      return this.owner.mouse.gesture({ x: at.clientX, y: at.clientY }, { ...init, ...at });
    }
    if ((type === "keydown" || type === "keyup") && (init.key ?? init.code)) {
      await this.focusIn({});
      // The system's input method keeps a key without a character, such as Enter, while it composes.
      if (init.isComposing && (init.key ?? "").length > 1) return;
      const held = [init.ctrlKey && "ctrl", init.altKey && "alt", init.shiftKey && "shift", init.metaKey && "cmd"];
      const key = [...held.filter(Boolean), keystroke(init.code ?? init.key ?? "")].join("-");
      const typed = init.code && init.key?.length === 1 ? { typed: init.key } : {};
      const how = { up: type === "keyup", held: !!init.repeat, composing: !!init.isComposing };
      return this.owner.request("key", { key, ...how, ...typed });
    }
    throw new Unsupported(`${this.what}.dispatchEvent(${type}): the app has no DOM events`);
  }

  /** Presses what opens the system's chooser, which answers with these files. */
  async setInputFiles(files: Upload | Upload[]) {
    const folder = mkdtempSync(join(tmpdir(), "ade-files-"));
    const paths = [files].flat().map((file) => {
      if (typeof file === "string") return resolve(file);
      const path = join(folder, file.name);
      writeFileSync(path, file.buffer);
      return path;
    });
    await this.owner.request("choose", { paths });
    const menu = await this.getAttribute("data-chooser");
    await this.click();
    // The composer's chooser is an item of its add menu.
    if (menu) await this.owner.getByRole("menuitem", { name: menu, exact: true }).click();
  }
}

export class Page extends Queries {
  readonly keyboard = new Keyboard(this);
  readonly mouse = new Mouse(this);
  patience = PATIENCE;

  constructor(
    readonly app: App,
    readonly label = "main",
  ) {
    super();
  }

  protected from(find: Find, what: string) {
    return new Locator(this, find, what);
  }

  request<T>(op: string, fields: Record<string, unknown> = {}) {
    return this.app.request<T>(op, { window: this.label, ...fields });
  }

  /** `on` is what the command is for: it fails when that is no longer where it was. */
  async input(command: string, on?: { id?: unknown; box: unknown }) {
    await this.request("input", { line: command, ...(on && { on: { id: on.id ?? null, box: on.box } }) });
  }

  async tree() {
    dialogs.clear();
    const tree = read(await this.request<Shown>("tree"));
    for (const name of dialogs) {
      const folder = `${process.env.ADE_OVERFLOW}.pictures`;
      const path = join(folder, `${name.replaceAll(/[^\w ]/g, "_").slice(0, 80)}.png`);
      if (existsSync(path)) continue;
      mkdirSync(folder, { recursive: true });
      await pause(300);
      await this.input(`screenshot ${line(path)}`).catch(() => {});
    }
    return tree;
  }

  /** Everything the window says of itself, for a search of what must not show. */
  content() {
    return this.outline();
  }

  async outline() {
    return outline(
      await this.tree().catch(
        () =>
          new Node({ parent: null, box: [0, 0, 0, 0], clip: [0, 0, 0, 0], text: "the app closed" }, -1, {
            size: [0, 0],
            title: "",
            active: false,
            scale: 1,
            nodes: [],
          }),
      ),
    );
  }

  /** Turns the wheel over what clips `node`, toward it. */
  async reveal(node: Node) {
    const { box, clip } = node.raw;
    const [width, height] = node.shown.size;
    // The place it is cut by may itself be scrolled away: then what holds that comes first.
    let area = [...clip];
    for (let outer = node.parent; outer && (area[2] <= 0 || area[3] <= 0); outer = outer.parent)
      area = [...outer.raw.clip];
    const x = Math.min(Math.max(area[0] + area[2] / 2, 1), width - 1);
    const y = Math.min(Math.max(area[1] + area[3] / 2, 1), height - 1);
    const along = (start: number, size: number, from: number, room: number) =>
      start < from
        ? start - from - 8
        : start + Math.min(size, room) > from + room
          ? start + Math.min(size, room) - from - room + 8
          : 0;
    await this.input(
      `scroll ${x} ${y} ${-along(box[0], box[2], area[0], area[2])} ${-along(box[1], box[3], area[1], area[3])}`,
    );
  }

  invoke<T = unknown>(command: string, args: Record<string, unknown> = {}) {
    return this.request<T>("invoke", { command, args });
  }

  /** What the page kept in `localStorage`. */
  storage(key: string, value?: string | false) {
    return this.request<string | null>("storage", { key, value });
  }

  /** Drops files of the system at a point of the window. */
  async dropFiles(at: { x: number; y: number }, paths: string[]) {
    await this.request("files", { at: [at.x, at.y], paths });
  }

  /** Holds files of the system over a point of the window; without files the drag leaves it. */
  async dragFiles(at: { x: number; y: number }, paths: string[]) {
    await this.request("files", { at: [at.x, at.y], paths, drag: true });
  }

  clipboard(text?: string) {
    return this.request<string | null>("clipboard", { text });
  }

  /** Copies a file as the system's file manager does, or the picture in it. */
  copyFile(path: string, as: "file" | "image" = "file") {
    return this.request("clipboard", { [as]: path });
  }

  async show(route: string) {
    await this.request("page", { page: route });
  }

  async title() {
    return (await this.tree()).shown.title;
  }

  async screenshot(options: { path?: string } = {}) {
    if (!options.path) throw new Unsupported("a screenshot of the app needs a path");
    await this.input(`screenshot ${line(options.path)}`);
    return Buffer.alloc(0);
  }

  viewportSize() {
    throw new Unsupported("ask setViewportSize");
  }

  async setViewportSize({ width, height }: { width: number; height: number }) {
    await this.input(`resize ${width} ${height}`);
    // The system resizes the window in its own time; one that may not be so small stays larger.
    for (let turn = 0; turn < 40; turn++) {
      const [wide, high] = (await this.tree()).shown.size;
      if (Math.abs(wide - width) < 1 && Math.abs(high - height) < 1) return;
      await pause(50);
    }
  }

  /** What the system asks for; what is left out stays as it was said last. */
  async emulateMedia(media: {
    colorScheme?: "light" | "dark" | null;
    reducedMotion?: "reduce" | "no-preference" | null;
    contrast?: "more" | "no-preference" | null;
    forcedColors?: "active" | "none" | null;
  }) {
    if (media.forcedColors) throw new Unsupported("the app has no forced colors: they are a browser's");
    await this.request("media", {
      dark: media.colorScheme ? media.colorScheme === "dark" : undefined,
      reducedMotion: media.reducedMotion ? media.reducedMotion === "reduce" : undefined,
      contrast: media.contrast ? media.contrast === "more" : undefined,
    });
  }

  /** The window as it is drawn now. */
  async picture() {
    const folder = mkdtempSync(join(tmpdir(), "ade-picture-"));
    try {
      const path = join(folder, "window.png");
      await this.input(`screenshot ${line(path)}`);
      return new Picture(readFileSync(path), (await this.tree()).shown.size[0]);
    } finally {
      rmSync(folder, { recursive: true, force: true });
    }
  }

  waitForTimeout(ms: number) {
    return pause(ms);
  }

  async waitForSelector(
    selector: string,
    options: Timeout & { state?: "visible" | "hidden" | "attached" | "detached" } = {},
  ) {
    await this.locator(selector).waitFor(options);
  }

  async bringToFront() {
    await this.request("raise");
  }

  /** The main window's view starts anew, from what the app stored. */
  async reload() {
    await this.request("reload");
  }

  isClosed() {
    return this.app.ended;
  }

  setDefaultTimeout(ms: number) {
    this.patience = ms;
  }

  // What the page told of itself has no counterpart: the app's errors are in its output.
  on() {
    return this;
  }

  off() {
    return this;
  }

  once() {
    return this;
  }

  window(label: string) {
    return new Page(this.app, label);
  }

  /** What the window's close button does. */
  async press() {
    await this.request("close");
  }

  /** The windows of the app, the main one first. */
  async windows() {
    return (await this.app.request<string[]>("windows")).map((label) => new Page(this.app, label));
  }

  evaluate(script: unknown, arg?: unknown) {
    return run(this, script, null, arg);
  }

  evaluateHandle(): Promise<never> {
    return Promise.reject(new Unsupported("page.evaluateHandle: the app keeps nothing for a script"));
  }

  async waitForFunction(script: unknown, arg?: unknown, options: Timeout = {}) {
    const until = Date.now() + (options.timeout ?? this.patience);
    while (!(await this.evaluate(script, arg))) {
      if (Date.now() > until) throw new Error(`the window did not come to what ${String(script)} waits for`);
      await pause(60);
    }
  }

  addInitScript(): Promise<never> {
    return Promise.reject(new Unsupported("page.addInitScript: the app runs no scripts"));
  }

  /** Only what the tests size the window with. */
  context() {
    const send = async (method: string, given: { width?: number; height?: number } = {}) => {
      if (method === "Emulation.setDeviceMetricsOverride" && given.width && given.height)
        return this.setViewportSize({ width: given.width, height: given.height });
      throw new Unsupported(`page.context: the app has no browser for ${method}`);
    };
    const unsupported = () => {
      throw new Unsupported("page.context: the app has no browser");
    };
    return new Proxy({} as { newCDPSession: () => Promise<{ send: typeof send; detach: () => Promise<void> }> }, {
      get: (_, name) => (name === "newCDPSession" ? async () => ({ send, detach: async () => {} }) : unsupported()),
    });
  }

  url(): never {
    throw new Unsupported("page.url: the app has no address");
  }
}
