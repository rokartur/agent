// The palette's results under their headings. Only the rows near the visible ones are in the page.
import { useCommandPalette, type CommandItem } from "@rokartur/ui/command-palette";
import { defaultRangeExtractor, useVirtualizer, type Range } from "@tanstack/react-virtual";
import { useCallback, useEffect, useMemo, type ReactNode } from "react";
import { useAppearance } from "./appearance";
import { useTranslation } from "./internationalization";
import { listLines, type Entry, type Line } from "./palette-model";

type Props = {
  /** Every row, the dimmed ones too, group after group: the kit has only those it can walk to. */
  entries: Entry[];
  label: string;
  className: string;
  /** Said in place of the rows when there are none. */
  empty: ReactNode;
  /** The heights in rem, as the stylesheet draws them. Only a dimmed row can be higher, where its reason wraps. */
  sizes: { heading: number; gap: number; row: (entry: Entry) => number };
  heading: (group: string, count: number) => ReactNode;
  /** `number` is that of the key that chooses the row, from 1. */
  row: (entry: Entry, number: number | undefined) => ReactNode;
};

/** The lines in sight and those in `kept`, in their order. */
export const drawnLines = (range: Range, kept: number[]) =>
  [...new Set([...kept, ...defaultRangeExtractor(range)])]
    .filter((at) => at >= 0 && at < range.count)
    .sort((a, b) => a - b);

export function PaletteList({ entries, label, className, empty, sizes, heading, row }: Props) {
  const t = useTranslation();
  const { listRef, inputId, safeActiveIndex } = useCommandPalette().state;
  const rem = useAppearance().shown.fontSizeInterface;
  const { lines, groups } = useMemo(() => listLines(entries), [entries]);
  useEdgeFade(!entries.length);
  const virtual = useVirtualizer({
    count: lines.length,
    getScrollElement: () => listRef.current,
    estimateSize: (at) => {
      const { entry } = lines[at]!;
      return rem * (entry ? sizes.row(entry) : sizes.heading + (at && sizes.gap));
    },
    // The old heights stay until this function changes, so a new list or font size needs a new one.
    getItemKey: useCallback((at: number) => lines[at]!.id, [lines, rem]),
    overscan: 10,
    initialRect: { width: 0, height: 330 },
    // The field names the lit row, and mod-1 to mod-9 count the first nine in the page.
    rangeExtractor: (range) =>
      drawnLines(range, [
        ...lines.flatMap(({ number }, at) => (number && number < 10 ? [at] : [])),
        lines.findIndex(({ index }) => index === safeActiveIndex),
      ]),
  });
  const drawn = virtual.getVirtualItems();
  const places = virtual.measurementsCache;
  return (
    <div
      ref={listRef}
      id={inputId + "-results"}
      role="listbox"
      aria-label={label}
      className={"palette-list " + className}
    >
      {!entries.length && empty}
      {entries.length > 0 && (
        // A press on a row would take the focus from the field.
        <div
          className="palette-rows"
          style={{ height: virtual.getTotalSize() }}
          onMouseDown={(event) => event.preventDefault()}
        >
          {groups.map(({ name, from, to }) => {
            const inside = drawn.filter(({ index }) => index >= from && index <= to);
            if (!inside.length) return null;
            const top = places[from]!.start + (from && rem * sizes.gap);
            return (
              <div
                key={name}
                role="group"
                aria-label={t(name)}
                className="absolute inset-x-0"
                style={{ top, height: places[to]!.end - top }}
              >
                {heading(name, to - from)}
                {inside.map(({ index, start, key }) => {
                  const line = lines[index]!;
                  if (!line.entry) return null;
                  return (
                    <Option
                      key={key}
                      line={line}
                      at={index}
                      top={start - top}
                      count={entries.length}
                      measure={virtual.measureElement}
                    >
                      {row(line.entry, line.number)}
                    </Option>
                  );
                })}
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}

function Option({
  line,
  at,
  top,
  count,
  measure,
  children,
}: {
  line: Line;
  at: number;
  top: number;
  count: number;
  measure: (row: HTMLElement | null) => void;
  children: ReactNode;
}) {
  const { state, actions } = useCommandPalette();
  const { inputId, safeActiveIndex, lastPointer } = state;
  const { index, number, position } = line;
  const entry = line.entry!;
  const place = { role: "option", "aria-posinset": position, "aria-setsize": count };
  if (index === undefined)
    return (
      <div
        {...place}
        ref={measure}
        data-index={at}
        aria-disabled="true"
        aria-selected="false"
        data-jump-skip=""
        className="palette-off"
        style={{ top }}
      >
        {children}
      </div>
    );
  return (
    <div
      {...place}
      id={`${inputId}-${entry.id}`}
      aria-selected={index === safeActiveIndex}
      aria-haspopup={entry.submenu ? "listbox" : undefined}
      data-jump-skip={number ? undefined : ""}
      // The first row brings its heading into view.
      style={{ top, scrollMarginTop: index ? undefined : "4rem" }}
      onClick={() => actions.choose(entry as CommandItem)}
      onPointerMove={({ clientX: x, clientY: y }) => {
        // WebKit sends a move to the row that scrolls under a pointer that stands still.
        if (x === lastPointer.current.x && y === lastPointer.current.y) return;
        lastPointer.current = { x, y };
        if (index !== safeActiveIndex) actions.setActiveIndex(index);
      }}
    >
      {children}
    </div>
  );
}

/** Marks a list whose rows go on past its top or bottom edge, for palette.css to fade that edge. */
function useEdgeFade(empty: boolean) {
  const { listRef } = useCommandPalette().state;
  useEffect(() => {
    const list = listRef.current!;
    const read = () => {
      // WebKit 26's scrollHeight is 24 px too much while the list shrinks, so what is in it is measured.
      const end = list.lastElementChild!.getBoundingClientRect().bottom;
      list.toggleAttribute("data-more-above", list.scrollTop > 1);
      list.toggleAttribute("data-more-below", end > list.getBoundingClientRect().bottom + 1);
    };
    const observer = new ResizeObserver(read);
    for (const element of [list, ...list.children]) observer.observe(element);
    list.addEventListener("scroll", read, { passive: true });
    return () => {
      observer.disconnect();
      list.removeEventListener("scroll", read);
    };
  }, [listRef, empty]);
}
