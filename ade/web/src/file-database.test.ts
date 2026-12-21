import { createRequire } from "node:module";
import { expect, test } from "vitest";
import { makeDatabase, previewDatabase } from "../e2e/database-fixture";
import { databaseSnapshot, SQLITE_BYTES } from "./file-database";

const init: typeof import("sql.js") = createRequire(import.meta.url)("sql.js/dist/sql-asm.js");

test("a database snapshot pages only the requested table and preserves the original bytes", async () => {
  const input = await previewDatabase();
  const before = input.slice();
  const snapshot = databaseSnapshot(await init(), input);
  try {
    expect(snapshot.tables).toEqual([
      { name: "orders", count: 53 },
      { name: "stock", count: 1 },
    ]);
    const rows = snapshot.page(0, 0);
    expect(rows.columns).toEqual(["id", "note", "photo", "missing", "doubled"]);
    expect(rows.rows).toHaveLength(50);
    expect(rows.rows[0]).toEqual(["1", "Example 1", "[blob: 1 byte]", "NULL", "2"]);
    expect(snapshot.page(0, 1).rows.at(-1)).toEqual(["53", "Example 53", "[blob: 53 bytes]", "NULL", "106"]);
    expect(snapshot.page(1, 0).rows).toEqual([["10", "3", "7"]]);
    for (const [table, page] of [
      [-1, 0],
      [1, 1],
      [0, 2],
      [0, -1],
      [0, 0.5],
      [0, Number.MAX_SAFE_INTEGER],
    ])
      expect(() => snapshot.page(table, page)).toThrow(/unavailable/);
  } finally {
    snapshot.close();
  }
  expect(input).toEqual(before);
});

test("views, virtual and shadow tables stay unavailable, ordinary quoted names work", async () => {
  const bytes = await makeDatabase(`CREATE VIRTUAL TABLE search USING fts3(note);
    INSERT INTO search VALUES('sample');
    CREATE VIEW audit AS SELECT * FROM search;
    CREATE TABLE "two ""quotes""" ("field ""one""" TEXT);
    INSERT INTO "two ""quotes""" VALUES ('sample text');
    CREATE TABLE empty (k TEXT);`);
  const snapshot = databaseSnapshot(await init(), bytes);
  try {
    expect(snapshot.tables).toEqual([
      { name: "empty", count: 0 },
      { name: 'two "quotes"', count: 1 },
    ]);
    expect(snapshot.page(0, 0).rows).toEqual([]);
    expect(snapshot.page(1, 0)).toEqual({ table: 1, page: 0, columns: ['field "one"'], rows: [["sample text"]] });
  } finally {
    snapshot.close();
  }
});

test("only fifty columns and 1024 characters per cell leave the reader, blob data stays in memory", async () => {
  const fields = Array.from({ length: 51 }, (_, index) => "f" + index + " TEXT");
  const bytes = await makeDatabase(
    "CREATE TABLE wide (note TEXT, photo BLOB, " +
      fields.join(",") +
      "); INSERT INTO wide(note,photo) VALUES ('" +
      "x".repeat(9000) +
      "', zeroblob(1200000));",
  );
  const snapshot = databaseSnapshot(await init(), bytes);
  try {
    const result = snapshot.page(0, 0);
    expect(result.columns).toHaveLength(50);
    expect(result.rows[0]).toHaveLength(50);
    expect(result.rows[0][0]).toHaveLength(1024);
    expect(result.rows[0][1]).toBe("[blob: 1200000 bytes]");
  } finally {
    snapshot.close();
  }
});

test("an invalid file, more than 100 tables and oversized input are refused", async () => {
  const engine = await init();
  expect(() => databaseSnapshot(engine, new Uint8Array(2048))).toThrow(/SQLite/);
  expect(() => databaseSnapshot(engine, new Uint8Array(SQLITE_BYTES + 1))).toThrow(/50 MiB/);
  const tooMany = await makeDatabase(
    Array.from({ length: 101 }, (_, index) => "CREATE TABLE t" + index + " (id INTEGER);").join(""),
  );
  expect(() => databaseSnapshot(engine, tooMany)).toThrow(/100 tables/);
});
