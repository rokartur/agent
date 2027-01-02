// What a date or time field holds and what its keys do, after Chromium's `<input type="date">`, `"time"` and
// `"datetime-local"`: the segments, the calendar and the columns of times, without the page. A day is "2027-01-02", a
// time of day its minutes since midnight.
import { msg } from "./internationalization";

export type DateKind = "date" | "time" | "datetime";
/** `hour` is 1 to 12 where a day has two halves, else 0 to 23. In `half` AM is 0 and PM is 1. */
export type Part = "day" | "month" | "year" | "hour" | "minute" | "half";
/** A segment, or what is written between two of them. */
export type Piece = { part: Part } | { between: string };
/** An empty segment has no value. */
export type Values = Partial<Record<Part, number>>;

export const PART_NAMES: Record<Part, string> = {
  day: msg("Day"),
  month: msg("Month"),
  year: msg("Year"),
  hour: msg("Hours"),
  minute: msg("Minutes"),
  half: "AM/PM",
};

const pad = (value: number, length = 2) => String(value).padStart(length, "0");
const languageOf = (tag: string) => tag.split("-")[0]!;

/** The system's own tag, with its region, when it speaks the language of `formatting`, as Chromium's fields take it. */
export function fieldTag(formatting: string, system: readonly string[]): string {
  const own = system[0];
  return own && languageOf(own) === languageOf(formatting) ? own : formatting;
}

const SAMPLE = Date.UTC(3333, 10, 22, 13, 44);
const DAY_FIGURES = { year: "numeric", month: "numeric", day: "numeric" } as const;
const CLOCK = { hour: "numeric", minute: "2-digit" } as const;

/** How the language writes a moment of `kind`: its segments in their order. */
export function datePieces(kind: DateKind, tag: string): Piece[] {
  const written = (options: Intl.DateTimeFormatOptions) =>
    new Intl.DateTimeFormat(tag, { ...options, calendar: "gregory", numberingSystem: "latn", timeZone: "UTC" })
      .formatToParts(SAMPLE)
      .map(({ type, value }): Piece => {
        if (type === "dayPeriod") return { part: "half" };
        if (type === "day" || type === "month" || type === "year" || type === "hour" || type === "minute")
          return { part: type };
        return { between: value.replaceAll("\u202f", " ") };
      });
  if (kind === "date") return written(DAY_FIGURES);
  if (kind === "time") return written(CLOCK);
  const between = ["fr", "sv", "ja", "ko", "zh"].includes(languageOf(tag)) ? " " : ", ";
  return [...written(DAY_FIGURES), { between }, ...written(CLOCK)];
}

const HALVES: Record<string, readonly [string, string]> = {
  ko: ["오전", "오후"],
  ja: ["午前", "午後"],
  zh: ["上午", "下午"],
};

export function halfNames(tag: string): readonly [string, string] {
  return HALVES[languageOf(tag)] ?? ["AM", "PM"];
}

/** The least and the most a segment takes. */
export function partRange(part: Part, twelve: boolean): [number, number] {
  switch (part) {
    case "day":
      return [1, 31];
    case "month":
      return [1, 12];
    case "year":
      return [1, 9999];
    case "hour":
      return twelve ? [1, 12] : [0, 23];
    case "minute":
      return [0, 59];
    case "half":
      return [0, 1];
  }
}

export function partText(part: Part, value: number | undefined, tag: string): string {
  if (value === undefined) return part === "day" ? "dd" : part === "month" ? "mm" : part === "year" ? "yyyy" : "--";
  if (part === "half") return halfNames(tag)[value]!;
  return pad(value, part === "year" ? 4 : 2);
}

export const utc = (day: string) => new Date(`${day}T00:00:00Z`);

function isDay(text: string): boolean {
  const at = utc(text);
  // 2026-02-30 parses as March 2.
  return /^\d{4}-\d{2}-\d{2}$/.test(text) && !Number.isNaN(at.getTime()) && at.toISOString().startsWith(text);
}

export function dayValues(day: string): Values {
  const [year, month, date] = day.split("-").map(Number);
  return { year, month, day: date };
}

export function timeValues(time: number, twelve: boolean): Values {
  const hour = Math.floor(time / 60);
  const minute = time % 60;
  return twelve ? { hour: ((hour + 11) % 12) + 1, minute, half: Math.floor(hour / 12) } : { hour, minute };
}

function dayOf({ year, month, day }: Values): string | null {
  if (year === undefined || month === undefined || day === undefined) return null;
  const text = `${pad(year, 4)}-${pad(month)}-${pad(day)}`;
  return isDay(text) ? text : null;
}

function timeOf({ hour, minute, half }: Values, twelve: boolean): number | null {
  if (hour === undefined || minute === undefined) return null;
  if (!twelve) return hour * 60 + minute;
  return half === undefined ? null : ((hour % 12) + half * 12) * 60 + minute;
}

const clock = (time: number) => `${pad(Math.floor(time / 60))}:${pad(time % 60)}`;

