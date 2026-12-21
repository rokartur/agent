import { useVirtualizer } from "@tanstack/react-virtual";
import { useEffect, useRef, useState } from "react";
import { DocumentNavigation } from "./file-document-navigation";
import type { PackageMessage, SheetData, Workbook } from "./file-package.worker";

function columnName(index: number) {
  let name = "";
  for (let n = index + 1; n > 0; n = Math.floor((n - 1) / 26)) name = String.fromCharCode(65 + ((n - 1) % 26)) + name;
  return name;
}

const HEIGHT = 28;
const WIDTH = 148;
const GUTTER = 60;

/** A workbook stays in its worker. Request only rectangular ranges near this
 * viewport and mount just the visible rows and columns, including sheet headers. */
function Grid({ worker, sheet, info }: { worker: Worker; sheet: number; info: Workbook[number] }) {
  const scroll = useRef<HTMLDivElement>(null);
  const [data, setData] = useState<SheetData>();
  const rowCount = Math.max(1, info.length);
  const columnCount = Math.max(1, info.columns);
  const rows = useVirtualizer({
    count: rowCount,
    getScrollElement: () => scroll.current,
    estimateSize: () => HEIGHT,
    overscan: 6,
    paddingStart: HEIGHT,
  });
  const columns = useVirtualizer({
    horizontal: true,
    count: columnCount,
    getScrollElement: () => scroll.current,
    estimateSize: () => WIDTH,
    overscan: 3,
    paddingStart: GUTTER,
  });
  const shown = rows.getVirtualItems(),
    visible = columns.getVirtualItems();
  const top = Math.max(0, Math.floor((shown[0]?.index ?? 0) / 32) * 32 - 32);
  const bottom = Math.min(rowCount, (Math.ceil(((shown.at(-1)?.index ?? 0) + 1) / 32) + 1) * 32);
  const left = Math.max(0, Math.floor((visible[0]?.index ?? 0) / 12) * 12 - 12);
  const right = Math.min(columnCount, (Math.ceil(((visible.at(-1)?.index ?? 0) + 1) / 12) + 1) * 12);
  useEffect(() => {
    const update = ({ data }: MessageEvent<PackageMessage>) => {
      if (
        data.state === "cells" &&
        data.data.sheet === sheet &&
        data.data.top === top &&
        data.data.left === left &&
        data.data.bottom === bottom &&
        data.data.right === right
      )
        setData(data.data);
    };
    worker.addEventListener("message", update);
    worker.postMessage({ op: "cells", sheet, top, bottom, left, right });
    return () => worker.removeEventListener("message", update);
  }, [worker, sheet, top, bottom, left, right]);

  return (
    <div
      ref={scroll}
      role="table"
      tabIndex={0}
      aria-label={info.name}
      aria-colcount={columnCount + 1}
      aria-rowcount={rowCount + 1}
      className="min-h-0 min-w-0 flex-1 overflow-auto text-xs selection:bg-accent/25 focus-visible:outline-accent"
    >
      <div className="relative min-w-full" style={{ height: rows.getTotalSize(), width: columns.getTotalSize() }}>
        <div
          role="row"
          aria-rowindex={1}
          className="sticky top-0 z-10 bg-surface-raised text-secondary"
          style={{ height: HEIGHT }}
        >
          <div
            role="columnheader"
            aria-colindex={1}
            className="sticky left-0 z-10 border-r border-b border-border bg-surface-raised"
            style={{ width: GUTTER, height: HEIGHT }}
          />
          {visible.map((col) => (
            <div
              key={col.key}
              role="columnheader"
              aria-colindex={col.index + 2}
              className="absolute top-0 grid place-items-center border-r border-b border-border"
              style={{ left: col.start, width: WIDTH, height: HEIGHT }}
            >
              {columnName(col.index)}
            </div>
          ))}
        </div>
        {shown.map((row) => (
          <div
            role="row"
            key={row.key}
            aria-rowindex={row.index + 2}
            className="absolute left-0 w-full hover:bg-surface-muted"
            style={{ top: row.start, height: HEIGHT }}
          >
            <div
              role="rowheader"
              aria-colindex={1}
              className="sticky left-0 z-[1] grid place-items-center border-r border-b border-border bg-surface-raised text-secondary tabular-nums"
              style={{ width: GUTTER, height: HEIGHT }}
            >
              {row.index + 1}
            </div>
            {visible.map((col) => {
              const value = data?.rows[row.index - data.top]?.[col.index - data.left] ?? "";
              return (
                <div
                  role="cell"
                  aria-colindex={col.index + 2}
                  key={col.key}
                  title={value}
                  className="absolute top-0 truncate border-r border-b border-border-subtle px-2 leading-7 select-text"
                  style={{ left: col.start, width: WIDTH, height: HEIGHT }}
                >
                  {value}
                </div>
              );
            })}
          </div>
        ))}
      </div>
    </div>
  );
}

export function Sheets({ worker, sheets }: { worker: Worker; sheets: Workbook }) {
  const [sheet, setSheet] = useState(0);
  return (
    <div data-file-preview="spreadsheet" className="flex min-h-0 min-w-0 flex-1 flex-col">
      <DocumentNavigation
        name="Sheet"
        index={sheet}
        total={sheets.length}
        titles={sheets.map((entry) => entry.name)}
        select={setSheet}
      />
      <Grid key={sheet} worker={worker} sheet={sheet} info={sheets[sheet]!} />
    </div>
  );
}
