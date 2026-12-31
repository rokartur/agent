import { SelectControl, SelectPopup, SelectRoot, SelectTrigger } from "@rokartur/ui/select";
import { Button } from "@rokartur/ui/button";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { Icon } from "./icon";
import {
  PAGE_ROWS,
  SQLITE_BYTES,
  type DatabaseRequest,
  type DatabaseResult,
  type TableInfo,
  type TableRows,
} from "./file-database";
import { previewSize } from "./file-preview-binary";
import { previewReadAll, type PreviewStat } from "./file-preview-ipc";
import { useTranslation } from "./internationalization";

const count = (n: number) => n.toLocaleString("en-US");
const rowCount = (n: number) => count(n) + (n === 1 ? " row" : " rows");
const INVALID = "Could not read the database. Check the file or open it in another app.";

// The database never enters React or a query cache. Switching files, switching
// to bytes and unmounting all cancel pending IPC reads and terminate the worker.
export default function DatabaseView({ session, stat, hex }: { session: string; stat: PreviewStat; hex: ReactNode }) {
  const t = useTranslation();
  const { path, size } = stat;
  const [bytes, setBytes] = useState(false);
  const [attempt, retry] = useState(0);
  const [error, setError] = useState("");
  const [tables, setTables] = useState<TableInfo[]>([]);
  const [data, setData] = useState<TableRows>();
  const [busy, setBusy] = useState(true);
  const select = useRef<(table: number, page: number) => void>(() => {});
  useEffect(() => {
    if (bytes) return;
    setBusy(true);
    setError("");
    setTables([]);
    setData(undefined);
    const controller = new AbortController();
    const { signal } = controller;
    let worker: Worker | undefined;
    let timer: ReturnType<typeof setTimeout>;
    let waiting = false;
    const close = () => {
      clearTimeout(timer);
      controller.abort();
      worker?.terminate();
      select.current = () => {};
    };
    const fail = (message = INVALID) => {
      if (signal.aborted) return;
      close();
      setError(message);
      setBusy(false);
    };
    const schedule = () => {
      clearTimeout(timer);
      timer = setTimeout(() => fail("The database took too long to open."), 15000);
    };
    const send = (request: DatabaseRequest, transfer: ArrayBuffer[] = []) => {
      if (signal.aborted || waiting || !worker) return;
      waiting = true;
      setBusy(true);
      schedule();
      try {
        worker.postMessage(request, transfer);
      } catch {
        fail();
      }
    };
    if (size > SQLITE_BYTES) {
      fail("This database is over 50 MiB. Open it in another app.");
      return;
    }
    schedule();
    previewReadAll(session, path, size, signal).then(
      (source) => {
        if (signal.aborted) return;
        if (source.length !== size) return fail();
        try {
          worker = new Worker(new URL("./file-database.worker.ts", import.meta.url), { type: "classic" });
          worker.onerror = () => fail();
          worker.onmessageerror = () => fail();
          worker.onmessage = ({ data: response }: MessageEvent<DatabaseResult>) => {
            if (signal.aborted) return;
            clearTimeout(timer);
            waiting = false;
            if (response.kind === "error") return fail(response.message);
            if (response.kind === "ready") setTables(response.tables);
            setData(response.rows);
            setBusy(false);
          };
          select.current = (table, page) => send({ kind: "select", table, page });
          send({ kind: "open", bytes: source }, [source.buffer]);
        } catch {
          fail();
        }
      },
      () => fail(),
    );
    return close;
  }, [session, path, size, bytes, attempt]);
  if (bytes) return hex;
  if (error)
    return (
      <div data-file-preview="sqlite" className="flex min-h-0 flex-1 flex-col items-center justify-center gap-3 p-4">
        <p role="alert" className="text-sm text-danger">
          {error}
        </p>
        <div className="flex gap-2">
          {size <= SQLITE_BYTES && (
            <Button size="sm" onClick={() => retry(attempt + 1)}>
              {t("Try again")}
            </Button>
          )}
          <Button size="sm" onClick={() => setBytes(true)}>
            {t("Show bytes")}
          </Button>
        </div>
      </div>
    );
  const table = data && tables[data.table];
  if (!table || !data)
    return (
      <p role="status" className="p-4 text-sm text-secondary">
        {busy ? t("Opening database…") : t("This database has no tables.")}
      </p>
    );
  const first = data.page * PAGE_ROWS;
  return (
    <div data-file-preview="sqlite" className="flex min-h-0 flex-1 flex-col text-xs">
      <div className="flex min-h-10 shrink-0 flex-wrap items-center gap-2 border-b border-border-subtle px-3 py-1">
        <div className="min-w-32 flex-1">
          <SelectRoot
            label={t("Table")}
            value={String(data.table)}
            options={tables.map((item, index) => ({
              value: String(index),
              label: item.name + " (" + rowCount(item.count) + ")",
            }))}
            onValueChange={(value) => {
              if (!busy && value) select.current(Number(value), 0);
            }}
          >
            <SelectControl>
              <SelectTrigger
                aria-label={t("Table")}
                aria-disabled={busy}
                aria-busy={busy}
                className="h-6! min-h-0! w-full gap-1 px-2 text-xs"
              />
              <SelectPopup />
            </SelectControl>
          </SelectRoot>
        </div>
        <button
          type="button"
          className="grid size-6 place-items-center rounded hover:bg-surface-muted disabled:opacity-40"
          aria-label="Previous rows"
          disabled={busy || first === 0}
          onClick={() => select.current(data.table, data.page - 1)}
        >
          <Icon name="chevron-left" className="size-3.5" />
        </button>
        <span className="shrink-0 tabular-nums" aria-live="polite">
          {table.count === 0
            ? "0 rows"
            : count(first + 1) + "–" + count(Math.min(first + PAGE_ROWS, table.count)) + " of " + count(table.count)}
        </span>
        <button
          type="button"
          className="grid size-6 place-items-center rounded hover:bg-surface-muted disabled:opacity-40"
          aria-label="Next rows"
          disabled={busy || first + PAGE_ROWS >= table.count}
          onClick={() => select.current(data.table, data.page + 1)}
        >
          <Icon name="chevron-right" className="size-3.5" />
        </button>
      </div>
      <div role="status" className="shrink-0 border-b border-border-subtle px-3 py-2 text-secondary tabular-nums">
        {rowCount(table.count)} · {data.columns.length} {data.columns.length === 1 ? "column" : "columns"} ·{" "}
        {previewSize(size)}
      </div>
      <p className="shrink-0 border-b border-border-subtle px-3 py-2 text-secondary">
        {t("Read-only. Up to 50 columns and 1,024 characters per cell. Blob contents are omitted.")}
      </p>
      <div
        className="min-h-0 flex-1 overflow-auto select-text [scrollbar-gutter:stable_both-edges]"
        key={data.table + ":" + data.page}
        tabIndex={0}
        role="region"
        aria-label={t("Table rows")}
        aria-busy={busy}
      >
        <table className="min-w-full border-separate border-spacing-0 text-xs" aria-label={path + ": " + table.name}>
          <thead className="sticky top-0 bg-background">
            <tr>
              {data.columns.map((name, i) => (
                <th
                  key={i}
                  scope="col"
                  className="border-r border-b border-border-subtle px-3 py-2 text-left font-medium whitespace-nowrap"
                >
                  {name}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {data.rows.map((row, index) => (
              <tr key={index} className="even:bg-surface-muted/30">
                {row.map((cell, column) => (
                  <td
                    key={column}
                    className="max-w-80 min-w-32 border-r border-b border-border-subtle px-3 py-1.5 align-top whitespace-pre-wrap break-words tabular-nums"
                  >
                    {cell}
                  </td>
                ))}
              </tr>
            ))}
          </tbody>
        </table>
        {!data.rows.length && <p className="p-4 text-sm text-secondary">{t("This table is empty.")}</p>}
      </div>
    </div>
  );
}
