import { describe, expect, it } from "vitest";
import {
  calendarKey,
  choose,
  columnKey,
  datePieces,
  fieldTag,
  firstWeekday,
  monthDays,
  openPicker,
  partText,
  putRow,
  readValue,
  rowOf,
  seen,
  stepPart,
  turn,
  typeDigit,
  typeHalf,
  unfold,
  writeValue,
  yearTop,
  type DateKind,
} from "./date-value";

const NOW = new Date(2026, 11, 31, 14, 5);
const picker = (day: string, time = "09:05") => openPicker(readValue("datetime", `${day}T${time}`, true), true, NOW);
const line = (kind: DateKind, tag: string) =>
  datePieces(kind, tag)
    .map((piece) => ("part" in piece ? piece.part : piece.between))
    .join("");

describe("the segments", () => {
  it("stand in the language's own order", () => {
    expect(line("date", "en-US")).toBe("month/day/year");
    expect(line("date", "en-GB")).toBe("day/month/year");
    expect(line("date", "pl")).toBe("day.month.year");
    expect(line("date", "sv")).toBe("year-month-day");
    expect(line("time", "pl")).toBe("hour:minute");
    expect(line("time", "en-US")).toBe("hour:minute half");
    expect(line("time", "ko")).toBe("half hour:minute");
    expect(line("datetime", "de")).toBe("day.month.year, hour:minute");
    expect(line("datetime", "fr")).toBe("day/month/year hour:minute");
  });

  it("take the system's region only in its own language", () => {
    expect(fieldTag("en", ["en-PL", "pl-PL"])).toBe("en-PL");
    expect(fieldTag("en", ["pl-PL"])).toBe("en");
    expect(fieldTag("pl", [])).toBe("pl");
  });

  it("show what is missing", () => {
    expect(partText("day", undefined, "en")).toBe("dd");
    expect(partText("half", undefined, "en")).toBe("--");
    expect(partText("year", 7, "en")).toBe("0007");
    expect(partText("half", 1, "ko")).toBe("오후");
  });
});

describe("the value", () => {
  it("is read and written in the form of its kind", () => {
    for (const twelve of [true, false]) {
      for (const [kind, value] of [
        ["date", "2027-01-02"],
        ["date", "0007-01-02"],
        ["time", "00:05"],
        ["time", "12:00"],
        ["time", "23:59"],
        ["datetime", "2027-01-02T09:05"],
      ] as const)
        expect(writeValue(kind, readValue(kind, value, twelve), twelve)).toBe(value);
    }
    expect(readValue("time", "00:05", true)).toEqual({ hour: 12, minute: 5, half: 0 });
  });

  it("is empty for a text that is no such value", () => {
    expect(readValue("date", "2027-02-30", false)).toEqual({});
    expect(readValue("date", "2027-01-02T09:05", false)).toEqual({});
    expect(readValue("time", "24:00", false)).toEqual({});
    expect(readValue("datetime", "2027-01-02", false)).toEqual({});
    expect(readValue("datetime", "", false)).toEqual({});
  });

  it("is empty while a segment is, or the day does not exist", () => {
    expect(writeValue("date", { year: 2027, month: 2 }, false)).toBe("");
    expect(writeValue("date", { year: 2027, month: 2, day: 30 }, false)).toBe("");
    expect(writeValue("time", { hour: 9, minute: 5 }, true)).toBe("");
  });
});

describe("typing", () => {
  it("moves on once no other digit fits", () => {
    expect(typeDigit("month", "", "1", false)).toEqual({ typed: "1", value: 1, full: false });
    expect(typeDigit("month", "1", "2", false)).toEqual({ typed: "12", value: 12, full: true });
    expect(typeDigit("month", "", "2", false)).toEqual({ typed: "2", value: 2, full: true });
    expect(typeDigit("day", "3", "9", false)).toEqual({ typed: "39", value: 31, full: true });
    expect(typeDigit("hour", "", "2", false).full).toBe(false);
    expect(typeDigit("hour", "", "2", true).full).toBe(true);
  });

  it("empties a segment at zero where zero is no value", () => {
    expect(typeDigit("day", "", "0", false).value).toBeUndefined();
    expect(typeDigit("hour", "", "0", false).value).toBe(0);
  });

  it("stays in the year, which takes four digits", () => {
    expect(typeDigit("year", "202", "7", false)).toEqual({ typed: "2027", value: 2027, full: false });
    expect(typeDigit("year", "2027", "5", false).value).toBe(2027);
  });

  it("knows a half of the day by its first letter", () => {
    expect(typeHalf("P", "en")).toBe(1);
    expect(typeHalf("a", "en")).toBe(0);
    expect(typeHalf("x", "en")).toBeUndefined();
  });

  it("steps past either end to the other", () => {
    expect(stepPart("minute", 59, true, false, 2026)).toBe(0);
    expect(stepPart("hour", 1, false, true, 2026)).toBe(12);
    expect(stepPart("day", undefined, false, false, 2026)).toBe(31);
    expect(stepPart("year", undefined, false, false, 2026)).toBe(2026);
  });
});

