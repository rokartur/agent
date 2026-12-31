// The worker behind the large text and table previews (T3's largeText.worker.ts): the page streams the file's bytes
// in, the worker indexes lines or parses rows, then serves pages and finds without blocking the UI thread.
import { indexDelimited } from "./file-preview-csv";
import { findPattern } from "./file-preview-find";
import { LineIndex } from "./file-preview-lines";
import { spanText } from "./file-row-text";
import { PAGE_ROWS as PAGE, type TextRequest, type TextResult } from "./file-preview-text-protocol";

/** Finding stops counting here so one letter in a huge file stays responsive. */
const MAX_FOUND = 100_000;

let mode: "lines" | "table" = "lines";
let delimiter: "," | "\t" = ",";
let index = new LineIndex();
let chunks: Uint8Array[] = [];
let offsets: number[] = [];
let byteCount = 0;
let table: ReturnType<typeof indexDelimited> | undefined;
const decoder = new TextDecoder();

const post = (result: TextResult) => (self as unknown as Worker).postMessage(result);

/** Bytes `[start, end)` across the received chunks. */
function slice(start: number, end: number): Uint8Array {
  let low = 0;
  let high = chunks.length - 1;
  while (low < high) {
    const mid = (low + high + 1) >>> 1;
    if (offsets[mid]! <= start) low = mid;
    else high = mid - 1;
  }
  const first = chunks[low];
  if (first && end <= offsets[low]! + first.length) {
    return first.subarray(start - offsets[low]!, end - offsets[low]!);
  }
  const out = new Uint8Array(end - start);
  let written = 0;
  for (let i = low; i < chunks.length && written < out.length; i++) {
    const chunk = chunks[i]!;
    const from = Math.max(0, start + written - offsets[i]!);
    const take = Math.min(chunk.length - from, out.length - written);
    if (take <= 0) continue;
    out.set(chunk.subarray(from, from + take), written);
    written += take;
  }
  return out;
}

function line(row: number) {
  const [start, end] = index.range(row);
  return decoder.decode(slice(start, end));
}

/** Rows as a spreadsheet pastes them. */
function tableLines(table: ReturnType<typeof indexDelimited>) {
  let at = -1;
  let page: string[][] = [];
  return (row: number) => {
    if (Math.floor(row / PAGE) !== at) page = table.page((at = Math.floor(row / PAGE)));
    return page[row % PAGE]!.join("\t");
  };
}

self.onmessage = (event: MessageEvent<TextRequest>) => {
  const request = event.data;
  try {
    switch (request.type) {
      case "open":
        mode = request.mode;
        delimiter = request.delimiter ?? ",";
        index = new LineIndex();
        chunks = [];
        offsets = [];
        byteCount = 0;
        table = undefined;
        break;
      case "chunk":
        offsets.push(byteCount);
        chunks.push(request.bytes);
        byteCount += request.bytes.length;
        if (mode === "lines") index.push(request.bytes);
        break;
      case "end": {
        index.finish();
        if (mode === "table") {
          table = indexDelimited(decoder.decode(slice(0, byteCount)), delimiter, PAGE);
          // The indexed text holds the source now. Release the input bytes.
          chunks = [];
          offsets = [];
          post({
            type: "meta",
            count: table.count,
            columns: table.columns,
            truncated: table.truncated || table.columnsTruncated,
          });
        } else post({ type: "meta", count: index.count, columns: 1, truncated: index.truncated });
        break;
      }
      case "page": {
        const start = request.index * PAGE;
        if (table) post({ type: "page", index: request.index, rows: table.page(request.index) });
        else {
          const rows: string[][] = [];
          for (let row = start; row < Math.min(start + PAGE, index.count); row++) rows.push([line(row)]);
          post({ type: "page", index: request.index, rows });
        }
        break;
      }
      case "find": {
        const pattern = findPattern(request.query);
        const found: [number, number][] = [];
        if (pattern) {
          const count = table?.count ?? index.count;
          let page: string[][] = [];
          outer: for (let row = 0; row < count; row++) {
            if (table && row % PAGE === 0) page = table.page(row / PAGE);
            const cells = table ? page[row % PAGE]! : [line(row)];
            for (let column = 0; column < cells.length; column++) {
              pattern.lastIndex = 0;
              while (pattern.test(cells[column]!)) {
                found.push([row, column]);
                if (found.length >= MAX_FOUND) break outer;
              }
            }
          }
        }
        post({ type: "found", id: request.id, matches: found, capped: found.length >= MAX_FOUND });
        break;
      }
      case "copy":
        post({ type: "copy", text: spanText(request.span, table ? tableLines(table) : line) });
        break;
    }
  } catch (error) {
    post({ type: "error", message: String(error instanceof Error ? error.message : error) });
  }
};
