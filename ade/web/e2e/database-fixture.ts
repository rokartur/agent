import { createRequire } from "node:module";

// Test-only database, generated entirely in memory. Never open a developer's database.
export async function makeDatabase(sql: string) {
  const init: typeof import("sql.js") = createRequire(import.meta.url)("sql.js/dist/sql-asm.js");
  const engine = await init();
  const db = new engine.Database();
  try {
    db.run(sql);
    return db.export();
  } finally {
    db.close();
  }
}

/** `image` is the address in a cell that reads like markup. */
export function previewDatabase(image = "https://example.invalid/never-fetch") {
  return makeDatabase(`CREATE TABLE orders (id INTEGER, note TEXT, photo BLOB, missing TEXT, doubled INTEGER GENERATED ALWAYS AS (id * 2) VIRTUAL);
    WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<53)
      INSERT INTO orders (id,note,photo) SELECT i,'Example '||i,zeroblob(i) FROM n;
    UPDATE orders SET note='<img src="${image}">' WHERE id=2;
    CREATE TABLE stock (size INTEGER, left INTEGER, available INTEGER GENERATED ALWAYS AS (size-left) STORED);
    INSERT INTO stock (size,left) VALUES (10,3);`);
}
