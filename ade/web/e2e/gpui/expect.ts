// `expect` for the native app's elements beside Playwright's own, which answers for everything else.
import { expect as playwright } from "@playwright/test";
import config from "../../playwright.config";
import { Locator, Page } from "./page";
import { containsText, type Match, matches, type Node } from "./tree";

type Options = { timeout?: number; ignoreCase?: boolean; message?: string; [option: string]: unknown };
type Check = { pass: boolean; got: unknown };
type Settings = { timeout?: number; message?: string; soft?: boolean };

const pause = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

const equals = (text: string, wanted: Match, ignoreCase = false) =>
  typeof wanted === "string" && ignoreCase
    ? matches(text.toLowerCase(), wanted.toLowerCase(), true)
    : matches(text, wanted, true);

/** One text for one element, or a list for as many. */
function texts(
  nodes: Node[],
  wanted: Match | Match[],
  same: (node: Node, wanted: Match) => boolean,
  exactly: boolean,
): Check {
  const got = nodes.map((node) => node.spaced);
  if (!Array.isArray(wanted))
    return { pass: nodes.length === 1 && same(nodes[0], wanted), got: got.length === 1 ? got[0] : got };
  if (exactly)
    return { pass: nodes.length === wanted.length && nodes.every((node, at) => same(node, wanted[at])), got };
  let at = 0;
  for (const node of nodes) if (at < wanted.length && same(node, wanted[at])) at++;
  return { pass: at === wanted.length, got };
}

const single =
  (look: (node: Node) => Check, absent = false) =>
  (nodes: Node[]): Check => {
    if (nodes.length > 1) throw new Error(`strict mode violation: ${nodes.length} elements`);
    return nodes[0] ? look(nodes[0]) : { pass: absent, got: "no such element" };
  };

const value = (got: string | null | undefined, wanted: unknown): Check => ({
  pass: wanted === undefined ? got != null : got != null && matches(got, wanted as Match, true),
  got,
});

type Matcher = (nodes: Node[], ...args: never[]) => Check;

const ELEMENT: Record<string, Matcher> = {
  toBeVisible: (nodes, options?: { visible?: boolean }) => {
    const wanted = options?.visible ?? true;
    return single(
      (node) => ({ pass: node.visible === wanted, got: node.visible ? "visible" : "hidden" }),
      !wanted,
    )(nodes);
  },
  toBeHidden: single((node) => ({ pass: !node.visible, got: node.visible ? "visible" : "hidden" }), true),
  toBeAttached: (nodes, options?: { attached?: boolean }) => ({
    pass: nodes.length > 0 === (options?.attached ?? true),
    got: `${nodes.length} elements`,
  }),
  toHaveCount: (nodes, count: number) => ({ pass: nodes.length === count, got: nodes.length }),
  toHaveText: (nodes, wanted: Match | Match[], options?: Options) =>
    texts(
      nodes,
      wanted,
      (node, one) =>
        equals(node.text, one, options?.ignoreCase) ||
        equals(node.spaced, one, options?.ignoreCase) ||
        // The lines of an editor were elements of their own, whose text a page joins.
        equals(node.text.replaceAll("\n", ""), one, options?.ignoreCase),
      true,
    ),
  toContainText: (nodes, wanted: Match | Match[]) => texts(nodes, wanted, containsText, false),
  toHaveValue: single((node) => ({ pass: false, got: node })),
  toBeFocused: single((node) => ({ pass: node.focused, got: node.focused ? "focused" : "not focused" })),
  toBeDisabled: single((node) => ({ pass: node.disabled, got: node.disabled ? "disabled" : "enabled" })),
  toBeEnabled: single((node) => ({ pass: !node.disabled, got: node.disabled ? "disabled" : "enabled" })),
  toBeEditable: single((node) => ({
    pass: !node.disabled && !node.readonly,
    got: node.readonly ? "read only" : "editable",
  })),
  toBeEmpty: single((node) => ({ pass: !(node.raw.value ?? node.text), got: node.raw.value ?? node.text })),
};

