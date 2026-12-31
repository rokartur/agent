import type { RowSpan } from "./file-row-text";

// Messages between the large text and table previews and their worker (file-preview-text.worker.ts).

/** Rows per page the worker sends. */
export const PAGE_ROWS = 200;

export type TextRequest =
  | { type: "open"; mode: "lines" | "table"; delimiter: "," | "\t" | null }
  | { type: "chunk"; bytes: Uint8Array }
  | { type: "end" }
  | { type: "page"; index: number }
  | { type: "find"; id: number; query: string }
  | { type: "copy"; span: RowSpan };

export type TextResult =
  | { type: "meta"; count: number; columns: number; truncated: boolean }
  | { type: "page"; index: number; rows: string[][] }
  /** Each match as `[row, column]`; one entry per occurrence. */
  | { type: "found"; id: number; matches: [number, number][]; capped: boolean }
  | { type: "copy"; text: string }
  | { type: "error"; message: string };