describe("the calendar", () => {
  it("opens at the value, or at now", () => {
    expect(picker("2027-01-02").opened).toEqual({ day: "2027-01-02", time: 545 });
    expect(openPicker({ day: 3 }, false, NOW).opened).toEqual({ day: "2026-12-31", time: 845 });
  });

  it("goes by days, weeks and months", () => {
    const to = (day: string, key: string) => calendarKey(picker(day), key)?.day;
    expect(to("2027-01-01", "ArrowLeft")).toBe("2026-12-31");
    expect(to("2027-01-30", "ArrowDown")).toBe("2027-02-06");
    expect(to("2027-01-15", "Home")).toBe("2027-01-01");
    expect(to("2027-01-01", "Home")).toBe("2026-12-01");
    expect(to("2027-01-15", "End")).toBe("2027-01-31");
    expect(to("2027-01-31", "End")).toBe("2027-02-28");
    expect(to("2028-01-31", "PageDown")).toBe("2028-02-29");
    expect(to("2027-01-31", "PageUp")).toBe("2026-12-31");
    expect(to("9999-12-31", "ArrowRight")).toBe("9999-12-31");
    expect(calendarKey(picker("2027-01-01"), "a")).toBeNull();
  });

  it("stops at the first and the last year", () => {
    expect(turn(picker("9999-12-05"), 1).day).toBe("9999-12-05");
    expect(turn(picker("0001-01-05"), -1).day).toBe("0001-01-05");
    expect(choose(picker("2027-01-05"), "2027-03-04").month).toBe("2027-03-01");
  });

  it("shows six weeks from the region's first weekday", () => {
    expect(firstWeekday("en")).toBe(0);
    expect(firstWeekday("en-GB")).toBe(1);
    expect(firstWeekday("pl")).toBe(1);
    const days = monthDays("2027-01-01", 1);
    expect([days[0], days[41], days.length]).toEqual(["2026-12-28", "2027-02-07", 42]);
    expect(monthDays("2027-01-01", 0)[0]).toBe("2026-12-27");
  });

  it("keeps the list of years in place as another one unfolds", () => {
    const open = { ...picker("2027-01-02"), years: { unfolded: 2027, from: 2027, scrolled: 0 } };
    const above = unfold(open, 2025);
    expect(yearTop(above.years!, 2025)).toBe(yearTop(open.years, 2025));
    expect(yearTop(above.years!, 2026)).toBe(yearTop(open.years, 2026) + 103);
    expect(unfold(above, 2027).years).toEqual(open.years);
  });
});

describe("the columns of times", () => {
  it("put a row and keep the rest of the time", () => {
    const at = picker("2027-01-02", "21:05");
    expect(putRow(at, "hour", 0, true).time).toBe(12 * 60 + 5);
    expect(putRow(at, "hour", 3, false).time).toBe(3 * 60 + 5);
    expect(putRow(at, "minute", 40, true).time).toBe(21 * 60 + 40);
    expect(putRow(at, "half", 0, true).time).toBe(9 * 60 + 5);
    expect(rowOf(at.time, "half", true)).toBe(1);
  });

  it("turn past their end and follow the chosen row", () => {
    const at = picker("2027-01-02", "11:59");
    expect(columnKey(at, "minute", "ArrowDown", true)?.time).toBe(11 * 60);
    expect(columnKey(at, "minute", "ArrowDown", true)?.scrolled.minute).toBe(0);
    expect(columnKey(at, "minute", "ArrowUp", true)?.scrolled.minute).toBe(-36);
    expect(columnKey(at, "half", "End", true)?.time).toBe(23 * 60 + 59);
    expect(columnKey(at, "hour", "a", true)).toBeNull();
  });

  it("scroll the shorter way round", () => {
    expect(seen(0, 3, 60)).toBe(0);
    expect(seen(0, 7, 60)).toBe(40);
    expect(seen(0, 59, 60)).toBe(-36);
  });
});
