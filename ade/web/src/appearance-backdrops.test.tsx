// The background cards of the appearance page, rendered to a string.
import { renderToStaticMarkup } from "react-dom/server";
import { expect, test } from "vitest";
import { BackdropCards } from "./appearance-backdrops";
import { BACKDROPS, SCENE_IDS } from "./backdrops";

const cards = (current: Parameters<typeof BackdropCards>[0]["current"]) =>
  [
    ...renderToStaticMarkup(<BackdropCards current={current} choose={() => {}} />).matchAll(
      /<button[^>]*>.*?<\/button>/g,
    ),
  ].map(([markup]) => ({
    id: /data-backdrop-id="([^"]*)"/.exec(markup)![1]!,
    name: markup.replace(/<[^>]+>/g, ""),
    checked: markup.includes('aria-checked="true"'),
    stop: markup.includes('tabindex="0"'),
    picture: markup.includes("<canvas"),
  }));

test("there is a card for no background and one with a picture for each background", () => {
  expect(cards("horizon").map(({ id, name, picture }) => [id, name, picture])).toEqual([
    ["none", "None", false],
    ...SCENE_IDS.map((id) => [id, BACKDROPS[id], true]),
  ]);
});

test("the one in use is checked, and is the one Tab stops at", () => {
  for (const current of ["none", ...SCENE_IDS] as const) {
    const drawn = cards(current);
    expect(drawn.filter((card) => card.checked).map((card) => card.id)).toEqual([current]);
    expect(drawn.filter((card) => card.stop).map((card) => card.id)).toEqual([current]);
  }
});