/** The value as its kind writes it, or "" while a segment is empty or the day does not exist. */
export function writeValue(kind: DateKind, values: Values, twelve: boolean): string {
  const day = kind === "time" ? "" : dayOf(values);
  const time = kind === "date" ? 0 : timeOf(values, twelve);
  if (day === null || time === null) return "";
  if (kind === "date") return day;
  return kind === "time" ? clock(time) : `${day}T${clock(time)}`;
}

/** The segments' values for `text`, none for a text that is no such value. */
export function readValue(kind: DateKind, text: string, twelve: boolean): Values {
  const at = kind === "datetime" ? text.indexOf("T") : kind === "date" ? text.length : -1;
  const [day, rest] = [text.slice(0, Math.max(at, 0)), text.slice(at + 1)];
  const time = /^([01]\d|2[0-3]):([0-5]\d)(:\d{2}(\.\d+)?)?$/.exec(rest);
  if ((kind !== "time" && !isDay(day)) || (kind !== "date" && !time)) return {};
  return {
    ...(kind !== "time" && dayValues(day)),
    ...(time && kind !== "date" && timeValues(Number(time[1]) * 60 + Number(time[2]), twelve)),
  };
}

/** One digit more in a segment that has `typed` since it got the focus. `full` sends the focus to the next one. */
export function typeDigit(part: Part, typed: string, digit: string, twelve: boolean) {
  const [least, most] = partRange(part, twelve);
  const long = String(most).length;
  const digits = typed.length < long ? typed + digit : typed;
  const value = Number(digits);
  return {
    typed: digits,
    value: value >= least ? Math.min(value, most) : undefined,
    // A year may have more digits in Chromium, where typing one never moves on.
    full: part !== "year" && (digits.length >= long || value * 10 > most),
  };
}

/** The half of the day whose name begins with `letter`. */
export function typeHalf(letter: string, tag: string): number | undefined {
  const at = halfNames(tag).findIndex((name) => name.toLowerCase().startsWith(letter.toLowerCase()));
  return at < 0 ? undefined : at;
}

/** Up and Down in a segment, past either end to the other. An empty year begins at this one. */
export function stepPart(part: Part, value: number | undefined, up: boolean, twelve: boolean, thisYear: number) {
  const [least, most] = partRange(part, twelve);
  if (value === undefined) return part === "year" ? thisYear : up ? least : most;
  if (up) return value >= most ? least : value + 1;
  return value <= least ? most : value - 1;
}

/** A row of the time columns, and of the list of years. */
export const ROW = 36;
export const YEAR_ROW = 25;
/** How much taller the year is whose months show. */
export const MONTHS = 103;
/** The height of a time column. */
const COLUMN = 248;

export const COLUMNS = ["hour", "minute", "half"] as const;
export type Column = (typeof COLUMNS)[number];

export type Picker = {
  /** The segments it opened with, and the day and time that showed then. */
  before: Values;
  opened: { day: string; time: number };
  day: string;
  time: number;
  /** The first day of the month that shows. */
  month: string;
  /** While months show instead of days: the year they are of, the one the list began at and how far it scrolled. */
  years: { unfolded: number; from: number; scrolled: number } | null;
  /** How far the hours and minutes scrolled. */
  scrolled: { hour: number; minute: number };
};

export const firstOfMonth = (day: string) => `${day.slice(0, 8)}01`;
export const yearOf = (day: string) => Number(day.slice(0, 4));

export function localDay(at: Date): string {
  return `${pad(at.getFullYear(), 4)}-${pad(at.getMonth() + 1)}-${pad(at.getDate())}`;
}

export function openPicker(values: Values, twelve: boolean, now: Date): Picker {
  const day = dayOf(values) ?? localDay(now);
  const time = timeOf(values, twelve) ?? now.getHours() * 60 + now.getMinutes();
  const scrolled = { hour: 0, minute: 0 };
  return { before: values, opened: { day, time }, day, time, month: firstOfMonth(day), years: null, scrolled };
}

/** Another day, null outside the years 1 to 9999. */
function shift(day: string, days: number): string | null {
  const at = utc(day);
  at.setUTCDate(at.getUTCDate() + days);
  const year = at.getUTCFullYear();
  return year >= 1 && year <= 9999 ? at.toISOString().slice(0, 10) : null;
}

const lastOfMonth = (day: string) => {
  const at = utc(firstOfMonth(day));
  at.setUTCMonth(at.getUTCMonth() + 1, 0);
  return at.toISOString().slice(0, 10);
};

export const choose = (picker: Picker, day: string): Picker => ({ ...picker, day, month: firstOfMonth(day) });

/** Another month, with the same day of it chosen, or its last one. */
export function turn(picker: Picker, months: number): Picker {
  const at = yearOf(picker.month) * 12 + Number(picker.month.slice(5, 7)) - 1 + months;
  const year = Math.floor(at / 12);
  if (year < 1 || year > 9999) return picker;
  const month = `${pad(year, 4)}-${pad((at % 12) + 1)}-01`;
  const last = lastOfMonth(month);
  const day = month.slice(0, 8) + picker.day.slice(8);
  return { ...picker, month, day: day > last ? last : day };
}

