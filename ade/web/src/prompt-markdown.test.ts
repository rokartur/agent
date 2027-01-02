import { describe, expect, it } from "vitest";
import { markedSpaces, promptMarkdown, promptMention } from "./prompt-markdown";

const mentions = (text: string) =>
  [...promptMarkdown(text).matchAll(/\]\((ade-mention:[^)]*)\)/g)].map((match) => promptMention(match[1]));

describe("promptMarkdown", () => {
  it("ends a line where the user ended it", () => {
    expect(promptMarkdown("one\ntwo\n\nthree")).toBe("one  \ntwo\n\nthree");
    expect(promptMarkdown("run `x`\nthen")).toBe("run `x`  \nthen");
  });
  it("leaves code as it was typed", () => {
    const code = "```sh\n  echo @a/b.ts\n  $foo\n```";
    expect(promptMarkdown(code)).toBe(code);
    expect(promptMarkdown("`@a/b.ts`")).toBe("`@a/b.ts`");
  });
  it("keeps the spaces a line starts with, but not those that nest a list", () => {
    const [first, second] = promptMarkdown("a\n   b").split("\n");
    expect(first).toBe("a  ");
    expect(markedSpaces(second.split("`")[1])).toBe("   ");
    expect(promptMarkdown("- a\n  - b\n\n  more")).toBe("- a  \n  - b\n\n  more");
  });
  it("turns mentions into links in their place", () => {
    const text = "see @src/a(b).ts, /skill:review and @thread:abc";
    expect(mentions(text)).toEqual([
      { kind: "file", value: "src/a(b).ts", label: "a(b).ts" },
      { kind: "skill", value: "review", label: "review" },
      { kind: "session", value: "abc", label: "" },
    ]);
    expect(promptMarkdown("@src/lib.rs now")).toMatch(/^\[file\]\(ade-mention:[^)]+\) now$/);
  });
  it("leaves names, issue numbers and shell variables as text", () => {
    for (const text of ["ask @anna", "fix #12", "echo $HOME", "[@a/b.ts](https://x.y)"])
      expect(promptMarkdown(text)).toBe(text);
  });
  it("does not touch typed HTML", () => {
    expect(promptMarkdown("<details><img src=x onerror=alert(1)></details>")).toBe(
      "<details><img src=x onerror=alert(1)></details>",
    );
  });
});

describe("promptMention", () => {
  it("reads only its own links", () => {
    expect(promptMention("https://example.com")).toBeNull();
    expect(promptMention("ade-mention:%7B")).toBeNull();
    expect(promptMention("ade-mention:" + encodeURIComponent('{"kind":"x","value":"","label":""}'))).toBeNull();
  });
});
