import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { DateField } from "./date-field";
import { DatePicker } from "./date-picker";
import { openPicker, readValue, type DateKind } from "./date-value";

const no = () => {};
const field = (props: Partial<Parameters<typeof DateField>[0]>) =>
  renderToStaticMarkup(<DateField kind="date" label="Day" value="2027-01-02" onChange={no} {...props} />);
const picker = (kind: DateKind, twelve: boolean) =>
  renderToStaticMarkup(
    <DatePicker
      kind={kind}
      tag="en-US"
      twelve={twelve}
      picker={openPicker(readValue("datetime", "2027-01-02T21:05", twelve), twelve, new Date(2026, 11, 31))}
      onPick={no}
      onScroll={no}
      onClear={no}
      onClose={no}
    />,
  );
const count = (html: string, part: string) => html.split(part).length - 1;

describe("DateField", () => {
  it("is a group of named segments with a button for the picker", () => {
    const html = field({});
    expect(html).toContain('role="group" aria-label="Day"');
    expect(count(html, 'role="spinbutton"')).toBe(3);
    expect(html).toContain('aria-valuetext="2027"');
    expect(html).toContain('aria-label="Show date picker"');
  });

  it("shows what is missing and says what is wrong", () => {
    const html = field({ value: "", error: "Pick the day." });
    expect(html).toContain(">yyyy<");
    expect(html).toContain('aria-invalid="true"');
    expect(html).toContain('role="alert"');
  });

  it("takes no focus and has no picker while it is off", () => {
    const html = field({ disabled: true });
    expect(html).not.toContain("tabindex");
    expect(html).not.toContain("Show date picker");
  });
});

describe("DatePicker", () => {
  it("shows six weeks for a day, with the value's selected", () => {
    const html = picker("date", true);
    expect(count(html, 'role="gridcell"')).toBe(42);
    expect(html).toContain('aria-label="Jan 2, 2027" aria-selected="true"');
    expect(html).toContain(">Today<");
    expect(html).not.toContain('role="listbox"');
  });

  it("shows a column for each part of a time", () => {
    expect(count(picker("time", true), 'role="listbox"')).toBe(3);
    expect(count(picker("datetime", false), 'role="listbox"')).toBe(2);
    expect(picker("time", false)).toMatch(/aria-selected="true"[^>]*>21</);
  });
});
