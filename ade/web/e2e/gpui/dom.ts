// What a script of the tests can ask a page, answered from the native app's window: `page.evaluate` runs the script here,
// over stand-ins for `document`, its elements and `localStorage`. What the app cannot tell throws `Unsupported`.
import type { Page } from "./page";
import { type Node, outline, select, Unsupported } from "./tree";

type Doing = () => Promise<unknown>;

/** What is marked in a text, as the page's `CSS.highlights` had it. */
class Highlight {
  constructor(
    private readonly look: Look,
    private readonly node: Node,
  ) {}

  toString() {
    return this.node.raw.data?.said ?? "";
  }
  get startContainer() {
    return { parentElement: this.look.element(this.node.parent!) };
  }
  getBoundingClientRect() {
    return this.look.element(this.node).getBoundingClientRect();
  }
}

/** One script's look at the window. What it changes is done in the app before its result comes back. */
class Look {
  readonly elements = new Map<Node, Element>();
  readonly done: Promise<unknown>[] = [];
  private last: Promise<unknown> = Promise.resolve();

  constructor(
    readonly page: Page,
    public root: Node,
  ) {}

  element(node: Node): Element {
    let element = this.elements.get(node);
    if (!element) this.elements.set(node, (element = new Element(this, node)));
    return element;
  }

  do(what: Doing) {
    this.last = this.last.then(what);
    this.done.push(this.last);
  }
}

const strict = <T extends object>(what: string, value: T): T =>
  new Proxy(value, {
    get(target, name) {
      if (name in target || typeof name === "symbol" || name === "then" || name === "toJSON")
        return Reflect.get(target, name, target);
      throw new Unsupported(`the app has nothing to say for ${what}.${name}`);
    },
    set: (target, name, value) => Reflect.set(target, name, value, target),
  });

export class Element {
  readonly nodeType = 1;
  readonly isConnected = true;
  readonly dataset: Record<string, string | undefined>;
  readonly classList;

  constructor(
    private readonly look: Look,
    readonly node: Node,
  ) {
    this.dataset = Object.fromEntries(
      Object.entries(node.raw.data ?? {}).map(([name, value]) => [
        name.replace(/-(\w)/g, (_, letter: string) => letter.toUpperCase()),
        value,
      ]),
    );
    const classes = (node.raw.data?.class ?? node.raw.id ?? "").split(" ");
    this.classList = { contains: (name: string) => classes.includes(name) };
    return strict("an element", this);
  }

  get id() {
    return this.node.raw.id ?? "";
  }
  get className() {
    return this.node.raw.data?.class ?? "";
  }
  get textContent() {
    return this.node.text;
  }
  get innerText() {
    return this.node.inner;
  }
  get value() {
    return this.node.raw.value ?? "";
  }
  /** Of a picture's own pixels, 0 while it has none. */
  get naturalWidth() {
    return Number(this.getAttribute("natural-width") ?? 0);
  }
  get disabled() {
    return this.node.disabled;
  }
  get checked() {
    return this.node.checked === "true";
  }
  get ariaLabel() {
    return this.getAttribute("aria-label");
  }
  get title() {
    return this.getAttribute("title") ?? "";
  }
  get tagName() {
    const roles: Record<string, string> = { textbox: "TEXTAREA", button: "BUTTON", link: "A", img: "IMG" };
    return roles[this.node.role] ?? "DIV";
  }
  get children() {
    return this.node.children.filter((child) => child.raw.text === undefined).map((child) => this.look.element(child));
  }
  get childElementCount() {
    return this.children.length;
  }
  get firstElementChild() {
    return this.children[0] ?? null;
  }
  get lastElementChild() {
    return this.children.at(-1) ?? null;
  }
  get parentElement() {
    return this.node.parent ? this.look.element(this.node.parent) : null;
  }
  get nextElementSibling() {
    const among = this.parentElement?.children ?? [];
    return among[among.indexOf(this) + 1] ?? null;
  }
  get previousElementSibling() {
    const among = this.parentElement?.children ?? [];
    return among[among.indexOf(this) - 1] ?? null;
  }

  /** What the page wrote on its root element, where the app has a look for all of it. */
  get style() {
    const variables = this.node.index < 0 ? this.node.shown.look?.variables : undefined;
    if (!variables) throw new Unsupported("the app has no styles of an element: compare what it draws");
    return strict("a style", {
      getPropertyValue: (name: string) => variables[name] ?? "",
      fontSize: variables["font-size"],
    });
  }

  /** All it says, for a test that looks for what must not be there. */
  get outerHTML() {
    return outline(this.node);
  }

