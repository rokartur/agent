// What a date or time field opens: a calendar with its list of months, and columns of times. They have the sizes and
// keys of Chromium's own, in the colors of the interface.
import { motionTokens } from "@rokartur/ui/motion";
import { motion } from "motion/react";
import { useEffect, useId, useRef, type KeyboardEvent, type ReactNode } from "react";
import { flushSync } from "react-dom";
import {
  calendarKey,
  choose,
  COLUMNS,
  columnKey,
  firstOfMonth,
  firstWeekday,
  halfNames,
  localDay,
  monthDays,
  PART_NAMES,
  putRow,
  ROW,
  rowCount,
  rowOf,
  turn,
  unfold,
  utc,
  YEAR_ROW,
  yearOf,
  yearTop,
  type Column,
  type DateKind,
  type Picker,
} from "./date-value";
import { msg, useLocale } from "./internationalization";

// Chromium's drawings, BSD license in public/licenses/chromium.txt.
const GLYPHS = {
  calendar:
    "M20 3h-1V1h-2v2H7V1H5v2H4c-1.1 0-2 .9-2 2v16c0 1.1.9 2 2 2h16c1.1 0 2-.9 2-2V5c0-1.1-.9-2-2-2zm0 18H4V8h16v13z",
  time: "M11.99 2C6.47 2 2 6.48 2 12s4.47 10 9.99 10C17.52 22 22 17.52 22 12S17.52 2 11.99 2zM12 20c-4.42 0-8-3.58-8-8s3.58-8 8-8 8 3.58 8 8-3.58 8-8 8zM12.5 7H11v6l5.25 3.15.75-1.23-4.5-2.67z",
  months: "M0 1H7L3.5 5z",
  previous:
    "M14.6484 8.10156L8.5 1.95312V16H7.5V1.95312L1.35156 8.10156L0.648438 7.39844L8 0.046875L15.3516 7.39844L14.6484 8.10156Z",
  next: "M15.3516 8.60156L8 15.9531L0.648438 8.60156L1.35156 7.89844L7.5 14.0469V0H8.5V14.0469L14.6484 7.89844L15.3516 8.60156Z",
};
const VIEWS: Record<keyof typeof GLYPHS, string> = {
  calendar: "0 0 24 24",
  time: "0 0 24 24",
  months: "0 -1 7 7",
  previous: "0 0 16 16",
  next: "0 0 16 16",
};

export function DateGlyph({ name }: { name: keyof typeof GLYPHS }) {
  return (
    <svg aria-hidden viewBox={VIEWS[name]} className={`date-glyph date-glyph-${name}`}>
      <path d={GLYPHS[name]} />
    </svg>
  );
}

type Shown = {
  picker: Picker;
  /** The tag of the field, whose region starts the week. */
  tag: string;
  twelve: boolean;
  /** Shows another moment; `writes` puts it into the field too. */
  onPick: (picker: Picker, writes: boolean) => void;
  /** How far a list turned, from whatever shows by then: the wheel can turn more than once a frame. */
  onScroll: (scroll: (picker: Picker) => Picker) => void;
  onClose: () => void;
};

export function DatePicker({ kind, onClear, ...shown }: Shown & { kind: DateKind; onClear: () => void }) {
  return (
    <div className="date-picker" data-kind={kind} data-twelve={shown.twelve || undefined}>
      {kind !== "time" && <Calendar {...shown} commits={kind === "date"} onClear={onClear} />}
      {kind !== "date" && <Times {...shown} />}
    </div>
  );
}

const plain = (event: KeyboardEvent) => !event.altKey && !event.ctrlKey && !event.metaKey && !event.shiftKey;

/** Enter takes what shows; `move` answers the keys of the list itself. */
function listKey(event: KeyboardEvent, { picker, onPick, onClose }: Shown, move: (key: string) => Picker | null) {
  if (!plain(event)) return;
  const next = event.key === "Enter" ? picker : move(event.key);
  if (!next) return;
  event.preventDefault();
  event.stopPropagation();
  onPick(next, true);
  if (event.key === "Enter") onClose();
}

/** React's own wheel listener cannot keep the page behind from scrolling. */
function useWheel(onTurn: (by: number) => void) {
  const list = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const element = list.current!;
    const wheel = (event: WheelEvent) => {
      event.preventDefault();
      event.stopPropagation();
      onTurn(event.deltaY);
    };
    element.addEventListener("wheel", wheel, { passive: false });
    return () => element.removeEventListener("wheel", wheel);
  }, [onTurn]);
  return list;
}

