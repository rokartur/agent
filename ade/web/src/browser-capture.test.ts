import { describe, expect, test } from "vitest";
import { attachedNotice, captureArea, captureFile, commentFile, pickFile } from "./browser-capture";

describe("what the tab attaches (SHOT-01, PICK-01)", () => {
  test("a screenshot is a PNG file with the bytes the page gave", async () => {
    const bytes = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0xff];
    const data = btoa(String.fromCharCode(...bytes));
    const file = captureFile({ name: "browser-1.png", data, width: 1, height: 1, url: "http://127.0.0.1:9/" });
    expect(file.name).toBe("browser-1.png");
    expect(file.type).toBe("image/png");
    expect([...new Uint8Array(await file.arrayBuffer())]).toEqual(bytes);
  });

  test("a picked element is its Markdown note", async () => {
    const note = "The user picked an element in the browser preview.\n";
    const file = pickFile({ tab: "t", element: undefined as never, note, name: "element-button-1.md" });
    expect(file.name).toBe("element-button-1.md");
    expect(file.type).toBe("text/markdown");
    expect(await file.text()).toBe(note);
  });

  test("says what it attached without the page's address", () => {
    expect(attachedNotice({ tag: "button" })).toBe("Attached <button> to the message.");
    expect(attachedNotice({ url: "https://example.com:8443/path?token=secret" })).toBe(
      "Attached a screenshot of example.com:8443 to the message.",
    );
    expect(attachedNotice({ url: "file:///tmp/site/index%20page.html" })).toBe(
      "Attached a screenshot of index page.html to the message.",
    );
    expect(attachedNotice({ url: "not a url" })).toBe("Attached a screenshot to the message.");
  });
});

describe("browser comments (WEB-09)", () => {
  const shot = { name: "browser-2.png", data: "", width: 100, height: 50, url: "https://example.test/\n# heading" };
  test("normalizes a reverse drag in image pixels and clips the edges", () => {
    expect(captureArea({ x: 87.5, y: 51 }, { x: -10, y: 4.7 }, 100, 50)).toEqual({ x: 0, y: 4, width: 88, height: 46 });
    expect(captureArea({ x: 0, y: 0 }, { x: 1, y: 5 }, 100, 50)).toBeNull();
    expect(captureArea({ x: 100, y: 1 }, { x: 120, y: 20 }, 100, 50)).toBeNull();
  });
  test("keeps the user comment first and the address on one line", async () => {
    const file = commentFile({ owner: "s", shot }, " Fix spacing ", { x: 1, y: 2, width: 30, height: 40 });
    expect(file.name).toBe("browser-2-area.md");
    const text = await file.text();
    expect(text.startsWith("Fix spacing\n\n")).toBe(true);
    expect(text).toContain("x=1, y=2, width=30, height=40");
    expect(text).toContain("    https://example.test/ # heading");
  });
  test("preserves the element note after the user comment", async () => {
    const pick = { tab: "t", element: undefined as never, note: "#item", name: "element-button-2.md" };
    const file = commentFile({ owner: "s", shot, pick }, "Fix", null);
    expect(file.name).toBe(pick.name);
    expect(await file.text()).toBe("Fix\n\n#item");
  });
});