  getAttribute(name: string) {
    return this.node.attribute(name);
  }
  hasAttribute(name: string) {
    return this.getAttribute(name) !== null;
  }
  querySelector(selector: string) {
    return this.querySelectorAll(selector)[0] ?? null;
  }
  querySelectorAll(selector: string) {
    return select(this.node, selector).map((node) => this.look.element(node));
  }
  matches(selector: string) {
    return select(this.look.root, selector).includes(this.node);
  }
  closest(selector: string) {
    const found = new Set(select(this.look.root, selector));
    for (let node: Node | null = this.node; node; node = node.parent)
      if (found.has(node)) return this.look.element(node);
    return null;
  }
  contains(other: Element | null) {
    for (let node: Node | null = other?.node ?? null; node; node = node.parent) if (node === this.node) return true;
    return false;
  }
  checkVisibility() {
    return this.node.visible;
  }

  getBoundingClientRect() {
    const [x, y, width, height] = this.node.raw.box;
    const box = { x, y, width, height, left: x, top: y, right: x + width, bottom: y + height };
    return Object.defineProperty(box, "toJSON", { value: () => ({ ...box }) }) as typeof box & { toJSON(): typeof box };
  }
  getClientRects() {
    return this.node.visible ? [this.getBoundingClientRect()] : [];
  }
  get offsetWidth() {
    return Math.round(this.node.raw.box[2]);
  }
  get offsetHeight() {
    return Math.round(this.node.raw.box[3]);
  }
  get clientWidth() {
    return this.offsetWidth;
  }
  get clientHeight() {
    return this.offsetHeight;
  }
  get scrollWidth() {
    return Math.round(this.node.raw.box[2] + (this.node.scroll?.[2] ?? 0));
  }
  get scrollHeight() {
    return Math.round(this.node.raw.box[3] + (this.node.scroll?.[3] ?? 0));
  }
  get scrollLeft() {
    return (this.node.scroll?.[0] ?? 0) + 0;
  }
  get scrollTop() {
    return (this.node.scroll?.[1] ?? 0) + 0;
  }
  set scrollLeft(left: number) {
    this.scrollTo({ left });
  }
  set scrollTop(top: number) {
    this.scrollTo({ top });
  }
  scrollTo(to: { left?: number; top?: number } | number, down?: number) {
    const { left = this.scrollLeft, top = this.scrollTop } = typeof to === "number" ? { left: to, top: down } : to;
    this.scrollBy({ left: left - this.scrollLeft, top: top - this.scrollTop });
  }
  scrollBy({ left = 0, top = 0 }: { left?: number; top?: number }) {
    const box = this.node.visibleBox;
    if (!box) return;
    this.look.do(() => this.look.page.input(`scroll ${box[0] + box[2] / 2} ${box[1] + box[3] / 2} ${-left} ${-top}`));
  }
  scrollIntoView() {
    this.look.do(() => this.look.page.reveal(this.node));
  }

  focus() {
    this.look.do(() => this.look.page.request("focus", { node: this.node.index }));
  }
  blur() {
    this.look.do(() => this.look.page.request("blur"));
  }
  /** As the keyboard chooses a text: from the start of the field, letter by letter. */
  setSelectionRange(start: number, end: number) {
    const press = (key: string, times = 1) => {
      for (let time = 0; time < times; time++) this.look.do(() => this.look.page.input(`key ${key}`));
    };
    this.focus();
    press(process.platform === "darwin" ? "cmd-up" : "ctrl-home");
    press("right", start);
    press("shift-right", end - start);
  }
  click() {
    const box = this.node.visibleBox;
    if (!box) throw new Unsupported("a click on what does not show");
    this.look.do(() => this.look.page.input(`click ${box[0] + box[2] / 2} ${box[1] + box[3] / 2} left`));
  }
}

let running = 0;
let kept: [string, PropertyDescriptor | undefined][] = [];

function install(globals: Record<string, unknown>) {
  const before: typeof kept = [];
  for (const [name, value] of Object.entries(globals)) {
    before.push([name, Object.getOwnPropertyDescriptor(globalThis, name)]);
    Object.defineProperty(globalThis, name, { value, configurable: true, writable: true });
  }
  if (!running++) kept = before;
}

function uninstall() {
  if (--running) return;
  for (const [name, value] of kept) {
    if (value) Object.defineProperty(globalThis, name, value);
    else Reflect.deleteProperty(globalThis, name);
  }
}