function useWritten() {
  const { formattingLocale } = useLocale();
  return (options: Intl.DateTimeFormatOptions) => {
    const format = new Intl.DateTimeFormat(formattingLocale, { ...options, calendar: "gregory", timeZone: "UTC" });
    return (day: string) => format.format(utc(day));
  };
}

function Calendar(props: Shown & { commits: boolean; onClear: () => void }) {
  const { picker, tag, commits, onPick, onClose, onClear } = props;
  const { translate: t } = useLocale();
  const written = useWritten();
  const id = useId();
  const table = useRef<HTMLDivElement>(null);
  const monthName = written({ year: "numeric", month: "long" });
  const dayName = written({ year: "numeric", month: "short", day: "numeric" });
  const weekday = written({ weekday: "narrow" });
  const today = localDay(new Date());
  const days = monthDays(picker.month, firstWeekday(tag));
  const weeks = [0, 7, 14, 21, 28, 35].map((at) => days.slice(at, at + 7));
  const pick = (day: string) => {
    onPick(choose(picker, day), true);
    if (commits) onClose();
  };
  const turns = (glyph: "previous" | "next", name: string, by: number) => (
    <button
      type="button"
      aria-label={t(name)}
      className="date-button date-turn press"
      style={{ visibility: picker.years ? "hidden" : undefined }}
      onClick={() => onPick(turn(picker, by), true)}
    >
      <DateGlyph name={glyph} />
    </button>
  );
  return (
    <div className="date-calendar">
      <div className="date-head">
        <button
          type="button"
          className="date-title"
          data-open={picker.years ? "" : undefined}
          onClick={() => {
            const year = yearOf(picker.month);
            onPick({ ...picker, years: { unfolded: year, from: year, scrolled: 0 } }, false);
          }}
        >
          {monthName(picker.month)}
          <DateGlyph name="months" />
        </button>
        {turns("previous", msg("Show previous month"), -1)}
        {turns("next", msg("Show next month"), 1)}
      </div>
      {picker.years ? (
        <MonthList
          {...props}
          years={picker.years}
          onMonth={(months) => {
            // The month pressed goes away with the list, and the focus would go with it.
            flushSync(() => onPick({ ...turn(picker, months), years: null }, true));
            table.current?.focus();
          }}
        />
      ) : (
        <>
          <div
            ref={table}
            role="grid"
            aria-label={monthName(picker.month)}
            aria-activedescendant={`${id}${picker.day}`}
            tabIndex={0}
            data-list="day"
            className="date-table"
            onKeyDown={(event) => listKey(event, props, (key) => calendarKey(picker, key))}
          >
            <div aria-hidden className="date-week">
              {days.slice(0, 7).map((day) => (
                <span key={day} className="date-weekday">
                  {weekday(day)}
                </span>
              ))}
            </div>
            {weeks.map((week) => (
              <div key={week[0]} role="row" className="date-week">
                {week.map((day) => (
                  <div
                    key={day}
                    id={`${id}${day}`}
                    role="gridcell"
                    aria-label={dayName(day)}
                    aria-selected={day === picker.day}
                    data-chosen={day === picker.day ? "" : undefined}
                    data-today={day === today ? "" : undefined}
                    data-other={firstOfMonth(day) === picker.month ? undefined : ""}
                    className="date-cell date-day"
                    onClick={() => pick(day)}
                  >
                    {day === picker.day && (
                      // Inline, so Motion keeps the corners round while the mark moves.
                      <motion.span
                        aria-hidden
                        layoutId={`${id}mark`}
                        transition={motionTokens.spring.snappy}
                        style={{ borderRadius: 6 }}
                        className="date-mark"
                      />
                    )}
                    {Number(day.slice(8))}
                  </div>
                ))}
              </div>
            ))}
          </div>
          <button
            type="button"
            className="date-button date-foot date-clear press"
            onClick={() => {
              onClear();
              onClose();
            }}
          >
            {t("Clear")}
          </button>
          <button type="button" className="date-button date-foot date-today press" onClick={() => pick(today)}>
            {t("Today")}
          </button>
        </>
      )}
    </div>
  );
}

