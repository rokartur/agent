import { expect, test } from "vitest";
import type { BotsView } from "./bots-ipc";
import { isModalPlace, placeName, timeIn, withAnswered, type BotPlace, type InboxEntry } from "./bots-model";

test("a time is written as the language chosen in the app has it", () => {
  const at = Date.UTC(2026, 11, 21, 15, 5);
  expect(timeIn(at, "UTC", "en-US")).toMatch(/^03:05\sPM$/u);
  expect(timeIn(at, "UTC", "pl")).toBe("15:05");
});

test("only a bot and a group conversation are pages of the bots", () => {
  const modal: BotPlace[] = [
    { page: "inbox" },
    { page: "work" },
    { page: "calendar" },
    { page: "edit", id: "" },
    { page: "edit", id: "a" },
    { page: "room", id: "" },
    { page: "import", id: "" },
  ];
  expect(modal.filter((place) => !isModalPlace(place))).toEqual([]);
  expect(isModalPlace({ page: "bot", id: "a" })).toBe(false);
  expect(isModalPlace({ page: "room", id: "r" })).toBe(false);
});

test("a place is called by its name", () => {
  const view = { bots: [{ id: "a", name: "Ana" }], rooms: [{ id: "r", name: "Talk" }] } as unknown as BotsView;
  const places: BotPlace[] = [
    { page: "bot", id: "a" },
    { page: "edit", id: "a" },
    { page: "room", id: "r" },
    { page: "room", id: "" },
  ];
  expect(places.map((place) => placeName(place, view))).toEqual(["Ana", "Edit Ana", "Talk", "New group conversation"]);
  expect(placeName({ page: "bot", id: "gone" }, undefined)).toBe("Bot");
});

test("an answered entry stays once and in its place until it goes", () => {
  const entry = (key: string, at: number) => ({ key, at }) as InboxEntry;
  const [newest, answered, oldest] = [entry("a", 3), entry("b", 2), entry("c", 1)];
  expect(withAnswered([newest, oldest], [answered])).toEqual([newest, answered, oldest]);
  expect(withAnswered([newest, { ...answered, at: 9 }, oldest], [answered])).toEqual([newest, answered, oldest]);
});
