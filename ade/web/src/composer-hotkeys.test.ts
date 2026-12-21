import { describe, expect, test } from "vitest";
import { composerOwnsKey } from "./composer-hotkeys";

// Vitest runs without a DOM here, so the page is the few calls the rule makes: boxes on a plane, painted top first.
type Box = { left: number; top: number; width: number; height: number };
type Mark = "inert" | "chat-body" | "composer-wrap" | "editable" | "overlay";
type Fake = {
  name: string;
  parent: Fake | null;
  box: Box | null;
  marks: Set<Mark>;
  ownerDocument: FakePage;
  closest: (selector: string) => Fake | null;
  contains: (other: Fake | null) => boolean;
  getBoundingClientRect: () => Box & { right: number; bottom: number };
};
type FakePage = {
  body: Fake;
  querySelector: (selector: string) => Fake | null;
  querySelectorAll: (selector: string) => Fake[];
  elementFromPoint: (x: number, y: number) => Fake | null;
};

const VIEW = { left: 0, top: 0, width: 1100, height: 780 };
/** Where the composer sits under a thread, and the page the window draws over its panes. */
const COMPOSER = { left: 195, top: 640, width: 710, height: 120 };
const OVER_PANES = { left: 0, top: 52, width: 1100, height: 728 };

function marked(node: Fake, selector: string) {
  if (selector === "[inert]") return node.marks.has("inert");
  if (selector === ".chat-body") return node.marks.has("chat-body");
  if (selector === ".composer-wrap") return node.marks.has("composer-wrap");
  if (selector.startsWith("input,textarea")) return node.marks.has("editable");
  if (selector.startsWith('[role="menu"]')) return node.marks.has("overlay");
  throw new Error(`The rule asked for ${selector}, which this page does not know.`);
}

function scene() {
  const all: Fake[] = [];
  /** What is painted, top first: the first box that holds a point is the element there. */
  const painted: Fake[] = [];
  const within = (box: Box, x: number, y: number) =>
    x >= box.left && x < box.left + box.width && y >= box.top && y < box.top + box.height;
  const page: FakePage = {
    body: null as unknown as Fake,
    querySelector: (selector) => all.find((node) => marked(node, selector)) ?? null,
    querySelectorAll: (selector) => all.filter((node) => marked(node, selector)),
    elementFromPoint: (x, y) =>
      within(VIEW, x, y) ? (painted.find((node) => node.box && within(node.box, x, y)) ?? page.body) : null,
  };
  const add = (name: string, parent: Fake | null, box: Box | null, ...marks: Mark[]): Fake => {
    const node: Fake = {
      name,
      parent,
      box,
      marks: new Set(marks),
      ownerDocument: page,
      closest(selector) {
        for (let at: Fake | null = node; at; at = at.parent) if (marked(at, selector)) return at;
        return null;
      },
      contains(other) {
        for (let at = other; at; at = at.parent) if (at === node) return true;
        return false;
      },
      getBoundingClientRect() {
        const { left, top, width, height } = node.box ?? { left: 0, top: 0, width: 0, height: 0 };
        return { left, top, width, height, right: left + width, bottom: top + height };
      },
    };
    all.push(node);
    return node;
  };
  page.body = add("body", null, VIEW);
  return { page, add, painted };
}

/** One thread with its composer in a window, nothing over it. */
function thread() {
  const { page, add, painted } = scene();
  const content = add("window-content", page.body, VIEW);
  const chat = add("chat", content, { left: 0, top: 52, width: 1100, height: 728 }, "chat-body");
  const row = add("row", chat, { left: 195, top: 200, width: 710, height: 60 });
  const composer = add("composer", chat, COMPOSER, "composer-wrap");
  const field = add("field", composer, { left: 211, top: 660, width: 678, height: 54 }, "editable");
  painted.push(field, composer, row, chat, content);
  return { page, add, painted, content, chat, row, composer, field };
}

const owns = (root: Fake | null, active: Fake | null) =>
  composerOwnsKey(root as unknown as Element | null, active as unknown as Element | null);

