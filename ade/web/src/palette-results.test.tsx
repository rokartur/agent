import { CommandPaletteRoot, type CommandItem } from "@rokartur/ui/command-palette";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, expect, test, vi } from "vitest";
import type { Entry } from "./palette-model";
import { drawnRows, PaletteList } from "./palette-results";

afterEach(() => vi.unstubAllGlobals());

function draw(items: Entry[], fontSize = 16) {
  vi.stubGlobal("document", { documentElement: null });
  vi.stubGlobal("getComputedStyle", () => ({ fontSize: `${fontSize}px` }));
  const markup = renderToStaticMarkup(
    <CommandPaletteRoot items={items as CommandItem[]}>
      <PaletteList />
    </CommandPaletteRoot>,
  );
  const tags = (role: string) => markup.match(new RegExp(`<[^>]*role="${role}"[^>]*>`, "g")) ?? [];
  return { markup, options: tags("option"), groups: tags("group") };
}
const threads = (count: number) =>
  Array.from({ length: count }, (_, at) => ({ id: `s${at}`, label: `Thread ${at}`, group: "Threads" }));

test("a long list has only the rows near the visible ones in the page and says how many there are", () => {
  const { options } = draw(threads(2_000));
  expect(options.length).toBeLessThan(40);
  expect(options[0]).toMatch(/aria-posinset="1".*aria-setsize="2000"/);
});

test("rows stand under the heading of their group, at the sizes the interface font gives them", () => {
  const { markup, groups } = draw(
    [
      { id: "new", label: "New session", group: "Actions" },
      { id: "off", label: "Fork", group: "Actions", reason: "Open a session first." },
      { id: "s1", label: "Greeting", group: "Threads" },
    ],
    20,
  );
  expect(groups).toHaveLength(2);
  const tops = [...markup.matchAll(/top:([\d.]+)/g)].map(([, top]) => Number(top) / 20);
  expect(tops).toEqual([0, 1.75, 3.75, 7.125, 8.875]);
  expect(markup).toContain(`height:${10.875 * 20}px`);
});

test("the rows to keep are in the page in their place, wherever the list is scrolled", () => {
  const range = { startIndex: 500, endIndex: 502, overscan: 1, count: 2000 };
  expect(drawnRows(range, [0, 1, 1999])).toEqual([0, 1, 499, 500, 501, 502, 503, 1999]);
  expect(drawnRows({ startIndex: 0, endIndex: 1, overscan: 9, count: 2 }, [-1, 0, 8])).toEqual([0, 1]);
});
