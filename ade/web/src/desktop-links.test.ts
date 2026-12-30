// WIN-20..22 and CHAT-83/84: what an `agent://` link leads to, decided without a window.
import { describe, expect, test } from "vitest";
import { LINK_FAILED, readLink, readPairing } from "./desktop-links";

/** Stands in for the environments' own check of a machine's name. */
const nameProblem = (name: string) =>
  /^[A-Za-z0-9]([A-Za-z0-9-]{0,61}[A-Za-z0-9])?$/.test(name.trim()) &&
  !["local", "auto"].includes(name.trim().toLowerCase())
    ? ""
    : `${name} is no machine's name.`;

const sessions = [
  { id: "7", project: "/work/widgets" },
  { id: "8", project: "/work/gadgets" },
];

describe("reading a link", () => {
  test("a malformed link opens nothing and says the draft and the session are untouched", () => {
    for (const raw of [
      "",
      "agent://",
      "agent://nowhere",
      "agent://new/extra?prompt=x",
      "ftp://example.com",
      "agent://threads/",
    ]) {
      const read = readLink(raw, sessions);
      expect(read.kind, raw).toBe("problem");
      if (read.kind !== "problem") continue;
      expect(read.title).toBe(LINK_FAILED);
      expect(read.message).toContain("Nothing was changed");
    }
  });
});

describe("a pairing link with a one-time code", () => {
  const code = "WXYZ23456789";

  test("is refused before anything is asked where the code would cross a network in the clear, or does not read", () => {
    const problem = (url: string) => {
      const pairing = readPairing(url, nameProblem);
      return pairing.ok ? "" : pairing.problem;
    };
    expect(problem(`http://192.168.1.20:3773/pair#token=${code}`)).toMatch(/^Plain http would send/);
    expect(problem("https://studio.tail1234.ts.net/pair#token=nonsense")).toMatch(/pairing code does not read/);
  });
});
