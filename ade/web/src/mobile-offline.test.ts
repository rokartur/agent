// What the device keeps between visits (MOB-02, MOB-04): the queue in writing order, drafts that remember what the
// computer last confirmed, and attachment bytes dropped once nothing names them. In memory, with fake data.
import { describe, expect, it } from "vitest";
import { argsKey, createOffline, isOfflinePath, offlineName } from "./mobile-offline";
import { memoryStore } from "./mobile-store";

describe("offline store", () => {
  it("keeps the queue in writing order with an idempotency key each", async () => {
    let now = 1000;
    const offline = createOffline(memoryStore(), () => now);
    await offline.enqueue("host-a", "s1", "first", []);
    now = 1000;
    await offline.enqueue("host-a", "s1", "second", [], "fixed-key");
    await offline.enqueue("host-b", "s2", "elsewhere", []);
    const items = await offline.queued("host-a");
    expect(items.map((item) => item.text)).toEqual(["first", "second"]);
    expect(items[0]?.id).toMatch(/^[0-9a-f]{24}$/);
    expect(items[1]?.id).toBe("fixed-key");
    expect((await offline.queued()).length).toBe(3);
  });

  it("keeps the first confirmed draft and a conflict across later offline drafts", async () => {
    const offline = createOffline(memoryStore());
    const base = { host: "host-a", session: "s1", paths: [], previousPaths: [] };
    await offline.keepDraft({ ...base, text: "one", previous: "computer's" });
    await offline.keepDraft({
      ...base,
      text: "two",
      previous: "one",
      conflict: "The draft changed in another window.",
    });
    const kept = await offline.keepDraft({ ...base, text: "three", previous: "two" });
    expect(kept.text).toBe("three");
    expect(kept.previous).toBe("computer's");
    expect(kept.conflict).toBe("The draft changed in another window.");
  });

  it("drops kept bytes once no message or draft names them", async () => {
    const store = memoryStore();
    const offline = createOffline(store);
    const path = await offline.keepBlob(new Blob(["fake bytes"]), "notes/plan.txt");
    expect(isOfflinePath(path)).toBe(true);
    expect(offlineName(path)).toBe("notes_plan.txt");
    const item = await offline.enqueue("host-a", "s1", "with a file", [path]);
    await offline.forgetBlobs([path], "host-a");
    expect(await offline.blob(path)).toBeDefined();
    await offline.remove(item.key);
    expect(await offline.blob(path)).toBeUndefined();
  });

  it("keys a read by its arguments whatever their order", () => {
    expect(argsKey({ b: 1, a: { d: 2, c: 3 } })).toBe(argsKey({ a: { c: 3, d: 2 }, b: 1 }));
    expect(argsKey({ id: "x" })).not.toBe(argsKey({ id: "y" }));
  });

  it("forgets saved reads and, asked, everything", async () => {
    const store = memoryStore();
    const offline = createOffline(store);
    await offline.keep("host-a", "sessions", {}, [{ id: "s1" }]);
    await offline.enqueue("host-a", "s1", "waiting", []);
    await offline.clearCache();
    expect(await offline.cached("host-a", "sessions", {})).toBeUndefined();
    expect(await offline.queued("host-a")).toHaveLength(1);
    await offline.clearCache(true);
    expect(await store.keys("")).toEqual([]);
  });
});
