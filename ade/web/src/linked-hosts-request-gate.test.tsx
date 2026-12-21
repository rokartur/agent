// The gate every session's tab renders (HOST-11): until an agent asks to link a computer it shows nothing, reads
// nothing and loads none of the module; a request the app tells of gives its own session the card.
import { readFileSync } from "node:fs";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, test } from "vitest";
import { LINK_REQUEST_EVENT as FROM_IPC } from "./linked-hosts-ipc";
import { LINK_REQUEST_EVENT, LinkRequestsGate, forgetHeard, hasAsked, heard } from "./linked-hosts-request-gate";

afterEach(forgetHeard);

describe("the card of an agent's request in its session's tab", () => {
  test("nothing for a session whose agent asked for nothing", () => {
    heard({ session: "other" });
    expect(renderToStaticMarkup(<LinkRequestsGate session="s1" />)).toBe("");
  });

  test("a request the app tells of gives its own session the card, and it stays once answered", () => {
    expect(hasAsked("s1")).toBe(false);
    heard({ session: "s1" });
    expect([hasAsked("s1"), hasAsked("s2")]).toEqual([true, false]);
    // The answer comes as the same event: the card stays, with what was answered.
    heard({ session: "s1" });
    expect(hasAsked("s1")).toBe(true);
    // A request of no session gives nobody a card.
    heard({ session: "" });
    expect(hasAsked("")).toBe(false);
  });

  test("the module loads on demand: the gate imports only React, the event and types, and names the one event", () => {
    const source = readFileSync(new URL("./linked-hosts-request-gate.tsx", import.meta.url), "utf8");
    const imports = [...source.matchAll(/^import\s+(type\s+)?[^;]*?from\s+"([^"]+)";/gms)].map(
      ([, type, from]) => `${type ? "type " : ""}${from}`,
    );
    expect(imports).toEqual(["@tauri-apps/api/event", "react", "type ./linked-hosts-bindings"]);
    expect(source).toContain('import("./linked-hosts-settings")');
    expect(LINK_REQUEST_EVENT).toBe("linked-hosts-request");
    expect(FROM_IPC).toBe(LINK_REQUEST_EVENT);
  });
});
