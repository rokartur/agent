// Match T3 Code Nightly 6517's BinaryViewer (MIT, public/licenses/t3-code-MIT.txt).
// The worker accepts a byte snapshot and numeric table/page indexes. There is no
// SQL, host path, database handle or raw blob in the window protocol.
import type { Database, SqlJsStatic } from "sql.js";

export const SQLITE_BYTES = 50 * 1024 * 1024;
export const PAGE_ROWS = 50;
export type TableInfo = { name: string; count: number };
export type TableRows = { table: number; page: number; columns: string[]; rows: string[][] };
export type DatabaseRequest = { kind: "open"; bytes: Uint8Array } | { kind: "select"; table: number; page: number };
export type DatabaseResult =
  | { kind: "ready"; tables: TableInfo[]; rows?: TableRows }
  | { kind: "rows"; rows: TableRows }
  | { kind: "error"; message: string };
export class DatabaseProblem extends Error {}

function identifier(name: unknown) {
  if (typeof name !== "string" || name.length > 512 || name.includes("\0"))
    throw new DatabaseProblem("This database has unsupported table or column names.");
  return '"' + name.replaceAll('"', '""') + '"';
}

function listTables(db: Database) {
  const tables: TableInfo[] = [];
  // SQLite classifies virtual tables, their shadow tables and views separately.
  // Do not infer this from SQL text, which can vary in whitespace and case.
  const list = db.prepare("PRAGMA main.table_list");
  try {
    let scanned = 0;
    while (list.step()) {
      if (++scanned > 1024) throw new DatabaseProblem("This database has too many schema entries.");
      const [schema, name, kind] = list.get();
      if (schema !== "main" || kind !== "table" || typeof name !== "string" || /^sqlite_/i.test(name)) continue;
      if (tables.length >= 100) throw new DatabaseProblem("This database has more than 100 tables.");
      const count = Number(db.exec("SELECT count(*) FROM main." + identifier(name))[0]?.values[0]?.[0]);
      if (!Number.isSafeInteger(count) || count < 0) throw new DatabaseProblem("This table is unavailable.");
      tables.push({ name, count });
    }
  } finally {
    list.free();
  }
  return tables.sort((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : 0));
}

function readPage(db: Database, tables: TableInfo[], table: number, page: number): TableRows {
  const entry = tables[table];
  if (
    !Number.isSafeInteger(table) ||
    !entry ||
    !Number.isSafeInteger(page) ||
    page < 0 ||
    page * PAGE_ROWS >= Math.max(entry.count, 1)
  )
    throw new DatabaseProblem("This page is unavailable.");
  const source = identifier(entry.name);
  const columns: string[] = [];
  const info = db.prepare("PRAGMA main.table_xinfo(" + source + ")");
  try {
    while (columns.length < 50 && info.step()) {
      const row = info.get();
      // Hidden=1 is a hidden column. Codes 2 and 3 are visible generated columns.
      if (row[6] !== 1) columns.push(String(row[1]));
    }
  } finally {
    info.free();
  }
  if (!columns.length) throw new DatabaseProblem("This table is unavailable.");
  // Bound the text before it leaves SQLite. Never copy a blob into a JavaScript cell.
  const fields = columns.map((name) => {
    const col = identifier(name);
    return (
      "CASE WHEN typeof(" +
      col +
      ")='blob' THEN '[blob: '||length(" +
      col +
      ")||CASE length(" +
      col +
      ") WHEN 1 THEN ' byte]' ELSE ' bytes]' END ELSE substr(CAST(" +
      col +
      " AS TEXT),1,1024) END"
    );
  });
  const result = db.exec("SELECT " + fields.join(",") + " FROM main." + source + " LIMIT ? OFFSET ?", [
    PAGE_ROWS,
    page * PAGE_ROWS,
  ])[0];
  const rows = result?.values.map((row) => row.map((cell) => (cell === null ? "NULL" : String(cell)))) ?? [];
  return { table, page, columns, rows };
}

export function databaseSnapshot(engine: SqlJsStatic, bytes: Uint8Array) {
  if (bytes.byteLength > SQLITE_BYTES)
    throw new DatabaseProblem("This database is over 50 MiB. Open it in another app.");
  if (bytes.byteLength < 100 || new TextDecoder().decode(bytes.subarray(0, 16)) !== "SQLite format 3\0")
    throw new DatabaseProblem("This file is not a readable SQLite database.");
  const db = new engine.Database(bytes);
  try {
    db.run(
      "PRAGMA trusted_schema=OFF; PRAGMA temp_store=MEMORY; PRAGMA cache_size=-2048; PRAGMA hard_heap_limit=33554432; PRAGMA query_only=ON;",
    );
    if (
      db.exec("PRAGMA query_only")[0]?.values[0]?.[0] !== 1 ||
      db.exec("PRAGMA trusted_schema")[0]?.values[0]?.[0] !== 0
    )
      throw new DatabaseProblem("A read-only preview is unavailable.");
    const tables = listTables(db);
    return {
      tables,
      page: (table: number, page: number) => readPage(db, tables, table, page),
      close: () => db.close(),
    };
  } catch (error) {
    db.close();
    throw error;
  }
}