/** Runs a script of a test with the stand-ins of the page in place. `subject` picks what it is given first. */
export async function run(
  page: Page,
  script: unknown,
  subject: ((root: Node) => Node | Node[]) | null,
  arg: unknown,
): Promise<unknown> {
  if (typeof script !== "function") throw new Unsupported("a script given as text");
  const look = new Look(page, await page.tree());
  const stored = await page.request<Record<string, string>>("stored");
  const { size, active, title, scale } = look.root.shown;
  // As the page's: what is stored are its own properties, so a script can list them and write them out.
  const localStorage = Object.assign(Object.create(null) as Record<string, unknown>, stored);
  const methods = {
    getItem: (key: string) => stored[key] ?? null,
    setItem(key: string, value: string) {
      localStorage[key] = stored[key] = String(value);
      look.do(() => page.storage(key, String(value)));
    },
    removeItem(key: string) {
      delete stored[key];
      delete localStorage[key];
      look.do(() => page.storage(key, false));
    },
    clear() {
      for (const key of Object.keys(stored)) this.removeItem(key);
    },
    key: (at: number) => Object.keys(stored)[at] ?? null,
    get length() {
      return Object.keys(stored).length;
    },
  };
  Object.setPrototypeOf(localStorage, methods);
  const focused = () => [...look.root.within()].findLast((node) => node.raw.focused) ?? look.root;
  const document = strict("document", {
    body: look.element(look.root),
    documentElement: look.element(look.root),
    title,
    visibilityState: "visible",
    readyState: "complete",
    hasFocus: () => active,
    fonts: { ready: Promise.resolve() },
    get activeElement() {
      return look.element(focused());
    },
    querySelector: (selector: string) => look.element(look.root).querySelector(selector),
    querySelectorAll: (selector: string) => look.element(look.root).querySelectorAll(selector),
    getElementById: (id: string) => look.element(look.root).querySelector(`#${id}`),
    elementFromPoint(x: number, y: number) {
      // A box that has no role, no words and no name is a layer the app lays out with: it takes no press.
      const told = ({ raw }: Node) => raw.role !== undefined || raw.text !== undefined || raw.data !== undefined;
      const over = [...look.root.within()]
        .filter(told)
        .filter(
          ({ visibleBox: box }) => box && x >= box[0] && x < box[0] + box[2] && y >= box[1] && y < box[1] + box[3],
        );
      return over.length ? look.element(over.at(-1)!) : null;
    },
  });
  const highlights = {
    get(name: string) {
      const found = select(look.root, `[data-highlight=${JSON.stringify(name)}]`);
      return found.length ? new Set(found.map((node) => new Highlight(look, node))) : undefined;
    },
  };
  // A page got a command's error as the text itself.
  const internals = {
    invoke: (command: string, args?: Record<string, unknown>) =>
      page.invoke(command, args).catch((error: unknown) => {
        throw error instanceof Error ? error.message : error;
      }),
  };
  const globals: Record<string, unknown> = {
    localStorage,
    // The app keeps nothing for one session of a page.
    sessionStorage: {},
    document,
    CSS: { highlights, escape: (text: string) => text.replace(/[^\w-]/g, "\\$&") },
    innerWidth: size[0],
    innerHeight: size[1],
    devicePixelRatio: scale,
    navigator: strict("navigator", {
      userAgent: "",
      platform: process.platform === "darwin" ? "MacIntel" : process.platform,
      clipboard: { readText: () => page.clipboard(), writeText: (text: string) => page.clipboard(text) },
    }),
    // The next frame, with what it shows.
    requestAnimationFrame(next: (time: number) => void) {
      void page.tree().then((root) => {
        look.root = root;
        next(performance.now());
      });
      return 0;
    },
    getComputedStyle: (element: Element) => element.style,
    StorageEvent: class {
      constructor(readonly type: string) {}
    },
  };
  globals.window = strict("window", {
    ...globals,
    __TAURI__: { core: internals },
    __TAURI_INTERNALS__: internals,
    setTimeout,
    clearTimeout,
    dispatchEvent(event: { type: string }) {
      // The app hears of a change to what it stores by itself.
      if (event.type !== "storage") throw new Unsupported(`the app hears no ${event.type} event`);
      return true;
    },
  });
  install(globals);
  try {
    const found = subject?.(look.root);
    const given = Array.isArray(found) ? found.map((node) => look.element(node)) : found && look.element(found);
    const result: unknown = await (script as (...args: unknown[]) => unknown)(...(subject ? [given, arg] : [arg]));
    await Promise.all(look.done);
    if (result instanceof Element) throw new Unsupported("a script that gives an element back");
    return plain(result);
  } finally {
    uninstall();
  }
}

/** What a page gives back of a value: plain, with `undefined` kept, which JSON turns into `null` in a list. */
function plain(value: unknown): unknown {
  if (Array.isArray(value)) return value.map(plain);
  if (typeof value === "function") return undefined;
  if (typeof value !== "object" || value === null) return value;
  if ("toJSON" in value && typeof value.toJSON === "function") return plain((value.toJSON as () => unknown)());
  return Object.fromEntries(Object.entries(value).map(([name, own]) => [name, plain(own)]));
}