/** The matchers that need their arguments to look at one element. */
function matcher(name: string, args: unknown[]): ((nodes: Node[]) => Check) | null {
  switch (name) {
    case "toHaveValue":
      return single((node) => value(node.value, args[0]));
    case "toBeChecked": {
      const { checked = true } = (args[0] as { checked?: boolean }) ?? {};
      return single((node) => ({ pass: (node.checked === "true") === checked, got: node.checked ?? "no state" }));
    }
    case "toHaveAttribute":
      return single((node) =>
        value(
          node.attribute(args[0] as string),
          typeof args[1] === "object" && !(args[1] instanceof RegExp) ? undefined : args[1],
        ),
      );
    case "toHaveJSProperty":
      // The two the tests ask for: how far a progress bar is, and how wide the pixels of a picture are.
      if (args[0] === "value")
        return single((node) => {
          const now = node.attribute("aria-valuenow");
          return { pass: now !== null && Math.abs(Number(now) - Number(args[1])) < 1e-6, got: now };
        });
      if (args[0] !== "naturalWidth") return null;
      return single((node) => {
        const width = node.attribute("natural-width");
        return { pass: width === String(args[1]), got: width };
      });
    case "toHaveId":
      return single((node) => value(node.raw.id, args[0]));
    case "toHaveClass":
      return single((node) => value(node.raw.data?.class ?? "", args[0]));
    case "toHaveRole":
      return single((node) => value(node.role, args[0]));
    case "toHaveAccessibleName":
      return single((node) => value(node.name || node.raw.label || "", args[0]));
    case "toHaveAccessibleDescription":
      return single((node) => value(node.description ?? "", args[0]));
    case "toBeInViewport": {
      const { ratio } = (args[0] as { ratio?: number }) ?? {};
      return single((node) => {
        const shows = node.visibleBox;
        const part = shows ? (shows[2] * shows[3]) / (node.raw.box[2] * node.raw.box[3]) : 0;
        return {
          pass: ratio === undefined ? part > 0 : part >= ratio - 0.001,
          got: `${Math.round(part * 100)} % in the window: ${node.raw.box} clipped to ${node.raw.clip}`,
        };
      });
    }
    default: {
      const known = ELEMENT[name];
      return known ? (nodes) => known(nodes, ...(args as never[])) : null;
    }
  }
}

function element(locator: Locator, settings: Settings, negated: boolean): unknown {
  return new Proxy(
    {},
    {
      get(_, name: string) {
        if (name === "not") return element(locator, settings, !negated);
        if (name === "then") return undefined;
        return async (...args: unknown[]) => {
          const look = matcher(name, args);
          if (!look) throw new Error(`expect(${locator.what}).${name}: the app has nothing to look at for it`);
          const options = args.at(-1) as Options | undefined;
          const timeout =
            // `toHaveCount(0)` has no options, and its 0 is no time to wait.
            (typeof options === "object" && !Array.isArray(options) && !(options instanceof RegExp)
              ? options?.timeout
              : undefined) ?? settings.timeout;
          const until = Date.now() + (typeof timeout === "number" ? timeout : config.expect!.timeout!);
          for (;;) {
            let seen: Check;
            try {
              seen = look(await locator.nodes());
            } catch (error) {
              if (Date.now() > until || locator.page().isClosed()) throw error;
              seen = { pass: negated, got: String(error) };
            }
            if (seen.pass !== negated) return;
            if (Date.now() > until) {
              const wanted = args.map((arg) => (arg instanceof RegExp ? String(arg) : JSON.stringify(arg))).join(", ");
              const text = `${settings.message ? `${settings.message}\n\n` : ""}expect(${locator.what})${negated ? ".not" : ""}.${name}(${wanted})\nReceived: ${typeof seen.got === "string" ? seen.got : JSON.stringify(seen.got)}\n\n${await locator.page().outline()}`;
              // Playwright counts the failure, and a soft one lets the test go on.
              (settings.soft ? playwright.soft : playwright)(false, text).toBe(true);
              return;
            }
            await pause(60);
          }
        };
      },
    },
  );
}

function window(page: Page, settings: Settings): unknown {
  const title = () => playwright.poll(() => page.title(), settings);
  return {
    toHaveTitle: (wanted: Match) => title().toMatch(wanted),
    not: { toHaveTitle: (wanted: Match) => title().not.toMatch(wanted) },
  };
}

type Expect = typeof playwright;

function route(base: Expect, settings: Settings = {}): Expect {
  const asked = (subject: unknown, message?: string | Options) => {
    const own = { ...settings, ...(typeof message === "string" ? { message } : message) };
    if (subject instanceof Locator) return element(subject, own, false);
    if (subject instanceof Page) return window(subject, own);
    return base(subject, message as string);
  };
  return new Proxy(base, {
    apply: (_, __, [subject, message]: [unknown, string?]) => asked(subject, message),
    get(target, name) {
      if (name === "soft")
        return (subject: unknown, message?: string) =>
          subject instanceof Locator
            ? element(subject, { ...settings, message, soft: true }, false)
            : target.soft(subject, message);
      if (name === "configure")
        return (options: Settings) => route(target.configure(options), { ...settings, ...options });
      return Reflect.get(target, name) as unknown;
    },
  });
}

export const expect = route(playwright);
