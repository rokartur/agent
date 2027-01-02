import { CommandPaletteRoot, type CommandItem } from "@rokartur/ui/command-palette";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, test, vi } from "vitest";
import { drawnLines, PaletteList } from "./palette-list";
import type { Entry } from "./palette-model";

const shown = vi.hoisted(() => ({ fontSizeInterface: 16 }));
vi.mock("./appearance", () => ({ useAppearance: () => ({ shown }) }));

const SIZES = { heading: 1.75, gap: 0.375, row: ({ below }: Entry) => (below ? 3 : 2) };

function draw(entries: Entry[], fontSize = 16) {
  shown.fontSizeInterface = fontSize;
  const markup = renderToStaticMarkup(
    <CommandPaletteRoot items={entries as CommandItem[]}>
      <PaletteList
        entries={entries}
        label="Results"
        className=""
        empty={null}
        sizes={SIZES}
        heading={(group) => group}
        row={({ label }) => label}
      />
    </CommandPaletteRoot>,
  );
  const tags = (role: string) => markup.match(new RegExp(`<[^>]*role="${role}"[^>]*>`, "g")) ?? [];
  return { markup, options: tags("option"), groups: tags("group") };
}

test("a long list has only the rows near the visible ones in the page and says how many there are", () => {
  const threads = Array.from({ length: 2_000 }, (_, at) => ({ id: `s${at}`, label: `Thread ${at}`, group: "Threads" }));
  const { options } = draw(threads);
  expect(options.length).toBeLessThan(40);
  expect(options[0]).toMatch(/aria-posinset="1".*aria-setsize="2000"/);
});

test("rows stand under the heading of their group, at the sizes the interface font gives them", () => {
  const { markup, options, groups } = draw(
    [
      { id: "new", label: "New thread", group: "Actions" },
      { id: "project", label: "orbit-api", group: "Actions", below: true },
      { id: "s1", label: "Greeting", group: "Threads" },
    ],
    20,
  );
  const rems = (tags: string[]) => tags.map((tag) => Number(tag.match(/top:([\d.]+)/)![1]) / 20);
  expect(rems(groups)).toEqual([0, 7.125]);
  expect(rems(options)).toEqual([1.75, 3.75, 1.75]);
  expect(markup).toContain(`height:${10.875 * 20}px`);
});

test("the lines to keep are in the page in their place, wherever the list is scrolled", () => {
  const range = { startIndex: 500, endIndex: 502, overscan: 1, count: 2000 };
  expect(drawnLines(range, [0, 1, 1999])).toEqual([0, 1, 499, 500, 501, 502, 503, 1999]);
  expect(drawnLines({ startIndex: 0, endIndex: 1, overscan: 9, count: 2 }, [-1, 0, 8])).toEqual([0, 1]);
});