function MonthList({
  picker,
  years,
  onPick,
  onScroll,
  onMonth,
}: Shown & { years: NonNullable<Picker["years"]>; onMonth: (months: number) => void }) {
  const written = useWritten();
  const monthName = written({ year: "numeric", month: "long" });
  const short = written({ month: "short" });
  const list = useWheel((by) =>
    onScroll((old) => (old.years ? { ...old, years: { ...old.years, scrolled: old.years.scrolled + by } } : old)),
  );
  const thisMonth = firstOfMonth(localDay(new Date()));
  const near = years.from + Math.floor(years.scrolled / YEAR_ROW);
  const shown = Array.from({ length: 18 }, (_, at) => near - 6 + at).filter((year) => year >= 1 && year <= 9999);
  return (
    <div ref={list} className="date-years">
      {shown.map((year) => (
        <div key={year} className="date-year" style={{ top: yearTop(years, year) }}>
          <button
            type="button"
            tabIndex={-1}
            aria-expanded={year === years.unfolded}
            className="date-year-name"
            onClick={() => onPick(unfold(picker, year), false)}
          >
            {year}
          </button>
          {year === years.unfolded && (
            <div className="date-months">
              {Array.from({ length: 12 }, (_, at) => {
                const month = `${String(year).padStart(4, "0")}-${String(at + 1).padStart(2, "0")}-01`;
                const chosen = month === firstOfMonth(picker.day);
                return (
                  <button
                    key={month}
                    type="button"
                    aria-label={monthName(month)}
                    aria-current={chosen || undefined}
                    data-chosen={chosen ? "" : undefined}
                    data-today={month === thisMonth ? "" : undefined}
                    className="date-cell date-month"
                    onClick={() =>
                      onMonth((year - yearOf(picker.month)) * 12 + at + 1 - Number(picker.month.slice(5, 7)))
                    }
                  >
                    {short(month)}
                  </button>
                );
              })}
            </div>
          )}
        </div>
      ))}
    </div>
  );
}

function Times(props: Shown) {
  const { twelve } = props;
  const lists = useRef<HTMLDivElement>(null);
  const columns = twelve ? COLUMNS : COLUMNS.slice(0, 2);
  return (
    <div ref={lists} className="date-times">
      {columns.map((column, at) => (
        <TimeColumn
          key={column}
          {...props}
          column={column}
          onSide={(by) => (lists.current!.children[at + by] as HTMLElement | undefined)?.focus()}
        />
      ))}
    </div>
  );
}

function TimeColumn({ column, onSide, ...shown }: Shown & { column: Column; onSide: (by: -1 | 1) => void }) {
  const { picker, tag, twelve, onPick, onScroll } = shown;
  const { translate: t } = useLocale();
  const id = useId();
  const count = rowCount(column, twelve);
  const chosen = rowOf(picker.time, column, twelve);
  // The columns begin with what was chosen as it opened; the half of the day, which has two rows, does not turn.
  const opened = rowOf(picker.opened.time, column, twelve);
  const scrolled = column === "half" ? 0 : picker.scrolled[column];
  const list = useWheel((by) => {
    if (column === "half") return;
    onScroll((old) => ({ ...old, scrolled: { ...old.scrolled, [column]: old.scrolled[column] + by } }));
  });
  const first = Math.floor(scrolled / ROW);
  const rows = Array.from({ length: Math.min(count, 8) }, (_, at) => first + at);
  const label = (row: number): ReactNode => {
    if (column === "half") return halfNames(tag)[row];
    if (column === "hour" && twelve && row === 0) return "12";
    return String(row).padStart(2, "0");
  };
  return (
    <div
      ref={list}
      role="listbox"
      aria-label={t(PART_NAMES[column])}
      aria-activedescendant={`${id}${chosen}`}
      tabIndex={0}
      data-list={column}
      className="date-column"
      onKeyDown={(event) => {
        if (plain(event) && (event.key === "ArrowLeft" || event.key === "ArrowRight")) {
          event.preventDefault();
          event.stopPropagation();
          onSide(event.key === "ArrowLeft" ? -1 : 1);
          return;
        }
        listKey(event, shown, (key) => columnKey(picker, column, key, twelve));
      }}
    >
      {rows.map((at) => {
        const row = (((opened + at) % count) + count) % count;
        return (
          <div
            key={row}
            id={`${id}${row}`}
            role="option"
            aria-selected={row === chosen}
            data-chosen={row === chosen ? "" : undefined}
            className="date-cell date-time"
            style={{ top: at * ROW - scrolled }}
            onClick={() => onPick(putRow(picker, column, row, twelve), true)}
          >
            {label(row)}
          </div>
        );
      })}
    </div>
  );
}