describe("the keys the composer takes away from its field (CHAT-20)", () => {
  test("with the focus nowhere, the only composer shown has the key", () => {
    const { page, composer } = thread();
    expect(owns(composer, page.body)).toBe(true);
    expect(owns(composer, null)).toBe(true);
  });

  test("with the focus nowhere and two composers shown, neither has it", () => {
    const { page, add, painted, content, composer } = thread();
    const second = add("second composer", content, { left: 600, top: 640, width: 400, height: 120 }, "composer-wrap");
    painted.unshift(second);
    expect(owns(composer, page.body)).toBe(false);
  });

  test("the focus on a row of its thread gives it the key, a field of the thread does not", () => {
    const { add, painted, chat, composer, row } = thread();
    expect(owns(composer, row)).toBe(true);
    const search = add("find in thread", chat, { left: 700, top: 60, width: 300, height: 32 }, "editable");
    painted.unshift(search);
    expect(owns(composer, search)).toBe(false);
  });

  test("the focus in another part of the window leaves the key there", () => {
    const { add, painted, content, composer } = thread();
    const sidebar = add("sidebar row", content, { left: 0, top: 100, width: 180, height: 28 });
    painted.unshift(sidebar);
    expect(owns(composer, sidebar)).toBe(false);
  });

  test("an open menu, list or dialog has the key first", () => {
    const { page, add, painted, composer, row } = thread();
    const menu = add("menu", page.body, { left: 300, top: 300, width: 200, height: 120 }, "overlay");
    painted.unshift(menu);
    expect(owns(composer, page.body)).toBe(false);
    expect(owns(composer, row)).toBe(false);
  });

  test("no composer, no key", () => {
    const { page } = thread();
    expect(owns(null, page.body)).toBe(false);
  });
});

describe("a composer that cannot be seen takes no key (CHAT-20, Settings over a running turn)", () => {
  test("a page over the panes keeps Escape, with the focus nowhere or left in the thread under it", () => {
    const { page, add, painted, composer, row } = thread();
    // `workspace.tsx` draws Settings over the panes and leaves the thread mounted under it.
    const settings = add("settings page", page.body, OVER_PANES);
    painted.unshift(settings);
    expect(owns(composer, page.body)).toBe(false);
    expect(owns(composer, null)).toBe(false);
    expect(owns(composer, row)).toBe(false);
  });

  test("closing the page gives the key back", () => {
    const { page, add, painted, composer } = thread();
    const settings = add("settings page", page.body, OVER_PANES);
    painted.unshift(settings);
    expect(owns(composer, page.body)).toBe(false);
    painted.shift();
    expect(owns(composer, page.body)).toBe(true);
  });

  test("a floating panel over a part of the composer does not take its keys", () => {
    const { page, add, painted, composer, row } = thread();
    // Over the middle of the composer, its ends still showing.
    const device = add("floating device", page.body, { left: 400, top: 300, width: 300, height: 480 });
    painted.unshift(device);
    expect(owns(composer, page.body)).toBe(true);
    expect(owns(composer, row)).toBe(true);
  });

  test("an inert part of the window holds no composer that takes keys", () => {
    const { page, composer, content, row } = thread();
    // The drawer of threads in a compact window makes the content inert.
    content.marks.add("inert");
    expect(owns(composer, page.body)).toBe(false);
    expect(owns(composer, row)).toBe(false);
  });

  test("a composer that is not laid out, as in a tab behind another, takes none", () => {
    const { page, painted, composer, field } = thread();
    composer.box = null;
    field.box = null;
    painted.splice(0, 2);
    expect(owns(composer, page.body)).toBe(false);
  });

  test("a composer pushed out of the window takes none", () => {
    const { page, composer, field } = thread();
    composer.box = { ...COMPOSER, top: 900 };
    field.box = { left: 211, top: 920, width: 678, height: 54 };
    expect(owns(composer, page.body)).toBe(false);
  });
});
