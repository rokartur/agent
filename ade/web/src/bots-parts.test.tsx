import { isValidElement, type ReactElement } from "react";
import { afterEach, expect, test, vi } from "vitest";
import { onBotRequests } from "./bots-events";
import { Text } from "./bots-parts";

afterEach(() => vi.unstubAllGlobals());

test("a session link in what a bot wrote opens the session, and a web link is left to the window", () => {
  vi.stubGlobal("window", new EventTarget());
  const opened: string[] = [];
  const stop = onBotRequests(
    () => {},
    (id) => opened.push(id),
  );
  const text = Text({ text: "[It](ade://session/s1)" }) as ReactElement<{ children: ReactElement }>;
  const { components } = text.props.children.props as {
    components: { a: (props: { href: string }) => ReactElement<{ onClick: (event: unknown) => void }> };
  };
  const click = (href: string) => {
    const link = components.a({ href });
    expect(isValidElement(link)).toBe(true);
    const preventDefault = vi.fn();
    link.props.onClick({ preventDefault });
    return preventDefault.mock.calls.length;
  };
  expect(click("ade://session/s1")).toBe(1);
  expect(click("https://example.com")).toBe(0);
  expect(opened).toEqual(["s1"]);
  stop();
});
