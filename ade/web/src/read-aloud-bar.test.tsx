// The read-aloud controls rendered to a string: their labels and what each state shows.
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import type { ReadAloudState } from "./read-aloud";
import { ReadAloudBarFace, ReadAloudButtonFace, readButtonLabel } from "./read-aloud-bar.tsx";

const noop = () => {};
const reading: ReadAloudState = {
  status: "playing",
  owner: "row-1",
  text: "Hello there my friend.",
  offset: 6,
  length: 5,
  rate: 1.25,
  error: "",
};
const bar = (state: ReadAloudState, skipCodeBlocks = true) =>
  renderToStaticMarkup(
    <ReadAloudBarFace
      state={state}
      skipCodeBlocks={skipCodeBlocks}
      onToggle={noop}
      onRate={noop}
      onSkipCode={noop}
      onStop={noop}
    />,
  );

describe("the button beside a reply (RA-01)", () => {
  test("its label follows the reader: read, stop, resume", () => {
    expect(readButtonLabel({ status: "idle", owner: null }, "row-1")).toBe("Read aloud");
    expect(readButtonLabel({ status: "playing", owner: "row-2" }, "row-1")).toBe("Read aloud");
    expect(readButtonLabel({ status: "loading", owner: "row-1" }, "row-1")).toBe("Stop reading");
    expect(readButtonLabel({ status: "playing", owner: "row-1" }, "row-1")).toBe("Stop reading");
    expect(readButtonLabel({ status: "paused", owner: "row-1" }, "row-1")).toBe("Resume reading");
  });

  test("it is pressed only for the reply being read, and says when there was nothing to read", () => {
    const mine = renderToStaticMarkup(<ReadAloudButtonFace state={reading} id="row-1" onClick={noop} />);
    expect(mine).toContain('aria-label="Stop reading"');
    expect(mine).toContain('aria-pressed="true"');
    const other = renderToStaticMarkup(
      <ReadAloudButtonFace state={reading} id="row-2" note="Nothing to read here." onClick={noop} />,
    );
    expect(other).toContain('aria-label="Read aloud"');
    expect(other).toContain('aria-pressed="false"');
    expect(other).toContain('<span role="status" class="text-xs text-secondary">Nothing to read here.</span>');
  });
});

describe("the bar above the composer (RA-04, RA-06, RA-07)", () => {
  test("nothing shows while nothing is read", () => {
    expect(bar({ ...reading, status: "idle", owner: null })).toBe("");
  });

  test("while reading: pause, the state, the word, the speed and stop", () => {
    const html = bar(reading);
    expect(html).toContain('role="toolbar"');
    expect(html).toContain('aria-label="Read aloud"');
    expect(html).toContain('aria-label="Pause reading"');
    expect(html).toContain('<span role="status" class="shrink-0">Reading aloud</span>');
    expect(html).toContain(">there</span>");
    expect(html).toContain('aria-label="Read-aloud speed"');
    for (const speed of ["0.75", "1", "1.25", "1.5"]) expect(html).toContain(`<option value="${speed}"`);
    expect(html).toMatch(/<option value="1.25" selected="">/);
    expect(html).toContain('aria-label="Stop reading"');
    expect(html).toMatch(/type="checkbox"[^>]*checked=""/);
  });

  test("preparing and paused say so, and paused offers to resume", () => {
    expect(bar({ ...reading, status: "loading" })).toContain("Preparing to read");
    const paused = bar({ ...reading, status: "paused" }, false);
    expect(paused).toContain(">Paused</span>");
    expect(paused).toContain('aria-label="Resume reading"');
    expect(paused).not.toMatch(/type="checkbox"[^>]*checked=""/);
  });

  test("a failure is an alert with only a way to dismiss it", () => {
    const html = bar({ ...reading, status: "error", owner: null, error: "Could not read aloud." });
    expect(html).toContain('role="alert"');
    expect(html).toContain("Could not read aloud");
    expect(html).toContain('aria-label="Dismiss"');
    expect(html).not.toContain("Pause reading");
    expect(html).not.toContain("Read-aloud speed");
  });
});
