import { expect, test } from "vitest";
import { CITATIONS_STORAGE_KEY, MAX_REMEMBERED_QUOTES, createCitationStore } from "./composer-citation-store";

function memory(initial: Record<string, string> = {}) {
  const values = new Map(Object.entries(initial));
  return {
    values,
    getItem: (key: string) => values.get(key) ?? null,
    setItem: (key: string, value: string) => void values.set(key, value),
  };
}

const source = (row: number, more: { reply?: boolean; session?: string } = {}) => ({
  session: more.session ?? "s",
  row,
  turns: 1,
  ...(more.reply ? { reply: true } : {}),
});

test("a quote's source is found again by its lines, and only by them", () => {
  const store = createCitationStore(memory());
  store.remember("> one\n> two", source(7), true);
  expect(store.sourceOf("> one\n> two")).toEqual({ session: "s", row: 7, turns: 1 });
  expect(store.sourceOf("> one")).toBeNull();
  expect(store.sourceOf("> one\n> two ")).toBeNull();
});

test("what is written to storage is where the quote came from, never its text", () => {
  const storage = memory();
  const store = createCitationStore(storage);
  store.remember("> the launch is on Friday", source(3, { reply: true }), true);
  const raw = storage.values.get(CITATIONS_STORAGE_KEY)!;
  expect(raw).not.toContain("launch");
  expect(raw).not.toContain("Friday");
  // Another window, or this one after a restart, knows the quote again.
  expect(createCitationStore(storage).sourceOf("> the launch is on Friday")).toEqual({
    session: "s",
    row: 3,
    turns: 1,
    reply: true,
  });
});

test("a private session's quote is remembered by this window only", () => {
  const storage = memory();
  const store = createCitationStore(storage);
  store.remember("> kept", source(1), true);
  store.remember("> private", source(2, { session: "p" }), false);
  expect(store.sourceOf("> private")).toEqual({ session: "p", row: 2, turns: 1 });
  expect(storage.values.get(CITATIONS_STORAGE_KEY)).not.toContain('"p"');
  expect(createCitationStore(storage).sourceOf("> private")).toBeNull();
  expect(createCitationStore(storage).sourceOf("> kept")).toEqual({ session: "s", row: 1, turns: 1 });
});

test("the same lines quoted again take their newest source", () => {
  const storage = memory();
  const store = createCitationStore(storage);
  store.remember("> same", source(1), true);
  store.remember("> same", source(5), true);
  expect(store.sourceOf("> same")?.row).toBe(5);
  expect(createCitationStore(storage).sourceOf("> same")?.row).toBe(5);
});

test("storage keeps the newest quotes, and the window forgets with it", () => {
  const storage = memory();
  const store = createCitationStore(storage);
  for (let row = 0; row < MAX_REMEMBERED_QUOTES + 5; row++) store.remember(`> quote ${row}`, source(row), true);
  const reopened = createCitationStore(storage);
  expect(reopened.sourceOf("> quote 0")).toBeNull();
  expect(reopened.sourceOf("> quote 4")).toBeNull();
  expect(reopened.sourceOf("> quote 5")?.row).toBe(5);
  expect(reopened.sourceOf(`> quote ${MAX_REMEMBERED_QUOTES + 4}`)?.row).toBe(MAX_REMEMBERED_QUOTES + 4);
  expect(store.sourceOf("> quote 0")).toBeNull();
});

test("a damaged or foreign value in storage reads as nothing remembered", () => {
  for (const raw of ["{", "[]", '"text"', '{"k":{"session":1}}', '{"k":{"session":"s","row":"1","turns":1}}']) {
    const store = createCitationStore(memory({ [CITATIONS_STORAGE_KEY]: raw }));
    expect(store.sourceOf("> anything")).toBeNull();
    // It still remembers what is quoted from now on.
    store.remember("> anything", source(1), true);
    expect(store.sourceOf("> anything")?.row).toBe(1);
  }
});

test("without storage the window still remembers", () => {
  const store = createCitationStore(null);
  store.remember("> a", source(1), true);
  expect(store.sourceOf("> a")?.row).toBe(1);
});
