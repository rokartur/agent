import { expect, test } from "vitest";
import { canRestoreStash, MAX_STASH_ENTRIES, STASH_FULL } from "./composer-stash";
import { STASH_STORAGE_KEY, createStashStore } from "./composer-stash-store";

function memory(initial: Record<string, string> = {}) {
  const values = new Map(Object.entries(initial));
  return {
    values,
    getItem: (key: string) => values.get(key) ?? null,
    setItem: (key: string, value: string) => void values.set(key, value),
  };
}

const stored = (storage: ReturnType<typeof memory>) =>
  JSON.parse(storage.values.get(STASH_STORAGE_KEY) ?? "[]") as { text: string }[];
const draft = (text: string, more: Partial<{ files: File[]; session: string; private: boolean }> = {}) => ({
  text,
  files: [],
  session: "s",
  private: false,
  ...more,
});

test("a stashed draft is listed newest first and written to storage", () => {
  const storage = memory();
  const store = createStashStore(storage, () => 1000);
  expect(store.add(draft("first"))).toBeNull();
  expect(store.add(draft("second"))).toBeNull();
  expect(store.list().map((entry) => entry.text)).toEqual(["second", "first"]);
  expect(stored(storage).map((entry) => entry.text)).toEqual(["second", "first"]);
  // Another window, or this one after a restart, reads the same list.
  expect(
    createStashStore(storage)
      .list()
      .map((entry) => entry.text),
  ).toEqual(["second", "first"]);
});

test("a private session's draft and a side question stay in memory", () => {
  const storage = memory();
  const store = createStashStore(storage);
  store.add(draft("kept"));
  store.add(draft("secret plan", { private: true }));
  store.add(draft("/btw what was that flag"));
  expect(store.list().map((entry) => entry.text)).toEqual(["/btw what was that flag", "secret plan", "kept"]);
  expect(stored(storage).map((entry) => entry.text)).toEqual(["kept"]);
  expect(storage.values.get(STASH_STORAGE_KEY)).not.toContain("secret");
  // Deleting another entry rewrites the list, still without them.
  store.remove(store.list().at(-1)!.id);
  expect(stored(storage)).toEqual([]);
  expect(store.list()).toHaveLength(2);
});

test("an empty draft is not stashed, and a full stash refuses with T3 Code's words", () => {
  const store = createStashStore(null);
  expect(store.add(draft("   "))).toBeNull();
  expect(store.list()).toEqual([]);
  for (let at = 0; at < MAX_STASH_ENTRIES; at++) store.add(draft(`draft ${at}`));
  expect(store.add(draft("one too many"))).toBe(STASH_FULL);
  expect(store.list()).toHaveLength(MAX_STASH_ENTRIES);
  expect(store.list()[0]!.text).toBe(`draft ${MAX_STASH_ENTRIES - 1}`);
});

test("taking an entry out returns its files while the window holds them", () => {
  const storage = memory();
  const store = createStashStore(storage);
  const file = new File(["x"], "notes.txt", { type: "text/plain" });
  store.add(draft("with a file", { files: [file] }));
  const id = store.list()[0]!.id;
  expect(store.list()[0]!.files).toEqual([{ name: "notes.txt", size: 1, type: "text/plain" }]);
  expect(store.hasFiles(id)).toBe(true);
  const taken = store.take(id)!;
  expect(taken.entry.text).toBe("with a file");
  expect(taken.files).toEqual([file]);
  expect(store.list()).toEqual([]);
  expect(store.take(id)).toBeNull();
});

test("after a restart the entry is there and its files are not", () => {
  const storage = memory();
  const first = createStashStore(storage);
  first.add(draft("with a file", { files: [new File(["x"], "notes.txt")] }));
  first.add(draft("text only"));
  const second = createStashStore(storage);
  const [plain, withFile] = second.list();
  expect(second.hasFiles(withFile!.id)).toBe(false);
  expect(second.take(withFile!.id)).toMatchObject({ files: null });
  // An entry that never had files has none to miss.
  expect(second.take(plain!.id)).toMatchObject({ files: [] });
});

test("listeners hear every change, and storage that throws is survived", () => {
  const store = createStashStore({
    getItem() {
      throw new Error("blocked");
    },
    setItem() {
      throw new Error("blocked");
    },
  });
  let told = 0;
  const stop = store.subscribe(() => told++);
  store.add(draft("a"));
  store.remove(store.list()[0]!.id);
  store.remove("missing");
  expect(told).toBe(2);
  stop();
  store.add(draft("b"));
  expect(told).toBe(2);
});

test("uploaded files stay on their original host and expire at 24 hours, leaving the prompt", () => {
  let clock = 123;
  const storage = memory();
  const store = createStashStore(storage, () => clock);
  const files = [new File(["abc"], "notes.txt")];
  store.add({ ...draft("read this", { files }), environment: "host:one" });
  const [entry] = store.list();
  expect(canRestoreStash(entry!, "host:one", "other")).toBe(true);
  expect(canRestoreStash(entry!, "host:two", "s")).toBe(false);
  expect(canRestoreStash(entry!, "local", "s")).toBe(false);
  const restored = createStashStore(storage).list()[0]!;
  expect(canRestoreStash(restored, "host:two", "s")).toBe(false);
  clock += 24 * 60 * 60 * 1000 - 1;
  expect(store.hasFiles(entry!.id)).toBe(true);
  clock++;
  expect(store.hasFiles(entry!.id)).toBe(false);
  expect(store.take(entry!.id)).toEqual({ entry, files: null });
  expect(canRestoreStash({ ...restored, files: [] }, "local", "other")).toBe(true);
});

test("CHAT-36: a prompt that names a saved key stays on the computer that holds the key", () => {
  const storage = memory();
  const store = createStashStore(storage);
  for (const path of ["/home/a/secrets/files/", "C:\\Users\\a\\secrets\\files\\"]) {
    const text = "Deploy with TOKEN (saved in `" + path + "0123456789abcdef0123456789abcdef`; read it)";
    store.add({ ...draft(text), environment: "local" });
    for (const entry of [store.list()[0]!, createStashStore(storage).list()[0]!]) {
      expect(canRestoreStash(entry, "local", "other")).toBe(true);
      expect(canRestoreStash(entry, "host:two", "s")).toBe(false);
      // Stashed before entries named their computer: only the session that wrote it surely has the key.
      const { environment: _, ...old } = entry;
      expect([canRestoreStash(old, "local", "other"), canRestoreStash(old, "local", old.session)]).toEqual([
        false,
        true,
      ]);
    }
  }
  store.add({ ...draft("read secrets/files/README"), environment: "local" });
  expect(store.list()[0]).not.toHaveProperty("environment");
  expect(canRestoreStash(store.list()[0]!, "host:two", "s")).toBe(true);
});
