import engineUrl from "sql.js/dist/sql-asm.js?url";
import { DatabaseProblem, databaseSnapshot, type DatabaseRequest, type DatabaseResult } from "./file-database";

// Load the local, self-contained sql.js classic script only in this worker.
// No WebAssembly permission, dynamic code generation or network is needed.
declare function importScripts(url: string): void;
declare const initSqlJs: typeof import("sql.js");
let current: ReturnType<typeof databaseSnapshot> | undefined;
const reply = (result: DatabaseResult) => self.postMessage(result);
self.onmessage = async ({ data }: MessageEvent<DatabaseRequest>) => {
  try {
    if (data.kind === "open") {
      if (current) throw new DatabaseProblem("This reader already has a database.");
      importScripts(engineUrl);
      const engine = await initSqlJs();
      current = databaseSnapshot(engine, data.bytes);
      const { tables } = current;
      reply({ kind: "ready", tables, rows: tables.length ? current.page(0, 0) : undefined });
    } else if (current && data.kind === "select") {
      reply({ kind: "rows", rows: current.page(data.table, data.page) });
    }
  } catch (error) {
    reply({
      kind: "error",
      message: error instanceof DatabaseProblem ? error.message : "This file is not a readable SQLite database.",
    });
    current?.close();
    current = undefined;
  }
};