/** What a key of the calendar's days does, null for one that is not theirs. */
export function calendarKey(picker: Picker, key: string): Picker | null {
  const to = (days: number) => choose(picker, shift(picker.day, days) ?? picker.day);
  switch (key) {
    case "ArrowLeft":
      return to(-1);
    case "ArrowRight":
      return to(1);
    case "ArrowUp":
      return to(-7);
    case "ArrowDown":
      return to(7);
    case "Home":
      return choose(picker, firstOfMonth(picker.day.endsWith("-01") ? to(-1).day : picker.day));
    case "End":
      return choose(picker, lastOfMonth(to(1).day));
    case "PageUp":
      return turn(picker, -1);
    case "PageDown":
      return turn(picker, 1);
    default:
      return null;
  }
}

/** How many rows a column has before it begins again. */
export function rowCount(column: Column, twelve: boolean): number {
  if (column === "hour") return twelve ? 12 : 24;
  return column === "minute" ? 60 : 2;
}

/** The row of a column that `time` is in. */
export function rowOf(time: number, column: Column, twelve: boolean): number {
  const hour = Math.floor(time / 60);
  if (column === "hour") return twelve ? hour % 12 : hour;
  return column === "minute" ? time % 60 : Math.floor(hour / 12);
}

export function putRow(picker: Picker, column: Column, row: number, twelve: boolean): Picker {
  const hour = Math.floor(picker.time / 60);
  const minute = picker.time % 60;
  if (column === "minute") return { ...picker, time: hour * 60 + row };
  const next = column === "half" ? (hour % 12) + row * 12 : twelve ? Math.floor(hour / 12) * 12 + row : row;
  return { ...picker, time: next * 60 + minute };
}

/** How far a turning column scrolls to show the row `at` whole, from where it is now: the shorter way round. */
export function seen(scrolled: number, at: number, count: number): number {
  const view = COLUMN - ROW;
  const whole = count * ROW;
  // The row's nearest place to the middle of what shows.
  const middle = scrolled + view / 2;
  const top = at * ROW + Math.round((middle - at * ROW) / whole) * whole;
  return Math.min(Math.max(scrolled, top - view), top);
}

/** What a key of a time column does, null for one that is not its own. */
export function columnKey(picker: Picker, column: Column, key: string, twelve: boolean): Picker | null {
  const count = rowCount(column, twelve);
  const now = rowOf(picker.time, column, twelve);
  const rows: Record<string, number> = {
    ArrowUp: (now + count - 1) % count,
    ArrowDown: (now + 1) % count,
    Home: 0,
    End: count - 1,
  };
  const row = rows[key];
  if (row === undefined) return null;
  const next = putRow(picker, column, row, twelve);
  if (column === "half") return next;
  const at = (row - rowOf(picker.opened.time, column, twelve) + count) % count;
  return { ...next, scrolled: { ...next.scrolled, [column]: seen(next.scrolled[column], at, count) } };
}

/** Shows the months of another year. The years over both stay where they are. */
export function unfold(picker: Picker, year: number): Picker {
  if (!picker.years) return picker;
  const { unfolded, from, scrolled } = picker.years;
  const moved = unfolded < from === year < from ? 0 : year < from ? -MONTHS : MONTHS;
  return { ...picker, years: { unfolded: year, from, scrolled: scrolled + moved } };
}

/** Where a year of the list stands in what shows of it. */
export function yearTop({ unfolded, from, scrolled }: NonNullable<Picker["years"]>, year: number): number {
  return (year - from) * YEAR_ROW - scrolled + (year > unfolded ? MONTHS : 0) - (from > unfolded ? MONTHS : 0);
}

// The regions whose week begins on another day than Monday, as CLDR says. WebKitGTK may lack `Intl.Locale.getWeekInfo`.
const SUNDAY =
  "AG AS BD BR BS BT BW BZ CA CO DM DO ET GT GU HK HN ID IL IN JM JP KE KH KR LA MH MM MO MT MX MZ NI NP PA PE PH PK PR PT PY SA SV TH TT TW UM US VE VI WS YE ZA ZW".split(
    " ",
  );
const SATURDAY = "AE AF BH DJ DZ EG IQ IR JO KW LY OM QA SD SY".split(" ");
const HOME: Record<string, string> = { en: "US", ja: "JP", ko: "KR", pt: "BR" };

/** The day a week starts on, 0 for Sunday. */
export function firstWeekday(tag: string): number {
  const [language, ...rest] = tag.split("-");
  const region = rest.find((part) => part.length === 2) ?? HOME[language!] ?? "";
  if (SUNDAY.includes(region)) return 0;
  return SATURDAY.includes(region) ? 6 : 1;
}

/** The six weeks the calendar shows of a month. */
export function monthDays(month: string, first: number): string[] {
  const before = (utc(month).getUTCDay() - first + 7) % 7;
  const start = shift(month, -before) ?? month;
  return Array.from({ length: 42 }, (_, at) => shift(start, at)).filter((day) => day !== null);
}
