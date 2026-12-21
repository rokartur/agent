// Where side chats open, as this device keeps it (plans/ade-t3-evidence/side-chat.md: SC-40, SC-42).
import { describe, expect, it } from "vitest";
import {
  createSideChatPrefsStore,
  parseSideChatPrefs,
  serializeSideChatPrefs,
  SIDE_CHAT_PREFS_KEY,
} from "./side-chat-prefs";

function memory(initial?: string) {
  const data = new Map<string, string>();
  if (initial !== undefined) data.set(SIDE_CHAT_PREFS_KEY, initial);
  return {
    data,
    getItem: (key: string) => data.get(key) ?? null,
    setItem: (key: string, value: string) => void data.set(key, value),
  };
}

describe("the side chat preference (CHAT-72)", () => {
  it("opens in the side panel until this device chooses", () => {
    expect(parseSideChatPrefs(null).target).toBe("panel");
    expect(parseSideChatPrefs("").target).toBe("panel");
    expect(createSideChatPrefsStore(null).get()).toBe("panel");
  });

  it("reads a stored choice and takes the default for what it does not know", () => {
    expect(parseSideChatPrefs('{"sideThreadOpenTarget":"main"}').target).toBe("main");
    for (const text of ['{"sideThreadOpenTarget":"window"}', '{"sideThreadOpenTarget":7}', "[]", "{broken", '"main"'])
      expect(parseSideChatPrefs(text).target).toBe("panel");
  });

  it("keeps the fields of a newer build through a write", () => {
    const storage = memory('{"version":9,"sideThreadOpenTarget":"panel","subagentColumns":3}');
    const store = createSideChatPrefsStore(storage);
    store.set("main");
    expect(JSON.parse(storage.data.get(SIDE_CHAT_PREFS_KEY)!)).toEqual({
      version: 1,
      sideThreadOpenTarget: "main",
      subagentColumns: 3,
    });
    expect(serializeSideChatPrefs("panel")).toBe('{"version":1,"sideThreadOpenTarget":"panel"}');
  });

  it("tells its listeners of a change once and of no change never", () => {
    const store = createSideChatPrefsStore(memory());
    let heard = 0;
    const stop = store.subscribe(() => heard++);
    store.set("main");
    store.set("main");
    expect([store.get(), heard]).toEqual(["main", 1]);
    store.reset();
    expect([store.get(), heard]).toEqual(["panel", 2]);
    stop();
    store.set("main");
    expect(heard).toBe(2);
  });

  it("hears what another window wrote", () => {
    const storage = memory();
    const [here, there] = [createSideChatPrefsStore(storage), createSideChatPrefsStore(storage)];
    let heard = 0;
    here.subscribe(() => heard++);
    there.set("main");
    expect(here.get()).toBe("panel");
    here.refresh();
    expect([here.get(), heard]).toEqual(["main", 1]);
  });

  it("keeps the choice for the run when storage refuses", () => {
    const store = createSideChatPrefsStore({
      getItem: () => {
        throw new Error("denied");
      },
      setItem: () => {
        throw new Error("full");
      },
    });
    expect(store.get()).toBe("panel");
    store.set("main");
    expect(store.get()).toBe("main");
  });

  it("is read when something opens, so a change moves nothing that is open", () => {
    // What is open is a tab of the layout; the store holds one word and no list of tabs to move.
    const store = createSideChatPrefsStore(memory());
    const opened: string[] = [];
    const open = (id: string) => opened.push(`${id}:${store.get()}`);
    open("a");
    store.set("main");
    open("b");
    expect(opened).toEqual(["a:panel", "b:main"]);
  });
});
